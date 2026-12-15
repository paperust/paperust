//! Reader: lays out a book in small steps, keeps the pages on the card and shows one page.
//!
//! Pages are laid out a few ahead of the reader and, while the device is idle, on to the end of
//! the book. They stay in the book's working folder, so the next time the book opens at once on
//! the page where the reader left it. A partly laid out book is continued by parsing it again
//! from the start and dropping the pages that are already stored.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use paperust_builtin_fonts as builtin;

use paperust_fonts::{FontFamily, Style};
use paperust_formats::BookSource;
use paperust_gfx::{Orientation, RenderMode, Renderer};
use paperust_image::BmpReader;
use paperust_layout::{ContentParser, FontMeasure, PageElement, RenderConfig, Section, WidthMode};
use paperust_platform::Color;

use crate::Plane;
use crate::fonts::ReaderFont;
use crate::library::{BookFiles, Bookmark, MAX_BOOKMARK_LABEL_BYTES, MAX_BOOKMARKS, Position, bookmark_label};
use crate::page_store::PageStore;
use crate::settings::Settings;
use crate::strings::{Language, Text};

/// Margins of the reading area in portrait orientation, as in the C++ firmware: the panel's
/// viewable inset plus padding, and room for the status bar at the bottom.
const MARGIN_TOP: i32 = 9;
const MARGIN_BOTTOM: i32 = 3 + 23;
/// Layout steps a chapter jump may take while it looks for the next chapter in a book that is
/// not laid out to its end yet. The search blocks the device, so it is short.
const CHAPTER_SEARCH_STEPS: u32 = 12;
/// Pages laid out per step when the reader needs them, and how close to the end of the laid-out
/// pages the reader may come before more are laid out at once.
const BATCH_PAGES: u32 = 5;
/// Pages laid out per idle step. Small, so that the device reacts to a button quickly.
const IDLE_BATCH_PAGES: u32 = 2;
const LOOKAHEAD_PAGES: usize = 3;
/// Pages on either side of the guessed page where a bookmark made in another layout looks for
/// its first words, and how many of them must match.
const BOOKMARK_SEARCH_PAGES: usize = 2;
const BOOKMARK_MATCH_WORDS: usize = 3;
/// Start of the label of a page without words; such a label is not searched for.
const PAGE_LABEL_PREFIX: &str = "[Page ";

/// Whether a word of a page is a word of a label. Either can be a piece of a hyphenated word,
/// ending in a hyphen, and the last word of a label can be cut at its length limit.
fn same_word(page_word: &str, label_word: &str, last: bool) -> bool {
    let (page_stem, label_stem) = (page_word.trim_end_matches('-'), label_word.trim_end_matches('-'));
    if page_stem.is_empty() || label_stem.is_empty() {
        return false;
    }
    page_stem == label_stem
        || ((last || label_word.ends_with('-')) && page_stem.starts_with(label_stem))
        || (page_word.ends_with('-') && label_stem.starts_with(page_stem))
}

pub struct Reader {
    source: BookSource,
    config: RenderConfig,
    /// The family of `config.font_id`.
    family: FontFamily<'static>,
    /// Battery charge for the status bar: `None` without a gauge, `Some(None)` while unknown.
    pub(crate) battery: Option<Option<u16>>,
    /// Left and right margin of the page, from the settings.
    margin_side: i32,
    /// Language of the texts the reader draws or reports.
    language: Language,
    files: BookFiles,
    store: PageStore,
    /// `None` once the whole book is laid out, or before the parser is needed.
    parser: Option<Box<dyn ContentParser>>,
    /// The whole book is in the store.
    complete: bool,
    /// Pages the parser must produce again before it reaches new ones, after a book that was
    /// partly laid out is opened again.
    skip_pages: usize,
    current: usize,
    /// The chapters found so far, in the order of the book.
    sections: Vec<Section>,
    /// The bookmarks of the book, in the order of the book.
    bookmarks: Vec<Bookmark>,
    /// The area of the pictures on the page drawn last, on the screen: x, y, width, height.
    pictures: Option<(i32, i32, i32, i32)>,
    /// The work left before the book is open: `None` once it is.
    opening: Option<Opening>,
}

/// What opening a book still has to do: find its place, which can mean laying out much of it.
#[derive(Debug, Clone, Copy)]
struct Opening {
    target: Option<Target>,
    /// The place found replaces the percent of a book moved from the C++ firmware.
    save: bool,
    /// Laying out failed on the way to a percent: the book opens on its first page.
    failed: bool,
}

