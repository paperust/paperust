//! The screens of the application: what a screen is to the shell ([`Screen`]), what happens
//! to it ([`Event`]), what it asks for in return ([`Transition`]) and the stack the shell keeps
//! them on ([`Nav`]); one module per screen, and the simple full-screen messages.
//!
//! The stacks the screens make: home at the bottom, with the library, the applications (and an
//! application or a network service over them) or the settings (and their pages) over it; with
//! a book open, its page at the bottom, the book menu over it, and the statistics, "Go to" or
//! the settings over the menu. A message, long work and the question about the imported files
//! are alone on the stack.

pub(crate) mod apps;
pub(crate) mod book_menu;
pub(crate) mod go_to;
pub(crate) mod home;
pub(crate) mod import_question;
pub(crate) mod library;
pub(crate) mod links;
pub(crate) mod message;
pub(crate) mod note;
pub(crate) mod reading;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod statistics;

use std::any::Any;

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
use paperust_formats::BookSource;
use paperust_gfx::{Canvas, FontId, Orientation, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, Color, InputEvent};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::firmware_update::FirmwareResult;
use crate::shell::Work;
use crate::transfer::{NetEvent, Service};

/// A screen of the application. The shell keeps the screens on a stack ([`Nav`]): the top one
/// gets the events and draws the frame; what every screen shares, the open book among it, is in
/// the [`Ctx`]. `Any`, so that tests can look inside the screen behind a `dyn Screen`.
pub(crate) trait Screen: Any {
    /// Which screen this is, for what the platform asks of the shell.
    fn kind(&self) -> Kind;

    /// Its name for the log of a board ([`Shell::screen_name`](crate::Shell::screen_name)); a
    /// screen that shares its kind with others has its own.
    fn name(&self) -> &'static str {
        self.kind().name()
    }

    /// Acts on an event; `view` is the frame on the panel, in the orientation it was drawn in,
    /// for the touch areas.
    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition;

    /// Draws the screen into the framebuffer, on a canvas in [`Screen::orientation`]. An error
    /// is shown as a message instead.
    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError>;

    /// How the screen is held: lists stay in portrait, the page of a book turns with the
    /// settings. The shell draws the frame in it, and maps touch points with the orientation
    /// of the frame on the panel.
    fn orientation(&self, _ctx: &Ctx) -> Orientation {
        Orientation::Portrait
    }

    /// The screen is on top again after the one above it left: a list shows its row in the
    /// middle again, home reads its book again.
    fn resume(&mut self, _ctx: &mut Ctx) {}

    /// On a small heap, the second source of a search stays open under this screen: the screen
    /// of the search ([`crate::search::Search::scan`]).
    fn keeps_search_source(&self) -> bool {
        false
    }

    /// Gets ready for the device to sleep: saves what it keeps. False keeps the device awake
    /// with the screen asking what to do; its answer then ends in [`Transition::Sleep`].
    fn prepare_sleep(&mut self, _ctx: &mut Ctx) -> bool {
        true
    }

    /// The service of paperust-net the platform should run while the screen is on top.
    fn service(&self) -> Option<Service> {
        None
    }

    /// The access code the web server asks for while the screen is on top and serves.
    fn web_access_code(&self) -> Option<&str> {
        None
    }

    /// What the screen asks of a book catalog, while [`Screen::service`] is
    /// [`Service::Catalog`].
    fn catalog_request(&self) -> Option<&crate::CatalogRequest> {
        None
    }

    /// The screen keeps the device awake: a joined network or a hotspot is up under it.
    fn keeps_awake(&self) -> bool {
        false
    }

    /// The selected row of a list, for tests.
    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        None
    }
}

/// Which screen is on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Home,
    Library,
    /// The page of the open book.
    Reader,
    BookMenu,
    GoTo,
    Statistics,
    Settings,
    /// A page of the settings: the saved networks, the Calibre password, the firmware update.
    Page,
    Apps,
    /// An application.
    App,
    /// Joining a network for a service, or for the time sync.
    Transfer,
    /// The message of long work, which the shell does.
    Working,
    /// The popup of a note over the page of the book.
    Note,
    /// An error message.
    Message,
    /// A notice over the screen that asked for something it cannot have now.
    Notice,
    ImportQuestion,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Home => "home",
            Kind::Library => "library",
            Kind::Reader => "reader",
            Kind::BookMenu => "book menu",
            Kind::GoTo => "go to",
            Kind::Statistics => "statistics",
            Kind::Settings => "settings",
            Kind::Page => "settings page",
            Kind::Apps => "apps",
            Kind::App => "app",
            Kind::Transfer => "transfer",
            Kind::Working => "working",
            Kind::Note => "note",
            Kind::Message => "message",
            Kind::Notice => "notice",
            Kind::ImportQuestion => "import question",
        }
    }
}

/// What happens to the screen on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    /// A button: pressed, released, repeated or held. Never a short release of Back or
    /// holding Power, which the shell turns into [`Event::Back`] and sleep.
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
    pub(crate) fn is_short(&self, button: Button) -> bool {
        *self == Event::Button(InputEvent::Release { button, long: false })
    }

    /// Up or Down pressed or repeated: a step through a list, down or not.
    pub(crate) fn list_step(&self) -> Option<bool> {
        match *self {
            Event::Button(
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)),
            ) => Some(button == Button::Down),
            _ => None,
        }
    }

    /// A swipe up or down: a screenful of a list, down (the finger going up) or not.
    pub(crate) fn list_page(&self) -> Option<bool> {
        match *self {
            Event::Swipe { from, to } => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                (dx.abs() <= dy.abs()).then_some(dy < 0)
            }
            _ => None,
        }
    }
}

