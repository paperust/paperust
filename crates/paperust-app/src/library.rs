//! What the reader remembers on the card: the page cache of every book, the position in it and
//! the book that was open last.
//!
//! Everything lives under `/.config/paperust` in small text files of `key=value` lines, written through
//! a temporary file so that a power loss leaves the previous version.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use paperust_doc::SourcePos;
use paperust_formats::{BookSource, Format, ZipArchive, ZipLimits};
use paperust_hal::storage::Storage;
use paperust_layout::Section;

use crate::book::RenderConfig;
use crate::page_store::PagesKey;

/// Bumped when the layout or the cached files change in a way that makes old caches wrong or
/// incomplete. Version 2 added the chapter starts (`sections.txt`), version 3 their titles,
/// version 4 the pictures of EPUB books, version 5 those of FB2 books, version 6 the layout key
/// of explicit fields and the header of `pages.bin`. Changes of the layout and of the parsers
/// have versions of their own ([`paperust_layout::LAYOUT_VERSION`],
/// [`paperust_formats::PARSER_VERSION`]), and so have the page files ([`crate::page_store`]).
/// The positions in the source (D5) changed `pages.bin` (format 2), `position.txt` and
/// `bookmarks.txt` without this version: the files of the older form are read once to convert
/// them (`crate::reader`), which needs to know whether the cached pages were laid out with the
/// current settings, that is the fingerprint of this version. Page cache v2 (format 3, the files
/// of the `pages` folder in place of `pages.bin`) kept it for the same reason: an old page file
/// does not open, so the book is laid out again, and a place of the form before the positions
/// still learns whether its page was of these settings.
const CACHE_VERSION: u32 = 6;

/// A position in the source as the files of a book keep it: `spine:byte`.
fn pos_text(pos: SourcePos) -> String {
    format!("{}:{}", pos.spine, pos.byte)
}

fn parse_pos(text: &str) -> Option<SourcePos> {
    let (spine, byte) = text.split_once(':')?;
    Some(SourcePos::new(spine.parse().ok()?, byte.parse().ok()?))
}

/// Stable 64-bit FNV-1a hash.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// A path read from a file of the card, relative to its root: only plain names, so that it
/// cannot leave the card (`..`, an absolute path).
pub(crate) fn on_card(sd_root: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    let plain = relative.components().all(|component| matches!(component, std::path::Component::Normal(_)));
    (plain && !relative.as_os_str().is_empty()).then(|| sd_root.join(relative))
}

fn read_value(storage: &dyn Storage, path: &Path, key: &str) -> Option<String> {
    let text = storage.read_durable_to_string(path).ok()?;
    text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=').map(str::to_string))
}

/// The working folder of a book, named after its location, including the archive entry. Its
/// pages, bookmarks and place depend on the layout; its cover and thumbnail do not.
pub fn book_dir(data_root: &Path, source: &BookSource) -> PathBuf {
    let location = format!("{}\n{}", source.path.to_string_lossy(), source.entry.as_deref().unwrap_or(""));
    data_root.join("cache").join(format!("{:016x}", fnv1a64(location.as_bytes())))
}

/// The working folder of one book and what is stored in it.
pub struct BookFiles {
    storage: Arc<dyn Storage>,
    dir: PathBuf,
    /// Identifies the book file and the layout settings the cached pages were made for.
    fingerprint: String,
    /// Pages of a book not laid out to its end are continued (see [`BookFiles::cache_state`]),
    /// whoever made them.
    resumable: bool,
    /// The pages come from the document events and the paginator, which the cache notes.
    on_events: bool,
    /// What the pages depend on, field by field, as the page files state it.
    pages_key: PagesKey,
    /// The pattern files of hyphenation the layout got for the languages it asked for
    /// ([`crate::hyphen::lookups_key`]), as `cache.txt` keeps them; `None` for pages that do not
    /// say (made before the pattern files).
    hyphen: Option<String>,
}

