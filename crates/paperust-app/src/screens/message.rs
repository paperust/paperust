//! The screens that are alone on the stack and draw nothing of their own: an error message and
//! the message of long work, both drawn by the shell when they come.

use paperust_gfx::Renderer;
use paperust_platform::{Button, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};

/// An error message; Up, Down, Power, a tap or Back returns to the library, or home if the book
/// was opened there.
#[derive(Debug)]
pub(crate) struct Message {
    pub(crate) home: bool,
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
        match leave {
            false => Transition::Stay,
            true if self.home => Transition::Home,
            true => Transition::Library { top: false },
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
