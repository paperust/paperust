//! The menu of the open book: back to reading, to the library, to the reading settings, "Go
//! to", the statistics, the front light on a board with one, a bookmark here, a search in the
//! book, its results and the next and previous match while there is one, back to the page a
//! link left if there is one, the notes of the page if it refers to any, its links if it has
//! any, the bookmarks and the chapters of the table of contents.

use std::fmt::Write;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_platform::Button;
use paperust_ui::{ListState, Row, RowSource};

use crate::ctx::{Ctx, note_progress};
use crate::error::AppError;
use crate::reader::Reader;
use crate::screens::go_to::GoTo;
use crate::screens::links::{self, LinksList};
use crate::screens::note::NotesList;
use crate::screens::search;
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
    /// A search in the book (G4).
    Search,
    /// The list of the matches of the search; a row only while there is one.
    SearchResults,
    /// The match after the one shown (the first without one); a row only while there is one.
    NextMatch,
    /// The match before the one shown; a row only while there is one.
    PreviousMatch,
    /// Back to the page the last link followed left (G3); a row only while there is one.
    Return,
    /// The notes the page refers to (G1); a row only on a page with any.
    Notes,
    /// The links of the page (G3); a row only on a page with any.
    Links,
    /// To a bookmark, by its index.
    GoToBookmark(usize),
    /// To a chapter of the table of contents, by its index.
    Chapter(usize),
}

/// The rows before the bookmarks, which come before the chapters: without a front light, and
/// with one, whose brightness and warmth come before the bookmark row.
const HEAD: [BookAction; 7] = [
    BookAction::Continue,
    BookAction::Library,
    BookAction::Settings,
    BookAction::GoTo,
    BookAction::Statistics,
    BookAction::Bookmark,
    BookAction::Search,
];
const HEAD_WITH_LIGHT: [BookAction; 9] = [
    BookAction::Continue,
    BookAction::Library,
    BookAction::Settings,
    BookAction::GoTo,
    BookAction::Statistics,
    BookAction::Light(LightRow::Brightness),
    BookAction::Light(LightRow::Warmth),
    BookAction::Bookmark,
    BookAction::Search,
];

fn head(light: bool) -> &'static [BookAction] {
    if light { &HEAD_WITH_LIGHT } else { &HEAD }
}

/// The rows that come after the head only on some pages, in their order: the results of a
/// search and its next and previous match, back to the page a link left, the notes of the page,
/// its links.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Extra {
    results: bool,
    next: bool,
    previous: bool,
    back: bool,
    notes: bool,
    links: bool,
}

impl Extra {
    /// The extra rows of the page shown by `reader`, with the search of `ctx`.
    fn of(reader: &Reader, ctx: &Ctx) -> Self {
        let search = ctx.search.as_deref().filter(|search| search.source == *reader.source());
        Self {
            results: search.is_some(),
            next: search.is_some_and(crate::search::Search::has_next),
            previous: search.is_some_and(crate::search::Search::has_previous),
            back: reader.can_go_back(),
            notes: reader.page_notes().is_ok_and(|notes| !notes.is_empty()),
            links: reader.page_links().is_ok_and(|links| !links.is_empty()),
        }
    }

    fn actions(self) -> impl Iterator<Item = BookAction> {
        [
            (self.results, BookAction::SearchResults),
            (self.next, BookAction::NextMatch),
            (self.previous, BookAction::PreviousMatch),
            (self.back, BookAction::Return),
            (self.notes, BookAction::Notes),
            (self.links, BookAction::Links),
        ]
        .into_iter()
        .filter_map(|(shown, action)| shown.then_some(action))
    }

    fn len(self) -> usize {
        self.actions().count()
    }
}

/// The rows before the bookmarks: the head and the extra rows.
fn fixed(light: bool, extra: Extra) -> usize {
    head(light).len() + extra.len()
}

/// The action of a row of the menu of `reader`; `None` past the last row. `extra`: the rows of
/// the page after the head.
fn action_at(reader: Option<&Reader>, light: bool, extra: Extra, row: usize) -> Option<BookAction> {
    let head = head(light);
    if let Some(action) = head.get(row) {
        return Some(*action);
    }
    if let Some(action) = extra.actions().nth(row - head.len()) {
        return Some(action);
    }
    let reader = reader?;
    let row = row - fixed(light, extra);
    let bookmarks = reader.bookmarks().len();
    if row < bookmarks {
        return Some(BookAction::GoToBookmark(row));
    }
    (row - bookmarks < reader.sections().len()).then_some(BookAction::Chapter(row - bookmarks))
}

