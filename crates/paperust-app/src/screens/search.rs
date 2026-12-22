//! Search in the book (G4): the query typed on the keyboard or chosen among the recent ones, the
//! search as long work that shows how far it got and stops for input, the list of its matches,
//! and the next and previous match from the book menu.
//!
//! The search reads a second source of the book in steps ([`search_step`]); on the X3 and X4
//! the layout of the book stops first and its parser is freed, as for a note, and without a free
//! block for the second source a notice says so. A match chosen shows its page, laid out to
//! first if the pages do not reach it, with the matches on it underlined; the page left is kept
//! to go back to, as for a link ("Return"). The search keeps the board's number of matches at
//! once ([`paperust_platform::Limits::search_hits`]); the last row of the list goes on with the
//! next ones, as "Next match" does past the last.

use std::fmt::Write;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_platform::Button;
use paperust_text::search::Query;
use paperust_ui::{KeyboardLayout, KeyboardView, ListState, Row, RowSource};

use crate::book::search::{SearchScan, Step};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::networks::{KeyboardInput, draw_keyboard, keyboard_button, keyboard_tap};
use crate::reader::Follow;
use crate::screens::links::moved;
use crate::screens::message::Notice;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::search::{Search, remember_query};
use crate::shell::{Opening, Work};
use crate::strings::Text;

/// Events of the book read in one step of the search, between two looks at the input: a few
/// hundred milliseconds on the C3, as for the search of a link's target.
const SEARCH_BUDGET: usize = 4096;

/// What follows the long work of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    /// The list of the matches, on the screen of the search.
    List,
    /// The next match: "Next match" past the matches kept.
    Next,
}

/// What a step of a search did ([`search_step`]).
pub(crate) enum Searched {
    /// More to read: the work goes on.
    Going,
    /// The search stopped or ended: what shows.
    Done(Transition),
}

/// The search of the open book, if it is of that book.
fn search_in(ctx: &Ctx) -> Option<&Search> {
    let source = ctx.book.as_deref()?.source();
    ctx.search.as_deref().filter(|search| search.source == *source)
}

/// [`search_in`], to change.
fn search_of(ctx: &mut Ctx) -> Option<&mut Search> {
    let source = ctx.book.as_deref()?.source();
    match ctx.search.as_deref_mut() {
        Some(search) if search.source == *source => Some(search),
        _ => None,
    }
}

/// The row "Search in the book" of the book menu: the recent queries if there are any, the
/// keyboard otherwise.
pub(crate) fn open(ctx: &mut Ctx) -> Transition {
    let mode = if ctx.recent_queries.is_empty() { Mode::Keyboard(keyboard(ctx, "")) } else { Mode::Recent };
    Transition::Push(Box::new(SearchScreen { list: ListState::at(1), mode }), RefreshMode::Half)
}

/// The row "Search results" of the book menu: the list of the matches, on the one shown last.
pub(crate) fn results(ctx: &mut Ctx) -> Transition {
    let Some(search) = search_of(ctx) else { return Transition::Stay };
    let row = search.current.map_or(1, |current| current + 1);
    Transition::Push(Box::new(SearchScreen { list: ListState::at(row), mode: Mode::Results }), RefreshMode::Half)
}

/// The rows "Next match" and "Previous match" of the book menu: the match after or before the
/// one shown, the search going on past the matches kept.
pub(crate) fn step_match(ctx: &mut Ctx, forward: bool) -> Transition {
    let Some(search) = search_of(ctx) else { return Transition::Stay };
    let index = match (search.current, forward) {
        (None, true) => Some(0),
        (Some(current), true) => Some(current + 1),
        (current, false) => current.and_then(|current| current.checked_sub(1)),
    };
    match index {
        Some(index) if index < search.hits.len() => show_hit(ctx, index, false),
        Some(_) if forward && search.has_more() => Transition::Work(Work::Search(Then::Next)),
        _ => Transition::Stay,
    }
}

/// The keyboard of a query, with `text` typed.
fn keyboard(ctx: &Ctx, text: &str) -> Box<KeyboardView> {
    let mut view = crate::networks::keyboard(Text::SearchRow, ctx.settings.language(), text.as_bytes(), false);
    view.layout = KeyboardLayout::Search;
    view
}

/// Starts a search of `text` in the open book, as long work; nothing for a query of nothing.
fn start(ctx: &mut Ctx, text: &str) -> bool {
    let text = text.trim();
    let Some(query) = Query::new(text.as_bytes()) else { return false };
    let Some(source) = ctx.book.as_deref().map(|reader| reader.source().clone()) else { return false };
    remember_query(&mut ctx.recent_queries, text);
    ctx.search = Some(Box::new(Search::new(source, text.to_string(), query, ctx.limits.search_hits)));
    true
}

