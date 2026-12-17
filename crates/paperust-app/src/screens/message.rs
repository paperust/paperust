//! The screens that are alone on the stack and draw nothing of their own: an error message and
//! the message of long work, both drawn by the shell when they come.

use paperust_gfx::Renderer;
use paperust_platform::{Button, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};

/// Where an error message returns to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Return {
    /// Home, where the book that did not open was chosen.
    Home,
    /// The library, where it was left.
    Library,
}

/// An error message; Up, Down, Power, a tap or Back returns to where it says.
#[derive(Debug)]
pub(crate) struct Message {
    pub(crate) back: Return,
}

impl Screen for Message {
    fn kind(&self) -> Kind {
        Kind::Message
    }

    fn event(&mut self, event: Event, _: &Renderer, _: &mut Ctx) -> Transition {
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

    /// The message stays as the shell drew it.
    fn draw(&mut self, _: &mut Renderer, _: &mut Ctx) -> Result<Drawn, AppError> {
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

    fn event(&mut self, _: Event, _: &Renderer, _: &mut Ctx) -> Transition {
        Transition::Stay
    }

    /// The message stays as the shell drew it, with its progress.
    fn draw(&mut self, _: &mut Renderer, _: &mut Ctx) -> Result<Drawn, AppError> {
        Ok(Drawn::Frame)
    }
}
