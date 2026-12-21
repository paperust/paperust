//! A book opened for reading: the events of its format (paperust-formats) laid out by the
//! paginator (paperust-layout), with its pictures converted for the page ([`PageImages`]) and,
//! for an EPUB book, the chapters of its table of contents.
//!
//! The formats only emit events and the layout only lays them out; this module pairs the two
//! with the reader's settings and folders, so that neither library depends on the other.

mod config;
pub mod cover;
mod images;
pub mod search;

use std::io;
use std::path::Path;

use paperust_doc::{Event, ImageSink, NoteEvents, NoteId, SourcePos};
use paperust_formats::{BookEvents, BookSource, Chapters, EpubBook, OpenBook, ZipLimits};
use paperust_image::MemoryBudget;
use paperust_layout::{
    ContentParser, LongBlocks, MAX_SECTION_TITLE_BYTES, MAX_SECTIONS, Page, Paginated, Paginator, Section, TextMeasure,
};
// `EventSource::select_note` on the events of a book.
use paperust_doc::EventSource as _;
use paperust_platform::Limits;

// The limits of formats on chapters and their titles fit those of the paginator, which this
// module relies on: every entry of a table of contents can become a chapter, and a Markdown title
// is not cut again.
const _: () = assert!(paperust_formats::epub::MAX_TOC_ENTRIES <= MAX_SECTIONS);
const _: () = assert!(paperust_formats::MAX_MARKDOWN_TITLE_BYTES <= MAX_SECTION_TITLE_BYTES);

pub use crate::hyphen::CardPatterns;
pub use config::RenderConfig;
pub use images::{PageImages, bmp_path};

/// The folder of a book's working folder that holds its pictures, converted for the page.
pub const IMAGES_DIR: &str = "images";

/// Opens the book at `source` for the layout `config`: the parser that lays it out in batches.
///
/// The working folder `work_dir` takes the archive entries a format must unpack (see
/// [`paperust_formats::open`]) and, with `show_images`, the pictures of an FB2 or EPUB book,
/// converted for the page into its [`IMAGES_DIR`] folder.
pub fn open(source: &BookSource, config: RenderConfig, work_dir: &Path) -> io::Result<Box<dyn ContentParser>> {
    Ok(Box::new(open_at(source, config, work_dir, None, BookLimits::DEFAULT)?))
}

/// The limits of the zip archives of the books, by the board's `limits`.
pub fn zip_limits(limits: &Limits) -> ZipLimits {
    ZipLimits { max_entries: limits.zip_entries, ..ZipLimits::DEFAULT }
}

/// The read buffer of a picture being converted: one sector. The progressive JPEG decoder reads
/// at random through a window of 512 bytes, and a larger buffer would be filled anew at every
/// jump (an 8 KiB one read a 2 MB cover 6.7 times over, this one 2.1 times: once to index its
/// scans, once to decode them); the other decoders read in order and lose nothing by it.
pub const PICTURE_READ_BUFFER: usize = 512;

/// The memory budget of a picture conversion, by the board's `limits`.
pub fn image_budget(limits: &Limits) -> MemoryBudget {
    let (max_width, max_height) = limits.image_max_size;
    MemoryBudget::new(limits.image_memory, max_width, max_height)
}

/// What the board lets a book take: its archive, and the conversion of its pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookLimits {
    pub zip: ZipLimits,
    pub images: MemoryBudget,
}

impl BookLimits {
    /// The limits of [`paperust_formats`] and [`MemoryBudget::DEFAULT`].
    pub const DEFAULT: Self = Self { zip: ZipLimits::DEFAULT, images: MemoryBudget::DEFAULT };

    /// The limits of the board's `limits`.
    pub fn of(limits: &Limits) -> Self {
        Self { zip: zip_limits(limits), images: image_budget(limits) }
    }
}

/// Where the layout of a book goes on after the parts laid out before: at the file `part` of
/// the source ([`paperust_doc::EventSource::seek_part`]), on the page `first_page`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub part: u16,
    pub first_page: u32,
    /// What the chapters of the table of contents need of the parts before it.
    pub done: DoneParts,
}

/// The parts of a book laid out before the layout resumed, as the chapters of an EPUB table of
/// contents need them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DoneParts {
    /// The spine and the first page of each part, in order.
    pub starts: Vec<(u16, u32)>,
    /// The anchors the table of contents points at: the spine, the [`anchor_id`] of the id, and
    /// the page.
    pub anchors: Vec<(u16, u64, u32)>,
}

