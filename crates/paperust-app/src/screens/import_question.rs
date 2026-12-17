//! Whether to erase the PapyriX files imported at the first start, asked before anything else
//! until it is answered: "Yes" or "No" ("No" comes selected); Back keeps the files, as "No"
//! does. Either answer is final, and the start the question held up goes on.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Button, Color, InputEvent};
use paperust_ui::Dialog;

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::{Language, Text};

/// What the question says.
pub(crate) fn question(language: Language) -> Dialog<'static> {
    let t = |text: Text| text.get(language);
    Dialog {
        title: t(Text::ImportedFromPapyrix),
        message: t(Text::ErasePapyrixFiles),
        yes: t(Text::Yes),
        no: t(Text::No),
    }
}

/// The question, with "Yes" selected or not.
#[derive(Debug)]
pub(crate) struct ImportQuestion {
    pub(crate) yes: bool,
}

impl ImportQuestion {
    fn answer(ctx: &mut Ctx, erase: bool) -> Transition {
        crate::import::answer(&*ctx.storage, &ctx.sd_root, &ctx.data_root, erase);
        ctx.import_answered = true;
        Transition::Start
    }
}

impl Screen for ImportQuestion {
    fn kind(&self) -> Kind {
        Kind::ImportQuestion
    }

    fn event(&mut self, event: Event, renderer: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            Event::Button(InputEvent::Press(button @ (Button::Up | Button::Left | Button::Down | Button::Right))) => {
                self.yes = matches!(button, Button::Up | Button::Left);
                Transition::Redraw(RefreshMode::Fast)
            }
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => {
                ImportQuestion::answer(ctx, self.yes)
            }
            Event::Back => ImportQuestion::answer(ctx, false),
            Event::Tap { x, y } => match question(ctx.settings.language()).answer_at(renderer, &ctx.theme, x, y) {
                Some(erase) => ImportQuestion::answer(ctx, erase),
                None => Transition::Stay,
            },
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        renderer.clear_screen(Color::White);
        question(ctx.settings.language()).draw(renderer, &ctx.theme, self.yes);
        Ok(Drawn::Frame)
    }
}