/// A step of the search: its source opened first unless it is open still (on a small heap the
/// layout stopped before), then events read until the search stops at the most matches it keeps
/// or the end of the book. When input waits, it stops where it is: the screen under the message
/// shows again, the list of the matches found so far, which can go on with the same source.
pub(crate) fn search_step(ctx: &mut Ctx, then: Then) -> Searched {
    let stopped = Searched::Done(Transition::Redraw(RefreshMode::Half));
    let block = ctx.limits.note_block;
    let input = ctx.input_waiting;
    let Some(search) = search_of(ctx) else { return stopped };
    if input {
        search.book.flush(&mut search.hits);
        return stopped;
    }
    if search.full {
        // The next matches, in the place of those kept.
        search.before += search.hits.len();
        search.hits.clear();
        search.current = None;
        search.full = false;
    }
    if search.scan.is_none() {
        if !search.has_more() {
            return finish(ctx, then);
        }
        if block.is_some()
            && let Some(reader) = ctx.book.as_deref_mut()
        {
            reader.release_layout();
        }
        if !ctx.has_free_block(block) {
            return Searched::Done(Transition::Push(
                Box::new(Notice { title: Text::SearchNoMemory, hint: Text::HintReturn }),
                RefreshMode::Fast,
            ));
        }
        let Some(reader) = ctx.book.as_deref() else { return stopped };
        let (source, config, dir, limits) = reader.search_source();
        let (source, config, dir) = (source.clone(), config.clone(), dir.to_path_buf());
        let Some(search) = search_of(ctx) else { return stopped };
        return match SearchScan::open(&source, &config, &dir, limits, search.book.resume()) {
            Ok(scan) => {
                search.scan = Some(Box::new(scan));
                Searched::Going
            }
            Err(error) => Searched::Done(Transition::Error(AppError::BookGone(error))),
        };
    }
    let Some(scan) = search.scan.as_deref_mut() else { return stopped };
    match search.book.step(scan, SEARCH_BUDGET, &mut search.hits, &mut || false) {
        Ok(Step::Going) => Searched::Going,
        Ok(step) => {
            search.full = step == Step::Full;
            if step == Step::Done {
                search.scan = None;
            }
            finish(ctx, then)
        }
        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => Searched::Going,
        Err(error) => {
            search.scan = None;
            Searched::Done(Transition::Error(AppError::BookGone(error)))
        }
    }
}

/// What shows once a search stopped at the most matches it keeps or ended.
fn finish(ctx: &mut Ctx, then: Then) -> Searched {
    let Some(search) = search_of(ctx) else { return Searched::Done(Transition::Stay) };
    match then {
        Then::List => Searched::Done(Transition::Redraw(RefreshMode::Half)),
        Then::Next => {
            let next = search.current.map_or(0, |current| current + 1);
            if next < search.hits.len() {
                Searched::Done(show_hit(ctx, next, false))
            } else {
                Searched::Done(Transition::Push(
                    Box::new(Notice { title: Text::NoMoreMatches, hint: Text::HintReturn }),
                    RefreshMode::Fast,
                ))
            }
        }
    }
}

/// Shows the match `index` of those kept: its page, with the matches on it underlined; the page
/// shown kept to go back to with `keep`.
fn show_hit(ctx: &mut Ctx, index: usize, keep: bool) -> Transition {
    let small_heap = ctx.limits.note_block.is_some();
    let Some(search) = search_of(ctx) else { return Transition::Stay };
    let Some(pos) = search.hits.get(index).map(|hit| hit.pos) else { return Transition::Stay };
    search.current = Some(index);
    if small_heap {
        // The page may need the layout, which never reads the book beside the search.
        search.scan = None;
    }
    let query = search.query.clone();
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    match reader.show_match(pos, &query, keep) {
        Ok(Follow::Far) => match ctx.book.take() {
            Some(reader) => Transition::Work(Work::Open(reader, Opening::Search)),
            None => Transition::Stay,
        },
        Ok(_) => moved(ctx),
        Err(error) => Transition::Error(error),
    }
}

/// What the screen of a search shows.
#[derive(Debug)]
enum Mode {
    /// "New search" and the recent queries.
    Recent,
    /// The keyboard of a query.
    Keyboard(Box<KeyboardView>),
    /// "New search", the matches kept, and a row to go on while the search can.
    Results,
}

/// The screen of a search, over the book menu.
#[derive(Debug)]
pub(crate) struct SearchScreen {
    list: ListState,
    mode: Mode,
}

