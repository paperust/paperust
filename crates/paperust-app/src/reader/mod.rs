//! Reader: lays out a book in small steps, keeps the pages on the card and shows one page.
//!
//! Pages are laid out a few ahead of the reader and, while the device is idle, on to the end of
//! the book. They stay in the book's working folder, one file per part of the book (a document of
//! an EPUB book), so the next time the book opens at once on the page where the reader left it.
//! A partly laid out book is continued from the start of the part after the last one laid out to
//! its end (an EPUB book; [`crate::book::Resume`]), or from the start of the book, dropping the
//! pages that are already stored.
//!
//! The place of the reader and the bookmarks are positions in the source: the start of a page
//! ([`paperust_layout::Page::start`]). In another layout (another font, other margins, a lost
//! page file) the book is laid out until the page that holds the position, found by its start.
//! The places saved before the positions are converted once ([`legacy`]).

mod legacy;
mod worker;

use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use paperust_doc::{NoteId, SourcePos};
use paperust_fonts::{Dir, FontFamily, Run, Style};
use paperust_formats::BookSource;
use paperust_gfx::{Canvas, FontId, Orientation, Renderer};
use paperust_hal::storage::Storage;
use paperust_image::BmpReader;
use paperust_layout::{
    ContentParser, FontMeasure, LineWord, LinkTarget, MAX_SIZES, Page, Section, TextMeasure, Typesetting,
};
use paperust_platform::Color;
use paperust_text::search::{Found, Matcher, Query};
use paperust_ui::{Status, StatusBar, Theme};

use crate::Plane;
use crate::book::{Book, BookLimits, CardPatterns, NoteSource, Place, RenderConfig, Resume, TargetScan};
use crate::error::{AppError, WorkFile};
use crate::fonts::ReaderFont;
use crate::hyphen::{HyphenPatterns, ReleaseOnClose};
use crate::library::{
    BookFiles, Bookmark, LegacyPosition, MAX_BOOKMARK_LABEL_BYTES, MAX_BOOKMARKS, SavedBookmarks, SavedPosition,
    bookmark_label, insert_bookmark,
};
use crate::note_index::{self, NoteIndex};
use crate::page_store::{Element, LinkRun, PageBuf, PageStore, PageView, Target, Word};
use crate::settings::Settings;
use crate::strings::{Language, Text};

pub use worker::LayoutThread;
use worker::{Batch, LayoutFonts, Worker};

/// Margins of the reading area in portrait orientation, as in the C++ firmware: the panel's
/// viewable inset plus padding, and room for the status bar at the bottom.
const MARGIN_TOP: i32 = 9;
const MARGIN_BOTTOM: i32 = 3 + 23;
/// The page is drawn black on white in every plane; the platform inverts the frame for the
/// dark theme.
const PAGE_THEME: Theme = Theme::light();
/// Layout steps a chapter jump may take while it looks for the next chapter in a book that is
/// not laid out to its end yet. The search blocks the device, so it is short.
const CHAPTER_SEARCH_STEPS: u32 = 12;
/// Pages laid out per step when the reader needs them, and how close to the end of the laid-out
/// pages the reader may come before more are laid out at once.
const BATCH_PAGES: u32 = 5;
/// Pages laid out per idle step. Small, so that the device reacts to a button quickly.
const IDLE_BATCH_PAGES: u32 = 2;
const LOOKAHEAD_PAGES: usize = 3;
/// How long one idle step waits for the batch on the layout thread: one sample of the buttons,
/// as the loop of the platform rests without work.
const BATCH_WAIT: Duration = Duration::from_millis(10);
/// Start of the label of a page without words.
const PAGE_LABEL_PREFIX: &str = "[Page ";
/// The popup of a note (G1): a sheet over the bottom of the page, two fifths of the screen
/// high, its text below a rule and a gap, its page count in a footer.
const SHEET_FIFTHS: i32 = 2;
const SHEET_GAP: i32 = 12;
const SHEET_FOOTER: i32 = 30;
/// How far beside the word of a reference to a note a tap still finds it, in pixels; above and
/// below, half the gap between its line and the next.
const TAP_SLOP_X: i32 = 12;

/// The places a reader goes back to after following links ([`Reader::go_back`]): the last ones.
pub const MAX_HISTORY: usize = 4;
/// The places of the targets of links found, kept so that a link followed again (back and forth
/// between a text and its contents) is not looked for again.
const MAX_LINK_PLACES: usize = 16;
/// How far below the baseline the line under a link is drawn, in pixels.
const UNDERLINE_GAP: i32 = 2;
/// How thick the bar under the letters of a match of a search is, in pixels: thicker than the
/// line under a link, which it covers, and black in every plane, as e-paper shows best.
const MATCH_BAR: i32 = 3;
/// The words of the next page read to finish a match that the end of a page cuts.
const MATCH_LOOKAHEAD_WORDS: usize = 64;

/// The matches of a search highlighted on a page (G4): the query, where the match shown starts,
/// and its page once the pages reach it; the bars of the page, made once for every plane drawn
/// ([`Bars`]). It goes when another page shows.
#[derive(Debug)]
struct Highlight {
    query: Query,
    pos: SourcePos,
    page: Option<usize>,
    bars: Option<Bars>,
}

/// The bars of a page under the matches of a search: the page and the number of pages they were
/// made with (the next page, laid out later, can finish a match), and the left, the baseline and
/// the width of each.
#[derive(Debug)]
struct Bars {
    made: (usize, usize),
    boxes: Vec<(i32, i32, i32)>,
}

/// The position of a character for the matcher of a page: the number of its word, and its offset
/// in the word.
fn word_at(index: u32, offset: u32) -> u64 {
    u64::from(index) << 32 | u64::from(offset)
}

/// [`word_at`], back.
fn word_and_offset(at: u64) -> (u32, u32) {
    ((at >> 32) as u32, at as u32)
}

/// A word of a page as a search sees it: its number among the words, its line, where it starts
/// and ends on the line, and its text.
struct SeenWord<'a> {
    index: u32,
    line: usize,
    x: i32,
    right: i32,
    text: &'a [u8],
}

/// Gives the words of pages to a matcher as the text they show ([`Reader::match_boxes`]): two
/// words of a line apart from each other are two words, the pieces of one word touch; the end
/// of a line is a space, but after a hyphen. A hyphen that ends a word is held to the next one:
/// at the end of a line it may be the layout's and is taken either way, but never as a match
/// of its own; within a line it is a hyphen.
#[derive(Default)]
struct WordFeed {
    /// The line of the last word and its right edge.
    last: Option<(usize, i32)>,
    /// Where the hyphen the last word ended with is, held.
    hyphen: Option<u64>,
}

impl WordFeed {
    /// The matches the word ends are added to `found`, as the numbers of their first and last
    /// words and the offsets of their first and last characters in them ([`word_at`]).
    fn word(&mut self, matcher: &mut Matcher<u64>, word: &SeenWord, found: &mut Vec<Found<u64>>) {
        let start = word_at(word.index, 0);
        let line_end = self.last.is_some_and(|(line, _)| line != word.line);
        let hyphen = self.hyphen.take();
        match (hyphen, line_end) {
            (Some(at), true) => Self::line_end_hyphen(matcher, at, found),
            (Some(at), false) => found.extend(matcher.push(u32::from(b'-'), at)),
            (None, _) => {}
        }
        match self.last {
            Some(_) if line_end => {
                if hyphen.is_none() {
                    found.extend(matcher.space(start));
                }
            }
            // One pixel apart is still one word, measured twice and rounded.
            Some((_, right)) if word.x > right + 1 => found.extend(matcher.space(start)),
            _ => {}
        }
        let ends_with_hyphen = word.text.len() > 1 && word.text.ends_with(b"-");
        let body = if ends_with_hyphen { &word.text[..word.text.len() - 1] } else { word.text };
        let mut codepoints = paperust_text::Codepoints::new(body);
        let mut offset = 0;
        while let Some(cp) = codepoints.next() {
            found.extend(matcher.push(cp, word_at(word.index, offset as u32)));
            offset = body.len() - codepoints.rest().len();
        }
        self.hyphen = ends_with_hyphen.then(|| word_at(word.index, body.len() as u32));
        self.last = Some((word.line, word.right));
    }

    /// No word follows: a hyphen held ends a line.
    fn end(&mut self, matcher: &mut Matcher<u64>, found: &mut Vec<Found<u64>>) {
        if let Some(at) = self.hyphen.take() {
            Self::line_end_hyphen(matcher, at, found);
        }
    }

    /// A hyphen at the end of a line, taken either way: a match of the hyphen alone is none.
    fn line_end_hyphen(matcher: &mut Matcher<u64>, at: u64, found: &mut Vec<Found<u64>>) {
        found.extend(matcher.push_optional(u32::from(b'-'), at).filter(|found| found.first != at));
    }
}

/// A link on the page shown: where it leads, its words, and the box of the words of each line
/// it is on, on the screen, as high as their line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    pub target: LinkTarget,
    pub label: String,
    pub boxes: Vec<(i32, i32, i32, i32)>,
}

/// What following a link did ([`Reader::follow_link`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Follow {
    /// The page of the target shows; the page before is the last to go back to.
    Moved,
    /// The pages do not reach the target yet: [`Reader::open_step`] lays the book out to it, as
    /// it does for a book being opened ([`Reader::is_opening`]); the page before is the last to
    /// go back to.
    Far,
    /// The target is a note: its popup shows it.
    Note(NoteId),
    /// The book has no such target.
    Missing,
    /// The link leads out of the book: its URL.
    External(String),
}

/// The file and the id hash of the target of a link in the book; none out of it.
fn link_key(target: &LinkTarget) -> Option<(u16, Option<u64>)> {
    match target {
        LinkTarget::External(_) => None,
        LinkTarget::Internal(note) => Some((note.spine, Some(note.id))),
        LinkTarget::Start(spine) => Some((*spine, None)),
    }
}