/// An anchor id as the page files keep it: its 64-bit FNV-1a hash. Ids are unique within one
/// file of the book, and only those of the table of contents are kept.
pub fn anchor_id(id: &str) -> u64 {
    crate::library::fnv1a64(id.as_bytes())
}

/// Opens the book as [`open`] does, starting at `resume` if it is given: from that file of the
/// source on, with the pages before it laid out before. A source that cannot start there (any
/// but an EPUB book, past its first document) is [`io::ErrorKind::Unsupported`]. A book in an
/// archive, or an EPUB book, beyond `limits.zip` does not open; its pictures are converted
/// within `limits.images`.
pub fn open_at(
    source: &BookSource,
    config: RenderConfig,
    work_dir: &Path,
    resume: Option<Resume>,
    limits: BookLimits,
) -> io::Result<Book> {
    let zip = limits.zip;
    let pictures = config.show_images && source.format().is_some_and(|format| format.has_pictures());
    let images = pictures.then(|| work_dir.join(IMAGES_DIR));
    let sink = images.clone().map(|dir| {
        let size = (config.viewport_width, config.viewport_height);
        Box::new(PageImages::new(dir, size, limits.images)) as Box<dyn ImageSink>
    });
    let OpenBook { mut events, rules } = paperust_formats::open(source, work_dir, sink, zip)?;
    events.set_css_rules(config.css);
    if let Some(resume) = &resume {
        events.seek_part(resume.part)?;
    }
    let mut book = Paginated::new(events, config.layout()).with_long_blocks(long_blocks(rules.long_blocks));
    // The notes found are kept where an index of them is of use.
    if source.format().is_some_and(paperust_formats::Format::seeks_notes) {
        book = book.with_note_index();
    }
    if rules.html_blocks {
        book = book.with_html_blocks();
    }
    if let Some(dir) = images {
        book = book.with_image_names(move |handle| bmp_path(&dir, handle.0).to_string_lossy().into_owned());
    }
    Ok(Book { book, toc: None, resumed: resume.map(Box::new) })
}

/// The most pages of a note that its popup shows; a longer note ends there.
pub const MAX_NOTE_PAGES: usize = 8;

/// Where a note is laid out: the book, its working folder, the board's limits and the pattern
/// files of hyphenation the book's layout uses.
pub struct NoteSource<'a> {
    pub source: &'a BookSource,
    pub work_dir: &'a Path,
    pub limits: BookLimits,
    pub patterns: &'a CardPatterns,
}

/// The pages of the note `note` of the book at `book.source`, laid out alone by `config` (the
/// reader's, at the size of the popup) with `measure`, at most [`MAX_NOTE_PAGES`]: the events of
/// its file read from `at`, where the index of the book's notes has its body, or from the start
/// of its file; pictures show as their placeholders. No pages if the book has no such note; true
/// with them if the note goes on past the last.
pub fn note_pages(
    book: &NoteSource,
    config: &RenderConfig,
    note: NoteId,
    at: Option<u32>,
    measure: &dyn TextMeasure,
) -> io::Result<(Vec<Page>, bool)> {
    let pages = note_pages_from(book, config, note, at, measure);
    match (at, pages) {
        // A place the note is not at (an index of another time of the book, a place past the
        // end): the note is read from the start of its file.
        (Some(_), Ok((pages, _))) if pages.is_empty() => note_pages_from(book, config, note, None, measure),
        (Some(_), Err(_)) => note_pages_from(book, config, note, None, measure),
        (_, pages) => pages,
    }
}

fn note_pages_from(
    book: &NoteSource,
    config: &RenderConfig,
    note: NoteId,
    at: Option<u32>,
    measure: &dyn TextMeasure,
) -> io::Result<(Vec<Page>, bool)> {
    let NoteSource { source, work_dir, limits, patterns } = *book;
    // Beside the reader's source, which reads what `open` unpacked of an archive.
    let OpenBook { mut events, rules } = paperust_formats::open_again(source, work_dir, None, limits.zip)?;
    events.set_css_rules(config.css);
    let layout = config.layout();
    let em = u16::try_from(measure.line_height().max(0)).unwrap_or(u16::MAX);
    events.set_em(em, layout.viewport_width);
    events.select_note(note, at)?;
    let mut book =
        Paginated::new(NoteEvents::new(events, note), layout).with_long_blocks(long_blocks(rules.long_blocks));
    if rules.html_blocks {
        book = book.with_html_blocks();
    }
    if let Some(find) = patterns.finder() {
        book = book.with_pattern_files(find);
    }
    let mut pages = Vec::new();
    // A page past the last tells that the note is cut.
    while pages.len() <= MAX_NOTE_PAGES && book.has_more_content() {
        let room = (MAX_NOTE_PAGES + 1 - pages.len()) as u32;
        if !book.parse_pages(measure, &mut |page| pages.push(page), room, &mut || false) {
            let kind = book.last_error().map_or(io::ErrorKind::InvalidData, io::Error::kind);
            return Err(io::Error::from(kind));
        }
    }
    let cut = pages.len() > MAX_NOTE_PAGES;
    pages.truncate(MAX_NOTE_PAGES);
    if !book.source().found() {
        pages.clear();
    }
    Ok((pages, cut))
}

