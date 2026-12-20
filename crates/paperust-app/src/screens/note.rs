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
use crate::page_store::PageBuf;
use crate::reader::PageNote;
use crate::screens::message::Notice;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::Text;

/// Opens the popup of `note` of the open book, or a notice if the book has no such note.
pub(crate) fn open(ctx: &mut Ctx, note: NoteId) -> Transition {
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    match reader.note_pages(note) {
        Ok(pages) if pages.is_empty() => {
            Transition::Push(Box::new(Notice { title: Text::NoteNotFound, hint: Text::HintReturn }), RefreshMode::Fast)
        }
        Ok(pages) => Transition::Push(Box::new(NotePopup { pages, page: 0 }), RefreshMode::Fast),
        Err(error) => Transition::Error(error),
    }
}

/// The popup of a note over the page of the book.
#[derive(Debug)]
pub(crate) struct NotePopup {
    pages: Vec<PageBuf>,
    page: usize,
}

impl NotePopup {
    /// To the next page of the note, or the one before; the first and last stay.
    fn turn(&mut self, forward: bool) -> Transition {
        let page = if forward { self.page + 1 } else { self.page.wrapping_sub(1) };
        if page < self.pages.len() {
            self.page = page;
            Transition::Redraw(RefreshMode::Fast)
        } else {
            Transition::Stay
        }
    }

    #[cfg(test)]
    pub(crate) fn pages(&self) -> (usize, usize) {
        (self.page, self.pages.len())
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
                    true if self.page + 1 < self.pages.len() => self.turn(true),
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
        reader.draw_note(canvas, &self.pages, self.page)?;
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
