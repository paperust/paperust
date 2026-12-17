//! "Go to": the place in the open book to go to, in percent of its pages, from 0 % to 100 % in
//! steps of [`GO_TO_STEP_PERCENT`]. The percents need all the pages, so the book is laid out to
//! its end first.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::Button;

use crate::ctx::{Ctx, note_progress};
use crate::error::AppError;
use crate::list::{ListState, Row};
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::Text;

/// Rows of the "Go to" screen: 0 % to 100 % in steps of this many percent.
const GO_TO_STEP_PERCENT: usize = 5;
pub(crate) const GO_TO_ROWS: usize = 100 / GO_TO_STEP_PERCENT + 1;

/// The "Go to" screen, over the book menu.
#[derive(Debug)]
pub(crate) struct GoTo {
    list: ListState,
}

impl GoTo {
    /// The screen of the open book laid out to its end, on the row of the current page.
    pub(crate) fn open(ctx: &mut Ctx) -> Result<Self, AppError> {
        // Opened from the book menu, over the open book: never without one.
        debug_assert!(ctx.book.is_some());
        let Some(reader) = ctx.book.as_deref_mut() else { return Err(AppError::NoBook) };
        reader.lay_out_all()?;
        let row = (reader.percent() + GO_TO_STEP_PERCENT / 2) / GO_TO_STEP_PERCENT;
        Ok(Self { list: ListState::at(row.min(GO_TO_ROWS - 1)) })
    }

    /// Goes to a row: the page of the book at its percent.
    fn choose(ctx: &mut Ctx, selected: usize) -> Transition {
        let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
        if selected >= GO_TO_ROWS {
            return Transition::Stay;
        }
        let before = reader.page_index();
        match reader.go_to_percent(selected * GO_TO_STEP_PERCENT) {
            Ok(()) => {
                reader.save_position();
                if reader.page_index() != before {
                    ctx.session.on_activity(ctx.now_ms, false);
                }
                note_progress(&mut ctx.session, reader);
                Transition::PopToRoot
            }
            Err(message) => Transition::Error(message),
        }
    }
}

impl Screen for GoTo {
    fn kind(&self) -> Kind {
        Kind::GoTo
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => GoTo::choose(ctx, self.list.selected),
            // Back to the book menu.
            Event::Back => Transition::Pop,
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    GoTo::choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, GO_TO_ROWS),
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref() else { return Ok(Drawn::Frame) };
        let t = |text: Text| text.get(ctx.settings.language());
        let rows: Vec<Row> = (0..GO_TO_ROWS)
            .map(|row| {
                let percent = row * GO_TO_STEP_PERCENT;
                Row::with_note(format!("{percent} %"), format!("{}", reader.page_at_percent(percent) + 1))
            })
            .collect();
        self.list.draw(renderer, t(Text::GoTo), &rows, "", t(Text::HintGo));
        Ok(Drawn::Frame)
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