#[derive(Debug, Clone, Copy)]
enum Target {
    /// The same place in a chapter after the pages were made again; the page number is the
    /// best guess left if the book has fewer chapters now.
    Chapter { chapter: usize, permille: u32, page: usize },
    /// A percent of the whole book.
    Percent(usize),
}

impl Reader {
    /// Starts opening a book on the page where it was left; [`Reader::open_step`] does the
    /// rest, a part at a time, so that the screen can show how far it got. `data_root` is the
    /// folder for the reader's working files on the card.
    pub fn begin(
        source: &BookSource,
        data_root: &Path,
        renderer: &Renderer,
        settings: &Settings,
        font: &ReaderFont,
    ) -> Result<Self, String> {
        // The page is laid out for the reading orientation, whatever the screen shows now.
        let (panel_width, panel_height) =
            (i32::from(renderer.framebuffer().width()), i32::from(renderer.framebuffer().height()));
        let (screen_width, screen_height) = match settings.orientation() {
            Orientation::Portrait | Orientation::PortraitInverted => (panel_height, panel_width),
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => (panel_width, panel_height),
        };
        let config = RenderConfig {
            font_id: font.id,
            line_compression: settings.line_compression(),
            indent_level: settings.indent_level(),
            spacing_level: 1,
            paragraph_alignment: settings.alignment(),
            hyphenation: settings.hyphenation(),
            plain_text_hyphenation: settings.hyphenation(),
            show_images: true,
            viewport_width: (screen_width - 2 * settings.side_margin()) as u16,
            viewport_height: (screen_height - MARGIN_TOP - MARGIN_BOTTOM) as u16,
        };
        let files = BookFiles::new(data_root, source, &config, &font.key);
        let cache_error = |error: std::io::Error| format!("cache: {error}");

        // Pages laid out before are used if they belong to this file and these settings.
        let cached = files
            .cache_state()
            .and_then(|complete| Some((PageStore::open(&files.pages_path(), files.pages_key()).ok()?, complete)));
        let (store, complete, sections) = match cached {
            Some((store, complete)) if !store.is_empty() => (store, complete, files.sections()),
            _ => {
                // Pictures converted for another file or other settings must not be reused.
                let _ = std::fs::remove_dir_all(files.dir().join("images"));
                let store = PageStore::create(&files.pages_path(), files.pages_key()).map_err(cache_error)?;
                files.write_cache_state(false).map_err(cache_error)?;
                (store, false, Vec::new())
            }
        };
        let skip_pages = store.len();
        let rebuilt = store.is_empty();
        let saved = files.position().unwrap_or(Position { page: 0, chapter: None });
        let mut reader = Self {
            source: source.clone(),
            config,
            family: font.family.clone(),
            battery: None,
            margin_side: settings.side_margin(),
            language: settings.language(),
            files,
            store,
            parser: None,
            complete,
            skip_pages,
            current: saved.page,
            sections,
            bookmarks: Vec::new(),
            pictures: None,
            opening: None,
        };
        reader.bookmarks = reader.files.bookmarks();
        let mut opening = Opening { target: None, save: false, failed: false };
        if rebuilt && let Some((chapter, permille)) = saved.chapter {
            // The pages are made again, for a changed book or changed settings. Page numbers
            // move with the layout; the chapter and the distance into it do not. Lay out to
            // the end of that chapter and find the same place.
            reader.current = 0;
            opening.target = Some(Target::Chapter { chapter, permille, page: saved.page });
        } else if reader.files.position().is_none()
            && let Some(percent) = reader.files.start_percent()
        {
            // A book moved from the C++ firmware: only how far it was read is known. The percent
            // is used once: from then on the book opens on the page found.
            opening = Opening { target: Some(Target::Percent(percent)), save: true, failed: false };
        }
        reader.opening = Some(opening);
        Ok(reader)
    }

    /// Whether opening the book has long work left: laying out to the place it was left.
    pub fn is_opening(&self) -> bool {
        match self.opening.and_then(|opening| opening.target) {
            // A book laid out to its end already finds a percent at once.
            Some(Target::Percent(_)) => !self.complete,
            target => target.is_some(),
        }
    }