/// The row of an action in the menu of `reader`.
fn row_of(reader: &Reader, light: bool, extra: Extra, action: BookAction) -> usize {
    let head = head(light);
    match action {
        BookAction::SearchResults
        | BookAction::NextMatch
        | BookAction::PreviousMatch
        | BookAction::Return
        | BookAction::Notes
        | BookAction::Links => head.len() + extra.actions().position(|listed| listed == action).unwrap_or(0),
        BookAction::GoToBookmark(index) => fixed(light, extra) + index,
        BookAction::Chapter(index) => fixed(light, extra) + reader.bookmarks().len() + index,
        action => head.iter().position(|listed| *listed == action).unwrap_or(0),
    }
}

/// The rows of the menu of `reader`.
fn rows(reader: &Reader, light: bool, extra: Extra) -> usize {
    fixed(light, extra) + reader.bookmarks().len() + reader.sections().len()
}

/// The book menu, over the page of the book.
#[derive(Debug)]
pub(crate) struct BookMenu {
    list: ListState,
    /// The rows of the page shown after the head.
    extra: Extra,
}

impl BookMenu {
    /// The menu of the open book, on the row of an action.
    pub(crate) fn on(ctx: &Ctx, action: BookAction) -> Self {
        let reader = ctx.book.as_deref();
        let extra = reader.map(|reader| Extra::of(reader, ctx)).unwrap_or_default();
        let row = reader.map_or(0, |reader| row_of(reader, ctx.has_front_light, extra, action));
        Self { list: ListState::at(row), extra }
    }

    /// Acts on a row.
    fn choose(&mut self, ctx: &mut Ctx, row: usize) -> Transition {
        match action_at(ctx.book.as_deref(), ctx.has_front_light, self.extra, row) {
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
            BookAction::Notes => {
                let notes = ctx.book.as_deref().map(Reader::page_notes);
                return match notes {
                    Some(Ok(notes)) => NotesList::open(ctx, notes),
                    Some(Err(error)) => Transition::Error(error),
                    None => Transition::Stay,
                };
            }
            BookAction::Links => {
                let links = ctx.book.as_deref().map(Reader::page_links);
                return match links {
                    Some(Ok(links)) => LinksList::open(links),
                    Some(Err(error)) => Transition::Error(error),
                    None => Transition::Stay,
                };
            }
            BookAction::Return => return links::go_back(ctx),
            BookAction::Search => return search::open(ctx),
            BookAction::SearchResults => return search::results(ctx),
            BookAction::NextMatch => return search::step_match(ctx, true),
            BookAction::PreviousMatch => return search::step_match(ctx, false),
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
}

/// The rows of the menu of the open book, each written from its action.
struct MenuRows<'a> {
    reader: &'a Reader,
    ctx: &'a Ctx,
    extra: Extra,
}

impl RowSource for MenuRows<'_> {
    fn len(&self) -> usize {
        rows(self.reader, self.ctx.has_front_light, self.extra)
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(action) = action_at(Some(self.reader), self.ctx.has_front_light, self.extra, index) else { return };
        let (reader, language) = (self.reader, self.ctx.settings.language());
        let t = |text: Text| text.get(language);
        let (label, note) = (&mut row.label, &mut row.note);
        let _ = match action {
            BookAction::Continue => {
                label.push_str(t(Text::ContinueReading));
                write!(note, "{}", reader.page_index() + 1)
            }
            BookAction::Library => label.write_str(t(Text::Library)),
            BookAction::Settings => label.write_str(t(Text::Settings)),
            BookAction::GoTo => label.write_str(t(Text::GoToRow)),
            BookAction::Statistics => label.write_str(t(Text::Statistics)),
            BookAction::Light(light) => label.write_str(self.ctx.settings.light_row(light, language, note)),
            BookAction::Bookmark => label.write_str(t(if reader.bookmark_here().is_some() {
                Text::RemoveBookmark
            } else if reader.bookmarks_full() {
                Text::BookmarksFull
            } else {
                Text::AddBookmark
            })),
            BookAction::Search => label.write_str(t(Text::SearchRow)),
            BookAction::SearchResults => label.write_str(t(Text::SearchResults)),
            BookAction::NextMatch => label.write_str(t(Text::NextMatch)),
            BookAction::PreviousMatch => label.write_str(t(Text::PreviousMatch)),
            BookAction::Return => label.write_str(t(Text::ReturnFromLink)),
            BookAction::Notes => label.write_str(t(Text::NotesOnPage)),
            BookAction::Links => label.write_str(t(Text::LinksOnPage)),
            BookAction::GoToBookmark(index) => match reader.bookmarks().get(index) {
                // The page is known once the pages laid out reach the bookmark.
                Some(bookmark) => {
                    let _ = write!(label, "* {}", bookmark.label);
                    match reader.bookmark_page(index) {
                        Some(page) => write!(note, "{}", page + 1),
                        None => Ok(()),
                    }
                }
                None => Ok(()),
            },
            BookAction::Chapter(index) => match reader.sections().get(index) {
                Some(section) => {
                    let _ = if section.title.is_empty() {
                        write!(label, "{} {}", t(Text::Section), index + 1)
                    } else {
                        label.write_str(&section.title)
                    };
                    write!(note, "{}", section.page + 1)
                }
                None => Ok(()),
            },
        };
    }
}

