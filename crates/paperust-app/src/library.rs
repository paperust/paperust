//! What the reader remembers on the card: the page cache of every book, the position in it and
//! the book that was open last.
//!
//! Everything lives under `/.paperust` in small text files of `key=value` lines, written through
//! a temporary file so that a power loss leaves the previous version.

use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use paperust_formats::BookSource;
use paperust_layout::{RenderConfig, Section};

/// Bumped when the layout or the cached files change in a way that makes old caches wrong or
/// incomplete. Version 2 added the chapter starts (`sections.txt`), version 3 their titles,
/// version 4 the pictures of EPUB books, version 5 those of FB2 books.
const CACHE_VERSION: u32 = 5;

/// Stable 64-bit FNV-1a hash.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Writes a file so that either the old or the new content survives a power loss.
fn write_atomically(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, content)?;
    // FAT cannot rename over an existing file.
    let _ = std::fs::remove_file(path);
    std::fs::rename(&temporary, path)
}

fn read_value(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('=').map(str::to_string))
}

/// The working folder of one book and what is stored in it.
pub struct BookFiles {
    dir: PathBuf,
    /// Identifies the book file and the layout settings the cached pages were made for.
    fingerprint: String,
}

impl BookFiles {
    pub fn new(data_root: &Path, source: &BookSource, config: &RenderConfig) -> Self {
        // The folder is named after the book's location, including the archive entry.
        let location = format!("{}\n{}", source.path.to_string_lossy(), source.entry.as_deref().unwrap_or(""));
        let dir = data_root.join("cache").join(format!("{:016x}", fnv1a64(location.as_bytes())));

        // A changed file or changed layout settings make the cached pages useless.
        let (size, modified) = std::fs::metadata(&source.path)
            .map(|meta| {
                let modified = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                (meta.len(), modified.map_or(0, |since| since.as_secs()))
            })
            .unwrap_or((0, 0));
        let fingerprint =
            format!("{CACHE_VERSION}:{size}:{modified}:{:016x}", fnv1a64(format!("{config:?}").as_bytes()));
        Self { dir, fingerprint }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn pages_path(&self) -> PathBuf {
        self.dir.join("pages.bin")
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join("cache.txt")
    }

    fn position_path(&self) -> PathBuf {
        self.dir.join("position.txt")
    }

    /// Whether the cached pages belong to this book and these settings, and if so whether the
    /// whole book is laid out.
    pub fn cache_state(&self) -> Option<bool> {
        let meta = self.meta_path();
        (read_value(&meta, "fingerprint")? == self.fingerprint)
            .then(|| read_value(&meta, "complete").as_deref() == Some("1"))
    }

    pub fn write_cache_state(&self, complete: bool) -> io::Result<()> {
        let content = format!("fingerprint={}\ncomplete={}\n", self.fingerprint, u8::from(complete));
        write_atomically(&self.meta_path(), &content)
    }

    fn sections_path(&self) -> PathBuf {
        self.dir.join("sections.txt")
    }

    /// The chapters found so far: one `page<TAB>title` line each.
    pub fn sections(&self) -> Vec<Section> {
        let text = std::fs::read_to_string(self.sections_path()).unwrap_or_default();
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
        let content: String = sections
            .iter()
            // A title is one line of the file.
            .map(|section| format!("{}\t{}\n", section.page, section.title.replace(['\t', '\n', '\r'], " ")))
            .collect();
        write_atomically(&self.sections_path(), &content)
    }

    fn bookmarks_path(&self) -> PathBuf {
        self.dir.join("bookmarks.txt")
    }

    /// The bookmarks of the book, in the order of the book. The file starts with the layout the
    /// pages were counted in, then one `chapter<TAB>permille<TAB>page<TAB>label` line each, `-`
    /// for no chapter and `~` before a page that is only a guess.
    pub fn bookmarks(&self) -> Vec<Bookmark> {
        let mut bytes = Vec::new();
        if let Ok(file) = std::fs::File::open(self.bookmarks_path()) {
            // A failed read leaves what was read.
            let _ = io::Read::read_to_end(&mut io::Read::take(file, MAX_BOOKMARKS_FILE_BYTES), &mut bytes);
        }
        let text = String::from_utf8_lossy(&bytes);
        let header = format!("layout\t{}", self.fingerprint);
        let same_layout = text.lines().next() == Some(header.as_str());
        let mut bookmarks: Vec<Bookmark> = text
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
                Some(Bookmark {
                    page: page.parse().ok().filter(|page| *page <= MAX_BOOKMARK_PAGE)?,
                    exact: same_layout && !guess,
                    chapter: chapter.zip(permille),
                    label: bookmark_label(label),
                })
            })
            .take(MAX_BOOKMARKS)
            .collect();
        bookmarks.sort_by_key(Bookmark::order);
        bookmarks
    }

    pub fn write_bookmarks(&self, bookmarks: &[Bookmark]) -> io::Result<()> {
        let mut content = format!("layout\t{}\n", self.fingerprint);
        for bookmark in bookmarks.iter().take(MAX_BOOKMARKS) {
            let (chapter, permille) = match bookmark.chapter {
                Some((chapter, permille)) => (chapter.to_string(), permille.to_string()),
                None => ("-".to_string(), "-".to_string()),
            };
            let guess = if bookmark.exact { "" } else { "~" };
            content.push_str(&format!(
                "{chapter}\t{permille}\t{guess}{}\t{}\n",
                bookmark.page,
                bookmark_label(&bookmark.label)
            ));
        }
        write_atomically(&self.bookmarks_path(), &content)
    }

    /// Where the reader was, if it was saved.
    pub fn position(&self) -> Option<Position> {
        let path = self.position_path();
        let page = read_value(&path, "page")?.parse().ok()?;
        let chapter = read_value(&path, "chapter").and_then(|value| value.parse().ok());
        let permille = read_value(&path, "permille").and_then(|value| value.parse().ok());
        Some(Position { page, chapter: chapter.zip(permille) })
    }

    pub fn write_position(&self, position: &Position) -> io::Result<()> {
        let mut content = format!("page={}\n", position.page);
        if let Some((chapter, permille)) = position.chapter {
            content.push_str(&format!("chapter={chapter}\npermille={permille}\n"));
        }
        write_atomically(&self.position_path(), &content)
    }
}