/// What a screen asks of the shell after an event. Every change of screen is drawn with a half
/// refresh, unless it says otherwise: [`Transition::Push`] gives its own, [`Transition::Start`]
/// draws with a full one as every start does, and [`Transition::Work`] shows its message with a
/// fast one.
pub(crate) enum Transition {
    /// Nothing to show.
    Stay,
    /// Draw the screen again with this refresh.
    Redraw(RefreshMode),
    /// Open a screen over this one, drawn with this refresh.
    Push(Box<dyn Screen>, RefreshMode),
    /// Open a screen in place of this one, drawn with this refresh.
    Replace(Box<dyn Screen>, RefreshMode),
    /// Back to the screen below.
    Pop,
    /// Back to the screen at the bottom: the page of the open book.
    PopToRoot,
    /// The page of the book turned, or to the neighbouring chapter: drawn with the refresh of
    /// the shell's count of turns.
    Turned { chapter: bool },
    /// Home again, its book read again.
    Home,
    /// The library over home: at its top folder, or where it was left.
    Library { top: bool },
    /// Open a book, chosen at home or in the library.
    OpenBook { source: BookSource },
    /// An error message instead of the screen; the open book closes.
    Error(AppError),
    /// Long work announced by a message, which the shell does.
    Work(Work),
    /// Sleep now: asked for before, refused by [`Screen::prepare_sleep`], and ready now.
    Sleep,
    /// Start again from home, as after waking: the question at the start was answered.
    Start,
}

/// How a drawn frame goes to the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawn {
    /// With the refresh the shell asked for.
    Frame,
    /// With a full refresh, whatever was asked: the screen changed all over.
    Full,
    /// A page with anti-aliased text: the framebuffer holds its black-and-white plane, and the
    /// platform asks for the gray ones ([`crate::Action::RefreshGray`]).
    Gray { pictures: bool },
}

/// The stack of screens: never empty, so there is always a screen on top.
pub(crate) struct Nav {
    bottom: Box<dyn Screen>,
    above: Vec<Box<dyn Screen>>,
}

impl Nav {
    pub(crate) fn new(bottom: Box<dyn Screen>) -> Self {
        Self { bottom, above: Vec::new() }
    }

    pub(crate) fn top(&self) -> &dyn Screen {
        self.above.last().unwrap_or(&self.bottom).as_ref()
    }

    pub(crate) fn top_mut(&mut self) -> &mut dyn Screen {
        self.above.last_mut().unwrap_or(&mut self.bottom).as_mut()
    }

    pub(crate) fn push(&mut self, screen: Box<dyn Screen>) {
        self.above.push(screen);
    }

    /// The screen whose service and radio the platform runs: the one on top, or the one
    /// under the notices over it ([`Kind::Notice`]).
    pub(crate) fn active(&self) -> &dyn Screen {
        let above = self.above.iter().rev().find(|screen| screen.kind() != Kind::Notice);
        above.unwrap_or(&self.bottom).as_ref()
    }

    /// [`Nav::active`], to change.
    pub(crate) fn active_mut(&mut self) -> &mut dyn Screen {
        let above = self.above.iter_mut().rev().find(|screen| screen.kind() != Kind::Notice);
        above.unwrap_or(&mut self.bottom).as_mut()
    }

    /// Drops the screen on top; the one at the bottom stays.
    pub(crate) fn pop(&mut self) {
        self.above.pop();
    }

    /// Drops every screen but the one at the bottom.
    pub(crate) fn pop_to_root(&mut self) {
        self.above.clear();
    }

    /// True if a screen of this kind is anywhere on the stack.
    pub(crate) fn holds(&self, kind: Kind) -> bool {
        std::iter::once(&self.bottom).chain(&self.above).any(|screen| screen.kind() == kind)
    }
}

/// Draws a short centred message with a hint below it, in portrait like every screen but the
/// page of a book.
pub(crate) fn draw_message(canvas: &mut Canvas, title: &str, hint: &str) {
    debug_assert_eq!(canvas.orientation(), Orientation::Portrait);
    canvas.clear_screen(Color::White);
    let centre = |view: &View, font: FontId, text: &str, style: Style| {
        (view.screen_width() - view.text_width(font, text, style)) / 2
    };
    let y = canvas.screen_height() / 2 - canvas.line_height(builtin::READER_LARGE);
    let x = centre(canvas, builtin::READER_LARGE, title, Style::Bold);
    canvas.draw_text(builtin::READER_LARGE, x, y, title, true, Style::Bold);
    let x = centre(canvas, builtin::UI, hint, Style::Regular);
    canvas.draw_text(builtin::UI, x, y + canvas.line_height(builtin::READER_LARGE) + 8, hint, true, Style::Regular);
}

/// The message of long work with a bar of how far it got: `done` of `total` parts.
pub(crate) fn draw_working(
    canvas: &mut Canvas,
    theme: &paperust_ui::Theme,
    title: &str,
    hint: &str,
    (done, total): (u64, u64),
) {
    draw_message(canvas, title, hint);
    let y = canvas.screen_height() / 2 + canvas.line_height(builtin::UI) + 24;
    // The bar counts in thousandths, which any size of book fits.
    let done = done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0) as i32;
    paperust_ui::draw_progress(canvas, theme, y, done, 1000);
}