/// The URL of a link out of the book.
fn external_url(target: &LinkTarget) -> String {
    match target {
        LinkTarget::External(url) => url.to_string(),
        LinkTarget::Internal(_) | LinkTarget::Start(_) => String::new(),
    }
}

/// A run of the words of a link on a line of a page, on the screen.
struct LinkBox<'a> {
    run: LinkRun<'a>,
    label: String,
    /// Left, top of the line, width, and the baseline of the line.
    x: i32,
    y: i32,
    width: i32,
    baseline: i32,
}

/// A reference to a note on the page shown: its note, the word that refers to it, and the box
/// of the word on the screen, as high as its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageNote {
    pub note: NoteId,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The pages of a note for its sheet ([`Reader::note_pages`]).
#[derive(Debug)]
pub struct NotePages {
    pub pages: Vec<PageBuf>,
    /// The note goes on past the last page, which [`crate::book::MAX_NOTE_PAGES`] cut.
    pub cut: bool,
}

pub struct Reader {
    source: BookSource,
    config: RenderConfig,
    /// The limits of the book's archive, if it is in one or is one, and of its pictures.
    limits: BookLimits,
    /// The family of `config.font_id`.
    family: FontFamily<'static>,
    /// The sizes of the font in the renderer, from the smallest, and the body text's among them;
    /// `None` for a font of one size.
    sizes: &'static [FontId],
    base: Option<usize>,
    /// Battery charge for the status bar: `None` without a gauge, `Some(None)` while unknown.
    pub(crate) battery: Option<Option<u16>>,
    /// Left and right margin of the page, from the settings.
    margin_side: i32,
    /// Language of the texts the reader draws or reports.
    language: Language,
    files: BookFiles,
    store: PageStore,
    /// Where the idle time lays out: `None` on the thread of the reader itself.
    layout_thread: Option<LayoutThread>,
    /// The last idle step failed.
    batch_failed: bool,
    /// The layout thread, while there is something to lay out. It has the parser while a batch
    /// is out. Before the pattern files, which it uses until it ends.
    worker: Option<Worker>,
    /// The pattern files of hyphenation from the card, let go on a board that keeps one when
    /// the reader is.
    patterns: ReleaseOnClose,
    /// `None` once the whole book is laid out, or before the parser is needed.
    parser: Option<Box<Book>>,
    /// The index of the notes of the book while its layout goes on.
    note_index: Option<NoteIndex>,
    /// The whole book is in the store.
    complete: bool,
    /// Pages the parser must produce again before it reaches new ones, after a book that was
    /// partly laid out is opened again: those after where it starts ([`PageStore::resume`]).
    skip_pages: usize,
    current: usize,
    /// The chapters found so far, in the order of the book.
    sections: Vec<Section>,
    /// The bookmarks of the book, in the order of the book.
    bookmarks: Vec<Bookmark>,
    /// The page of each bookmark in this layout, once the pages reach it.
    bookmark_pages: Vec<Option<usize>>,
    /// The bookmarks are of the form before the positions, until the book menu needs them
    /// ([`Reader::convert_bookmarks`]).
    legacy_bookmarks: bool,
    /// The area of the pictures on the page drawn last, on the screen: x, y, width, height.
    pictures: Option<(i32, i32, i32, i32)>,
    /// The work left before the book is open: `None` once it is.
    opening: Option<Opening>,
    /// The line under the page.
    status: StatusBar,
    /// The starts of the pages the links followed left, the last one last: the places to go
    /// back to. In memory only, with the reader: lost when the book closes or opens again.
    history: Vec<SourcePos>,
    /// The places of the targets of links found ([`MAX_LINK_PLACES`]): the file and the hash
    /// of the id (`None`: the start of the file).
    link_places: Vec<((u16, Option<u64>), Place)>,
    /// The matches of a search highlighted on the page of the match shown.
    highlight: Option<Box<Highlight>>,
}

/// What opening a book still has to do: find its place, which can mean laying out much of it.
#[derive(Clone, Copy)]
struct Opening {
    /// The position to open at, once the pages reach it.
    target: Option<SourcePos>,
    /// The saved place of the form before the positions, converted once the pages reach it.
    legacy: Option<LegacyPosition>,
    /// The work can take long: the pages do not reach the place yet.
    long: bool,
}

/// What a book opens with from the card: the card, the folder of the reader's working files on
/// it, and its pattern files of hyphenation.
pub struct Card<'a> {
    pub storage: Arc<dyn Storage>,
    pub data_root: &'a Path,
    pub patterns: &'a CardPatterns,
}

impl Reader {
    /// Starts opening a book on the page where it was left; [`Reader::open_step`] does the
    /// rest, a part at a time, so that the screen can show how far it got.
    pub fn begin(
        card: Card,
        source: &BookSource,
        renderer: &Renderer,
        settings: &Settings,
        font: &ReaderFont,
        limits: BookLimits,
    ) -> Result<Self, AppError> {
        let Card { storage, data_root, patterns } = card;
        // The page is laid out for the reading orientation, whatever the screen shows now.
        let (panel_width, panel_height) =
            (i32::from(renderer.framebuffer().width()), i32::from(renderer.framebuffer().height()));
        let (screen_width, screen_height) = match settings.orientation() {
            Orientation::Portrait | Orientation::PortraitInverted => (panel_height, panel_width),
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => (panel_width, panel_height),
        };
        let config = RenderConfig {
            font_id: font.id.get(),
            line_compression: settings.line_compression(),
            indent_level: settings.indent_level(),
            spacing_level: 1,
            paragraph_alignment: settings.alignment(),
            hyphenation: settings.hyphenation(),
            show_images: true,
            viewport_width: (screen_width - 2 * settings.side_margin()) as u16,
            viewport_height: (screen_height - MARGIN_TOP - MARGIN_BOTTOM) as u16,
            typesetting: Typesetting::default(),
            css: paperust_formats::CssRules::default(),
        };
        let mut files = BookFiles::new(storage, data_root, source, &config, &font.key);
        // Before the pages are made again, which marks them as of these settings.
        let same_layout = files.same_layout();
        let saved = files.position();

        // Pages laid out before are used if they belong to this file and these settings. A file
        // without pages is closed before it is made again: FAT refuses to open a file for writing
        // while it is open (`CONFIG_FATFS_FS_LOCK`).
        // The pattern files of hyphenation that the pages were laid out with must still be the
        // files their languages get: pages that do not say were made before there were any, and
        // hold while there are none.
        let stored_hyphen = files.stored_hyphen();
        let hyphen_holds = || {
            !config.hyphenation
                || match &stored_hyphen {
                    Some(recorded) => patterns.with(|patterns| patterns.still_holds(recorded)).unwrap_or(true),
                    None => !patterns.with(|patterns| patterns.any_file()).unwrap_or(false),
                }
        };
        let cached = files
            .cache_state()
            .filter(|_| hyphen_holds())
            .and_then(|complete| Some((PageStore::open(&files.pages_path(), files.pages_key()).ok()?, complete)))
            .filter(|(store, _)| !store.is_empty());
        let (store, complete, sections) = match cached {
            Some((store, noted)) => {
                files.set_hyphen(stored_hyphen);
                // Laid out to the end as the last commit of the page file says, made with the
                // last pages; `cache.txt` follows it, and can lag after a power loss.
                let complete = store.is_finished();
                if complete != noted {
                    files.write_cache_state(complete).map_err(cache_error)?;
                }
                (store, complete, files.sections())
            }
            None => {
                // Pictures converted for another file or other settings must not be reused.
                let _ = std::fs::remove_dir_all(files.dir().join(crate::book::IMAGES_DIR));
                let store = PageStore::create(&files.pages_path(), files.pages_key()).map_err(cache_error)?;
                // Pages laid out from now on say which pattern files their languages got.
                files.set_hyphen(Some(String::new()));
                // A place of the form before the positions keeps that its page is of another
                // layout, which the new cache state hides.
                if let Some(SavedPosition::Legacy(position)) = saved
                    && !same_layout
                    && !position.guess
                {
                    files.mark_position_guess().map_err(cache_error)?;
                }
                files.write_cache_state(false).map_err(cache_error)?;
                (store, false, Vec::new())
            }
        };
        let skip_pages = store.len();
        let saved_bookmarks = files.bookmarks();
        let mut reader = Self {
            source: source.clone(),
            config,
            limits,
            family: font.family.clone(),
            sizes: font.sizes,
            base: font.sizes.iter().position(|id| *id == font.id).filter(|_| font.sizes.len() > 1),
            battery: None,
            margin_side: settings.side_margin(),
            language: settings.language(),
            files,
            store,
            layout_thread: None,
            batch_failed: false,
            worker: None,
            patterns: ReleaseOnClose(patterns.clone()),
            parser: None,
            note_index: None,
            complete,
            skip_pages,
            current: 0,
            sections,
            bookmarks: Vec::new(),
            bookmark_pages: Vec::new(),
            legacy_bookmarks: false,
            pictures: None,
            opening: None,
            status: StatusBar::new(source.name()),
            history: Vec::new(),
            link_places: Vec::new(),
            highlight: None,
        };
        let mut opening = Opening { target: None, legacy: None, long: false };
        match saved {
            Some(SavedPosition::At(pos)) => {
                opening.target = Some(pos);
                // The first pages are laid out at once, as for any book opened; only a place
                // past them is long work.
                if !reader.reaches(pos).map_err(cache_error)? {
                    reader.extend_step(BATCH_PAGES)?;
                }
                opening.long = !reader.reaches(pos).map_err(cache_error)?;
            }
            Some(SavedPosition::Legacy(mut position)) => {
                // A page number of the form before the positions holds if the pages were laid
                // out with these settings (as they are again: the pages did not change with the
                // positions).
                position.guess |= !same_layout;
                (opening.legacy, opening.long) = (Some(position), true);
            }
            None => {}
        }
        match saved_bookmarks {
            SavedBookmarks::Current(bookmarks) => reader.set_bookmarks(bookmarks),
            SavedBookmarks::Legacy(_) => reader.legacy_bookmarks = true,
        }
        reader.opening = Some(opening);
        Ok(reader)
    }

