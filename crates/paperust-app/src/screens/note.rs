//! Notes (G1): the popup of a note over the page, and the list of the notes the page refers to.
//!
//! The popup is a sheet over the bottom of the page with the note laid out alone at the
//! reader's style. Down and Up (a tap on the sheet, a swipe) go through its pages; Back, a
//! short press of Power or a tap above the sheet closes it, back to the page as it was. On the
//! X4 Pro a tap on a reference opens it ([`crate::screens::reading`]); on any board the book
//! menu lists the notes of the page ("Notes on this page"), which opens the popup of a page with
//! one note at once, and otherwise this list.

use std::fmt::Write;

use paperust_doc::NoteId;
use paperust_gfx::{Canvas, Orientation, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::{ListState, Row, RowSource};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::reader::{NotePages, PageNote};
use crate::screens::message::Notice;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::shell::Work;
use crate::strings::Text;

/// Opens the popup of `note` of the open book, or a notice if the book has no such note. On a
/// small heap ([`paperust_platform::Limits::note_block`]) a message comes first, as the note can
/// take a while to find with the layout of the book stopped.
pub(crate) fn open(ctx: &mut Ctx, note: NoteId) -> Transition {
    if ctx.book.is_none() {
        return Transition::Stay;
    }
    match ctx.limits.note_block {
        Some(_) => Transition::Work(Work::Note(note)),
        None => open_now(ctx, note),
    }
}

/// Opens the popup of `note` of the open book now, the layout of the book stopped first on a
/// small heap, or a notice if the book has no such note or the heap no block for it.
pub(crate) fn open_now(ctx: &mut Ctx, note: NoteId) -> Transition {
    let block = ctx.limits.note_block;
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    let notice = |title| Transition::Push(Box::new(Notice { title, hint: Text::HintReturn }), RefreshMode::Fast);
    if block.is_some() {
        reader.release_layout();
    }
    if !ctx.has_free_block(block) {
        return notice(Text::NoteNoMemory);
    }
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    match reader.note_pages(note) {
        Ok(note) if note.pages.is_empty() => notice(Text::NoteNotFound),
        Ok(note) => Transition::Push(Box::new(NotePopup { note, page: 0, sheet_only: false }), RefreshMode::Fast),
        Err(error) => Transition::Error(error),
    }
}

/// The popup of a note over the page of the book.
#[derive(Debug)]
pub(crate) struct NotePopup {
    note: NotePages,
    page: usize,
    /// The canvas holds the popup over the page, and only the sheet changes: a turn of its pages.
    sheet_only: bool,
}

impl NotePopup {
    /// To the next page of the note, or the one before; the first and last stay.
    fn turn(&mut self, forward: bool) -> Transition {
        let page = if forward { self.page + 1 } else { self.page.wrapping_sub(1) };
        if page < self.note.pages.len() {
            self.page = page;
            self.sheet_only = true;
            Transition::Redraw(RefreshMode::Fast)
        } else {
            Transition::Stay
        }
    }

    #[cfg(test)]
    pub(crate) fn pages(&self) -> (usize, usize) {
        (self.page, self.note.pages.len())
    }

    #[cfg(test)]
    pub(crate) fn cut(&self) -> bool {
        self.note.cut
    }
}

impl Screen for NotePopup {
    fn kind(&self) -> Kind {
        Kind::Note
    }

    fn event(&mut self, event: Event, _: &View, ctx: &mut Ctx) -> Transition {
        match event {
            Event::Back => Transition::PopToRoot,
            _ if event.is_short(Button::Power) => Transition::PopToRoot,
            Event::Button(InputEvent::Release { button: Button::Down, long: false }) => self.turn(true),
            Event::Button(InputEvent::Release { button: Button::Up, long: false }) => self.turn(false),
            Event::Tap { y, .. } => {
                let on_sheet = ctx.book.as_deref().is_some_and(|reader| reader.on_sheet(y));
                match on_sheet {
                    // A tap on the last page closes the note.
                    true if self.page + 1 < self.note.pages.len() => self.turn(true),
                    _ => Transition::PopToRoot,
                }
            }
            Event::Swipe { from, to } => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let forward = if dx.abs() > dy.abs() { dx < 0 } else { dy < 0 };
                self.turn(forward)
            }
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref_mut() else { return Ok(Drawn::Frame) };
        reader.battery = ctx.battery;
        let sheet_only = std::mem::take(&mut self.sheet_only);
        reader.draw_note(canvas, &self.note, self.page, sheet_only)?;
        Ok(Drawn::Frame)
    }

    /// Over the page, in its orientation.
    fn orientation(&self, ctx: &Ctx) -> Orientation {
        ctx.settings.orientation()
    }
}

/// The notes the page refers to, over the book menu: "Back", then a row per reference.
#[derive(Debug)]
pub(crate) struct NotesList {
    list: ListState,
    notes: Vec<PageNote>,
}

impl NotesList {
    /// The notes of the page, or the popup of its one note.
    pub(crate) fn open(ctx: &mut Ctx, notes: Vec<PageNote>) -> Transition {
        match notes.as_slice() {
            [] => Transition::Stay,
            [one] => open(ctx, one.note),
            _ => Transition::Push(Box::new(Self { list: ListState::at(1), notes }), RefreshMode::Half),
        }
    }

    fn choose(&mut self, ctx: &mut Ctx, row: usize) -> Transition {
        match row.checked_sub(1).and_then(|index| self.notes.get(index)) {
            Some(note) => open(ctx, note.note),
            None => Transition::Pop,
        }
    }
}

/// The rows of the list: "Back", then each reference by its word.
struct NoteRows<'a> {
    notes: &'a [PageNote],
    back: &'a str,
    note: &'a str,
}

impl RowSource for NoteRows<'_> {
    fn len(&self) -> usize {
        self.notes.len() + 1
    }

    fn row(&self, index: usize, row: &mut Row) {
        match index.checked_sub(1).and_then(|index| self.notes.get(index)) {
            None => row.label.push_str(self.back),
            Some(note) => {
                let _ = write!(row.label, "{} {}", self.note, note.label);
                let _ = write!(row.note, "{index}");
            }
        }
    }
}

impl Screen for NotesList {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn name(&self) -> &'static str {
        "notes"
    }

    fn event(&mut self, event: Event, _: &View, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => Transition::Pop,
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, self.notes.len() + 1),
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
        let rows = NoteRows { notes: &self.notes, back: t(Text::Back), note: t(Text::Note) };
        self.list.draw(canvas, &ctx.theme, t(Text::NotesOnPage), &rows, "", t(Text::HintOpen));
        Ok(Drawn::Frame)
    }

    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