/// Where a link of a book leads in its source ([`find_target`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The position of the first word or picture at or after the target: the page that holds
    /// it ([`crate::page_store::PageStore::page_holding`]) shows the target. The position of the
    /// last event of its file if no word or picture comes after it: its last page.
    At(SourcePos),
    /// The target is a note, out of the flow: its popup shows it.
    Note(NoteId),
    /// The file of the book has no element of that id, or the book no such file (or nothing of
    /// it).
    Missing,
}

/// Where the target of a link is in the book at `source`: the element whose id hashes to `id`
/// in the file `spine` ([`paperust_doc::Event::Target`]), or the start of the file without an
/// id. The events of that file are read from its start with `config`'s rules of style sheets,
/// beside the reader's source (an EPUB book from the start of the file, other books from their
/// start), without pictures, until the target and the first word or picture after it.
pub fn find_target(
    source: &BookSource,
    config: &RenderConfig,
    work_dir: &Path,
    limits: BookLimits,
    spine: u16,
    id: Option<u64>,
) -> io::Result<Place> {
    let mut scan = TargetScan::open(source, config, work_dir, limits, spine, id)?;
    loop {
        if let Some(place) = scan.step(usize::MAX, &mut || false)? {
            return Ok(place);
        }
    }
}

/// The search of [`find_target`] in steps, so that it shows its message and stops for input: a
/// second source of the book read from the start of the target's file.
pub struct TargetScan {
    events: Box<dyn BookEvents>,
    spine: u16,
    id: Option<u64>,
    found: bool,
    last: Option<SourcePos>,
}

impl TargetScan {
    /// The search of the element of `id` in the file `spine` (its start without an id).
    pub fn open(
        source: &BookSource,
        config: &RenderConfig,
        work_dir: &Path,
        limits: BookLimits,
        spine: u16,
        id: Option<u64>,
    ) -> io::Result<Self> {
        let OpenBook { mut events, .. } = paperust_formats::open_again(source, work_dir, None, limits.zip)?;
        events.set_css_rules(config.css);
        // A source of one file, or one that cannot start at a file, is read from its start.
        let _ = events.seek_part(spine);
        Ok(Self { events, spine, id, found: id.is_none(), last: None })
    }

    /// Reads at most `budget` events: the place once it is known. When `should_abort` says
    /// stop, an error of kind [`io::ErrorKind::Interrupted`]: the search goes on at the next step.
    pub fn step(&mut self, budget: usize, should_abort: &mut dyn FnMut() -> bool) -> io::Result<Option<Place>> {
        let spine = self.spine;
        for _ in 0..budget {
            let Some(located) = self.events.next_event_or_abort(should_abort)? else { return Ok(Some(self.end())) };
            let pos = located.pos;
            if pos.spine < spine {
                continue;
            }
            if pos.spine > spine {
                return Ok(Some(self.end()));
            }
            self.last = Some(pos);
            match (self.found, located.event) {
                (false, Event::Target(target)) if Some(NoteId::hash(target.as_bytes())) == self.id => self.found = true,
                (false, Event::NoteStart(note)) if Some(NoteId::hash(note.as_bytes())) == self.id => {
                    return Ok(Some(Place::Note(NoteId::new(spine, note))));
                }
                (true, Event::Run { text, .. }) => {
                    // The first word of the run: after its spaces.
                    let Some(offset) = text.iter().position(|byte| !byte.is_ascii_whitespace()) else { continue };
                    let offset = u32::try_from(offset).unwrap_or(u32::MAX);
                    return Ok(Some(Place::At(SourcePos::new(spine, pos.byte.saturating_add(offset)))));
                }
                (true, Event::Marker { .. } | Event::Image(_)) => return Ok(Some(Place::At(pos))),
                _ => {}
            }
            if should_abort() {
                return Err(io::ErrorKind::Interrupted.into());
            }
        }
        Ok(None)
    }