impl Screen for BookMenu {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn event(&mut self, event: Event, _: &View, ctx: &mut Ctx) -> Transition {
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
                        let rows =
                            ctx.book.as_deref().map_or(0, |reader| rows(reader, ctx.has_front_light, self.extra));
                        self.list.step(down, rows)
                    }
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref() else { return Ok(Drawn::Frame) };
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        let footer = if reader.is_complete() {
            t(Text::HintOpen).to_string()
        } else {
            format!("{}    {}", t(Text::HintOpen), t(Text::ChaptersStillFound))
        };
        let rows = MenuRows { reader, ctx, extra: self.extra };
        self.list.draw(canvas, &ctx.theme, &reader.source().name(), &rows, "", &footer);
        Ok(Drawn::Frame)
    }

    /// Back from a screen over the menu, on the row that opened it. The rows of the page are
    /// those of now: a search started over the menu adds its rows.
    fn resume(&mut self, ctx: &mut Ctx) {
        let mut row = self.list.selected;
        if let Some(reader) = ctx.book.as_deref() {
            let extra = Extra::of(reader, ctx);
            if extra != self.extra {
                if let Some(action) = action_at(Some(reader), ctx.has_front_light, self.extra, row) {
                    row = row_of(reader, ctx.has_front_light, extra, action);
                }
                self.extra = extra;
            }
        }
        self.list = ListState::at(row);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows before the bookmarks keep their places; the light shifts the bookmark row and the
    /// search after it.
    #[test]
    fn the_rows_before_the_bookmarks_keep_their_places() {
        let none = Extra::default();
        assert_eq!(action_at(None, false, none, 3), Some(BookAction::GoTo));
        assert_eq!(action_at(None, false, none, 5), Some(BookAction::Bookmark));
        assert_eq!(action_at(None, false, none, 6), Some(BookAction::Search));
        assert_eq!(action_at(None, true, none, 5), Some(BookAction::Light(LightRow::Brightness)));
        assert_eq!(action_at(None, true, none, 6), Some(BookAction::Light(LightRow::Warmth)));
        assert_eq!(action_at(None, true, none, 7), Some(BookAction::Bookmark));
        assert_eq!(action_at(None, true, none, 8), Some(BookAction::Search));
        assert_eq!(action_at(None, true, none, 9), None, "no bookmarks or chapters without a book");
        // The notes of a page that refers to any follow the search row.
        let notes = Extra { notes: true, ..none };
        assert_eq!(action_at(None, false, notes, 7), Some(BookAction::Notes));
        assert_eq!(action_at(None, true, notes, 9), Some(BookAction::Notes));
        assert_eq!(action_at(None, true, notes, 10), None);
        // The search's rows first, then "Return", the notes and the links.
        let all = Extra { results: true, next: true, previous: true, back: true, notes: true, links: true };
        assert_eq!(action_at(None, false, all, 7), Some(BookAction::SearchResults));
        assert_eq!(action_at(None, false, all, 8), Some(BookAction::NextMatch));
        assert_eq!(action_at(None, false, all, 9), Some(BookAction::PreviousMatch));
        assert_eq!(action_at(None, false, all, 10), Some(BookAction::Return));
        assert_eq!(action_at(None, false, all, 11), Some(BookAction::Notes));
        assert_eq!(action_at(None, false, all, 12), Some(BookAction::Links));
        assert_eq!(action_at(None, false, all, 13), None);
        let links = Extra { links: true, ..none };
        assert_eq!(action_at(None, true, links, 9), Some(BookAction::Links));
        let first = Extra { results: true, next: true, ..none };
        assert_eq!(action_at(None, false, first, 8), Some(BookAction::NextMatch));
        assert_eq!(action_at(None, false, first, 9), None, "no previous match before the first");
    }
}
