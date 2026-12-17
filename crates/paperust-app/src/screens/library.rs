//! The library: the browser of the books folder. Up and Down move the selection, a short Power
//! press or a tap opens it, a swipe up or down scrolls by a screenful; Back goes up a folder,
//! and home from the top.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::Button;

use crate::browser::Opened;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};

/// The library on the screen; the browser itself is [`Ctx::browser`], which keeps its folder
/// while a book is read.
#[derive(Debug)]
pub(crate) struct Library;

impl Library {
    fn open_selected(ctx: &mut Ctx) -> Transition {
        match ctx.browser.open_selected() {
            Opened::Nothing => Transition::Stay,
            Opened::Folder => Transition::Redraw(RefreshMode::Fast),
            Opened::Failed(message) => Transition::Error(message),
            Opened::Book(source) => Transition::OpenBook { source, from_home: false },
        }
    }
}

impl Screen for Library {
    fn kind(&self) -> Kind {
        Kind::Library
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        let moved = match event {
            _ if event.is_short(Button::Power) => return Library::open_selected(ctx),
            Event::Tap { y, .. } => {
                if !ctx.browser.select_at(y) {
                    return Transition::Stay;
                }
                return Library::open_selected(ctx);
            }
            // Up a folder; home from the top of the library.
            Event::Back => {
                if !ctx.browser.go_up() {
                    return Transition::Pop;
                }
                true
            }
            _ => match (event.list_step(), event.list_page()) {
                (Some(down), _) => ctx.browser.step(down),
                // Sliding a list up brings the rows below.
                (_, Some(down)) => ctx.browser.page(down),
                _ => false,
            },
        };
        if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        ctx.browser.draw(renderer, &ctx.footer, ctx.settings.language());
        Ok(Drawn::Frame)
    }
}
