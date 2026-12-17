//! The reading statistics of the open book: progress, time read, sessions and pages turned. Any
//! press of Power, a tap or Back returns to the book menu.

use paperust_gfx::Renderer;
use paperust_platform::Button;

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::list::{ListState, Row};
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::stats;
use crate::strings::Text;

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
        let rows = [
            Row::new(t(Text::Back)),
            Row::with_note(
                t(Text::Progress),
                record.progress.map_or_else(|| "—".to_string(), |percent| format!("{percent}%")),
            ),
            Row::with_note(
                t(Text::TimeRead),
                stats::format_duration(record.seconds, units, language == crate::strings::Language::Russian),
            ),
            Row::with_note(t(Text::Sessions), format!("{}", record.sessions)),
            Row::with_note(t(Text::PagesTurned), format!("{}", record.pages)),
        ];
        self.list.draw(renderer, &reader.source().name(), &rows, "", t(Text::HintReturn));
        Ok(Drawn::Frame)
    }
}