/// The rows of the recent queries: "New search", then the queries.
struct RecentRows<'a> {
    new: &'a str,
    recent: &'a [String],
}

impl RowSource for RecentRows<'_> {
    fn len(&self) -> usize {
        self.recent.len() + 1
    }

    fn row(&self, index: usize, row: &mut Row) {
        match index.checked_sub(1).and_then(|index| self.recent.get(index)) {
            Some(text) => row.label.push_str(text),
            None => row.label.push_str(self.new),
        }
    }
}

/// The rows of the matches: "New search", a row a match by its piece of text with its page on
/// the right (or how far into the book it is, before the pages reach it), "Nothing found" for
/// none, and the row that goes on while the search can.
struct HitRows<'a> {
    search: &'a Search,
    reader: &'a crate::reader::Reader,
    new: &'a str,
    nothing: &'a str,
    further: &'a str,
    /// The characters of a piece of text shown before its match, so that the match shows on a
    /// narrow screen ([`lead_chars`]).
    lead: usize,
}

/// The characters of the text before a match that a row of the list shows on a screen `width`
/// pixels wide: about a third of the row (12 on the X4 and the X4 Pro, 13 on the X3), all of the
/// context on a screen of 1000 pixels or more.
fn lead_chars(width: i32) -> usize {
    usize::try_from(width / 40).unwrap_or(0)
}

/// The piece of text `text` from at most `lead` characters before its match at `mark`, from a
/// word if one starts there, after an ellipsis when it is cut.
fn near_match(text: &str, mark: usize, lead: usize, label: &mut String) {
    let before = text.get(..mark).unwrap_or_default();
    let Some((cut, _)) = before.char_indices().rev().nth(lead.saturating_sub(1)).filter(|_| lead > 0) else {
        label.push_str(text);
        return;
    };
    let cut = if cut == 0 { 0 } else { before[cut..].find(' ').map_or(cut, |space| cut + space + 1) };
    if cut == 0 {
        label.push_str(text);
        return;
    }
    label.push('\u{2026}');
    label.push_str(&text[cut..]);
}

impl HitRows<'_> {
    /// The row after the matches: going on, or "Nothing found".
    fn tail(&self) -> Option<&str> {
        if self.search.has_more() {
            Some(self.further)
        } else if self.search.hits.is_empty() {
            Some(self.nothing)
        } else {
            None
        }
    }
}

impl RowSource for HitRows<'_> {
    fn len(&self) -> usize {
        1 + self.search.hits.len() + usize::from(self.tail().is_some())
    }

    fn row(&self, index: usize, row: &mut Row) {
        let hits = &self.search.hits;
        if index == 0 {
            row.label.push_str(self.new);
            let _ = write!(row.note, "{}", self.search.before + hits.len());
            return;
        }
        match hits.get(index - 1) {
            Some(hit) => {
                let (text, mark) = hits.snippet(hit);
                near_match(text, mark.start, self.lead, &mut row.label);
                let _ = match self.reader.match_page(hit.pos, &self.search.query) {
                    Some(page) => write!(row.note, "{}", page + 1),
                    None => write!(row.note, "{}%", hit.percent),
                };
            }
            None => row.label.push_str(self.tail().unwrap_or_default()),
        }
    }
}

impl SearchScreen {
    /// The rows of the list shown.
    fn rows(&self, ctx: &mut Ctx) -> usize {
        match &self.mode {
            Mode::Recent => ctx.recent_queries.len() + 1,
            Mode::Keyboard(_) => 0,
            Mode::Results => search_of(ctx)
                .map_or(1, |search| 1 + search.hits.len() + usize::from(search.has_more() || search.hits.is_empty())),
        }
    }

    /// A query typed or chosen: its search, as long work, whose matches this screen lists.
    fn search(&mut self, ctx: &mut Ctx, text: &str) -> Transition {
        if !start(ctx, text) {
            return Transition::Stay;
        }
        (self.list, self.mode) = (ListState::at(1), Mode::Results);
        Transition::Work(Work::Search(Then::List))
    }