    /// Does a part of the work of opening the book. Returns whether more is left.
    pub fn open_step(&mut self) -> Result<bool, String> {
        let Some(mut opening) = self.opening else { return Ok(false) };
        match opening.target {
            Some(Target::Chapter { chapter, permille, page }) => {
                if !self.complete && self.sections.len() <= chapter.saturating_add(1) {
                    self.extend_step(BATCH_PAGES)?;
                    return Ok(true);
                }
                self.current = self.find_in_chapter(chapter, permille)?.unwrap_or(page);
            }
            Some(Target::Percent(percent)) => match self.extend_step(BATCH_PAGES) {
                Ok(true) => return Ok(true),
                Ok(false) => self.current = self.page_at_percent(percent),
                // A book that cannot be laid out to its end still opens, on its first page, if
                // any of it could be.
                Err(error) if self.store.is_empty() => {
                    self.opening = None;
                    return Err(error);
                }
                Err(_) => {
                    self.current = 0;
                    opening.failed = true;
                }
            },
            None => {}
        }
        self.opening = None;
        if let Err(error) = self.extend_to_lookahead()
            && !opening.failed
        {
            return Err(error);
        }
        if self.store.is_empty() {
            return Err(Text::EmptyBook.get(self.language).to_string());
        }
        self.current = self.current.min(self.store.len() - 1);
        if opening.save {
            self.save_position();
        }
        Ok(false)
    }

    /// How much of the book is laid out, as parts of a whole, for a progress bar.
    pub fn layout_progress(&self) -> (u64, u64) {
        match &self.parser {
            _ if self.complete => (1, 1),
            Some(parser) => parser.progress(),
            None => (0, 1),
        }
    }

    /// Lays out one batch of pages towards the end of the book. Returns whether more is left.
    pub fn lay_out_step(&mut self) -> Result<bool, String> {
        self.extend_step(BATCH_PAGES)
    }

    /// The page at `permille` thousandths into a chapter, laying out the book to the end of the
    /// chapter first; `None` if the book has no such chapter.
    fn find_in_chapter(&mut self, chapter: usize, permille: u32) -> Result<Option<usize>, String> {
        while !self.complete && self.sections.len() <= chapter.saturating_add(1) {
            self.extend_step(BATCH_PAGES)?;
        }
        let permille = permille.min(1000) as usize;
        Ok(self
            .section_range(chapter)
            .map(|(start, end)| start + ((end - start).saturating_mul(permille) + 500) / 1000))
    }

    /// First page of a chapter and the page after its last one, once that is known: the start
    /// of the next chapter, or the end of a book that is laid out completely.
    fn section_range(&self, index: usize) -> Option<(usize, usize)> {
        let start = self.sections.get(index)?.page as usize;
        let end = match self.sections.get(index + 1) {
            Some(next) => next.page as usize,
            None if self.complete => self.store.len(),
            None => return None,
        };
        (end > start).then_some((start, end))
    }

    pub fn source(&self) -> &BookSource {
        &self.source
    }

    /// Lays out one batch of up to `batch_pages` pages. Returns whether there is more to lay out.
    fn extend_step(&mut self, batch_pages: u32) -> Result<bool, String> {
        if self.complete {
            return Ok(false);
        }
        if self.parser.is_none() {
            let parser = paperust_formats::open(&self.source, self.config.clone(), self.files.dir())
                .map_err(|error| format!("cannot open: {error}"))?;
            self.parser = Some(parser);
        }
        let Some(parser) = self.parser.as_mut() else { return Ok(false) };
        let measure = FontMeasure::new(&self.family, WidthMode::BoundingBox);

        let before = (self.store.len(), self.skip_pages);
        let mut failure = None;
        let (store, skip_pages) = (&mut self.store, &mut self.skip_pages);
        let parsed = parser.parse_pages(
            &measure,
            &mut |page| {
                if *skip_pages > 0 {
                    // Already stored by an earlier session.
                    *skip_pages -= 1;
                } else if failure.is_none()
                    && let Err(error) = store.append(&page)
                {
                    failure = Some(error);
                }
            },
            batch_pages,
            &mut || false,
        );
        if let Some(error) = failure {
            return Err(format!("cache: {error}"));
        }
        // The pages must be on the card before anything refers to them: the device can go to
        // sleep at any moment, and a file that is only open loses what was appended.
        if self.store.len() != before.0 {
            self.store.sync().map_err(|error| format!("cache: {error}"))?;
        }
        if !parsed {
            return Err(Text::CannotReadBook.get(self.language).to_string());
        }
        // Chapters found so far; the parser counts pages from the start of the book. It reports
        // them from the first one on, with titles that can still be growing.
        let found = parser.sections();
        if found.len() >= self.sections.len() && found != self.sections.as_slice() {
            self.sections = found.to_vec();
            self.files.write_sections(&self.sections).map_err(|error| format!("cache: {error}"))?;
        }
        if !parser.has_more_content() {
            self.complete = true;
            self.parser = None;
            self.skip_pages = 0;
            self.files.write_cache_state(true).map_err(|error| format!("cache: {error}"))?;
            return Ok(false);
        }
        if before == (self.store.len(), self.skip_pages) {
            return Err("pagination made no progress".to_string());
        }
        Ok(true)
    }

