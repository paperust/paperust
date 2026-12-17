//! The reading statistics of the open book: progress, time read, sessions and pages turned. Any
//! press of Power, a tap or Back returns to the book menu.

use std::fmt::Write;

use paperust_gfx::Renderer;
use paperust_platform::Button;
use paperust_ui::{ListState, Row, RowSource};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::stats;
use crate::strings::Text;

/// The rows: "Back", then a figure of the book with its value.
struct Figures<'a> {
    labels: [&'a str; 5],
    record: stats::Record,
    units: [&'a str; 3],
    russian: bool,
}

impl RowSource for Figures<'_> {
    fn len(&self) -> usize {
        self.labels.len()
    }

    fn row(&self, index: usize, row: &mut Row) {
        row.label.push_str(self.labels.get(index).copied().unwrap_or_default());
        let record = &self.record;
        let note = &mut row.note;
        let _ = match index {
            1 => match record.progress {
                Some(percent) => write!(note, "{percent}%"),
                None => write!(note, "—"),
            },
            2 => write!(note, "{}", stats::format_duration(record.seconds, self.units, self.russian)),
            3 => write!(note, "{}", record.sessions),
            4 => write!(note, "{}", record.pages),
            _ => Ok(()),
        };
    }
}

/// The statistics, over the book menu.
#[derive(Debug)]
pub(crate) struct Statistics {
    list: ListState,
}

impl Statistics {
    pub(crate) fn new() -> Self {
        Self { list: ListState::at(0) }
    }
}

impl Screen for Statistics {
    fn kind(&self) -> Kind {
        Kind::Statistics
    }

    fn event(&mut self, event: Event, _: &Renderer, _: &mut Ctx) -> Transition {
        match event {
            Event::Back | Event::Tap { .. } => Transition::Pop,
            _ if event.is_short(Button::Power) => Transition::Pop,
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref() else { return Ok(Drawn::Frame) };
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        let live = ctx.session.snapshot(ctx.now_ms);
        let record = ctx.stats.find(reader.source()).unwrap_or_default().with_live(&live);
        let units = [t(Text::SecondsUnit), t(Text::MinutesUnit), t(Text::HoursUnit)];
        let rows = Figures {
            labels: [Text::Back, Text::Progress, Text::TimeRead, Text::Sessions, Text::PagesTurned].map(t),
            record,
            units,
            russian: language == crate::strings::Language::Russian,
        };
        self.list.draw(renderer, &ctx.theme, &reader.source().name(), &rows, "", t(Text::HintReturn));
        Ok(Drawn::Frame)
    }
}
