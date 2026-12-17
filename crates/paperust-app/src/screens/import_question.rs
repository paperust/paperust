//! Whether to erase the PapyriX files imported at the first start, asked before anything else
//! until it is answered: "Yes" or "No" ("No" comes selected); Back keeps the files, as "No"
//! does. Either answer is final, and the start the question held up goes on.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Button, Color, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::strings::Text;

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
            Event::Tap { x, y } => {
                let theme = paperust_ui::Theme::light();
                let message = Text::ErasePapyrixFiles.get(ctx.settings.language());
                let layout = paperust_ui::confirmation_dialog_bounds(renderer, &theme, message);
                match layout.choices.iter().position(|choice| choice.contains(x, y)) {
                    Some(choice) => ImportQuestion::answer(ctx, choice == 0),
                    None => Transition::Stay,
                }
            }
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let t = |text: Text| text.get(ctx.settings.language());
        renderer.clear_screen(Color::White);
        paperust_ui::draw_dialog(
            renderer,
            &paperust_ui::Theme::light(),
            t(Text::ImportedFromPapyrix),
            t(Text::ErasePapyrixFiles),
            if self.yes { 0 } else { 1 },
            t(Text::Yes),
            t(Text::No),
        );
        Ok(Drawn::Frame)
    }
}