impl BookFiles {
    /// `font_key` identifies a reader font from the card; empty for a built-in font.
    pub fn new(
        storage: Arc<dyn Storage>,
        data_root: &Path,
        source: &BookSource,
        config: &RenderConfig,
        font_key: &str,
    ) -> Self {
        let dir = book_dir(data_root, source);

        // A changed file or changed layout settings make the cached pages useless.
        let (size, modified) = storage
            .metadata(&source.path)
            .map(|meta| {
                let modified = meta.modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                (meta.len, modified.map_or(0, |since| since.as_secs()))
            })
            .unwrap_or((0, 0));
        let mut layout = config.cache_key().to_le_bytes().to_vec();
        layout.extend_from_slice(&paperust_formats::PARSER_VERSION.to_le_bytes());
        layout.extend_from_slice(font_key.as_bytes());
        let fingerprint = format!("{CACHE_VERSION}:{size}:{modified}:{:016x}", fnv1a64(&layout));
        let format = Format::of_name(&source.name());
        let resumable = !matches!(format, Some(Format::Markdown | Format::Fb2 | Format::Html | Format::Epub));
        let on_events = format.is_some();
        let mut settings = config.cache_key().to_le_bytes().to_vec();
        settings.extend_from_slice(font_key.as_bytes());
        let mut file = size.to_le_bytes().to_vec();
        file.extend_from_slice(&modified.to_le_bytes());
        let pages_key = PagesKey {
            book_format: match format {
                None => 0,
                Some(Format::Text) => 1,
                Some(Format::Markdown) => 2,
                Some(Format::Fb2) => 3,
                Some(Format::Html) => 4,
                Some(Format::Epub) => 5,
            },
            layout: paperust_layout::LAYOUT_VERSION,
            parser: paperust_formats::PARSER_VERSION,
            settings: fnv1a64(&settings),
            source: fnv1a64(&file),
        };
        let hyphen = None;
        Self { storage, dir, fingerprint, resumable, on_events, pages_key, hyphen }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The card the files are on.
    pub fn storage(&self) -> &dyn Storage {
        &*self.storage
    }

    /// The page file ([`crate::page_store`]).
    pub fn pages_path(&self) -> PathBuf {
        self.dir.join("pages.bin")
    }

    /// The key the page file is written with: pages of another book file or other settings do
    /// not open, even when `cache.txt` is lost or out of step with them.
    pub fn pages_key(&self) -> PagesKey {
        self.pages_key
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join("cache.txt")
    }

    fn position_path(&self) -> PathBuf {
        self.dir.join("position.txt")
    }

    /// Whether the cached pages belong to this book and these settings, and if so whether the
    /// whole book is laid out.
    ///
    /// The pages of a Markdown, FB2, HTML or EPUB book not laid out to its end are used only if
    /// the document events made them (`events=1` in `cache.txt`). Before the events, the fillers
    /// of these formats gave pages that depended on where their batches ended (Markdown kept the
    /// words of the lines after a header, a quote line, a code fence or a rule, which are dropped
    /// otherwise; FB2 dropped or restyled a title that started right after the page limit, and
    /// could put the rest of a paragraph on the page of the next section; HTML broke the lines of
    /// the rest of a block anew in the next batch when the limit fell within it), and the reader
    /// continues a book by laying it out again from the start and skipping the cached pages:
    /// continued with today's pages, such a cache could repeat or lose a line at the seam. Their
    /// complete caches stay, as `PARSER_VERSION` does.
    pub fn cache_state(&self) -> Option<bool> {
        let meta = self.meta_path();
        let storage = &*self.storage;
        if read_value(storage, &meta, "fingerprint")? != self.fingerprint {
            return None;
        }
        let complete = read_value(storage, &meta, "complete").as_deref() == Some("1");
        let resumable = self.resumable || read_value(storage, &meta, "events").as_deref() == Some("1");
        (complete || resumable).then_some(complete)
    }

    /// Whether the cached pages, if any, were laid out for this book file and these settings,
    /// complete or not: their page numbers hold now.
    pub fn same_layout(&self) -> bool {
        read_value(&*self.storage, &self.meta_path(), "fingerprint").is_some_and(|stored| stored == self.fingerprint)
    }

    /// The pattern files the cached pages were laid out with, as `cache.txt` says: `None` for
    /// pages made before the pattern files.
    pub fn stored_hyphen(&self) -> Option<String> {
        read_value(&*self.storage, &self.meta_path(), "hyphen")
    }

    /// The pattern files of the pages so far, as `cache.txt` is to say ([`BookFiles::set_hyphen`]).
    pub fn hyphen(&self) -> Option<&str> {
        self.hyphen.as_deref()
    }

    /// The pattern files of the pages from now on: those of the cached pages, or none for pages
    /// made anew ([`BookFiles::write_cache_state`] writes them).
    pub fn set_hyphen(&mut self, hyphen: Option<String>) {
        self.hyphen = hyphen;
    }

    /// Adds what the layout got for languages it asked for: true if that changed what
    /// `cache.txt` is to say.
    pub fn add_hyphen_lookups(&mut self, lookups: &[crate::hyphen::Lookup]) -> bool {
        if lookups.is_empty() {
            return false;
        }
        let known = self.hyphen.take().unwrap_or_default();
        let mut entries: Vec<String> = known.split(' ').filter(|entry| !entry.is_empty()).map(str::to_string).collect();
        // Only lookups of valid tags are written: nothing of a book's own tag that is not one
        // reaches `cache.txt`.
        for lookup in lookups {
            let Some(entry) = lookup.key() else { continue };
            let language = format!("{}=", lookup.language);
            match entries.iter_mut().find(|known| known.starts_with(&language)) {
                Some(known) => *known = entry,
                None => entries.push(entry),
            }
        }
        let hyphen = entries.join(" ");
        let changed = hyphen != known;
        self.hyphen = Some(hyphen);
        changed
    }

    /// Forgets the cached pages, so that the book is laid out again when it opens: a page of
    /// them did not read back. A failed removal leaves them as they are.
    pub fn forget_cache(&self) {
        let _ = self.storage.remove_durable(&self.meta_path());
    }

    pub fn write_cache_state(&self, complete: bool) -> io::Result<()> {
        let mut content = format!("fingerprint={}\ncomplete={}\n", self.fingerprint, u8::from(complete));
        if self.on_events {
            content.push_str("events=1\n");
        }
        if let Some(hyphen) = &self.hyphen {
            let _ = writeln!(content, "hyphen={hyphen}");
        }
        self.storage.write_durable(&self.meta_path(), content.as_bytes())
    }

    fn sections_path(&self) -> PathBuf {
        self.dir.join("sections.txt")
    }

    /// The chapters found so far: one `page<TAB>title` line each.
    pub fn sections(&self) -> Vec<Section> {
        let text = self.storage.read_durable_to_string(&self.sections_path()).unwrap_or_default();
        let mut sections: Vec<Section> = text
            .lines()
            .filter_map(|line| {
                let (page, title) = line.split_once('\t').unwrap_or((line, ""));
                Some(Section { page: page.trim().parse().ok()?, title: title.to_string() })
            })
            .collect();
        sections.sort_by_key(|section| section.page);
        sections
    }

    pub fn write_sections(&self, sections: &[Section]) -> io::Result<()> {
        // Built at its size: a book of hundreds of chapters writes this while it is laid out.
        let digits = |page: u32| page.checked_ilog10().unwrap_or(0) as usize + 1;
        let size = sections.iter().map(|section| digits(section.page) + section.title.len() + 2).sum();
        let mut content = String::with_capacity(size);
        for section in sections {
            // Writing to a `String` does not fail.
            let _ = write!(content, "{}\t", section.page);
            // A title is one line of the file.
            content.extend(section.title.chars().map(|c| if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c }));
            content.push('\n');
        }
        self.storage.write_durable(&self.sections_path(), content.as_bytes())
    }

