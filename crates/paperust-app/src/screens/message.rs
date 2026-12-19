//! The messages: an error message and the message of long work, which are alone on the stack,
//! the shell drawing the latter with its progress as the work goes on, and a notice over a screen.

use paperust_gfx::{Canvas, View};
use paperust_platform::{Button, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition, draw_message};
use crate::strings::Text;

/// Where an error message returns to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Return {
    /// Home, where the book that did not open was chosen.
    Home,
    /// The library, where it was left.
    Library,
}

/// An error message under "Cannot read", in the language of the interface; Up, Down, Power, a
/// tap or Back returns to where it says.
#[derive(Debug)]
pub(crate) struct Message {
    pub(crate) error: AppError,
    pub(crate) back: Return,
}

impl Screen for Message {
    fn kind(&self) -> Kind {
        Kind::Message
    }

    fn event(&mut self, event: Event, _: &View, _: &mut Ctx) -> Transition {
        let leave = match event {
            Event::Button(InputEvent::Press(Button::Up | Button::Down)) | Event::Back | Event::Tap { .. } => true,
            _ => event.is_short(Button::Power),
        };
        match (leave, self.back) {
            (false, _) => Transition::Stay,
            (true, Return::Home) => Transition::Home,
            (true, Return::Library) => Transition::Library { top: false },
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let language = ctx.settings.language();
        draw_message(canvas, Text::CannotRead.get(language), &self.error.message(language));
        Ok(Drawn::Frame)
    }
}

/// The message of long work, which [`crate::Shell`] does before it reads the next event.
#[derive(Debug)]
pub(crate) struct Working;

impl Screen for Working {
    fn kind(&self) -> Kind {
        Kind::Working
    }

    fn event(&mut self, _: Event, _: &View, _: &mut Ctx) -> Transition {
        Transition::Stay
    }

    /// The message stays as the shell drew it, with its progress.
    fn draw(&mut self, _: &mut Canvas, _: &mut Ctx) -> Result<Drawn, AppError> {
        Ok(Drawn::Frame)
    }
}

/// A notice over the screen that asked for what it cannot have now: a second network service
/// while one runs. Up, Down, Power, a tap or Back returns to that screen.
#[derive(Debug)]
pub(crate) struct Notice {
    pub(crate) title: Text,
    pub(crate) hint: Text,
}

impl Screen for Notice {
    fn kind(&self) -> Kind {
        Kind::Notice
    }

    fn event(&mut self, event: Event, _: &View, _: &mut Ctx) -> Transition {
        match event {
            Event::Button(InputEvent::Press(Button::Up | Button::Down)) | Event::Back | Event::Tap { .. } => {
                Transition::Pop
            }
            _ if event.is_short(Button::Power) => Transition::Pop,
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let language = ctx.shown_settings().language();
        draw_message(canvas, self.title.get(language), self.hint.get(language));
        Ok(Drawn::Frame)
    }
}
