//! The menu of the open book: back to reading, to the library, to the reading settings, "Go
//! to", the statistics, the front light on a board with one, a bookmark here, the bookmarks and
//! the chapters of the table of contents.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::Button;

use crate::ctx::{Ctx, note_progress};
use crate::error::AppError;
use crate::list::{ListState, Row};
use crate::reader::Reader;
use crate::screens::go_to::GoTo;
use crate::screens::settings::SettingsScreen;
use crate::screens::statistics::Statistics;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::settings::LightRow;
use crate::shell::Work;
use crate::strings::Text;

/// What a row of the book menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BookAction {
    /// Back to the page; also the Back key.
    Continue,
    Library,
    Settings,
    GoTo,
    Statistics,
    /// A level of the front light, on a board with one: brightness or warmth.
    Light(LightRow),
    /// Adds a bookmark on the page, or removes the one there.
    Bookmark,
    /// To a bookmark, by its index.
    GoToBookmark(usize),
    /// To a chapter of the table of contents, by its index.
    Chapter(usize),
}

/// The rows before the bookmarks, which come before the chapters: without a front light, and
/// with one, whose brightness and warmth come before the bookmark row.
const HEAD: [BookAction; 6] = [
    BookAction::Continue,
    BookAction::Library,
    BookAction::Settings,
    BookAction::GoTo,
    BookAction::Statistics,
    BookAction::Bookmark,
];
const HEAD_WITH_LIGHT: [BookAction; 8] = [
    BookAction::Continue,
    BookAction::Library,
    BookAction::Settings,
    BookAction::GoTo,
    BookAction::Statistics,
    BookAction::Light(LightRow::Brightness),
    BookAction::Light(LightRow::Warmth),
    BookAction::Bookmark,
];

fn head(light: bool) -> &'static [BookAction] {
    if light { &HEAD_WITH_LIGHT } else { &HEAD }
}

/// The action of a row of the menu of `reader`; `None` past the last row.
fn action_at(reader: Option<&Reader>, light: bool, row: usize) -> Option<BookAction> {
    let head = head(light);
    if let Some(action) = head.get(row) {
        return Some(*action);
    }
    let reader = reader?;
    let row = row - head.len();
    let bookmarks = reader.bookmarks().len();
    if row < bookmarks {
        return Some(BookAction::GoToBookmark(row));
    }
    (row - bookmarks < reader.sections().len()).then_some(BookAction::Chapter(row - bookmarks))
}

/// The row of an action in the menu of `reader`.
fn row_of(reader: &Reader, light: bool, action: BookAction) -> usize {
    let head = head(light);
    match action {
        BookAction::GoToBookmark(index) => head.len() + index,
        BookAction::Chapter(index) => head.len() + reader.bookmarks().len() + index,
        action => head.iter().position(|listed| *listed == action).unwrap_or(0),
    }
}

/// The rows of the menu of `reader`.
fn rows(reader: &Reader, light: bool) -> usize {
    head(light).len() + reader.bookmarks().len() + reader.sections().len()
}

/// The book menu, over the page of the book.
#[derive(Debug)]
pub(crate) struct BookMenu {
    list: ListState,
}

impl BookMenu {
    /// The menu of the open book, on the row of an action.
    pub(crate) fn on(ctx: &Ctx, action: BookAction) -> Self {
        let row = ctx.book.as_deref().map_or(0, |reader| row_of(reader, ctx.has_front_light, action));
        Self { list: ListState::at(row) }
    }

    /// Acts on a row.
    fn choose(&mut self, ctx: &mut Ctx, row: usize) -> Transition {
        match action_at(ctx.book.as_deref(), ctx.has_front_light, row) {
            Some(action) => self.act(ctx, action),
            None => Transition::Stay,
        }
    }