    /// The place at the end of the target's file.
    fn end(&self) -> Place {
        match self.last {
            Some(last) if self.found => Place::At(last),
            _ => Place::Missing,
        }
    }
}

/// The rule of long blocks of a format, for the paginator.
fn long_blocks(rule: paperust_formats::LongBlocks) -> LongBlocks {
    match rule {
        paperust_formats::LongBlocks::Cut => LongBlocks::Cut,
        paperust_formats::LongBlocks::KeepLastLine => LongBlocks::KeepLastLine,
        paperust_formats::LongBlocks::MovingMark => LongBlocks::MovingMark,
        paperust_formats::LongBlocks::MarkAtSoftBreak => LongBlocks::MarkAtSoftBreak,
    }
}

/// The pages of a book: its events laid out by the paginator.
pub struct Book {
    book: Paginated<Box<dyn BookEvents>>,
    /// The chapters of an EPUB book, once its table of contents is known.
    toc: Option<Box<TocChapters>>,
    /// The parts laid out before the paginator started, if it did not start at the first.
    resumed: Option<Box<Resume>>,
}

impl Book {
    /// Hyphenates the languages that are not built in by the pattern files of `patterns`; to be
    /// given before the first batch.
    pub fn with_card_patterns(mut self, patterns: &CardPatterns) -> Self {
        if let Some(find) = patterns.finder() {
            self.book = self.book.with_pattern_files(find);
        }
        self
    }

    fn layout(&self) -> Layout<'_> {
        Layout { paginator: self.book.paginator(), resumed: self.resumed.as_deref() }
    }

    /// The file of the source the layout started at, if not the first.
    #[cfg(test)]
    pub(crate) fn resumed_part(&self) -> Option<u16> {
        self.resumed.as_ref().map(|resumed| resumed.part)
    }

    /// The notes found since the last call, with the positions of their bodies, for the index
    /// of the book's notes ([`crate::note_index`]).
    pub fn take_notes(&mut self) -> Vec<(NoteId, SourcePos)> {
        self.book.take_notes()
    }

    /// The anchors of the file `spine` that the table of contents points at, with their pages in
    /// the book, once the paginator went past that file: the [`anchor_id`] of each, and the page.
    pub fn part_anchors(&self, spine: u16) -> Vec<(u64, u32)> {
        let Chapters::Toc(Some(epub)) = self.book.source().chapters() else { return Vec::new() };
        let Some(path) = epub.spine().get(usize::from(spine)) else { return Vec::new() };
        let layout = self.layout();
        let mut anchors: Vec<(u64, u32)> = Vec::new();
        let ids = epub.toc().iter().filter(|entry| entry.href == *path).filter_map(|entry| entry.fragment.as_deref());
        for id in ids {
            // A document has few entries; each id once.
            let hash = anchor_id(id);
            if !anchors.iter().any(|(known, _)| *known == hash)
                && let Some(page) = layout.anchor_page(spine, id)
            {
                anchors.push((hash, page));
            }
        }
        anchors
    }
}

/// The pages of the parts of a book as far as they are known: those laid out before the
/// paginator started ([`Resume`]), then the paginator's, counted on from them.
struct Layout<'a> {
    paginator: &'a Paginator,
    resumed: Option<&'a Resume>,
}

impl Layout<'_> {
    /// The parts before this one were laid out before.
    fn done(&self, spine: u16) -> Option<&DoneParts> {
        self.resumed.filter(|resumed| spine < resumed.part).map(|resumed| &resumed.done)
    }

    fn offset(&self) -> u32 {
        self.resumed.map_or(0, |resumed| resumed.first_page)
    }

    /// The first page of the part `spine`: of the first part with pages from it on.
    fn part_start(&self, spine: u16) -> Option<u32> {
        let done = self.done(spine).and_then(|done| done.starts.iter().find(|(at, _)| *at >= spine));
        done.map(|(_, page)| *page).or_else(|| Some(self.paginator.part_start(spine)? + self.offset()))
    }

    fn anchor_page(&self, spine: u16, id: &str) -> Option<u32> {
        match self.done(spine) {
            Some(done) => {
                let id = anchor_id(id);
                done.anchors.iter().find(|(at, anchor, _)| *at == spine && *anchor == id).map(|(.., page)| *page)
            }
            None => Some(self.paginator.anchor_page(spine, id)? + self.offset()),
        }
    }

    fn parts_done(&self) -> u16 {
        self.paginator.parts_done().max(self.resumed.map_or(0, |resumed| resumed.part))
    }

    fn page_count(&self) -> u32 {
        self.paginator.page_count() + self.offset()
    }
}