    /// Whether opening the book has long work left: laying out to the place it was left.
    pub fn is_opening(&self) -> bool {
        self.opening.as_ref().is_some_and(|opening| opening.long)
    }

    /// Does a part of the work of opening the book. Returns whether more is left.
    pub fn open_step(&mut self) -> Result<bool, AppError> {
        let Some(mut opening) = self.opening else { return Ok(false) };
        if let Some(position) = opening.legacy {
            let Some(target) = legacy::convert_position(self, position)? else {
                self.extend_step(BATCH_PAGES)?;
                return Ok(true);
            };
            (opening.target, opening.legacy) = (Some(target), None);
            self.opening = Some(opening);
        }
        if let Some(target) = opening.target {
            if !self.reaches(target).map_err(cache_error)? {
                self.extend_step(BATCH_PAGES)?;
                return Ok(true);
            }
            self.current = match self.highlight.as_deref() {
                // Laid out to a match of a search: the page that shows it.
                Some(highlight) if highlight.pos == target => self.match_page(target, &highlight.query),
                _ => self.store.page_holding(target).map_err(cache_error)?,
            }
            .unwrap_or(0);
        }
        self.opening = None;
        self.extend_to_lookahead()?;
        if self.store.is_empty() {
            return Err(AppError::EmptyBook);
        }
        self.current = self.current.min(self.store.len() - 1);
        Ok(false)
    }

    /// Whether the pages laid out reach `pos`: the page that holds it is known. It is once the
    /// book is laid out to its end, or a page starts after it.
    fn reaches(&self, pos: SourcePos) -> std::io::Result<bool> {
        if self.complete {
            return Ok(true);
        }
        match self.store.len().checked_sub(1) {
            Some(last) => Ok(self.store.start(last)? > pos),
            None => Ok(false),
        }
    }

    /// Converts the bookmarks of the form before the positions, if the book has them ([`legacy`]):
    /// the book menu lists the bookmarks with their pages. Lays the book out as far as they need.
    pub fn convert_bookmarks(&mut self) -> Result<(), AppError> {
        if !self.legacy_bookmarks {
            return Ok(());
        }
        // Read again: the list is not held while the book is read.
        let bookmarks = match self.files.bookmarks() {
            SavedBookmarks::Current(bookmarks) => bookmarks,
            SavedBookmarks::Legacy(old) => legacy::convert_bookmarks(self, &old)?,
        };
        self.set_bookmarks(bookmarks);
        self.legacy_bookmarks = false;
        Ok(())
    }

    /// Takes the bookmarks, in the order of the book, and finds the pages of those the pages
    /// laid out reach.
    fn set_bookmarks(&mut self, bookmarks: Vec<Bookmark>) {
        self.bookmarks = bookmarks;
        self.bookmark_pages = vec![None; self.bookmarks.len()];
        self.find_bookmark_pages();
    }

    /// Finds the pages of the bookmarks that the pages laid out reach now. A failed read leaves
    /// the page unknown, for the next time.
    fn find_bookmark_pages(&mut self) {
        if self.bookmark_pages.iter().all(Option::is_some) {
            return;
        }
        // Positions at or after the start of the last page laid out wait for more pages; the
        // start is read once for all of them.
        let last_start = match self.store.len().checked_sub(1) {
            _ if self.complete => None,
            Some(last) => match self.store.start(last) {
                Ok(start) => Some(start),
                Err(_) => return,
            },
            None => return,
        };
        let pages = self
            .bookmarks
            .iter()
            .zip(&self.bookmark_pages)
            .map(|(bookmark, page)| match page {
                Some(page) => Some(*page),
                None if last_start.is_some_and(|start| bookmark.pos >= start) => None,
                None => self.store.page_holding(bookmark.pos).ok().flatten(),
            })
            .collect();
        self.bookmark_pages = pages;
    }

    /// How much of the book is laid out, as parts of a whole, for a progress bar.
    pub fn layout_progress(&self) -> (u64, u64) {
        match &self.parser {
            _ if self.complete => (1, 1),
            Some(parser) => parser.progress(),
            None => self.worker.as_ref().and_then(Worker::progress).unwrap_or((0, 1)),
        }
    }

    /// Lays out one batch of pages towards the end of the book. Returns whether more is left.
    pub fn lay_out_step(&mut self) -> Result<bool, AppError> {
        self.extend_step(BATCH_PAGES)
    }

    pub fn source(&self) -> &BookSource {
        &self.source
    }

    /// What a search of the book opens its second source with ([`crate::book::search`]): the
    /// book, the layout's rules of style sheets, the working folder and the limits.
    pub fn search_source(&self) -> (&BookSource, &RenderConfig, &Path, BookLimits) {
        (&self.source, &self.config, self.files.dir(), self.limits)
    }

    /// The page that shows a match of `query` at `pos`, if the pages laid out reach it: the
    /// page that holds it, or the page before when the match starts in the first piece of the
    /// word that page ends with, cut by the layout (a page that starts with the end of a word
    /// starts at the word; [`crate::book::search::starts_in_first_piece`]).
    pub fn match_page(&self, pos: SourcePos, query: &Query) -> Option<usize> {
        if !self.complete_or_reaches(pos) {
            return None;
        }
        let page = self.store.page_holding(pos).ok().flatten()?;
        let Some(start) = page.checked_sub(1).and_then(|_| self.store.start(page).ok()) else { return Some(page) };
        let offset = pos.byte.wrapping_sub(start.byte) as usize;
        // A piece of a word is within a run.
        if start.spine != pos.spine || offset >= paperust_doc::MAX_RUN_BYTES {
            return Some(page);
        }
        // The word the page before ends with, if the layout may have cut it: one page in memory
        // at a time, and the next only when the match can be in the piece.
        let mut buf = PageBuf::default();
        if self.load(page - 1, &mut buf).is_err() {
            return Some(page);
        }
        let last = buf.view().text_elements().filter_map(|element| match element {
            Element::Line { words, .. } => words.last().map(|word| word.text),
            Element::Image { .. } => None,
        });
        let Some(last) = last.last().filter(|last| last.len() > offset + 1 && last.ends_with(b"-")).map(<[u8]>::to_vec)
        else {
            return Some(page);
        };
        if self.load(page, &mut buf).is_err() {
            return Some(page);
        }
        let first = buf.view().text_elements().find_map(|element| match element {
            Element::Line { mut words, .. } => words.next().map(|word| word.text),
            Element::Image { .. } => None,
        });
        let Some(first) = first else { return Some(page) };
        Some(if crate::book::search::starts_in_first_piece(&last, first, offset, query) { page - 1 } else { page })
    }

    /// Lets the idle time lay out on a thread of its own.
    pub fn set_layout_thread(&mut self, options: Option<LayoutThread>) {
        self.layout_thread = options;
    }

    /// Lays out one batch of up to `batch_pages` pages. Returns whether there is more to lay
    /// out. A batch that is out on the layout thread is the one: this waits for it.
    fn extend_step(&mut self, batch_pages: u32) -> Result<bool, AppError> {
        if self.complete {
            return Ok(false);
        }
        if self.batch_is_out()
            && let Some(batch) = self.take_batch(None)?
        {
            return self.keep_batch(batch);
        }
        self.ready_parser()?;
        let Some(parser) = self.parser.as_mut() else { return Ok(false) };
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let measure = fonts.measure(self.config.typesetting.shaper());

        let before = (self.store.len(), self.skip_pages);
        let mut kept = Ok(());
        let (store, skip_pages, family) = (&mut self.store, &mut self.skip_pages, &self.family);
        let parsed = parser.parse_pages(
            &measure,
            &mut |page| {
                // Measured without the glyphs the font file no longer gives: not stored.
                if !family.read_failed() && kept.is_ok() {
                    kept = keep_page(store, skip_pages, &page);
                }
            },
            batch_pages,
            &mut || false,
        );
        kept.map_err(cache_error)?;
        self.end_batch(before, parsed)
    }

