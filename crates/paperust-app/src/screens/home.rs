//! Home: the card of the last book with its cover, and four buttons: Read, Library, Apps,
//! Settings. A short Power press reads the book (opens the library without one), Down opens the
//! library, Up the settings, holding Down the applications, Back reads the book; a tap works on
//! the buttons and on the card.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::HomeHit;

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::apps::Apps;
use crate::screens::settings::SettingsScreen;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};

/// The home screen; its book is [`Ctx::home`], read when home is entered.
#[derive(Debug)]
pub(crate) struct Home;

impl Home {
    /// Acts on a button of the home screen.
    pub(crate) fn choice(hit: HomeHit, ctx: &mut Ctx) -> Transition {
        match hit {
            HomeHit::Read => match ctx.home.as_ref() {
                Some(book) => Transition::OpenBook { source: book.source.clone(), from_home: true },
                None => Transition::Stay,
            },
            HomeHit::Browse => Transition::Library { top: true },
            HomeHit::Apps => Transition::Push(Box::new(Apps::at(1)), RefreshMode::Half),
            HomeHit::Settings => Transition::Push(Box::new(SettingsScreen::open(ctx)), RefreshMode::Half),
            HomeHit::None => Transition::Stay,
        }
    }
}

impl Screen for Home {
    fn kind(&self) -> Kind {
        Kind::Home
    }

    fn event(&mut self, event: Event, renderer: &Renderer, ctx: &mut Ctx) -> Transition {
        let hit = match event {
            _ if event.is_short(Button::Power) => {
                if ctx.home.is_some() {
                    HomeHit::Read
                } else {
                    HomeHit::Browse
                }
            }
            Event::Button(InputEvent::Release { button: Button::Down, long: false }) => HomeHit::Browse,
            Event::Button(InputEvent::Release { button: Button::Up, long: false }) => HomeHit::Settings,
            // Three buttons have no key of their own for Apps: holding Down opens them.
            Event::Button(InputEvent::LongPress(Button::Down)) => HomeHit::Apps,
            Event::Back => HomeHit::Read,
            Event::Tap { x, y } => {
                let (width, height) = (renderer.screen_width(), renderer.screen_height());
                ctx.home_view(ctx.settings.language()).hit_test(x, y, width, height)
            }
            _ => return Transition::Stay,
        };
        Home::choice(hit, ctx)
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        ctx.draw_home(renderer);
        Ok(Drawn::Frame)
    }

    /// Home again from the screen over it: the newest recent book may have changed.
    fn resume(&mut self, ctx: &mut Ctx) {
        ctx.load_home();
    }
}