    /// Acts on a row of a list.
    fn choose(&mut self, ctx: &mut Ctx, row: usize) -> Transition {
        match &self.mode {
            Mode::Keyboard(_) => Transition::Stay,
            Mode::Recent => match row.checked_sub(1).and_then(|index| ctx.recent_queries.get(index)).cloned() {
                Some(text) => self.search(ctx, &text),
                None => {
                    self.mode = Mode::Keyboard(keyboard(ctx, ""));
                    Transition::Redraw(RefreshMode::Half)
                }
            },
            Mode::Results => {
                let Some(search) = search_of(ctx) else { return Transition::Pop };
                if row == 0 {
                    let text = search.text.clone();
                    self.mode = Mode::Keyboard(keyboard(ctx, &text));
                    return Transition::Redraw(RefreshMode::Half);
                }
                match row - 1 {
                    index if index < search.hits.len() => show_hit(ctx, index, true),
                    _ if search.has_more() => {
                        // The next matches show from the top of the list.
                        if search.full {
                            self.list = ListState::at(1);
                        }
                        Transition::Work(Work::Search(Then::List))
                    }
                    _ => Transition::Stay,
                }
            }
        }
    }

    /// The keyboard: a key typed, the query confirmed, or back to the list it came from.
    fn type_key(&mut self, ctx: &mut Ctx, input: KeyboardInput) -> Transition {
        let Mode::Keyboard(view) = &mut self.mode else { return Transition::Stay };
        match input {
            KeyboardInput::Nothing => Transition::Stay,
            KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
            KeyboardInput::Back => self.back(ctx),
            KeyboardInput::Press => {
                if !view.confirm_key() {
                    return Transition::Redraw(RefreshMode::Fast);
                }
                let text = String::from_utf8_lossy(view.input()).into_owned();
                self.search(ctx, &text)
            }
        }
    }

    /// Back: from the keyboard to the list it came from, from a list to the book menu.
    fn back(&mut self, ctx: &mut Ctx) -> Transition {
        let Mode::Keyboard(_) = self.mode else { return Transition::Pop };
        self.mode = if search_of(ctx).is_some() {
            Mode::Results
        } else if !ctx.recent_queries.is_empty() {
            Mode::Recent
        } else {
            return Transition::Pop;
        };
        self.list = ListState::at(self.list.selected);
        Transition::Redraw(RefreshMode::Half)
    }
}

impl Screen for SearchScreen {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn name(&self) -> &'static str {
        "search"
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        if let Mode::Keyboard(keyboard) = &mut self.mode {
            let input = match event {
                Event::Button(input) => keyboard_button(keyboard, input),
                Event::Back => KeyboardInput::Back,
                Event::Tap { x, y } => keyboard_tap(keyboard, view, &ctx.theme, x, y),
                _ => KeyboardInput::Nothing,
            };
            return self.type_key(ctx, input);
        }
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => self.back(ctx),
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
                        let rows = self.rows(ctx);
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
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        match &self.mode {
            Mode::Keyboard(view) => draw_keyboard(canvas, &ctx.theme, view, language),
            Mode::Recent => {
                let rows = RecentRows { new: t(Text::NewSearch), recent: &ctx.recent_queries };
                self.list.draw(canvas, &ctx.theme, t(Text::SearchRow), &rows, "", t(Text::HintOpen));
            }
            Mode::Results => {
                let (Some(reader), Some(search)) = (ctx.book.as_deref(), search_in(ctx)) else {
                    return Ok(Drawn::Frame);
                };
                let further = if search.full { t(Text::NextMatches) } else { t(Text::SearchFurther) };
                let lead = lead_chars(canvas.screen_width());
                let rows =
                    HitRows { search, reader, new: t(Text::NewSearch), nothing: t(Text::NothingFound), further, lead };
                let title = format!("{}: {}", t(Text::Search), search.text);
                // The rows past the end after the matches went for the next ones.
                if self.list.selected >= rows.len() {
                    self.list = ListState::at(rows.len().saturating_sub(1));
                }
                self.list.draw(canvas, &ctx.theme, &title, &rows, "", t(Text::HintOpen));
            }
        }
        Ok(Drawn::Frame)
    }

    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    fn keeps_search_source(&self) -> bool {
        true
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        match self.mode {
            Mode::Keyboard(_) => None,
            _ => Some(self.list.selected),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str, mark: usize, lead: usize) -> String {
        let mut label = String::new();
        near_match(text, mark, lead, &mut label);
        label
    }

    #[test]
    fn a_row_starts_near_its_match_on_a_narrow_screen() {
        let text = "the quick brown fox jumps over the lazy dog";
        let mark = text.find("lazy").unwrap();
        assert_eq!(label(text, mark, 12), "\u{2026}over the lazy dog", "from a word, at most 12 before");
        assert_eq!(label(text, mark, 40), text, "all of it fits");
        assert_eq!(label(text, 4, 12), text);
        assert_eq!(label("ааааааааааааааааааж", 36, 5), "\u{2026}аааааж", "within a word, at a character");
        assert_eq!(lead_chars(480), 12);
    }
}