    /// Lays out pages until the current page has pages ahead of it, or the book ends.
    fn extend_to_lookahead(&mut self) -> Result<(), String> {
        while !self.complete && self.store.len() <= self.current + LOOKAHEAD_PAGES {
            self.extend_step(BATCH_PAGES)?;
        }
        Ok(())
    }

    /// Uses idle time to lay out more of the book. Returns whether there is more to do.
    pub fn idle(&mut self) -> Result<bool, String> {
        self.extend_step(IDLE_BATCH_PAGES)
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
    pub fn turn(&mut self, forward: bool) -> Result<bool, String> {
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
    pub fn jump_chapter(&mut self, forward: bool) -> Result<bool, String> {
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
    pub fn lay_out_all(&mut self) -> Result<(), String> {
        while self.extend_step(BATCH_PAGES)? {}
        Ok(())
    }

    /// Lays out the whole book and goes to a percent of its pages.
    pub fn go_to_percent(&mut self, percent: usize) -> Result<(), String> {
        self.lay_out_all()?;
        self.current = self.page_at_percent(percent);
        self.extend_to_lookahead()
    }

    /// Goes to a page that is laid out. Returns `Ok(false)` for a page that is not.
    pub fn go_to(&mut self, page: usize) -> Result<bool, String> {
        if page >= self.store.len() {
            return Ok(false);
        }
        self.current = page;
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// The current page, with its place in the chapter when the length of the chapter is known.
    fn position(&self) -> Position {
        let chapter = self.current_section().and_then(|index| {
            let (start, end) = self.section_range(index)?;
            let length = end - start;
            // Rounded, so that the same layout gives back exactly this page.
            Some((index, (((self.current - start) * 1000 + length / 2) / length) as u32))
        });
        Position { page: self.current, chapter }
    }

    /// Remembers the current page on the card.
    pub fn save_position(&self) {
        // A failed write only loses the place; reading goes on.
        let _ = self.files.write_position(&self.position());
    }

    /// The bookmarks, in the order of the book.
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    /// The bookmark on the current page, if there is one.
    pub fn bookmark_here(&self) -> Option<usize> {
        self.bookmarks.iter().position(|bookmark| bookmark.exact && bookmark.page == self.current)
    }

    /// Whether another bookmark can be added.
    pub fn bookmarks_full(&self) -> bool {
        self.bookmarks.len() >= MAX_BOOKMARKS
    }

    /// Removes the bookmark of the current page, or adds one. Returns `Ok(false)` when the
    /// bookmarks are full.
    pub fn toggle_bookmark(&mut self) -> Result<bool, String> {
        let mut bookmarks = self.bookmarks.clone();
        if let Some(index) = self.bookmark_here() {
            bookmarks.remove(index);
        } else {
            if self.bookmarks_full() {
                return Ok(false);
            }
            // The place in the chapter needs the length of the chapter: lay it out to its end.
            if let Some(index) = self.current_section() {
                while !self.complete && self.sections.len() <= index + 1 {
                    self.extend_step(BATCH_PAGES)?;
                }
            }
            let Position { page, chapter } = self.position();
            let label = self.page_label()?;
            let bookmark = Bookmark { page, exact: true, chapter, label };
            let at = bookmarks.partition_point(|other| other.order() <= bookmark.order());
            bookmarks.insert(at, bookmark);
        }
        self.files.write_bookmarks(&bookmarks).map_err(|error| format!("bookmarks: {error}"))?;
        self.bookmarks = bookmarks;
        Ok(true)
    }

    /// The first words of a page that fit in `limit` bytes with a space between them; at least
    /// one word, which can be longer.
    fn page_words(&mut self, page: usize, limit: usize) -> Result<Vec<String>, String> {
        let page = self.store.load(page).map_err(|error| format!("cache: {error}"))?;
        let mut words: Vec<String> = Vec::new();
        let mut length = 0;
        for word in page.lines().flat_map(|(line, ..)| line.words.iter()) {
            let word = String::from_utf8_lossy(&word.text).into_owned();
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
    fn page_label(&mut self) -> Result<String, String> {
        let mut label = self.page_words(self.current, MAX_BOOKMARK_LABEL_BYTES)?.join(" ");
        if label.is_empty() {
            label = format!("{PAGE_LABEL_PREFIX}{}]", self.current + 1);
        }
        Ok(bookmark_label(&label))
    }

    /// The page near `guess` that holds the start of a label: the place in the chapter is only
    /// as exact as a page, and a word at the very start of a page can move to its neighbour.
    /// The guess stays when no page near it has the words.
    fn find_words_near(&mut self, guess: usize, label: &str) -> Result<usize, String> {
        if label.starts_with(PAGE_LABEL_PREFIX) {
            return Ok(guess);
        }
        let all: Vec<&str> = label.split(' ').filter(|word| !word.is_empty()).collect();
        // The first word can be the tail of a word hyphenated on the page before; in another
        // layout it is whole, so the words after it are tried too.
        let attempts: Vec<&[&str]> = [all.get(..), all.get(1..)]
            .into_iter()
            .flatten()
            .filter(|words| !words.is_empty())
            .map(|words| &words[..words.len().min(BOOKMARK_MATCH_WORDS)])
            .collect();
        let cut = label.len() >= MAX_BOOKMARK_LABEL_BYTES;
        let mut candidates: Vec<usize> = (guess.saturating_sub(BOOKMARK_SEARCH_PAGES)..=guess + BOOKMARK_SEARCH_PAGES)
            .filter(|page| *page < self.store.len())
            .collect();
        candidates.sort_by_key(|page| page.abs_diff(guess));
        for wanted in attempts {
            // A label cut at its limit can end in a part of a word; any label's last word can be
            // the last on the page, hyphenated.
            let last = wanted.len() - 1;
            let is_last = |index: usize| index == last && (cut || index + 1 == all.len());
            for page in &candidates {
                let words = self.page_words(*page, usize::MAX)?;
                // The words in a row, as far as the page goes.
                let holds = (0..words.len()).any(|start| {
                    words[start..]
                        .iter()
                        .zip(wanted)
                        .enumerate()
                        .all(|(index, (word, wanted))| same_word(word, wanted, is_last(index)))
                });
                if holds {
                    return Ok(*page);
                }
            }
        }
        Ok(guess)
    }

    /// All words of the current page.
    #[cfg(test)]
    pub fn page_text(&mut self) -> String {
        let page = self.store.load(self.current).expect("the page is stored");
        let words: Vec<String> = page
            .lines()
            .flat_map(|(line, ..)| line.words.iter().map(|word| String::from_utf8_lossy(&word.text).into_owned()))
            .collect();
        words.join(" ")
    }

    /// Goes to a bookmark. A bookmark made in another layout is found by its chapter and the
    /// distance into it, and then remembers the page of this layout.
    pub fn go_to_bookmark(&mut self, index: usize) -> Result<bool, String> {
        let Some(bookmark) = self.bookmarks.get(index).cloned() else { return Ok(false) };
        let found = match (bookmark.exact, bookmark.chapter) {
            (false, Some((chapter, permille))) => self.find_in_chapter(chapter, permille)?,
            _ => None,
        };
        let target = found.unwrap_or(bookmark.page);
        while !self.complete && self.store.len() <= target.saturating_add(BOOKMARK_SEARCH_PAGES) {
            self.extend_step(BATCH_PAGES)?;
        }
        if self.store.is_empty() {
            return Ok(false);
        }
        let mut target = target.min(self.store.len() - 1);
        if !bookmark.exact {
            target = self.find_words_near(target, &bookmark.label)?;
        }
        self.current = target;
        self.extend_to_lookahead()?;
        // The place is found now, in this layout, also for a bookmark without a chapter.
        if !bookmark.exact
            && let Some(stored) = self.bookmarks.get_mut(index)
        {
            stored.page = self.current;
            stored.exact = true;
            // A failed write only means the search is made again next time.
            let _ = self.files.write_bookmarks(&self.bookmarks);
        }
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
    /// that plane's mode.
    pub fn draw_plane(&mut self, renderer: &mut Renderer, plane: Plane) -> Result<(), String> {
        match plane {
            Plane::Bw => self.draw(renderer),
            Plane::BwWithoutImages => {
                // The pictures are not decoded only to be covered.
                self.draw_on(renderer, Color::White, false)?;
                if let Some((x, y, width, height)) = self.pictures {
                    renderer.fill_rect(x, y, width, height, Color::White);
                }
                Ok(())
            }
            Plane::GrayLsb | Plane::GrayMsb => {
                let mode = if plane == Plane::GrayLsb { RenderMode::GrayscaleLsb } else { RenderMode::GrayscaleMsb };
                renderer.set_render_mode(mode);
                let drawn = self.draw_on(renderer, Color::Black, true);
                renderer.set_render_mode(RenderMode::Bw);
                drawn
            }
        }
    }

    pub fn draw(&mut self, renderer: &mut Renderer) -> Result<(), String> {
        self.draw_on(renderer, Color::White, true)
    }

    /// Draws the current page and the status bar on a cleared screen.
    fn draw_on(&mut self, renderer: &mut Renderer, background: Color, with_pictures: bool) -> Result<(), String> {
        let page = self.store.load(self.current).map_err(|error| format!("cache: {error}"))?;
        renderer.clear_screen(background);
        self.pictures = None;
        for element in &page.elements {
            match element {
                PageElement::Line { line, x, y } => {
                    for word in &line.words {
                        let word_x = self.margin_side + i32::from(*x) + i32::from(word.x);
                        renderer.draw_text(
                            self.config.font_id,
                            word_x,
                            MARGIN_TOP + i32::from(*y),
                            &word.text,
                            true,
                            word.style,
                        );
                    }
                }
                PageElement::Image { path, x, y, width, height } => {
                    let (x, y) = (self.margin_side + i32::from(*x), MARGIN_TOP + i32::from(*y));
                    let (width, height) = (i32::from(*width), i32::from(*height));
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
                    let bitmap = File::open(path).ok().and_then(|file| BmpReader::new(BufReader::new(file), true).ok());
                    match bitmap {
                        Some(mut bitmap) => renderer.draw_bitmap(&mut bitmap, x, y, width, height),
                        None => {
                            // The picture's file is gone (a cleaned card): a placeholder keeps its place.
                            let text = Text::ImagePlaceholder.get(self.language);
                            let text_width = renderer.text_width(self.config.font_id, text, Style::Regular);
                            let text_x = (x + (width - text_width) / 2).max(x);
                            renderer.draw_text(self.config.font_id, text_x, y + height / 2, text, true, Style::Regular);
                        }
                    }
                }
            }
        }

        // Status bar: page number and battery charge on the left, file name on the right when
        // it fits. A plus marks a page count that is still growing; the charge reads `--%`
        // while the gauge has none, as in the C++ status bar.
        let status_y = renderer.screen_height() - MARGIN_BOTTOM + 4;
        let more = if self.complete { "" } else { "+" };
        let mut position = format!("{} / {}{more}", self.current + 1, self.store.len());
        match self.battery {
            Some(Some(percentage)) => position.push_str(&format!("    {percentage}%")),
            Some(None) => position.push_str("    --%"),
            None => {}
        }
        renderer.draw_text(builtin::SMALL, self.margin_side, status_y, &position, true, Style::Regular);
        let name = self.source.name();
        let name_width = renderer.text_width(builtin::SMALL, &name, Style::Regular);
        let name_x = renderer.screen_width() - self.margin_side - name_width;
        if name_x > self.margin_side + renderer.text_width(builtin::SMALL, &position, Style::Regular) + 16 {
            renderer.draw_text(builtin::SMALL, name_x, status_y, &name, true, Style::Regular);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::same_word;

    #[test]
    fn words_match_across_hyphenation_and_the_label_limit() {
        assert!(same_word("слово,", "слово,", false));
        assert!(!same_word("слово", "слова", false));
        // A label cut at its limit.
        assert!(same_word("Петербурга", "Петер", true));
        assert!(!same_word("Петербурга", "Петер", false));
        // Hyphenated on one side or the other.
        assert!(same_word("inter-", "interesting", false));
        assert!(same_word("interesting", "inter-", false));
        assert!(!same_word("-", "-", true));
    }
}