    fn bookmarks_path(&self) -> PathBuf {
        self.dir.join("bookmarks.txt")
    }

    /// The bookmarks of the book, in the order of the book. The file starts with the line
    /// `positions`, then has one `spine:byte<TAB>label` line each; a file whose first line is a
    /// bookmark is of this form too. A file of the form before the positions gives its bookmarks
    /// to convert ([`SavedBookmarks::Legacy`]).
    pub fn bookmarks(&self) -> SavedBookmarks {
        let mut bytes = Vec::new();
        if let Ok(file) = self.storage.open_durable(&self.bookmarks_path()) {
            // A failed read leaves what was read.
            let _ = io::Read::read_to_end(&mut io::Read::take(file, MAX_BOOKMARKS_FILE_BYTES), &mut bytes);
        }
        let text = String::from_utf8_lossy(&bytes);
        let current = |line: &str| {
            let (pos, label) = line.split_once('\t')?;
            Some(Bookmark { pos: parse_pos(pos)?, label: bookmark_label(label) })
        };
        if text.lines().next().is_none_or(|first| first == BOOKMARKS_HEADER || current(first).is_some()) {
            let mut bookmarks = Vec::new();
            for bookmark in text.lines().filter_map(current) {
                if bookmarks.len() < MAX_BOOKMARKS {
                    insert_bookmark(&mut bookmarks, bookmark);
                }
            }
            return SavedBookmarks::Current(bookmarks);
        }
        let header = format!("layout\t{}", self.fingerprint);
        let same_layout = text.lines().next() == Some(header.as_str());
        // In the order of the file: the conversion puts them in the order of the book.
        let bookmarks: Vec<LegacyBookmark> = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(4, '\t');
                let (chapter, permille, page, label) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
                let chapter = chapter.parse().ok().filter(|chapter| *chapter <= MAX_BOOKMARK_CHAPTER);
                let permille = permille.parse().ok().filter(|permille| *permille <= 1000);
                let (page, guess) = match page.strip_prefix('~') {
                    Some(page) => (page, true),
                    None => (page, false),
                };
                Some(LegacyBookmark {
                    page: page.parse().ok().filter(|page| *page <= MAX_BOOKMARK_PAGE)?,
                    exact: same_layout && !guess,
                    chapter: chapter.zip(permille),
                    label: bookmark_label(label),
                })
            })
            .take(MAX_BOOKMARKS)
            .collect();
        SavedBookmarks::Legacy(bookmarks)
    }

    pub fn write_bookmarks(&self, bookmarks: &[Bookmark]) -> io::Result<()> {
        let mut content = format!("{BOOKMARKS_HEADER}\n");
        for bookmark in bookmarks.iter().take(MAX_BOOKMARKS) {
            content.push_str(&format!("{}\t{}\n", pos_text(bookmark.pos), bookmark_label(&bookmark.label)));
        }
        self.storage.write_durable(&self.bookmarks_path(), content.as_bytes())
    }

    /// Where the reader was, if it was saved: `pos=spine:byte`, the start of the page in the
    /// source, or the page and the place in its chapter of the form before the positions, with
    /// `guess=1` once the page is known to be of another layout ([`LegacyPosition::guess`]).
    pub fn position(&self) -> Option<SavedPosition> {
        let (storage, path) = (&*self.storage, self.position_path());
        let text = storage.read_durable_to_string(&path).ok()?;
        let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        if let Some(pos) = value("pos") {
            return parse_pos(pos).map(SavedPosition::At);
        }
        let page = value("page")?.parse().ok()?;
        let chapter = value("chapter").and_then(|value| value.parse().ok());
        let permille = value("permille").and_then(|value| value.parse().ok());
        let guess = value("guess").is_some();
        Some(SavedPosition::Legacy(LegacyPosition { page, chapter: chapter.zip(permille), guess }))
    }

    /// Marks the place of the form before the positions as a guess: the cached pages are about
    /// to be laid out again, and the layout they had is lost with them.
    pub fn mark_position_guess(&self) -> io::Result<()> {
        let text = self.storage.read_durable_to_string(&self.position_path())?;
        let content = format!("{}\nguess=1\n", text.trim_end());
        self.storage.write_durable(&self.position_path(), content.as_bytes())
    }

    pub fn write_position(&self, pos: SourcePos) -> io::Result<()> {
        let content = format!("pos={}\n", pos_text(pos));
        self.storage.write_durable(&self.position_path(), content.as_bytes())
    }
}

/// The first line of `bookmarks.txt` since the bookmarks are positions in the source.
const BOOKMARKS_HEADER: &str = "positions";

/// Puts a bookmark in its place in the order of the book, unless one is at the same place
/// already. Returns its index and whether it was put there. A short list: no sort is needed.
pub fn insert_bookmark(bookmarks: &mut Vec<Bookmark>, bookmark: Bookmark) -> (usize, bool) {
    let at = bookmarks.partition_point(|other| other.pos < bookmark.pos);
    let new = bookmarks.get(at).is_none_or(|other| other.pos != bookmark.pos);
    if new {
        bookmarks.insert(at, bookmark);
    }
    (at, new)
}

/// Bookmarks kept per book, as in the C++ firmware.
pub const MAX_BOOKMARKS: usize = 50;
/// Bounds of the numbers read from a `bookmarks.txt` of the form before the positions: a larger
/// page or chapter is not in any book the reader lays out, and the file is short.
const MAX_BOOKMARK_PAGE: usize = 1_000_000;
const MAX_BOOKMARK_CHAPTER: usize = paperust_layout::MAX_SECTIONS;
const MAX_BOOKMARKS_FILE_BYTES: u64 = 64 * 1024;

/// Longest label of a bookmark (the first words of its page), as in the C++ firmware.
pub const MAX_BOOKMARK_LABEL_BYTES: usize = 63;

/// A marked place in a book: the start of the page it was made on ([`paperust_layout::Page::start`]),
/// which finds its page in any layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub pos: SourcePos,
    /// The first words of the page.
    pub label: String,
}

