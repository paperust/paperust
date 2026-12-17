//! The screens of the application: what a screen is to the shell ([`Screen`]), what happens
//! to it ([`Event`]) and what it asks for in return ([`Transition`]), and the simple
//! full-screen messages.

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_platform::{Color, InputEvent};

use crate::ctx::Ctx;
use crate::firmware_update::FirmwareResult;
use crate::transfer::NetEvent;

/// A screen of the application. The shell keeps the screens on a stack: the top one gets the
/// events and draws the frame; what every screen shares is in the [`Ctx`].
pub(crate) trait Screen: std::fmt::Debug {
    /// Acts on an event; `renderer` is the screen as drawn last, for the touch areas.
    fn event(&mut self, event: Event, renderer: &Renderer, ctx: &mut Ctx) -> Transition;

    /// Draws the screen into the framebuffer. An error is shown as a message instead.
    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, String>;

    /// Gets ready for the device to sleep: saves what it keeps. False keeps the device awake
    /// with the screen asking what to do; its answer then ends in [`Transition::Sleep`].
    fn prepare_sleep(&mut self, _ctx: &mut Ctx) -> bool {
        true
    }
}

/// What happens to the screen on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    /// A button: pressed, released, repeated or held. Never the Back key or holding Power,
    /// which the shell turns into [`Event::Back`] and sleep.
    Button(InputEvent),
    /// The Back key: the touch key below the screen.
    Back,
    /// A tap at a point of the screen, in logical coordinates.
    Tap { x: i32, y: i32 },
    /// A swipe between two points of the screen, in logical coordinates.
    Swipe { from: (i32, i32), to: (i32, i32) },
    /// News from the radio.
    Net(NetEvent),
    /// `done` of the `total` bytes of a firmware update are written.
    FirmwareProgress { done: u64, total: u64 },
    /// The firmware update ended.
    FirmwareFinished(FirmwareResult),
}

impl Event {
    /// A short press of `button`: its release before it was held.
    pub(crate) fn is_short(&self, button: paperust_platform::Button) -> bool {
        *self == Event::Button(InputEvent::Release { button, long: false })
    }
}

/// What a screen asks of the shell after an event.
#[derive(Debug)]
pub(crate) enum Transition {
    /// Nothing to show.
    Stay,
    /// Draw the screen again with this refresh.
    Redraw(RefreshMode),
    /// Back to the screen below, which is drawn with a half refresh.
    Pop,
    /// Sleep now: asked for before, refused by [`Screen::prepare_sleep`], and ready now.
    Sleep,
}

/// How a drawn frame goes to the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// With the refresh the shell asked for.
    Frame,
    /// With a full refresh, whatever was asked: the screen changed all over.
    Full,
}

/// Draws a short centred message with a hint below it, in portrait like every screen but the
/// page of a book.
pub(crate) fn draw_message(renderer: &mut Renderer, title: &str, hint: &str) {
    renderer.set_orientation(Orientation::Portrait);
    renderer.clear_screen(Color::White);
    let centre = |renderer: &Renderer, font: i32, text: &str, style: Style| {
        (renderer.screen_width() - renderer.text_width(font, text, style)) / 2
    };
    let y = renderer.screen_height() / 2 - renderer.line_height(builtin::READER_LARGE);
    let x = centre(renderer, builtin::READER_LARGE, title, Style::Bold);
    renderer.draw_text(builtin::READER_LARGE, x, y, title, true, Style::Bold);
    let x = centre(renderer, builtin::UI, hint, Style::Regular);
    renderer.draw_text(builtin::UI, x, y + renderer.line_height(builtin::READER_LARGE) + 8, hint, true, Style::Regular);
}

/// The message of long work with a bar of how far it got: `done` of `total` parts.
pub(crate) fn draw_working(renderer: &mut Renderer, title: &str, hint: &str, (done, total): (u64, u64)) {
    draw_message(renderer, title, hint);
    let y = renderer.screen_height() / 2 + renderer.line_height(builtin::UI) + 24;
    // The bar counts in thousandths, which any size of book fits.
    let done = done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0) as i32;
    paperust_ui::draw_progress(renderer, &paperust_ui::Theme::light(), y, done, 1000);
}