    /// Whether the layout thread has the parser and works on a batch.
    fn batch_is_out(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.progress().is_some())
    }

    /// Whether the layout thread runs.
    #[cfg(test)]
    pub fn lays_out_on_thread(&self) -> bool {
        self.worker.is_some()
    }

    /// The batch that is out, waiting for it at most `wait`, or to its end without one.
    fn take_batch(&mut self, wait: Option<Duration>) -> Result<Option<Batch>, AppError> {
        let Some(worker) = self.worker.as_mut() else { return Ok(None) };
        worker.take(wait).map_err(|_| {
            // The parser is lost with the thread; the next step opens it again.
            self.worker = None;
            AppError::Layout
        })
    }

    /// Puts what the layout thread made into the store, and takes the parser back.
    fn keep_batch(&mut self, batch: Batch) -> Result<bool, AppError> {
        self.parser = Some(batch.parser);
        let before = (self.store.len(), self.skip_pages);
        for page in &batch.pages {
            keep_page(&mut self.store, &mut self.skip_pages, page).map_err(cache_error)?;
        }
        self.end_batch(before, batch.parsed)
    }

    /// Gives the layout thread the next batch, starting it for the first. Returns false when
    /// there is no thread: then the reader lays out by itself from now on.
    fn begin_batch(&mut self) -> Result<bool, AppError> {
        self.ready_parser()?;
        if self.worker.is_none() {
            let Some(options) = self.layout_thread else { return Ok(false) };
            match Worker::start(options) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => {
                    log::warn!("layout: no thread ({error})");
                    self.layout_thread = None;
                    return Ok(false);
                }
            }
        }
        let (Some(worker), Some(parser)) = (self.worker.as_mut(), self.parser.take()) else { return Ok(false) };
        let fonts = LayoutFonts {
            family: self.family.clone(),
            id: FontId::new(self.config.font_id),
            sizes: self.sizes,
            base: self.base,
            shaper: self.config.typesetting.shaper(),
        };
        if let Err(parser) = worker.begin(parser, fonts, IDLE_BATCH_PAGES) {
            self.parser = Some(parser);
            self.worker = None;
            self.layout_thread = None;
            return Ok(false);
        }
        Ok(true)
    }

    /// Ends the layout thread, before the card goes: the batch it works on is stopped, and laid
    /// out again if the reader goes on.
    pub fn stop_layout(&mut self) {
        self.worker = None;
    }

    /// Opens the parser if it is not.
    fn ready_parser(&mut self) -> Result<(), AppError> {
        self.check_font()?;
        if self.parser.is_none() {
            let parser = self.open_parser()?;
            self.parser = Some(Box::new(parser));
        }
        Ok(())
    }

    /// Commits a batch whose pages are in the store, which had `before` (the pages, and those
    /// to skip) at its start: the notes, the chapters and the state of the page file follow.
    /// Returns whether there is more to lay out.
    fn end_batch(&mut self, before: (usize, usize), parsed: bool) -> Result<bool, AppError> {
        let Some(parser) = self.parser.as_mut() else { return Ok(false) };
        // The notes found go to their index, a hint that may lose what fails.
        let notes = parser.take_notes();
        if let Some(index) = self.note_index.as_mut()
            && index.append(&notes).and_then(|()| index.sync()).is_err()
        {
            self.note_index = None;
        }
        // The pages must be on the card before anything refers to them: the device can go to
        // sleep at any moment, and a file that is only open loses what was appended.
        if self.store.len() != before.0 {
            self.store.sync().map_err(cache_error)?;
        }
        if self.family.read_failed() {
            return Err(AppError::FontLost);
        }
        if !parsed {
            return Err(AppError::Unreadable);
        }
        // What the layout got for its languages that are not built in goes into `cache.txt`
        // with the pages.
        let lookups = self.patterns.0.with(HyphenPatterns::take_lookups).unwrap_or_default();
        // A batch done: a pattern file loaded for it did not exhaust the memory.
        self.patterns.0.with(HyphenPatterns::settle);
        let hyphen_changed = self.files.add_hyphen_lookups(&lookups);
        let more = parser.has_more_content();
        // The parts laid out to their end get their index, with their anchors.
        self.store.finish(!more, &mut |spine| parser.part_anchors(spine)).map_err(cache_error)?;
        // Chapters found so far; the parser counts pages from the start of the book. It reports
        // them from the first one on, with titles that can still be growing.
        let found = parser.sections();
        if found.len() >= self.sections.len() && found != self.sections.as_slice() {
            self.sections = found.to_vec();
            self.files.write_sections(&self.sections).map_err(cache_error)?;
        }
        if !more {
            self.complete = true;
            self.parser = None;
            self.worker = None;
            self.note_index = None;
            self.skip_pages = 0;
            self.files.write_cache_state(true).map_err(cache_error)?;
        } else if hyphen_changed {
            self.files.write_cache_state(false).map_err(cache_error)?;
        }
        if more && before == (self.store.len(), self.skip_pages) && notes.is_empty() {
            // A batch may end at notes without a page (an FB2 book's notes at its end).
            return Err(AppError::Layout);
        }
        self.find_bookmark_pages();
        Ok(more)
    }

    /// The parser of the book, starting after the parts of the store laid out to their end, if
    /// the source can start there, otherwise at the start of the book; the pages it gives again
    /// before new ones are skipped.
    fn open_parser(&mut self) -> Result<Book, AppError> {
        let (source, dir) = (&self.source, self.files.dir());
        if let Some((part, first_page, skip)) = self.store.resume() {
            let done = self.store.done_parts().map_err(cache_error)?;
            let resume = Resume { part, first_page, done };
            match crate::book::open_at(source, self.config.clone(), dir, Some(resume), self.limits) {
                Ok(parser) => {
                    let parser = parser.with_card_patterns(&self.patterns.0);
                    self.skip_pages = skip;
                    self.open_note_index(part);
                    return Ok(parser);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {}
                Err(error) => return Err(AppError::BookGone(error)),
            }
        }
        self.skip_pages = self.store.len();
        let parser = crate::book::open_at(source, self.config.clone(), dir, None, self.limits)
            .map_err(AppError::BookGone)?
            .with_card_patterns(&self.patterns.0);
        self.open_note_index(0);
        Ok(parser)
    }

    /// Opens the index of the notes for a layout from the file `from` of the source on, for a
    /// format that uses one ([`Reader::seeks_notes`]). An index that cannot be written is done
    /// without: the notes are then read from their files.
    fn open_note_index(&mut self, from: u16) {
        self.note_index = self
            .seeks_notes()
            .then(|| NoteIndex::open(&note_index::path(self.files.dir()), &self.files.pages_key(), from).ok())
            .flatten();
    }

    /// The book's format reads a note from where its body is, which the index of the notes keeps
    /// ([`paperust_formats::Format::seeks_notes`]).
    fn seeks_notes(&self) -> bool {
        self.source.format().is_some_and(paperust_formats::Format::seeks_notes)
    }

    /// The references to notes of the page shown, in the order of the page, with the boxes of
    /// their words on the screen.
    pub fn page_notes(&self) -> Result<Vec<PageNote>, AppError> {
        let mut buf = PageBuf::default();
        self.load(self.current, &mut buf)?;
        let view = buf.view();
        // In the order of the words, as the layout found them.
        let notes: Vec<(u16, NoteId)> = view.notes().collect();
        if notes.is_empty() {
            return Ok(Vec::new());
        }
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let measure = fonts.measure(self.config.typesetting.shaper());
        let height = measure.line_height();
        let mut found = Vec::with_capacity(notes.len());
        let mut index = 0u16;
        for element in view.elements() {
            let Element::Line { words, x, y } = element else { continue };
            for word in words {
                if let Some((_, note)) = notes.iter().find(|(at, _)| *at == index) {
                    let sized: &dyn TextMeasure = measure.at_step(word.size).unwrap_or(&measure);
                    found.push(PageNote {
                        note: *note,
                        label: String::from_utf8_lossy(word.text).into_owned(),
                        x: self.margin_side + i32::from(x) + i32::from(word.x),
                        y: MARGIN_TOP + i32::from(y),
                        width: sized.text_width(word.text, word.style).max(1),
                        height,
                    });
                }
                index += 1;
            }
        }
        Ok(found)
    }

    /// The note a tap at `(x, y)` on a page `screen_width` wide refers to: the nearest reference
    /// whose word is within [`TAP_SLOP_X`] beside the tap and whose line, with half the gap to
    /// the lines around it, is under it. A tap on the side margins turns the page whatever is
    /// near.
    pub fn note_at(&self, x: i32, y: i32, screen_width: i32) -> Option<NoteId> {
        if x < self.margin_side || x >= screen_width - self.margin_side {
            return None;
        }
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let height = fonts.measure(self.config.typesetting.shaper()).line_height();
        let pitch = (height as f32 * self.config.line_compression) as i32;
        let half_gap = (pitch - height).max(0) / 2;
        let distance = |from: i32, low: i32, high: i32| if from < low { low - from } else { (from - high).max(0) };
        self.page_notes()
            .ok()?
            .into_iter()
            .filter_map(|note| {
                let line = note.height.min(pitch.max(1));
                let dx = distance(x, note.x, note.x + note.width);
                let dy = distance(y, note.y - half_gap, note.y + line + half_gap);
                (dx <= TAP_SLOP_X && dy == 0).then(|| (dx, (y - note.y - line / 2).abs(), note.note))
            })
            .min_by_key(|&(dx, dy, _)| (dx, dy))
            .map(|(.., note)| note)
    }

    /// The links of the page shown, in the order of the page, with the boxes of their words on
    /// the screen: one per line, a link over several lines once.
    pub fn page_links(&self) -> Result<Vec<PageLink>, AppError> {
        let mut buf = PageBuf::default();
        self.load(self.current, &mut buf)?;
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let measure = fonts.measure(self.config.typesetting.shaper());
        let height = measure.line_height();
        let mut links: Vec<PageLink> = Vec::new();
        let mut last_word = None;
        for link in self.link_boxes(buf.view(), MARGIN_TOP, &fonts, &measure, true) {
            let target = link.run.target.to_link_target();
            let rect = (link.x, link.y, link.width, height);
            match links.last_mut() {
                // The same link goes on from the line before.
                Some(last) if last_word.is_some_and(|word| word + 1 == link.run.first) && last.target == target => {
                    last.label.push(' ');
                    last.label.push_str(&link.label);
                    last.boxes.push(rect);
                }
                _ => links.push(PageLink { target, label: link.label, boxes: vec![rect] }),
            }
            last_word = Some(link.run.last);
        }
        Ok(links)
    }

    /// The runs of the words of the links of a page whose top is at `origin` on the screen, with
    /// their boxes, and with their words if `labels`.
    fn link_boxes<'a>(
        &self,
        view: PageView<'a>,
        origin: i32,
        fonts: &SizedFonts,
        measure: &FontMeasure,
        labels: bool,
    ) -> Vec<LinkBox<'a>> {
        let mut runs = view.links().peekable();
        if runs.peek().is_none() {
            return Vec::new();
        }
        let ascender = |step: i8| i32::from(fonts.font(step).1.regular.ascender());
        let mut boxes = Vec::new();
        let mut index = 0u16;
        for element in view.elements() {
            let Element::Line { words, x, y } = element else { continue };
            let baseline = words.clone().map(|word| ascender(word.size)).max().unwrap_or(0);
            let end = index + words.clone().count() as u16;
            while let Some(run) = runs.next_if(|run| run.first < end) {
                // The page store keeps the runs in order; one before this line is skipped.
                let Some(skip) = run.first.checked_sub(index) else { continue };
                let (mut left, mut right, mut label) = (i32::MAX, i32::MIN, String::new());
                for word in
                    words.clone().skip(usize::from(skip)).take(usize::from(run.last.saturating_sub(run.first)) + 1)
                {
                    let sized: &dyn TextMeasure = measure.at_step(word.size).unwrap_or(measure);
                    let word_x = self.margin_side + i32::from(x) + i32::from(word.x);
                    left = left.min(word_x);
                    right = right.max(word_x + sized.text_width(word.text, word.style).max(1));
                    if labels {
                        if !label.is_empty() {
                            label.push(' ');
                        }
                        label.push_str(&String::from_utf8_lossy(word.text));
                    }
                }
                if left < right {
                    let top = origin + i32::from(y);
                    boxes.push(LinkBox { run, label, x: left, y: top, width: right - left, baseline: top + baseline });
                }
            }
            index = end;
        }
        boxes
    }

    /// The link a tap at `(x, y)` on a page `screen_width` wide is on: the nearest whose words
    /// are within [`TAP_SLOP_X`] beside the tap and whose line, with half the gap to the lines
    /// around it, is under it. A tap on the side margins turns the page whatever is near.
    pub fn link_at(&self, x: i32, y: i32, screen_width: i32) -> Option<LinkTarget> {
        if x < self.margin_side || x >= screen_width - self.margin_side {
            return None;
        }
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let height = fonts.measure(self.config.typesetting.shaper()).line_height();
        let pitch = (height as f32 * self.config.line_compression) as i32;
        let half_gap = (pitch - height).max(0) / 2;
        let distance = |from: i32, low: i32, high: i32| if from < low { low - from } else { (from - high).max(0) };
        self.page_links()
            .ok()?
            .into_iter()
            .flat_map(|link| link.boxes.into_iter().map(move |rect| (rect, link.target.clone())))
            .filter_map(|((left, top, width, line), target)| {
                let line = line.min(pitch.max(1));
                let dx = distance(x, left, left + width);
                let dy = distance(y, top - half_gap, top + line + half_gap);
                (dx <= TAP_SLOP_X && dy == 0).then(|| (dx, (y - top - line / 2).abs(), target))
            })
            .min_by_key(|&(dx, dy, _)| (dx, dy))
            .map(|(.., target)| target)
    }

    /// Follows a link of the book: to the page of its target, the page shown kept to go back to
    /// ([`Reader::go_back`]). The target is looked for in the events of its file
    /// ([`crate::book::find_target`]) and kept for the next time. The place of the reader moves
    /// (the caller saves it).
    pub fn follow_link(&mut self, target: &LinkTarget) -> Result<Follow, AppError> {
        let Some(key) = link_key(target) else { return Ok(Follow::External(external_url(target))) };
        let place = match self.known_place(target) {
            Some(place) => place,
            None => crate::book::find_target(&self.source, &self.config, self.files.dir(), self.limits, key.0, key.1)
                .map_err(AppError::BookGone)?,
        };
        self.follow_place(target, place)
    }

    /// Where the target of a link was found before, if it was among the last
    /// [`MAX_LINK_PLACES`].
    pub fn known_place(&self, target: &LinkTarget) -> Option<Place> {
        let key = link_key(target)?;
        self.link_places.iter().find(|(known, _)| *known == key).map(|(_, place)| *place)
    }

    /// Whether following `target` needs no search and no layout: its place is known and laid
    /// out, or it leads out of the book.
    pub fn follows_at_once(&self, target: &LinkTarget) -> bool {
        match (link_key(target), self.known_place(target)) {
            (None, _) => true,
            (_, Some(Place::At(pos))) => self.reaches(pos).unwrap_or(false),
            (_, Some(Place::Note(_) | Place::Missing)) => true,
            (_, None) => false,
        }
    }

    /// The search of the target of a link in the events of its file, in steps, beside the
    /// layout ([`crate::book::TargetScan`]); none for a link out of the book.
    pub fn target_scan(&self, target: &LinkTarget) -> Result<Option<TargetScan>, AppError> {
        let Some((spine, id)) = link_key(target) else { return Ok(None) };
        TargetScan::open(&self.source, &self.config, self.files.dir(), self.limits, spine, id)
            .map(Some)
            .map_err(AppError::BookGone)
    }

    /// Follows a link whose target is at `place`, as [`Reader::follow_link`] does once it found
    /// it: the place kept for the next time, the page of the target shown, or laid out to.
    pub fn follow_place(&mut self, target: &LinkTarget, place: Place) -> Result<Follow, AppError> {
        let Some(key) = link_key(target) else { return Ok(Follow::External(external_url(target))) };
        if self.known_place(target).is_none() {
            if self.link_places.len() >= MAX_LINK_PLACES {
                self.link_places.remove(0);
            }
            self.link_places.push((key, place));
        }
        let pos = match place {
            Place::At(pos) => pos,
            Place::Note(note) => return Ok(Follow::Note(note)),
            Place::Missing => return Ok(Follow::Missing),
        };
        let reaches = self.reaches(pos).map_err(cache_error)?;
        let page = if reaches { self.store.page_holding(pos).map_err(cache_error)? } else { None };
        // A target on the page shown: nothing to go back to.
        if page == Some(self.current) {
            return Ok(Follow::Moved);
        }
        self.remember_page()?;
        self.move_to(pos, reaches, page)
    }

    /// Keeps the page shown to go back to, the oldest of [`MAX_HISTORY`] dropped.
    fn remember_page(&mut self) -> Result<(), AppError> {
        let here = self.position().map_err(cache_error)?;
        if self.history.len() >= MAX_HISTORY {
            self.history.remove(0);
        }
        self.history.push(here);
        Ok(())
    }

    /// Moves to the page `page` that holds `pos`, or, when the pages do not `reach` it, starts
    /// laying the book out to it as for a book being opened.
    fn move_to(&mut self, pos: SourcePos, reaches: bool, page: Option<usize>) -> Result<Follow, AppError> {
        if !reaches {
            self.opening = Some(Opening { target: Some(pos), legacy: None, long: true });
            return Ok(Follow::Far);
        }
        self.current = page.unwrap_or(self.current);
        self.extend_to_lookahead()?;
        Ok(Follow::Moved)
    }

    /// Shows the match of a search that starts at `pos` (G4): the page that holds it, laid out
    /// to first if the pages do not reach it ([`Follow::Far`]), with the matches of `query` on
    /// it highlighted until another page shows. With `keep`, the page shown is kept to go back
    /// to ([`Reader::go_back`]) unless the match is on it. The place moves (the caller saves it).
    pub fn show_match(&mut self, pos: SourcePos, query: &Query, keep: bool) -> Result<Follow, AppError> {
        let reaches = self.reaches(pos).map_err(cache_error)?;
        let page = if reaches { self.match_page(pos, query) } else { None };
        self.highlight = Some(Box::new(Highlight { query: query.clone(), pos, page, bars: None }));
        if keep && page != Some(self.current) {
            self.remember_page()?;
        }
        self.move_to(pos, reaches, page)
    }

    /// Whether the page shown highlights the matches of the search, as the page of the match
    /// shown; the highlight goes once another page shows.
    fn highlighted(&mut self) -> bool {
        let Some(highlight) = self.highlight.as_deref() else { return false };
        let page = match highlight.page {
            None => self.match_page(highlight.pos, &highlight.query),
            page => page,
        };
        match page {
            Some(page) if page == self.current => {
                if let Some(highlight) = self.highlight.as_deref_mut() {
                    highlight.page = Some(page);
                }
                true
            }
            Some(_) => {
                self.highlight = None;
                false
            }
            None => false,
        }
    }

    /// The bars under the matches on the page shown, `view`: made once for the page and the
    /// pages laid out, for every plane drawn; none without the highlight.
    fn highlight_bars(&mut self, view: PageView) -> &[(i32, i32, i32)] {
        if !self.highlighted() {
            return &[];
        }
        let key = (self.current, self.store.len());
        let made = self.highlight.as_deref().and_then(|highlight| highlight.bars.as_ref()).map(|bars| bars.made);
        if made != Some(key) {
            let boxes = match self.highlight.as_deref() {
                Some(highlight) => self.match_boxes(view, &highlight.query, MARGIN_TOP),
                None => Vec::new(),
            };
            if let Some(highlight) = self.highlight.as_deref_mut() {
                highlight.bars = Some(Bars { made: key, boxes });
            }
        }
        self.highlight.as_deref().and_then(|highlight| highlight.bars.as_ref()).map_or(&[], |bars| &bars.boxes)
    }

    /// [`Reader::reaches`] for a caller that cannot fail: a failed read does not reach.
    fn complete_or_reaches(&self, pos: SourcePos) -> bool {
        self.reaches(pos).unwrap_or(false)
    }

    /// The bars the page shown draws under the matches of a search: the left, the baseline and
    /// the width of each; none without the highlight.
    #[cfg(test)]
    pub fn highlights(&mut self) -> Vec<(i32, i32, i32)> {
        let mut buf = PageBuf::default();
        self.load(self.current, &mut buf).unwrap();
        self.highlight_bars(buf.view()).to_vec()
    }

    /// The pieces of the words of the page `view`, whose top is at `origin` on the screen, that
    /// the matches of `query` cover: the left, the baseline of the line and the width of each.
    /// A match that the end of the page cuts is followed onto the next page, if it is laid out,
    /// to tell it from a part of the query that ends the page.
    fn match_boxes(&self, view: PageView, query: &Query, origin: i32) -> Vec<(i32, i32, i32)> {
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let measure = fonts.measure(self.config.typesetting.shaper());
        let ascender = |step: i8| i32::from(fonts.font(step).1.regular.ascender());
        let width = |word: &Word, text: &[u8]| {
            let sized: &dyn TextMeasure = measure.at_step(word.size).unwrap_or(&measure);
            sized.text_width(text, word.style)
        };
        // The words of the page, with the baseline of their line; the lines that repeat words
        // of a table (its header row on the pages it goes on to) are no text of the book.
        let mut words: Vec<(Word, i32, SeenWord)> = Vec::new();
        for (line, element) in view.elements().enumerate() {
            let Element::Line { words: line_words, x, y } = element else { continue };
            if view.repeats_words(line) {
                continue;
            }
            let baseline =
                origin + i32::from(y) + line_words.clone().map(|word| ascender(word.size)).max().unwrap_or(0);
            for word in line_words {
                let left = self.margin_side + i32::from(x) + i32::from(word.x);
                let seen = SeenWord {
                    index: words.len() as u32,
                    line,
                    x: left,
                    right: left + width(&word, word.text),
                    text: word.text,
                };
                words.push((word, baseline, seen));
            }
        }
        let mut matcher = Matcher::<u64>::new(query);
        let (mut feed, mut found) = (WordFeed::default(), Vec::new());
        for (_, _, seen) in &words {
            feed.word(&mut matcher, seen, &mut found);
        }
        let count = words.len() as u32;
        let mut next = PageBuf::default();
        if matcher.pending().is_some() && self.load(self.current + 1, &mut next).is_ok() {
            let mut index = count;
            let next_view = next.view();
            'lines: for (line, element) in next_view.elements().enumerate() {
                let Element::Line { words: line_words, x, .. } = element else { continue };
                if next_view.repeats_words(line) {
                    continue;
                }
                for word in line_words {
                    let left = self.margin_side + i32::from(x) + i32::from(word.x);
                    // Lines of the next page are never lines of this one.
                    let seen = SeenWord {
                        index,
                        line: usize::MAX - line,
                        x: left,
                        right: left + width(&word, word.text),
                        text: word.text,
                    };
                    feed.word(&mut matcher, &seen, &mut found);
                    index += 1;
                    if matcher.pending().is_none() || (index - count) as usize >= MATCH_LOOKAHEAD_WORDS {
                        break 'lines;
                    }
                }
            }
        }
        feed.end(&mut matcher, &mut found);
        let mut boxes = Vec::new();
        let found = found.into_iter().map(|Found { first, last }| (word_and_offset(first), word_and_offset(last)));
        for (first, last) in found.filter(|(first, _)| first.0 < count) {
            for (index, (word, baseline, seen)) in
                words.iter().enumerate().take(last.0.min(count - 1) as usize + 1).skip(first.0 as usize)
            {
                let index = index as u32;
                let start = if index == first.0 && !word.rtl { first.1 as usize } else { 0 };
                let end = if index == last.0 && !word.rtl {
                    let at = (last.1 as usize).min(word.text.len());
                    at + word.text[at..].iter().skip(1).take_while(|byte| *byte & 0xC0 == 0x80).count() + 1
                } else {
                    word.text.len()
                };
                let (start, end) = (start.min(word.text.len()), end.min(word.text.len()));
                let left = seen.x + width(word, &word.text[..start]);
                let right = seen.x + width(word, &word.text[..end]);
                if right > left {
                    boxes.push((left, *baseline, right - left));
                }
            }
        }
        boxes
    }

    /// Whether a link was followed from a page to go back to.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    /// Goes back to the page the last link followed left. Returns `Ok(false)` without one.
    pub fn go_back(&mut self) -> Result<bool, AppError> {
        let Some(pos) = self.history.pop() else { return Ok(false) };
        // The page was laid out: the pages reach it.
        while !self.reaches(pos).map_err(cache_error)? {
            self.extend_step(BATCH_PAGES)?;
        }
        self.current = self.store.page_holding(pos).map_err(cache_error)?.unwrap_or(self.current);
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// Stops the layout to free its memory, for a note to open on a small heap: the parser and
    /// the index of the notes go; the next step of the layout opens the parser again, at the
    /// start of the last part laid out to its end ([`PageStore::resume`]).
    pub fn release_layout(&mut self) {
        self.worker = None;
        self.parser = None;
        self.note_index = None;
    }

    /// The top of the sheet of a note on the screen, its text and its height.
    fn sheet(&self) -> (i32, i32, i32) {
        let screen_height = i32::from(self.config.viewport_height) + MARGIN_TOP + MARGIN_BOTTOM;
        let top = screen_height - screen_height * SHEET_FIFTHS / 5;
        let text = top + SHEET_GAP;
        (top, text, screen_height - SHEET_FOOTER - text)
    }

    /// The pages of `note`, laid out alone at the reader's style for its sheet, at most
    /// [`crate::book::MAX_NOTE_PAGES`]: none if the book has no such note. Neither the place of
    /// the reader nor the layout of the book changes.
    pub fn note_pages(&mut self, note: NoteId) -> Result<NotePages, AppError> {
        self.check_font()?;
        let (_, _, height) = self.sheet();
        let config = RenderConfig { viewport_height: height.max(1) as u16, ..self.config.clone() };
        let seeks = self.seeks_notes();
        let at = match self.note_index.as_mut() {
            Some(index) => index.find(note),
            None if seeks => note_index::find(&note_index::path(self.files.dir()), &self.files.pages_key(), note),
            None => None,
        };
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let measure = fonts.measure(self.config.typesetting.shaper());
        let book = NoteSource {
            source: &self.source,
            work_dir: self.files.dir(),
            limits: self.limits,
            patterns: &self.patterns.0,
        };
        let (pages, cut) = crate::book::note_pages(&book, &config, note, at, &measure).map_err(AppError::BookGone)?;
        self.patterns.0.with(HyphenPatterns::settle);
        self.check_font()?;
        let pages = pages.iter().map(PageBuf::from_page).collect::<Result<_, _>>().map_err(AppError::CacheCorrupt)?;
        Ok(NotePages { pages, cut })
    }

    /// Draws the page with the sheet of a note over its bottom: the page `page` of the note's
    /// `pages`, and how many there are. With `sheet_only`, the frame of the sheet over the same
    /// page is in the canvas (a turn of the note's pages): only the sheet is drawn again.
    pub fn draw_note(
        &mut self,
        canvas: &mut Canvas,
        note: &NotePages,
        page: usize,
        sheet_only: bool,
    ) -> Result<(), AppError> {
        let (top, text, _) = self.sheet();
        let width = canvas.screen_width();
        let mut cover = top;
        if !sheet_only {
            self.draw_on(canvas, Color::White, true)?;
            // A line of the page the sheet cuts through is covered whole.
            cover = self.covered_from(top).unwrap_or(top);
        }
        canvas.fill_rect(0, cover, width, canvas.screen_height() - cover, Color::White);
        canvas.fill_rect(0, top, width, 2, Color::Black);
        let pages = &note.pages;
        if let Some(buf) = pages.get(page) {
            self.draw_elements(canvas, buf.view(), text, false);
        }
        let footer = canvas.screen_height() - SHEET_FOOTER + 6;
        let font = paperust_builtin_fonts::UI;
        let hint = Text::NoteHint.get(self.language);
        canvas.draw_text(font, self.margin_side, footer, hint, true, Style::Regular);
        if pages.len() > 1 || note.cut {
            // A note cut short says so on its last page.
            let more = if note.cut && page + 1 == pages.len() { "+" } else { "" };
            let count = format!("{}/{}{more}", page + 1, pages.len());
            let x = width - self.margin_side - canvas.text_width(font, &count, Style::Regular);
            canvas.draw_text(font, x, footer, &count, true, Style::Regular);
        }
        self.check_font()
    }

    /// The top on the screen of the line of the page shown that `top` cuts through, if any.
    fn covered_from(&self, top: i32) -> Option<i32> {
        let mut buf = PageBuf::default();
        self.load(self.current, &mut buf).ok()?;
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let height = fonts.measure(self.config.typesetting.shaper()).line_height();
        buf.view()
            .elements()
            .filter_map(|element| match element {
                Element::Line { y, .. } => Some(MARGIN_TOP + i32::from(y)),
                // A picture the sheet cuts keeps what shows of it.
                Element::Image { .. } => None,
            })
            .find(|&y| y < top && y + height > top)
    }

    /// Whether a point of the screen is on the sheet of a note.
    pub fn on_sheet(&self, y: i32) -> bool {
        y >= self.sheet().0
    }

    /// Lays out pages until the current page has pages ahead of it, or the book ends.
    fn extend_to_lookahead(&mut self) -> Result<(), AppError> {
        while !self.complete && self.store.len() <= self.current + LOOKAHEAD_PAGES {
            self.extend_step(BATCH_PAGES)?;
        }
        Ok(())
    }

    /// Uses idle time to lay out more of the book. Returns whether there is more to do. With a
    /// layout thread, this keeps the batch it made and gives it the next one, or waits a moment
    /// ([`BATCH_WAIT`]) while it works.
    ///
    /// After a batch that failed (the card gone or full, a book that does not read), the reader
    /// tries by itself until one succeeds: a batch given out would count as work each time, and
    /// keep the device awake for ever.
    pub fn idle(&mut self) -> Result<bool, AppError> {
        let on_thread = self.layout_thread.is_some() && !self.batch_failed && !self.complete;
        let done = if on_thread { self.idle_on_thread() } else { self.extend_step(IDLE_BATCH_PAGES) };
        self.batch_failed = done.is_err();
        done
    }

    fn idle_on_thread(&mut self) -> Result<bool, AppError> {
        if self.batch_is_out() {
            let Some(batch) = self.take_batch(Some(BATCH_WAIT))? else { return Ok(true) };
            if !self.keep_batch(batch)? {
                return Ok(false);
            }
        }
        if self.begin_batch()? { Ok(true) } else { self.extend_step(IDLE_BATCH_PAGES) }
    }

    pub fn page_index(&self) -> usize {
        self.current
    }

    pub fn pages_known(&self) -> usize {
        self.store.len()
    }

    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Goes to the next or the previous page. Returns `Ok(false)` at either end of the book.
    pub fn turn(&mut self, forward: bool) -> Result<bool, AppError> {
        if forward {
            if self.current + 1 >= self.store.len() {
                // The reader caught up with the layout: lay out more now.
                self.extend_to_lookahead()?;
                if self.current + 1 >= self.store.len() {
                    return Ok(false);
                }
            }
            self.current += 1;
            // Stay a few pages ahead even if the platform gives no idle time.
            self.extend_to_lookahead()?;
        } else {
            if self.current == 0 {
                return Ok(false);
            }
            self.current -= 1;
        }
        Ok(true)
    }

    /// Jumps to the start of the next chapter, or of the current one and then the previous one.
    /// Returns `Ok(false)` and stays on the page if there is no such chapter, or if the next
    /// chapter is not laid out yet and a short search does not reach it.
    pub fn jump_chapter(&mut self, forward: bool) -> Result<bool, AppError> {
        let current = self.current as u32;
        let target = if forward {
            let next = |sections: &[Section]| sections.iter().map(|section| section.page).find(|page| *page > current);
            let mut steps = 0;
            while next(&self.sections).is_none() && !self.complete && steps < CHAPTER_SEARCH_STEPS {
                self.extend_step(BATCH_PAGES)?;
                steps += 1;
            }
            next(&self.sections)
        } else {
            // Without chapters there is nothing to jump to, not even the first page.
            let before = self.sections.iter().map(|section| section.page).rfind(|page| *page < current);
            before.or((!self.sections.is_empty()).then_some(0))
        };
        let Some(target) = target.map(|page| (page as usize).min(self.store.len().saturating_sub(1))) else {
            return Ok(false);
        };
        if target == self.current {
            return Ok(false);
        }
        self.current = target;
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// The chapters found so far.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Index of the chapter the current page belongs to.
    pub fn current_section(&self) -> Option<usize> {
        self.sections.iter().rposition(|section| section.page as usize <= self.current)
    }

    /// The page at a percent of the pages laid out.
    pub fn page_at_percent(&self, percent: usize) -> usize {
        let last = self.store.len().saturating_sub(1);
        (last * percent.min(100) + 50) / 100
    }

    /// How far into the pages laid out the current page is, in percent.
    pub fn percent(&self) -> usize {
        let last = self.store.len().saturating_sub(1);
        (self.current * 100 + last / 2).checked_div(last).unwrap_or(0)
    }

    /// Lays out the book to its end.
    pub fn lay_out_all(&mut self) -> Result<(), AppError> {
        while self.extend_step(BATCH_PAGES)? {}
        Ok(())
    }

    /// Lays out the whole book and goes to a percent of its pages.
    pub fn go_to_percent(&mut self, percent: usize) -> Result<(), AppError> {
        self.lay_out_all()?;
        self.current = self.page_at_percent(percent);
        self.extend_to_lookahead()
    }

    /// Goes to a page that is laid out. Returns `Ok(false)` for a page that is not.
    pub fn go_to(&mut self, page: usize) -> Result<bool, AppError> {
        if page >= self.store.len() {
            return Ok(false);
        }
        self.current = page;
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// Where the current page starts in the source.
    fn position(&self) -> std::io::Result<SourcePos> {
        self.store.start(self.current)
    }

    /// Remembers the current page on the card: its start in the source.
    pub fn save_position(&self) {
        // A failed read or write only loses the place; reading goes on.
        if let Ok(pos) = self.position() {
            let _ = self.files.write_position(pos);
        }
    }

    /// The bookmarks, in the order of the book.
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    /// The page of a bookmark in this layout, once the pages laid out reach it.
    pub fn bookmark_page(&self, index: usize) -> Option<usize> {
        self.bookmark_pages.get(index).copied().flatten()
    }

    /// The bookmark on the current page, if there is one.
    pub fn bookmark_here(&self) -> Option<usize> {
        self.bookmark_pages.iter().position(|page| *page == Some(self.current))
    }

    /// Whether another bookmark can be added.
    pub fn bookmarks_full(&self) -> bool {
        self.bookmarks.len() >= MAX_BOOKMARKS
    }

    /// Removes the bookmark of the current page, or adds one at its start. Returns `Ok(false)`
    /// when the bookmarks are full.
    pub fn toggle_bookmark(&mut self) -> Result<bool, AppError> {
        let (mut bookmarks, mut pages) = (self.bookmarks.clone(), self.bookmark_pages.clone());
        if let Some(index) = self.bookmark_here() {
            bookmarks.remove(index);
            pages.remove(index);
        } else {
            if self.bookmarks_full() {
                return Ok(false);
            }
            let pos = self.position().map_err(AppError::CacheCorrupt)?;
            let label = self.page_label()?;
            match insert_bookmark(&mut bookmarks, Bookmark { pos, label }) {
                (at, true) => pages.insert(at, Some(self.current)),
                // A bookmark at the same place is this page's, wherever its page was thought.
                (at, false) => pages[at] = Some(self.current),
            }
        }
        self.files.write_bookmarks(&bookmarks).map_err(|error| AppError::Io(WorkFile::Bookmarks, error))?;
        (self.bookmarks, self.bookmark_pages) = (bookmarks, pages);
        Ok(true)
    }

    /// The first words of a page that fit in `limit` bytes with a space between them; at least
    /// one word, which can be longer.
    fn page_words(&mut self, page: usize, limit: usize) -> Result<Vec<String>, AppError> {
        let mut buf = PageBuf::default();
        self.load(page, &mut buf)?;
        let mut words: Vec<String> = Vec::new();
        let mut length = 0;
        let text = buf.view().text_elements().filter_map(|element| match element {
            Element::Line { words, .. } => Some(words),
            Element::Image { .. } => None,
        });
        for word in text.flatten() {
            let word = String::from_utf8_lossy(word.text).into_owned();
            let added = if words.is_empty() { word.len() } else { word.len() + 1 };
            if !words.is_empty() && length + added > limit {
                break;
            }
            length += added;
            words.push(word);
        }
        Ok(words)
    }

    /// The first words of the current page.
    fn page_label(&mut self) -> Result<String, AppError> {
        let mut label = self.page_words(self.current, MAX_BOOKMARK_LABEL_BYTES)?.join(" ");
        if label.is_empty() {
            label = format!("{PAGE_LABEL_PREFIX}{}]", self.current + 1);
        }
        Ok(bookmark_label(&label))
    }

    /// Where the current page starts in the source, and where the next one does, if it is laid
    /// out.
    #[cfg(test)]
    pub fn page_bounds(&self) -> (SourcePos, Option<SourcePos>) {
        (self.store.start(self.current).expect("the page is stored"), self.store.start(self.current + 1).ok())
    }

    /// The place saved on the card, if it is a position.
    #[cfg(test)]
    pub fn position_saved(&self) -> Option<SourcePos> {
        match self.files.position()? {
            SavedPosition::At(pos) => Some(pos),
            SavedPosition::Legacy(_) => None,
        }
    }

    /// Where the layout goes on after the parts of the page file that ended.
    #[cfg(test)]
    pub fn store_resume(&self) -> Option<(u16, u32, usize)> {
        self.store.resume()
    }

    /// The file of the source the layout started at, when it went on after parts laid out before.
    #[cfg(test)]
    pub fn resumed_part(&self) -> Option<u16> {
        self.parser.as_ref()?.resumed_part()
    }

    /// All words of the current page.
    #[cfg(test)]
    pub fn page_text(&mut self) -> String {
        let mut buf = PageBuf::default();
        self.store.load(self.current, &mut buf).expect("the page is stored");
        let words: Vec<String> =
            buf.view().words().map(|word| String::from_utf8_lossy(word.text).into_owned()).collect();
        words.join(" ")
    }

    /// Reads a page of the store. A page that does not read back makes the cache be laid out
    /// again the next time the book opens.
    fn load(&self, page: usize, buf: &mut PageBuf) -> Result<(), AppError> {
        self.store.load(page, buf).map_err(|error| {
            if error.kind() == std::io::ErrorKind::InvalidData {
                self.files.forget_cache();
            }
            AppError::CacheCorrupt(error)
        })
    }

    /// Goes to a bookmark: to the page that holds its position, laying the book out to it.
    pub fn go_to_bookmark(&mut self, index: usize) -> Result<bool, AppError> {
        let Some(pos) = self.bookmarks.get(index).map(|bookmark| bookmark.pos) else { return Ok(false) };
        while !self.reaches(pos).map_err(cache_error)? {
            self.extend_step(BATCH_PAGES)?;
        }
        let Some(page) = self.store.page_holding(pos).map_err(cache_error)? else { return Ok(false) };
        self.current = page;
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// Whether the reader font has gray levels; a gray frame of a 1-bit font would be wasted.
    pub fn font_is_antialiased(&self) -> bool {
        self.family.regular.is_two_bit()
    }

    /// Whether the page drawn last has pictures.
    pub fn page_has_pictures(&self) -> bool {
        self.pictures.is_some()
    }

    /// Draws one picture of the current page for a grayscale frame, as `ReaderState` of the C++
    /// firmware does: a grayscale plane starts black (no bits set) and gets the page drawn in
    /// that plane's mode, the mode of `canvas` ([`Plane::render_mode`]).
    pub fn draw_plane(&mut self, canvas: &mut Canvas, plane: Plane) -> Result<(), AppError> {
        debug_assert_eq!(canvas.mode(), plane.render_mode());
        match plane {
            Plane::Bw => self.draw(canvas),
            Plane::BwWithoutImages => {
                // The pictures are not decoded only to be covered.
                self.draw_on(canvas, Color::White, false)?;
                if let Some((x, y, width, height)) = self.pictures {
                    canvas.fill_rect(x, y, width, height, Color::White);
                }
                Ok(())
            }
            Plane::GrayLsb | Plane::GrayMsb => self.draw_on(canvas, Color::Black, true),
        }
    }

    /// An error once a read of the font's file failed (a family from the card read in place,
    /// the card removed): pages measured or drawn since may lack glyphs.
    /// Whether a pattern file that the pages of the book were laid out with (or without) changed
    /// on the card since: then the book is to be opened again, which lays it out again.
    pub fn patterns_changed(&self) -> bool {
        self.config.hyphenation
            && self.files.hyphen().is_some_and(|recorded| {
                !self.patterns.0.with(|patterns| patterns.still_holds(recorded)).unwrap_or(true)
            })
    }

    fn check_font(&self) -> Result<(), AppError> {
        if self.family.read_failed() { Err(AppError::FontLost) } else { Ok(()) }
    }

    /// The reader font in the canvas, as the layout keeps its identifier.
    fn font_id(&self) -> FontId {
        FontId::new(self.config.font_id)
    }

    pub fn draw(&mut self, canvas: &mut Canvas) -> Result<(), AppError> {
        self.draw_on(canvas, Color::White, true)
    }

    /// Draws the current page and the status bar on a cleared screen.
    fn draw_on(&mut self, canvas: &mut Canvas, background: Color, with_pictures: bool) -> Result<(), AppError> {
        // One allocation for the page, freed with it: the page is not kept between frames.
        let mut buf = PageBuf::default();
        self.load(self.current, &mut buf)?;
        canvas.clear_screen(background);
        self.pictures = None;
        self.draw_elements(canvas, buf.view(), MARGIN_TOP, with_pictures);
        // The matches of a search on the page of the match shown: a bar under their letters.
        for &(x, baseline, width) in self.highlight_bars(buf.view()) {
            canvas.fill_rect(x, baseline + UNDERLINE_GAP, width, MATCH_BAR, Color::Black);
        }

        let status_y = canvas.screen_height() - MARGIN_BOTTOM + 4;
        let status =
            Status { page: self.current + 1, pages: self.store.len(), growing: !self.complete, battery: self.battery };
        self.status.draw(canvas, &PAGE_THEME, self.margin_side, status_y, status);
        self.check_font()
    }

    /// Draws the lines and pictures of a page whose top is at `origin` on the screen; the box of
    /// its pictures is kept for the page shown.
    fn draw_elements(&mut self, canvas: &mut Canvas, view: PageView, origin: i32, with_pictures: bool) {
        // The words are drawn with the shaper the layout measured them with, each at its size,
        // on the baseline of the largest ascender of the line, raised or lowered from it.
        let shaper = self.config.typesetting.shaper();
        let fonts = SizedFonts::new(&self.family, FontId::new(self.config.font_id), self.sizes, self.base);
        let ascender = |step: i8| i32::from(fonts.font(step).1.regular.ascender());
        // The words of links get a thin line under them, dotted for a link out of the book; the
        // layout does not change.
        for link in self.link_boxes(view, origin, &fonts, &fonts.measure(shaper), false) {
            let y = link.baseline + UNDERLINE_GAP;
            match link.run.target {
                Target::External(_) => {
                    for dot in (0..link.width).step_by(4) {
                        canvas.fill_rect(link.x + dot, y, 2.min(link.width - dot), 1, Color::Black);
                    }
                }
                Target::Internal(_) | Target::Start(_) => canvas.fill_rect(link.x, y, link.width, 1, Color::Black),
            }
        }
        // The cells of a table get a thin frame each; the rules of cells next to each other
        // fall on the same pixels, and a box that goes on one above it has no top rule, nor the
        // box above a bottom rule.
        for cell in view.cells() {
            let (x, y) = (self.margin_side + i32::from(cell.x), origin + i32::from(cell.y));
            let (width, height) = (i32::from(cell.width), i32::from(cell.height));
            if width == 0 || height == 0 {
                continue;
            }
            if !cell.open_top {
                canvas.fill_rect(x, y, width, 1, Color::Black);
            }
            if !cell.open_bottom {
                canvas.fill_rect(x, y + height - 1, width, 1, Color::Black);
            }
            canvas.fill_rect(x, y, 1, height, Color::Black);
            canvas.fill_rect(x + width - 1, y, 1, height, Color::Black);
        }
        for element in view.elements() {
            match element {
                Element::Line { words, x, y } => {
                    let baseline = words.clone().map(|word| ascender(word.size)).max().unwrap_or(0);
                    for word in words {
                        let word_x = self.margin_side + i32::from(x) + i32::from(word.x);
                        let dir = if word.rtl { Dir::Rtl } else { Dir::Ltr };
                        let run = Run::new(word.text, dir);
                        let (font, _) = fonts.font(word.size);
                        let raise = LineWord::raise(word.baseline, ascender(word.size));
                        let top = origin + i32::from(y) + baseline - ascender(word.size) - raise;
                        canvas.draw_run(font, word_x, top, run, true, word.style, &shaper);
                    }
                }
                Element::Image { path, x, y, width, height } => {
                    let (x, y) = (self.margin_side + i32::from(x), origin + i32::from(y));
                    let (width, height) = (i32::from(width), i32::from(height));
                    // The bounding box of all pictures, as `Page::getImageBoundingBox` gives it.
                    self.pictures = Some(match self.pictures {
                        None => (x, y, width, height),
                        Some((left, top, w, h)) => {
                            let (right, bottom) = ((left + w).max(x + width), (top + h).max(y + height));
                            let (left, top) = (left.min(x), top.min(y));
                            (left, top, right - left, bottom - top)
                        }
                    });
                    if !with_pictures {
                        continue;
                    }
                    let bitmap = self
                        .files
                        .storage()
                        .open(Path::new(path))
                        .ok()
                        .and_then(|file| BmpReader::new(BufReader::new(file), true).ok());
                    match bitmap {
                        Some(mut bitmap) => canvas.draw_bitmap(&mut bitmap, x, y, width, height),
                        None => {
                            // The picture's file is gone (a cleaned card): a placeholder keeps its place.
                            let text = Text::ImagePlaceholder.get(self.language);
                            let text_width = canvas.text_width(self.font_id(), text, Style::Regular);
                            let text_x = (x + (width - text_width) / 2).max(x);
                            canvas.draw_text(self.font_id(), text_x, y + height / 2, text, true, Style::Regular);
                        }
                    }
                }
            }
        }
    }
}

/// The fonts of the sizes of the reader font: the identifiers in the canvas and the families.
struct SizedFonts<'a> {
    /// From the smallest; the body text's family past the sizes.
    families: [&'a FontFamily<'static>; MAX_SIZES],
    ids: &'static [FontId],
    /// The body text among the sizes; `None` for a font of one size.
    base: Option<usize>,
    body: (FontId, &'a FontFamily<'static>),
}

impl<'a> SizedFonts<'a> {
    /// The sizes `ids` of the font whose body text is `id` in `family`: the built-in families
    /// of those identifiers, `family` for the others.
    fn new(family: &'a FontFamily<'static>, id: FontId, ids: &'static [FontId], base: Option<usize>) -> Self {
        let mut families = [family; MAX_SIZES];
        let ids = if base.is_some() { &ids[..ids.len().min(MAX_SIZES)] } else { &[] };
        for (slot, size) in families.iter_mut().zip(ids) {
            if let Some((_, builtin)) = paperust_builtin_fonts::families().iter().find(|(other, _)| other == size) {
                *slot = builtin;
            }
        }
        Self { families, ids, base, body: (id, family) }
    }

    /// The identifier and the family of the size `step` (the body text's for a step the font
    /// does not have).
    fn font(&self, step: i8) -> (FontId, &'a FontFamily<'static>) {
        let index = self.base.and_then(|base| usize::try_from(base as isize + isize::from(step)).ok());
        match index.filter(|index| *index < self.ids.len()) {
            Some(index) => (self.ids[index], self.families[index]),
            None => self.body,
        }
    }

    /// The measure of the layout: the sizes, or the body text's family alone.
    fn measure(&self, shaper: paperust_fonts::TextShaper) -> FontMeasure<'a> {
        self.base
            .and_then(|base| FontMeasure::with_sizes(&self.families[..self.ids.len()], base, shaper))
            .unwrap_or_else(|| FontMeasure::with_shaper(self.body.1, shaper))
    }
}

/// Stores a page, or skips it when an earlier session stored it.
fn keep_page(store: &mut PageStore, skip_pages: &mut usize, page: &Page) -> std::io::Result<()> {
    if *skip_pages > 0 {
        *skip_pages -= 1;
        return Ok(());
    }
    store.append(page)
}

/// A failure of the page cache.
fn cache_error(error: std::io::Error) -> AppError {
    AppError::Io(WorkFile::Cache, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matches of `query` in lines of words, each word with its line and whether a gap comes
    /// before it on that line: the first and last words of each match.
    fn matches(query: &str, words: &[(usize, &str)]) -> Vec<(u32, u32)> {
        let query = Query::new(query.as_bytes()).unwrap();
        let mut matcher = Matcher::<u64>::new(&query);
        let (mut feed, mut found) = (WordFeed::default(), Vec::new());
        let mut x = 0;
        for (index, (line, text)) in words.iter().enumerate() {
            x += 20;
            let word = SeenWord { index: index as u32, line: *line, x, right: x + 10, text: text.as_bytes() };
            feed.word(&mut matcher, &word, &mut found);
        }
        feed.end(&mut matcher, &mut found);
        found.iter().map(|found| (word_and_offset(found.first).0, word_and_offset(found.last).0)).collect()
    }

    #[test]
    fn a_hyphen_at_the_end_of_a_line_is_taken_either_way_but_not_alone() {
        // "exam-" ends a line, "ple" starts the next.
        assert_eq!(matches("example", &[(0, "an"), (0, "exam-"), (1, "ple")]), [(1, 2)]);
        assert_eq!(matches("exam-ple", &[(0, "an"), (0, "exam-"), (1, "ple")]), [(1, 2)]);
        // A hyphen query does not underline every hyphen the layout put at a line end.
        assert!(matches("-", &[(0, "exam-"), (1, "ple"), (1, "end-")]).is_empty());
        // Within a line a hyphen is one, and not a way to join two words.
        assert_eq!(matches("-", &[(0, "pre-"), (0, "and"), (0, "post")]), [(0, 0)]);
        assert!(matches("preand", &[(0, "pre-"), (0, "and")]).is_empty());
        assert_eq!(matches("pre- and", &[(0, "pre-"), (0, "and")]), [(0, 1)]);
    }
}