/// The bookmarks of `bookmarks.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedBookmarks {
    Current(Vec<Bookmark>),
    /// The bookmarks of the form before the positions, to convert once.
    Legacy(Vec<LegacyBookmark>),
}

/// A bookmark of the form before the positions: a page, and the chapter and the distance into it
/// that found it in another layout, with the words of the page to look for near it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyBookmark {
    /// The page, and whether it is exact: false once the layout changed since the bookmark was
    /// made, when the chapter and the distance into it find the place, and the page is a guess.
    pub page: usize,
    pub exact: bool,
    pub chapter: Option<(usize, u32)>,
    /// The first words of the page.
    pub label: String,
}

/// Cuts a label to [`MAX_BOOKMARK_LABEL_BYTES`] on a character boundary, on one line.
pub fn bookmark_label(text: &str) -> String {
    let text = text.replace(['\t', '\n', '\r'], " ");
    let mut end = text.len().min(MAX_BOOKMARK_LABEL_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim().to_string()
}

/// The place of the reader in `position.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedPosition {
    /// The start of the page in the source.
    At(SourcePos),
    /// The form before the positions, to convert once.
    Legacy(LegacyPosition),
}

/// A place in a book of the form before the positions. The page number is exact for the layout
/// it was saved with; the chapter and the distance into it find the same place after the layout
/// settings change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyPosition {
    pub page: usize,
    /// Index of the chapter and how far into it the page is, in thousandths of its length.
    pub chapter: Option<(usize, u32)>,
    /// The page is of another layout: the chapter finds the place.
    pub guess: bool,
}

/// The book that was open when the device went to sleep or lost power.
pub struct LastBook {
    storage: Arc<dyn Storage>,
    path: PathBuf,
    sd_root: PathBuf,
}

impl LastBook {
    pub fn new(storage: Arc<dyn Storage>, data_root: &Path, sd_root: &Path) -> Self {
        Self { storage, path: data_root.join("last-book.txt"), sd_root: sd_root.to_path_buf() }
    }

    /// The file of the stored book, whether or not it is still on the card.
    pub fn stored(&self) -> Option<PathBuf> {
        // The path is stored relative to the card, so it holds on any mount point.
        on_card(&self.sd_root, &read_value(&*self.storage, &self.path, "path")?)
    }

    pub fn load(&self) -> Option<BookSource> {
        let path = self.stored()?;
        let entry = read_value(&*self.storage, &self.path, "entry").filter(|entry| !entry.is_empty());
        self.storage.is_file(&path).then_some(BookSource { path, entry })
    }

    pub fn save(&self, source: &BookSource) -> io::Result<()> {
        let relative = source.path.strip_prefix(&self.sd_root).unwrap_or(&source.path);
        let content = format!("path={}\nentry={}\n", relative.to_string_lossy(), source.entry.as_deref().unwrap_or(""));
        self.storage.write_durable(&self.path, content.as_bytes())
    }

    pub fn clear(&self) {
        // With its backup, which would bring the book back.
        let _ = self.storage.remove_durable(&self.path);
    }
}

/// Most books the recent list keeps.
pub const MAX_RECENT: usize = 20;
/// A recent list file larger than this is damaged and ignored.
const MAX_RECENT_FILE_BYTES: u64 = 64 * 1024;
/// Page numbers above this in the recent list are damaged lines.
const MAX_RECENT_PAGE: usize = 1_000_000;

/// A book in the recent list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentBook {
    pub source: BookSource,
    pub title: String,
    /// The page the book was left on, from 1.
    pub page: usize,
    /// Pages of the book, 0 while its layout is not finished.
    pub total: usize,
}

/// The books opened last, newest first, in `/.config/paperust/recent.txt`: one line per book,
/// `path<TAB>entry in an archive<TAB>title<TAB>page<TAB>total`, the path relative to the card.
pub struct RecentBooks {
    storage: Arc<dyn Storage>,
    path: PathBuf,
    sd_root: PathBuf,
    /// The archives of the books are opened within these.
    zip: ZipLimits,
}

/// A field of a line: tabs and line breaks would split it.
fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// True if a name cannot be stored as a field without changing it.
pub(crate) fn breaks_line(text: &str) -> bool {
    text.contains(['\t', '\n', '\r'])
}

impl RecentBooks {
    pub fn new(storage: Arc<dyn Storage>, data_root: &Path, sd_root: &Path) -> Self {
        Self { storage, path: data_root.join("recent.txt"), sd_root: sd_root.to_path_buf(), zip: ZipLimits::DEFAULT }
    }

    /// Opens the archives of the books within `zip` ([`ZipLimits::DEFAULT`] unless set): a
    /// book in an archive beyond them is not on the card for this board.
    pub fn set_zip_limits(&mut self, zip: ZipLimits) {
        self.zip = zip;
    }

    #[cfg(test)]
    pub(crate) fn zip_limits(&self) -> ZipLimits {
        self.zip
    }

    /// Whether `archive`, as it opened, holds `entry`: `false` when the archive is gone or lacks
    /// the entry, `None` when it cannot tell (an archive that is damaged, beyond the board's
    /// limits or on a failing card), so that the book is not dropped for good.
    fn archive_holds(archive: &io::Result<ZipArchive>, entry: &str) -> Option<bool> {
        match archive {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
            Ok(archive) => archive.find(entry).ok().map(|found| found.is_some()),
        }
    }