    /// Acts on an action: a screen over the menu, the light, a bookmark, or the page of the
    /// book at the place chosen.
    fn act(&mut self, ctx: &mut Ctx, action: BookAction) -> Transition {
        match action {
            BookAction::Library => {
                ctx.close_book();
                return Transition::Library { top: false };
            }
            BookAction::Statistics => {
                if let Some(reader) = &ctx.book {
                    note_progress(&mut ctx.session, reader);
                }
                return Transition::Push(Box::new(Statistics::new()), RefreshMode::Half);
            }
            BookAction::Settings => {
                return Transition::Push(Box::new(SettingsScreen::open(ctx)), RefreshMode::Half);
            }
            BookAction::GoTo => {
                if ctx.book.as_deref().is_some_and(|reader| !reader.is_complete()) {
                    // The percents need all the pages: laid out as long work, which takes the
                    // book and gives it back with the "Go to" screen.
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
            BookAction::Light(row) => {
                // Applied and kept at once, as the light controls of C++'s reader menu.
                ctx.settings.step_light(row);
                let _ = ctx.settings.save(&*ctx.storage, &ctx.data_root);
                return Transition::Redraw(RefreshMode::Fast);
            }
            BookAction::Continue | BookAction::Bookmark | BookAction::GoToBookmark(_) | BookAction::Chapter(_) => {}
        }
        let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
        let page_before = reader.page_index();
        match action {
            BookAction::Bookmark => match reader.toggle_bookmark() {
                Ok(true) => {}
                Err(message) => return Transition::Error(message),
                // Full: stay in the menu.
                Ok(false) => return Transition::Stay,
            },
            BookAction::GoToBookmark(index) => match reader.go_to_bookmark(index) {
                Ok(_) => reader.save_position(),
                Err(message) => return Transition::Error(message),
            },
            BookAction::Chapter(index) => {
                let page = reader.sections().get(index).map(|section| section.page as usize);
                match page.map(|page| reader.go_to(page)) {
                    Some(Ok(true)) => reader.save_position(),
                    Some(Err(message)) => return Transition::Error(message),
                    // The chapter is not there any more: stay in the menu.
                    _ => return Transition::Stay,
                }
            }
            _ => {}
        }
        if reader.page_index() != page_before {
            // A bookmark or a chapter moved the reader.
            ctx.session.on_activity(ctx.now_ms, false);
            note_progress(&mut ctx.session, reader);
        }
        Transition::Pop
    }

    /// The row of an action: its label and value.
    fn item(reader: &Reader, ctx: &Ctx, action: BookAction) -> Row {
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language).to_string();
        let (label, value) = match action {
            BookAction::Continue => (t(Text::ContinueReading), format!("{}", reader.page_index() + 1)),
            BookAction::Library => (t(Text::Library), String::new()),
            BookAction::Settings => (t(Text::Settings), String::new()),
            BookAction::GoTo => (t(Text::GoToRow), String::new()),
            BookAction::Statistics => (t(Text::Statistics), String::new()),
            BookAction::Light(row) => {
                let (label, value) = ctx.settings.light_row(row, language);
                (label.to_string(), value)
            }
            BookAction::Bookmark => {
                let label = if reader.bookmark_here().is_some() {
                    Text::RemoveBookmark
                } else if reader.bookmarks_full() {
                    Text::BookmarksFull
                } else {
                    Text::AddBookmark
                };
                (t(label), String::new())
            }
            BookAction::GoToBookmark(index) => match reader.bookmarks().get(index) {
                // A page counted in another layout is only known once the bookmark is used.
                Some(bookmark) => (
                    format!("* {}", bookmark.label),
                    if bookmark.exact { format!("{}", bookmark.page + 1) } else { String::new() },
                ),
                None => (String::new(), String::new()),
            },
            BookAction::Chapter(index) => match reader.sections().get(index) {
                Some(section) => {
                    let title = if section.title.is_empty() {
                        format!("{} {}", t(Text::Section), index + 1)
                    } else {
                        section.title.clone()
                    };
                    (title, format!("{}", section.page + 1))
                }
                None => (String::new(), String::new()),
            },
        };
        Row::with_note(label, value)
    }
}

impl Screen for BookMenu {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => self.act(ctx, BookAction::Continue),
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
                        let rows = ctx.book.as_deref().map_or(0, |reader| rows(reader, ctx.has_front_light));
                        self.list.step(down, rows)
                    }
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref() else { return Ok(Drawn::Frame) };
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        let rows: Vec<Row> = (0..rows(reader, ctx.has_front_light))
            .filter_map(|row| action_at(Some(reader), ctx.has_front_light, row))
            .map(|action| Self::item(reader, ctx, action))
            .collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows before the bookmarks keep their places; the light shifts the bookmark row.
    #[test]
    fn the_rows_before_the_bookmarks_keep_their_places() {
        assert_eq!(action_at(None, false, 3), Some(BookAction::GoTo));
        assert_eq!(action_at(None, false, 5), Some(BookAction::Bookmark));
        assert_eq!(action_at(None, true, 5), Some(BookAction::Light(LightRow::Brightness)));
        assert_eq!(action_at(None, true, 6), Some(BookAction::Light(LightRow::Warmth)));
        assert_eq!(action_at(None, true, 7), Some(BookAction::Bookmark));
        assert_eq!(action_at(None, true, 8), None, "no bookmarks or chapters without a book");
    }
}
