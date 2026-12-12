//! Reader: lays out a book in small steps, keeps the pages on the card and shows one page.
//!
//! Pages are laid out a few ahead of the reader and, while the device is idle, on to the end of
//! the book. They stay in the book's working folder, so the next time the book opens at once on
//! the page where the reader left it. A partly laid out book is continued by parsing it again
//! from the start and dropping the pages that are already stored.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use paperust_fonts::{FontFamily, Style, builtin};
use paperust_formats::BookSource;
use paperust_gfx::Renderer;
use paperust_image::BmpReader;
use paperust_layout::{ContentParser, FontMeasure, PageElement, PageStore, RenderConfig, Section, WidthMode};
use paperust_platform::Color;

use crate::library::{BookFiles, Position};
use crate::settings::Settings;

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

fn font_family(font_id: i32) -> Option<&'static FontFamily<'static>> {
    builtin::families().iter().find(|(id, _)| *id == font_id).map(|(_, family)| family)
}

pub struct Reader {
    source: BookSource,
    config: RenderConfig,
    /// Left and right margin of the page, from the settings.
    margin_side: i32,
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
}

impl Reader {
    /// Opens a book on the page where it was left. `data_root` is the folder for the reader's
    /// working files on the card.
    pub fn open(
        source: &BookSource,
        data_root: &Path,
        renderer: &Renderer,
        settings: &Settings,
    ) -> Result<Self, String> {
        let config = RenderConfig {
            font_id: settings.font_id(),
            line_compression: settings.line_compression(),
            indent_level: settings.indent_level(),
            spacing_level: 1,
            paragraph_alignment: settings.alignment(),
            hyphenation: settings.hyphenation(),
            plain_text_hyphenation: settings.hyphenation(),
            show_images: true,
            viewport_width: (renderer.screen_width() - 2 * settings.side_margin()) as u16,
            viewport_height: (renderer.screen_height() - MARGIN_TOP - MARGIN_BOTTOM) as u16,
        };
        let files = BookFiles::new(data_root, source, &config);
        let cache_error = |error: std::io::Error| format!("cache: {error}");

        // Pages laid out before are used if they belong to this file and these settings.
        let cached =
            files.cache_state().and_then(|complete| Some((PageStore::open(&files.pages_path()).ok()?, complete)));
        let (store, complete, sections) = match cached {
            Some((store, complete)) if !store.is_empty() => (store, complete, files.sections()),
            _ => {
                // Pictures converted for another file or other settings must not be reused.
                let _ = std::fs::remove_dir_all(files.dir().join("images"));
                let store = PageStore::create(&files.pages_path()).map_err(cache_error)?;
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
            margin_side: settings.side_margin(),
            files,
            store,
            parser: None,
            complete,
            skip_pages,
            current: saved.page,
            sections,
        };
        if rebuilt && let Some((chapter, permille)) = saved.chapter {
            // The pages are made again, for a changed book or changed settings. Page numbers
            // move with the layout; the chapter and the distance into it do not. Lay out to
            // the end of that chapter and find the same place.
            reader.current = 0;
            while !reader.complete && reader.sections.len() <= chapter + 1 {
                reader.extend_step(BATCH_PAGES)?;
            }
            reader.current = match reader.section_range(chapter) {
                Some((start, end)) => start + ((end - start) * permille as usize + 500) / 1000,
                // The book has fewer chapters now: the page number is the best guess left.
                None => saved.page,
            };
        }
        reader.extend_to_lookahead()?;
        if reader.store.is_empty() {
            return Err("the book has no text".to_string());
        }
        reader.current = reader.current.min(reader.store.len() - 1);
        Ok(reader)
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
        let family = font_family(self.config.font_id).ok_or("the reader font is missing")?;
        let measure = FontMeasure::new(family, WidthMode::BoundingBox);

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
            return Err("cannot read the book".to_string());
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

    /// Goes to a page that is laid out. Returns `Ok(false)` for a page that is not.
    pub fn go_to(&mut self, page: usize) -> Result<bool, String> {
        if page >= self.store.len() {
            return Ok(false);
        }
        self.current = page;
        self.extend_to_lookahead()?;
        Ok(true)
    }

    /// Remembers the current page on the card, together with its place in the chapter when the
    /// length of the chapter is known.
    pub fn save_position(&self) {
        let chapter = self.current_section().and_then(|index| {
            let (start, end) = self.section_range(index)?;
            let length = end - start;
            // Rounded, so that the same layout gives back exactly this page.
            Some((index, (((self.current - start) * 1000 + length / 2) / length) as u32))
        });
        // A failed write only loses the place; reading goes on.
        let _ = self.files.write_position(&Position { page: self.current, chapter });
    }

    pub fn draw(&mut self, renderer: &mut Renderer) -> Result<(), String> {
        let page = self.store.load(self.current).map_err(|error| format!("cache: {error}"))?;
        renderer.clear_screen(Color::White);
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
                    let bitmap = File::open(path).ok().and_then(|file| BmpReader::new(BufReader::new(file), true).ok());
                    match bitmap {
                        Some(mut bitmap) => renderer.draw_bitmap(&mut bitmap, x, y, width, height),
                        None => {
                            // The picture's file is gone (a cleaned card): a placeholder keeps its place.
                            let text = "[Image]";
                            let text_width = renderer.text_width(self.config.font_id, text, Style::Regular);
                            let text_x = (x + (width - text_width) / 2).max(x);
                            renderer.draw_text(self.config.font_id, text_x, y + height / 2, text, true, Style::Regular);
                        }
                    }
                }
            }
        }

        // Status bar: page number on the left, file name on the right when it fits. A plus
        // marks a page count that is still growing.
        let status_y = renderer.screen_height() - MARGIN_BOTTOM + 4;
        let more = if self.complete { "" } else { "+" };
        let position = format!("{} / {}{more}", self.current + 1, self.store.len());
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