impl ContentParser for Book {
    fn parse_pages(
        &mut self,
        measure: &dyn TextMeasure,
        on_page: &mut dyn FnMut(Page),
        max_pages: u32,
        should_abort: &mut dyn FnMut() -> bool,
    ) -> bool {
        // CSS lengths in em are lengths in lines of the font.
        let width = self.book.paginator().settings().viewport_width;
        let em = u16::try_from(measure.line_height().max(0)).unwrap_or(u16::MAX);
        self.book.source_mut().set_em(em, width);
        let ok = self.book.parse_pages(measure, on_page, max_pages, should_abort);
        if let Chapters::Toc(Some(epub)) = self.book.source().chapters() {
            let finished = !self.book.has_more_content();
            let layout = Layout { paginator: self.book.paginator(), resumed: self.resumed.as_deref() };
            self.toc.get_or_insert_default().update(epub, &layout, finished);
        }
        ok
    }

    fn has_more_content(&self) -> bool {
        // A book whose package cannot be read has no pages.
        self.book.has_more_content() && !self.book.source().is_broken()
    }

    fn progress(&self) -> (u64, u64) {
        self.book.progress()
    }

    fn sections(&self) -> &[Section] {
        match self.book.source().chapters() {
            Chapters::Events => self.book.sections(),
            Chapters::Toc(_) => self.toc.as_ref().map_or(&[], |toc| &toc.sections),
        }
    }
}

/// The chapters of an EPUB book: the entries of its table of contents, in its order, each given
/// out once its page is known. An entry that points at a document starts on the document's first
/// page, one with a fragment on the page of the element with that id, or on the document's first
/// page if the document has no such element (or an earlier entry has the same fragment). An entry
/// that points outside the spine is left out; one with a fragment in a document missing from the
/// archive starts where that document would. A book without a table of contents has a chapter
/// for every document of the spine. No chapter starts past the last page of a finished book.
#[derive(Default)]
struct TocChapters {
    /// Entries of the table of contents already given out as sections.
    entries_done: usize,
    sections: Vec<Section>,
}

impl TocChapters {
    /// The first page of the document `spine`, once the paginator reached it or went past it.
    fn document_start(paginator: &Layout, spine: u16, finished: bool) -> Option<u32> {
        // A document without events (missing, unreadable) starts where the next one does, and
        // one after the last on the last page.
        paginator.part_start(spine).or_else(|| finished.then(|| paginator.page_count().saturating_sub(1)))
    }

    /// Gives out the entries of the table of contents whose pages are known, in their order.
    fn update(&mut self, book: &EpubBook, paginator: &Layout, finished: bool) {
        let spine_len = book.spine().len();
        let toc = book.toc();
        if toc.is_empty() {
            // Without a table of contents every document of the spine is a chapter.
            while self.sections.len() < MAX_SECTIONS && self.sections.len() < spine_len {
                let spine = self.sections.len() as u16;
                let Some(page) = Self::document_start(paginator, spine, finished) else { break };
                self.sections.push(Section { page, title: String::new() });
            }
            return;
        }
        while self.entries_done < toc.len() && self.sections.len() < MAX_SECTIONS {
            let entry = &toc[self.entries_done];
            let Some(spine) = book.spine().iter().position(|path| *path == entry.href) else {
                // An entry outside the spine leads nowhere.
                self.entries_done += 1;
                continue;
            };
            let spine = spine as u16;
            let page = match &entry.fragment {
                None => Self::document_start(paginator, spine, finished),
                // An id is known once its document is laid out to its end; a document missing
                // from the archive never is, and its entries take where it would start.
                Some(_) if !book.has_document(spine) => Self::document_start(paginator, spine, finished),
                Some(_) if !finished && paginator.parts_done() <= spine => None,
                Some(fragment) => {
                    let earlier = toc[..self.entries_done]
                        .iter()
                        .any(|other| other.href == entry.href && other.fragment.as_ref() == Some(fragment));
                    let anchor = if earlier { None } else { paginator.anchor_page(spine, fragment) };
                    anchor.or_else(|| Self::document_start(paginator, spine, true))
                }
            };
            let Some(mut page) = page else { break };
            if finished {
                // No chapter starts past the last page (an anchor bound to the empty end of a
                // book).
                page = page.min(paginator.page_count().saturating_sub(1));
            }
            self.sections.push(Section { page, title: entry.title.clone() });
            self.entries_done += 1;
        }
    }
}