/// Bookmarks kept per book, as in the C++ firmware.
pub const MAX_BOOKMARKS: usize = 50;
/// Bounds of the numbers read from `bookmarks.txt`: a larger page or chapter is not in any
/// book the reader lays out, and the file is short.
const MAX_BOOKMARK_PAGE: usize = 1_000_000;
const MAX_BOOKMARK_CHAPTER: usize = paperust_layout::MAX_SECTIONS;
const MAX_BOOKMARKS_FILE_BYTES: u64 = 64 * 1024;

/// Longest label of a bookmark (the first words of its page), as in the C++ firmware.
pub const MAX_BOOKMARK_LABEL_BYTES: usize = 63;

/// A marked place in a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// The page, and whether it is exact: false once the layout changed since the bookmark was
    /// made, when the chapter and the distance into it find the place, and the page is a guess.
    pub page: usize,
    pub exact: bool,
    pub chapter: Option<(usize, u32)>,
    /// The first words of the page.
    pub label: String,
}

impl Bookmark {
    /// Order in the book: by chapter and distance into it, then by page.
    pub fn order(&self) -> (usize, u32, usize) {
        let (chapter, permille) = self.chapter.unwrap_or((0, 0));
        (chapter, permille, self.page)
    }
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

/// A place in a book. The page number is exact for the layout it was saved with; the chapter
/// and the distance into it find the same place after the layout settings change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub page: usize,
    /// Index of the chapter and how far into it the page is, in thousandths of its length.
    pub chapter: Option<(usize, u32)>,
}

/// The book that was open when the device went to sleep or lost power.
pub struct LastBook {
    path: PathBuf,
    sd_root: PathBuf,
}

impl LastBook {
    pub fn new(data_root: &Path, sd_root: &Path) -> Self {
        Self { path: data_root.join("last-book.txt"), sd_root: sd_root.to_path_buf() }
    }

    pub fn load(&self) -> Option<BookSource> {
        // The path is stored relative to the card, so it holds on any mount point.
        let path = self.sd_root.join(read_value(&self.path, "path")?);
        let entry = read_value(&self.path, "entry").filter(|entry| !entry.is_empty());
        path.is_file().then_some(BookSource { path, entry })
    }