    /// The stored list as it is, without checking the card. Damaged lines are skipped.
    pub fn load(&self) -> Vec<RecentBook> {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let read = self
            .storage
            .open_durable(&self.path)
            .and_then(|file| file.take(MAX_RECENT_FILE_BYTES + 1).read_to_end(&mut bytes));
        if read.is_err() || bytes.len() as u64 > MAX_RECENT_FILE_BYTES {
            return Vec::new();
        }
        let Ok(text) = String::from_utf8(bytes) else { return Vec::new() };
        let mut books: Vec<RecentBook> = Vec::new();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(path), Some(entry), Some(title), Some(page), Some(total), None) =
                (fields.next(), fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let (Ok(page), Ok(total)) = (page.parse::<usize>(), total.parse::<usize>()) else { continue };
            if page > MAX_RECENT_PAGE || total > MAX_RECENT_PAGE {
                continue;
            }
            let Some(path) = on_card(&self.sd_root, path) else { continue };
            let source = BookSource { path, entry: (!entry.is_empty()).then(|| entry.to_string()) };
            if books.iter().any(|book| book.source == source) {
                continue;
            }
            books.push(RecentBook { source, title: title.to_string(), page, total });
            if books.len() == MAX_RECENT {
                break;
            }
        }
        books
    }

    /// Writes the list as it is, newest first.
    pub fn save(&self, books: &[RecentBook]) -> io::Result<()> {
        let content: String = books
            .iter()
            .map(|book| {
                let relative = book.source.path.strip_prefix(&self.sd_root).unwrap_or(&book.source.path);
                format!(
                    "{}\t{}\t{}\t{}\t{}\n",
                    field(&relative.to_string_lossy()),
                    field(book.source.entry.as_deref().unwrap_or("")),
                    field(&book.title),
                    book.page,
                    book.total
                )
            })
            .collect();
        self.storage.write_durable(&self.path, content.as_bytes())
    }

    /// Puts a book first, or moves it there with its new page. A book whose path or archive
    /// entry has a tab or a line break is not kept: its line could not hold it.
    pub fn record(&self, book: RecentBook) -> io::Result<()> {
        let relative = book.source.path.strip_prefix(&self.sd_root).ok().map(|path| path.to_string_lossy());
        let Some(relative) = relative.filter(|relative| on_card(&self.sd_root, relative).is_some()) else {
            return Ok(());
        };
        if breaks_line(&relative) || book.source.entry.as_deref().is_some_and(breaks_line) {
            return Ok(());
        }
        let mut books = self.load();
        books.retain(|other| other.source != book.source);
        books.insert(0, book);
        books.truncate(MAX_RECENT);
        self.save(&books)
    }

    /// Drops a book from the list, as one that no longer opens.
    pub fn forget(&self, source: &BookSource) -> io::Result<()> {
        let mut books = self.load();
        let before = books.len();
        books.retain(|book| book.source != *source);
        if books.len() == before { Ok(()) } else { self.save(&books) }
    }

    /// The newest book still on the card, without checking the others or rewriting the file.
    pub fn first_present(&self) -> Option<RecentBook> {
        self.load().into_iter().find(|book| match &book.source.entry {
            None => self.storage.is_file(&book.source.path),
            Some(entry) => {
                Self::archive_holds(&ZipArchive::open_with(&book.source.path, self.zip), entry) != Some(false)
            }
        })
    }

    /// The list to show: books no longer on the card are dropped, from the file too. Each
    /// archive is opened once, for all its books, and dropped before the next one opens. A book
    /// in an archive that cannot tell whether it holds the book stays, and the file is left as
    /// it is.
    pub fn present(&self) -> Vec<RecentBook> {
        let books = self.load();
        let mut found = vec![false; books.len()];
        let mut uncertain = false;
        for (index, book) in books.iter().enumerate() {
            let path = &book.source.path;
            let in_archive = |other: &RecentBook| other.source.entry.is_some() && other.source.path == *path;
            match &book.source.entry {
                None => found[index] = self.storage.is_file(path),
                // The books of an archive seen before are known.
                Some(_) if books[..index].iter().any(in_archive) => {}
                Some(_) => {
                    let archive = ZipArchive::open_with(path, self.zip);
                    for (later, other) in books.iter().enumerate().skip(index).filter(|(_, other)| in_archive(other)) {
                        let held = other
                            .source
                            .entry
                            .as_deref()
                            .map_or(Some(false), |entry| Self::archive_holds(&archive, entry));
                        uncertain |= held.is_none();
                        found[later] = held.unwrap_or(true);
                    }
                }
            }
        }
        let present: Vec<RecentBook> =
            books.iter().zip(&found).filter(|(_, found)| **found).map(|(book, _)| book.clone()).collect();
        if present.len() != books.len() && !uncertain {
            let _ = self.save(&present);
        }
        present
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use paperust_hal::storage::StdStorage;
    use paperust_layout::{BlockStyle, Typesetting};

    fn config(width: u16) -> RenderConfig {
        RenderConfig {
            font_id: 1,
            line_compression: 1.0,
            indent_level: 0,
            spacing_level: 1,
            paragraph_alignment: BlockStyle::Justified,
            hyphenation: true,
            show_images: false,
            viewport_width: width,
            viewport_height: 765,
            typesetting: Typesetting::default(),
            css: paperust_formats::CssRules::default(),
        }
    }

    fn card(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-library-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Книги")).unwrap();
        std::fs::write(root.join("Книги/роман.txt"), "текст").unwrap();
        root
    }

    #[test]
    fn cache_is_valid_only_for_the_same_book_and_settings() {
        let root = card("cache");
        let data = root.join(crate::DATA_DIR);
        let source = BookSource::file(root.join("Книги/роман.txt"));
        let files = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "");
        assert_eq!(files.cache_state(), None, "nothing cached yet");
        files.write_cache_state(false).unwrap();
        assert_eq!(BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "").cache_state(), Some(false));
        files.write_cache_state(true).unwrap();
        assert_eq!(BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "").cache_state(), Some(true));

        // Other settings or a changed file invalidate the cache; the folder stays the same.
        let other_settings = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(500), "");
        assert_eq!(other_settings.dir(), files.dir());
        assert_eq!(other_settings.cache_state(), None);
        std::fs::write(&source.path, "текст стал длиннее").unwrap();
        assert_eq!(BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "").cache_state(), None);

        // The pages of a Markdown book that the filler before the events made are used only when
        // it is laid out to its end; those of the events are continued.
        std::fs::write(root.join("Книги/записки.md"), "# Глава\nтекст").unwrap();
        let markdown = BookFiles::new(
            Arc::new(StdStorage),
            &data,
            &BookSource::file(root.join("Книги/записки.md")),
            &config(464),
            "",
        );
        let before_events = |files: &BookFiles, complete: u8| {
            let content = format!("fingerprint={}\ncomplete={complete}\n", files.fingerprint);
            files.storage.write_durable(&files.meta_path(), content.as_bytes()).unwrap();
        };
        before_events(&markdown, 0);
        assert_eq!(markdown.cache_state(), None);
        before_events(&markdown, 1);
        assert_eq!(markdown.cache_state(), Some(true));
        markdown.write_cache_state(false).unwrap();
        assert_eq!(markdown.cache_state(), Some(false));
        markdown.write_cache_state(true).unwrap();
        assert_eq!(markdown.cache_state(), Some(true));
        let in_archive = BookFiles::new(
            Arc::new(StdStorage),
            &data,
            &BookSource::zip_entry(&source.path, "docs/записки.MD"),
            &config(464),
            "",
        );
        before_events(&in_archive, 0);
        assert_eq!(in_archive.cache_state(), None);
        in_archive.write_cache_state(false).unwrap();
        assert_eq!(in_archive.cache_state(), Some(false));
        // So are those of an FB2, HTML or EPUB book, also one in an archive.
        std::fs::write(root.join("Книги/роман.fb2"), "<FictionBook/>").unwrap();
        std::fs::write(root.join("Книги/страница.html"), "<p>текст</p>").unwrap();
        std::fs::write(root.join("Книги/книга.epub"), "PK").unwrap();
        for book in [
            BookSource::file(root.join("Книги/роман.fb2")),
            BookSource::zip_entry(&source.path, "книги/роман.FB2"),
            BookSource::file(root.join("Книги/страница.html")),
            BookSource::zip_entry(&source.path, "книги/страница.xhtml"),
            BookSource::file(root.join("Книги/книга.epub")),
        ] {
            let book = BookFiles::new(Arc::new(StdStorage), &data, &book, &config(464), "");
            before_events(&book, 0);
            assert_eq!(book.cache_state(), None);
            before_events(&book, 1);
            assert_eq!(book.cache_state(), Some(true));
            book.write_cache_state(false).unwrap();
            assert_eq!(book.cache_state(), Some(false));
        }

        // An entry of an archive has its own folder.
        let entry = BookFiles::new(
            Arc::new(StdStorage),
            &data,
            &BookSource::zip_entry(&source.path, "a.txt"),
            &config(464),
            "",
        );
        assert_ne!(entry.dir(), files.dir());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The bookmarks of a file of the current form.
    fn current(files: &BookFiles) -> Vec<Bookmark> {
        match files.bookmarks() {
            SavedBookmarks::Current(bookmarks) => bookmarks,
            SavedBookmarks::Legacy(bookmarks) => panic!("bookmarks of the old form: {bookmarks:?}"),
        }
    }

    fn legacy(files: &BookFiles) -> Vec<LegacyBookmark> {
        match files.bookmarks() {
            SavedBookmarks::Legacy(bookmarks) => bookmarks,
            SavedBookmarks::Current(bookmarks) => panic!("bookmarks of the current form: {bookmarks:?}"),
        }
    }

    #[test]
    fn bookmarks_round_trip_as_positions_in_any_layout() {
        let root = card("bookmarks");
        let data = root.join(crate::DATA_DIR);
        let source = BookSource::file(root.join("Книги/роман.txt"));
        let files = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "");
        assert!(current(&files).is_empty());
        let mark = |spine, byte, label: &str| Bookmark { pos: SourcePos::new(spine, byte), label: label.to_string() };
        let late = mark(2, 500, "Глава\tтри");
        let early = mark(0, 120_000, "Начало");
        let plain = mark(1, 7, "Без главы");
        files.write_bookmarks(&[late.clone(), early.clone(), plain.clone()]).unwrap();
        // In the order of the book; a label is one line.
        let read = current(&files);
        assert_eq!(read, [early.clone(), plain.clone(), Bookmark { label: "Глава три".to_string(), ..late.clone() }]);
        // The same in another layout.
        let other = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(400), "");
        assert_eq!(current(&other), read);

        // At most fifty; long labels are cut on a character boundary; bad lines are skipped, and
        // so is a second bookmark at the same place.
        let many: Vec<Bookmark> = (0..60).map(|byte| mark(0, byte, &"ж".repeat(40))).collect();
        files.write_bookmarks(&many).unwrap();
        let read = current(&files);
        assert_eq!(read.len(), MAX_BOOKMARKS);
        assert_eq!(read[0].label, "ж".repeat(31));
        files.write_bookmarks(std::slice::from_ref(&early)).unwrap();
        let path = files.dir().join("bookmarks.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        let bad = "x\ty\nnonsense\n0:120000\tagain\n70000:1\tspine\n1:-1\tbyte\n3:4\tтекст\n";
        std::fs::write(&path, format!("{text}{bad}")).unwrap();
        assert_eq!(current(&files), [early.clone(), mark(3, 4, "текст")]);
        // A file that lost its first line is of this form if that line is a bookmark.
        std::fs::write(&path, "3:4\tтекст\n0:120000\tНачало\n").unwrap();
        assert_eq!(current(&files), [early.clone(), mark(3, 4, "текст")]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bookmarks_of_the_old_form_are_read_to_convert() {
        let root = card("old-bookmarks");
        let data = root.join(crate::DATA_DIR);
        let source = BookSource::file(root.join("Книги/роман.txt"));
        let files = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "");
        let path = files.dir().join("bookmarks.txt");
        std::fs::create_dir_all(files.dir()).unwrap();
        // As the firmware before the positions wrote them, in this layout.
        let old =
            format!("layout\t{}\n2\t500\t40\tГлава три\n0\t120\t3\tНачало\n-\t-\t~7\tБез главы\n", files.fingerprint);
        std::fs::write(&path, &old).unwrap();
        let mark =
            |page, exact, chapter, label: &str| LegacyBookmark { page, exact, chapter, label: label.to_string() };
        assert_eq!(
            legacy(&files),
            [
                mark(40, true, Some((2, 500)), "Глава три"),
                mark(3, true, Some((0, 120)), "Начало"),
                mark(7, false, None, "Без главы")
            ]
        );
        // Another layout: the pages are guesses.
        let other = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(400), "");
        assert!(legacy(&other).iter().all(|bookmark| !bookmark.exact));
        assert_eq!(legacy(&other)[1].chapter, Some((0, 120)));

        // Numbers out of range are dropped; a file without its header line keeps every bookmark,
        // as guesses; bytes that are not UTF-8 do not lose the other lines.
        let hostile = format!("3\t1001\t9\ta\n{}\t5\t9\tb\n1\t5\t{}\tc\n", usize::MAX, usize::MAX);
        std::fs::write(&path, hostile).unwrap();
        let read = legacy(&files);
        assert_eq!(read.len(), 2);
        assert!(read.iter().all(|bookmark| bookmark.chapter.is_none() && !bookmark.exact));
        let mut bytes = b"0\t10\t4\t".to_vec();
        bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
        bytes.extend_from_slice("0\t20\t6\tслово\n".as_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(legacy(&files).len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn position_and_last_book_round_trip() {
        let root = card("position");
        let data = root.join(crate::DATA_DIR);
        let source = BookSource::zip_entry(root.join("Книги/роман.txt"), "глава/один.md");
        let files = BookFiles::new(Arc::new(StdStorage), &data, &source, &config(464), "");
        assert_eq!(files.position(), None);
        files.write_position(SourcePos::new(3, 41_000)).unwrap();
        assert_eq!(files.position(), Some(SavedPosition::At(SourcePos::new(3, 41_000))));
        // The form before the positions, to convert.
        let path = files.dir().join("position.txt");
        std::fs::write(&path, "page=41\n").unwrap();
        let old = |page, chapter, guess| Some(SavedPosition::Legacy(LegacyPosition { page, chapter, guess }));
        assert_eq!(files.position(), old(41, None, false));
        std::fs::write(&path, "page=42\nchapter=3\npermille=250").unwrap();
        assert_eq!(files.position(), old(42, Some((3, 250)), false));
        files.mark_position_guess().unwrap();
        assert_eq!(files.position(), old(42, Some((3, 250)), true));
        std::fs::write(&path, "page=42\nchapter=3\npermille=250\n").unwrap();
        let in_chapter = LegacyPosition { page: 42, chapter: Some((3, 250)), guess: false };
        std::fs::write(&path, "pos=3:x\npage=1\n").unwrap();
        assert_eq!(files.position(), None, "a bad position is no position");

        assert!(files.sections().is_empty());
        let chapters = vec![
            Section { page: 0, title: "Глава первая".to_string() },
            Section { page: 13, title: String::new() },
            Section { page: 40, title: "Tab\tand newline\nin a title".to_string() },
        ];
        files.write_sections(&chapters).unwrap();
        let read = files.sections();
        assert_eq!(read[..2], chapters[..2]);
        assert_eq!(read[2], Section { page: 40, title: "Tab and newline in a title".to_string() });

        let last = LastBook::new(Arc::new(StdStorage), &data, &root);
        assert_eq!(last.load(), None);
        last.save(&source).unwrap();
        assert_eq!(last.load(), Some(source.clone()));
        // The stored path is relative to the card.
        assert_eq!(read_value(&StdStorage, &data.join("last-book.txt"), "path").as_deref(), Some("Книги/роман.txt"));
        // A book that is gone is not offered.
        std::fs::remove_file(&source.path).unwrap();
        assert_eq!(last.load(), None);
        last.clear();
        assert!(!data.join("last-book.txt").exists());

        // A power loss between the two renames of a write leaves only the backup: it is still the
        // saved place and the last book, and clearing takes it too.
        std::fs::write(&source.path, "text").unwrap();
        last.save(&source).unwrap();
        let last_path = data.join("last-book.txt");
        std::fs::rename(&last_path, paperust_hal::storage::backup_path(&last_path)).unwrap();
        assert_eq!(last.load(), Some(source.clone()));
        last.clear();
        assert_eq!(last.load(), None);
        let position = files.dir().join("position.txt");
        std::fs::write(&position, "page=42\nchapter=3\npermille=250\n").unwrap();
        std::fs::rename(&position, paperust_hal::storage::backup_path(&position)).unwrap();
        assert_eq!(files.position(), Some(SavedPosition::Legacy(in_chapter)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_pages_key_follows_the_book_the_settings_and_the_font() {
        let root = card("pages-key");
        let data = root.join(crate::DATA_DIR);
        let source = BookSource::file(root.join("a.txt"));
        std::fs::write(&source.path, "text").unwrap();
        let key =
            |width, font: &str| BookFiles::new(Arc::new(StdStorage), &data, &source, &config(width), font).pages_key();
        assert_eq!(key(464, ""), key(464, ""));
        assert_ne!(key(464, ""), key(465, ""));
        assert_ne!(key(464, ""), key(464, "Serif:12345"));
        let before = key(464, "");
        std::fs::write(&source.path, "longer text").unwrap();
        assert_ne!(key(464, ""), before, "another book file");
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn recent(root: &Path, name: &str, page: usize) -> RecentBook {
        RecentBook { source: BookSource::file(root.join(name)), title: name.to_string(), page, total: 0 }
    }

    #[test]
    fn recent_books_keep_order_and_limit() {
        let root = card("recent");
        let data = root.join(crate::DATA_DIR);
        let store = RecentBooks::new(Arc::new(StdStorage), &data, &root);
        assert!(store.load().is_empty());
        for index in 0..MAX_RECENT + 3 {
            store.record(recent(&root, &format!("{index}.txt"), index + 1)).unwrap();
        }
        let books = store.load();
        assert_eq!(books.len(), MAX_RECENT);
        // Newest first; the oldest fell out.
        assert_eq!(books[0].title, format!("{}.txt", MAX_RECENT + 2));
        assert_eq!(books.last().unwrap().title, "3.txt");
        // Opening a book again moves it to the top with its new page.
        store.record(recent(&root, "10.txt", 99)).unwrap();
        let books = store.load();
        assert_eq!((books[0].title.as_str(), books[0].page), ("10.txt", 99));
        assert_eq!(books.iter().filter(|book| book.title == "10.txt").count(), 1);
        // Tabs in a title do not break the line; an archive entry round-trips.
        let zipped = RecentBook {
            source: BookSource::zip_entry(root.join("Книги/a.zip"), "в/архиве.fb2"),
            title: "Tab\there".to_string(),
            page: 3,
            total: 120,
        };
        store.record(zipped.clone()).unwrap();
        assert_eq!(store.load()[0], RecentBook { title: "Tab here".to_string(), ..zipped });
        assert!(std::fs::read_to_string(data.join("recent.txt")).unwrap().starts_with("Книги/a.zip\tв/архиве.fb2\t"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn broken_recent_lines_are_ignored_and_missing_books_dropped() {
        let root = card("recent-broken");
        let data = root.join(crate::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(root.join("here.txt"), "text").unwrap();
        std::fs::write(
            data.join("recent.txt"),
            "here.txt\t\tHere\t4\t10\n\
             too\tfew\n\
             gone.txt\t\tGone\t1\t0\n\
             here.txt\t\tDuplicate\t1\t0\n\
             big.txt\t\tBig\t99999999999\t0\n\
             \t\tNo path\t1\t0\n\
             a.txt\t\tA\tx\t0\n\
             extra.txt\t\tExtra\t1\t0\tfield\n",
        )
        .unwrap();
        let store = RecentBooks::new(Arc::new(StdStorage), &data, &root);
        let titles: Vec<String> = store.load().into_iter().map(|book| book.title).collect();
        assert_eq!(titles, ["Here", "Gone"]);
        // Shown, the book that is gone is dropped, from the file too.
        let present: Vec<String> = store.present().into_iter().map(|book| book.title).collect();
        assert_eq!(present, ["Here"]);
        assert_eq!(store.load().len(), 1);
        // An archive without the entry is gone too.
        std::fs::copy(
            PathBuf::from(concat!(env!("PAPERUST_FORMATS_DIR"), "/testdata/books/two.txt.zip")),
            root.join("two.zip"),
        )
        .unwrap();
        for entry in ["first.txt", "third.txt"] {
            store
                .record(RecentBook {
                    source: BookSource::zip_entry(root.join("two.zip"), entry),
                    title: entry.into(),
                    page: 1,
                    total: 0,
                })
                .unwrap();
        }
        let present: Vec<String> = store.present().into_iter().map(|book| book.title).collect();
        assert_eq!(present, ["first.txt", "Here"]);
        // An archive that cannot tell, damaged or beyond the board's limits, keeps its books,
        // and the file is not written while one cannot.
        std::fs::write(root.join("broken.zip"), "not a zip").unwrap();
        for (archive, entry) in [("broken.zip", "a.txt"), ("two.zip", "first.txt")] {
            store
                .record(RecentBook {
                    source: BookSource::zip_entry(root.join(archive), entry),
                    title: format!("{archive}/{entry}"),
                    page: 1,
                    total: 0,
                })
                .unwrap();
        }
        store
            .record(RecentBook {
                source: BookSource::file(root.join("gone.txt")),
                title: "Gone".into(),
                page: 1,
                total: 0,
            })
            .unwrap();
        let mut store = store;
        store.set_zip_limits(paperust_formats::ZipLimits { max_entries: 1, ..paperust_formats::ZipLimits::DEFAULT });
        let present: Vec<String> = store.present().into_iter().map(|book| book.title).collect();
        assert_eq!(present, ["two.zip/first.txt", "broken.zip/a.txt", "Here"]);
        assert_eq!(store.load().len(), 4, "the book that is gone waits for an archive that can tell");
        assert_eq!(store.first_present().map(|book| book.title).as_deref(), Some("two.zip/first.txt"));
        store.set_zip_limits(paperust_formats::ZipLimits::DEFAULT);
        std::fs::remove_file(root.join("broken.zip")).unwrap();
        let present: Vec<String> = store.present().into_iter().map(|book| book.title).collect();
        assert_eq!(present, ["two.zip/first.txt", "Here"]);
        assert_eq!(store.load().len(), 2);
        // Paths that leave the card are not read, and not written.
        std::fs::write(
            data.join("recent.txt"),
            "/etc/passwd\t\tRoot\t1\t0\n../outside.txt\t\tUp\t1\t0\nhere.txt\t\tHere\t1\t0\n",
        )
        .unwrap();
        let titles: Vec<String> = store.load().into_iter().map(|book| book.title).collect();
        assert_eq!(titles, ["Here"]);
        store
            .record(RecentBook { source: BookSource::file("/elsewhere/a.txt"), title: "A".into(), page: 1, total: 0 })
            .unwrap();
        store
            .record(RecentBook {
                source: BookSource::zip_entry(root.join("two.zip"), "tab\there.txt"),
                title: "T".into(),
                page: 1,
                total: 0,
            })
            .unwrap();
        assert_eq!(store.load().len(), 1);
        // A huge file is ignored.
        std::fs::write(data.join("recent.txt"), "x".repeat(MAX_RECENT_FILE_BYTES as usize + 1)).unwrap();
        assert!(store.load().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
