//! The menu of the open book: back to reading, to the library, to the reading settings, "Go
//! to", the statistics, the front light on a board with one, a bookmark here, the bookmarks and
//! the chapters of the table of contents.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::Button;

use crate::ctx::{Ctx, note_progress};
use crate::list::{ListState, Row};
use crate::reader::Reader;
use crate::screens::go_to::GoTo;
use crate::screens::settings::SettingsScreen;
use crate::screens::statistics::Statistics;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::settings::LightRow;
use crate::shell::Work;
use crate::strings::Text;

/// Rows of the book menu before the bookmarks, which come before the chapters.
pub(crate) const MENU_CONTINUE: usize = 0;
pub(crate) const MENU_LIBRARY: usize = 1;
pub(crate) const MENU_SETTINGS: usize = 2;
pub(crate) const MENU_GO_TO: usize = 3;
pub(crate) const MENU_STATISTICS: usize = 4;
/// Without a front light; with one, its brightness and warmth come first (`MENU_BRIGHTNESS`,
/// `MENU_WARMTH`), the rows after them move down by [`MENU_LIGHT_ROWS`].
pub(crate) const MENU_BOOKMARK: usize = 5;
pub(crate) const MENU_FIRST_BOOKMARK: usize = 6;
pub(crate) const MENU_BRIGHTNESS: usize = 5;
const MENU_WARMTH: usize = 6;
const MENU_LIGHT_ROWS: usize = 2;

/// Rows the front light adds to the book menu before the bookmark row.
fn menu_light_rows(light: bool) -> usize {
    if light { MENU_LIGHT_ROWS } else { 0 }
}

/// First row of the chapters in the book menu.
pub(crate) fn first_chapter_row(reader: &Reader, light: bool) -> usize {
    MENU_FIRST_BOOKMARK + menu_light_rows(light) + reader.bookmarks().len()
}

/// The book menu, over the page of the book.
#[derive(Debug)]
pub(crate) struct BookMenu {
    list: ListState,
}

impl BookMenu {
    pub(crate) fn new(list: ListState) -> Self {
        Self { list }
    }

    /// Acts on a row: a screen over the menu, the light, a bookmark, or the page of the book
    /// at the place chosen.
    fn choose(&mut self, ctx: &mut Ctx, selected: usize) -> Transition {
        if selected == MENU_LIBRARY {
            ctx.close_book();
            return Transition::Library { top: false };
        }
        if selected == MENU_STATISTICS {
            if let Some(reader) = &ctx.book {
                note_progress(&mut ctx.session, reader);
            }
            return Transition::Push(Box::new(Statistics::new()), RefreshMode::Half);
        }
        if selected == MENU_SETTINGS {
            return Transition::Push(Box::new(SettingsScreen::open(ctx)), RefreshMode::Half);
        }
        if selected == MENU_GO_TO {
            if ctx.book.as_deref().is_some_and(|reader| !reader.is_complete()) {
                // The percents need all the pages: laid out as long work, which takes the book
                // and gives it back with the "Go to" screen.
                return match ctx.book.take() {
                    Some(reader) => Transition::Work(Work::LayOut(reader)),
                    None => Transition::Stay,
                };
            }
            return match GoTo::open(ctx) {
                Ok(screen) => Transition::Push(Box::new(screen), RefreshMode::Half),
                Err(message) => Transition::Error(message),
            };
        }
        let light = ctx.has_front_light;
        if light && (selected == MENU_BRIGHTNESS || selected == MENU_WARMTH) {
            // Applied and kept at once, as the light controls of C++'s reader menu.
            ctx.settings.step_light(LightRow::ALL[selected - MENU_BRIGHTNESS]);
            let _ = ctx.settings.save(&*ctx.storage, &ctx.data_root);
            return Transition::Redraw(RefreshMode::Fast);
        }
        let selected = if light && selected > MENU_WARMTH { selected - MENU_LIGHT_ROWS } else { selected };
        let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
        let page_before = reader.page_index();
        if selected == MENU_BOOKMARK {
            match reader.toggle_bookmark() {
                Ok(true) => {}
                Err(message) => return Transition::Error(message),
                // Full: stay in the menu.
                Ok(false) => return Transition::Stay,
            }
        } else if (MENU_FIRST_BOOKMARK..first_chapter_row(reader, false)).contains(&selected) {
            match reader.go_to_bookmark(selected - MENU_FIRST_BOOKMARK) {
                Ok(_) => reader.save_position(),
                Err(message) => return Transition::Error(message),
            }
        } else if selected >= first_chapter_row(reader, false) {
            let page =
                reader.sections().get(selected - first_chapter_row(reader, false)).map(|section| section.page as usize);
            match page.map(|page| reader.go_to(page)) {
                Some(Ok(true)) => reader.save_position(),
                Some(Err(message)) => return Transition::Error(message),
                // The chapter is not there any more: stay in the menu.
                _ => return Transition::Stay,
            }
        }
        if reader.page_index() != page_before {
            // A bookmark or a chapter moved the reader.
            ctx.session.on_activity(ctx.now_ms, false);
            note_progress(&mut ctx.session, reader);
        }
        Transition::Pop
    }
}

impl Screen for BookMenu {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => self.choose(ctx, MENU_CONTINUE),
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => {
                        let rows = ctx.book.as_deref().map_or(0, |reader| {
                            first_chapter_row(reader, ctx.has_front_light) + reader.sections().len()
                        });
                        self.list.step(down, rows)
                    }
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, String> {
        let Some(reader) = ctx.book.as_deref() else { return Ok(Drawn::Frame) };
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        let mut rows = vec![
            Row::with_note(t(Text::ContinueReading), format!("{}", reader.page_index() + 1)),
            Row::new(t(Text::Library)),
            Row::new(t(Text::Settings)),
            Row::new(t(Text::GoToRow)),
            Row::new(t(Text::Statistics)),
        ];
        if ctx.has_front_light {
            for row in &LightRow::ALL[..MENU_LIGHT_ROWS] {
                let (label, value) = ctx.settings.light_row(*row, language);
                rows.push(Row::with_note(label, value));
            }
        }
        rows.push(Row::new(if reader.bookmark_here().is_some() {
            t(Text::RemoveBookmark)
        } else if reader.bookmarks_full() {
            t(Text::BookmarksFull)
        } else {
            t(Text::AddBookmark)
        }));
        rows.extend(reader.bookmarks().iter().map(|bookmark| {
            // A page counted in another layout is only known once the bookmark is used.
            let page = if bookmark.exact { format!("{}", bookmark.page + 1) } else { String::new() };
            Row::with_note(format!("* {}", bookmark.label), page)
        }));
        rows.extend(reader.sections().iter().enumerate().map(|(index, section)| {
            let title = if section.title.is_empty() {
                format!("{} {}", t(Text::Section), index + 1)
            } else {
                section.title.clone()
            };
            Row::with_note(title, format!("{}", section.page + 1))
        }));
        let footer = if reader.is_complete() {
            t(Text::HintOpen).to_string()
        } else {
            format!("{}    {}", t(Text::HintOpen), t(Text::ChaptersStillFound))
        };
        self.list.draw(renderer, &reader.source().name(), &rows, "", &footer);
        Ok(Drawn::Frame)
    }

    /// Back from a screen over the menu, on the row that opened it.
    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