    pub fn save(&self, source: &BookSource) -> io::Result<()> {
        let relative = source.path.strip_prefix(&self.sd_root).unwrap_or(&source.path);
        let content = format!("path={}\nentry={}\n", relative.to_string_lossy(), source.entry.as_deref().unwrap_or(""));
        write_atomically(&self.path, &content)
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_layout::BlockStyle;

    fn config(width: u16) -> RenderConfig {
        RenderConfig {
            font_id: 1,
            line_compression: 1.0,
            indent_level: 0,
            spacing_level: 1,
            paragraph_alignment: BlockStyle::Justified,
            hyphenation: true,
            plain_text_hyphenation: false,
            show_images: false,
            viewport_width: width,
            viewport_height: 765,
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
        let data = root.join(".paperust");
        let source = BookSource::file(root.join("Книги/роман.txt"));
        let files = BookFiles::new(&data, &source, &config(464));
        assert_eq!(files.cache_state(), None, "nothing cached yet");
        files.write_cache_state(false).unwrap();
        assert_eq!(BookFiles::new(&data, &source, &config(464)).cache_state(), Some(false));
        files.write_cache_state(true).unwrap();
        assert_eq!(BookFiles::new(&data, &source, &config(464)).cache_state(), Some(true));

        // Other settings or a changed file invalidate the cache; the folder stays the same.
        let other_settings = BookFiles::new(&data, &source, &config(500));
        assert_eq!(other_settings.dir(), files.dir());
        assert_eq!(other_settings.cache_state(), None);
        std::fs::write(&source.path, "текст стал длиннее").unwrap();
        assert_eq!(BookFiles::new(&data, &source, &config(464)).cache_state(), None);

        // An entry of an archive has its own folder.
        let entry = BookFiles::new(&data, &BookSource::zip_entry(&source.path, "a.txt"), &config(464));
        assert_ne!(entry.dir(), files.dir());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn bookmarks_round_trip_and_become_guesses_in_another_layout() {
        let root = card("bookmarks");
        let data = root.join(".paperust");
        let source = BookSource::file(root.join("Книги/роман.txt"));
        let files = BookFiles::new(&data, &source, &config(464));
        assert!(files.bookmarks().is_empty());
        let late = Bookmark { page: 40, exact: true, chapter: Some((2, 500)), label: "Глава\tтри".to_string() };
        let early = Bookmark { page: 3, exact: true, chapter: Some((0, 120)), label: "Начало".to_string() };
        let plain = Bookmark { page: 7, exact: false, chapter: None, label: "Без главы".to_string() };
        files.write_bookmarks(&[late.clone(), early.clone(), plain.clone()]).unwrap();
        // In the order of the book; a label is one line.
        let read = files.bookmarks();
        assert_eq!(read, [plain.clone(), early.clone(), Bookmark { label: "Глава три".to_string(), ..late.clone() }]);

        // Another layout: the pages are guesses now.
        let other = BookFiles::new(&data, &source, &config(400));
        assert!(other.bookmarks().iter().all(|bookmark| !bookmark.exact));
        assert_eq!(other.bookmarks()[1].chapter, Some((0, 120)));

        // At most fifty; long labels are cut on a character boundary; bad lines are skipped.
        let many: Vec<Bookmark> =
            (0..60).map(|page| Bookmark { page, exact: true, chapter: None, label: "ж".repeat(40) }).collect();
        files.write_bookmarks(&many).unwrap();
        let read = files.bookmarks();
        assert_eq!(read.len(), MAX_BOOKMARKS);
        assert_eq!(read[0].label, "ж".repeat(31));
        files.write_bookmarks(std::slice::from_ref(&early)).unwrap();
        let path = files.dir().join("bookmarks.txt");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{text}x\ty\tz\tw\nnonsense\n-\t-\t~5\tтекст\n")).unwrap();
        let read = files.bookmarks();
        assert_eq!(read.len(), 2);
        assert_eq!((read[0].page, read[0].exact, read[0].chapter), (5, false, None));

        // Numbers out of range are dropped; a file without its header line keeps every bookmark,
        // as guesses; bytes that are not UTF-8 do not lose the other lines.
        let hostile = format!("3\t1001\t9\ta\n{}\t5\t9\tb\n1\t5\t{}\tc\n", usize::MAX, usize::MAX);
        std::fs::write(&path, hostile).unwrap();
        let read = files.bookmarks();
        assert_eq!(read.len(), 2);
        assert!(read.iter().all(|bookmark| bookmark.chapter.is_none() && !bookmark.exact));
        let mut bytes = b"0\t10\t4\t".to_vec();
        bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
        bytes.extend_from_slice("0\t20\t6\tслово\n".as_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(files.bookmarks().len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn position_and_last_book_round_trip() {
        let root = card("position");
        let data = root.join(".paperust");
        let source = BookSource::zip_entry(root.join("Книги/роман.txt"), "глава/один.md");
        let files = BookFiles::new(&data, &source, &config(464));
        assert_eq!(files.position(), None);
        files.write_position(&Position { page: 41, chapter: None }).unwrap();
        assert_eq!(files.position(), Some(Position { page: 41, chapter: None }));
        let in_chapter = Position { page: 42, chapter: Some((3, 250)) };
        files.write_position(&in_chapter).unwrap();
        assert_eq!(files.position(), Some(in_chapter));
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

        let last = LastBook::new(&data, &root);
        assert_eq!(last.load(), None);
        last.save(&source).unwrap();
        assert_eq!(last.load(), Some(source.clone()));
        // The stored path is relative to the card.
        assert_eq!(read_value(&data.join("last-book.txt"), "path").as_deref(), Some("Книги/роман.txt"));
        // A book that is gone is not offered.
        std::fs::remove_file(&source.path).unwrap();
        assert_eq!(last.load(), None);
        last.clear();
        assert!(!data.join("last-book.txt").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
