//! Mini-applications (`src/apps`, `MiniApps.h` in C++): small programs opened from the Apps
//! screen, which own the screen until they leave. Each keeps its saves in
//! `/.config/paperust/apps/`.

pub mod game2048;

use std::path::Path;

use paperust_hal::storage::Storage;
use paperust_platform::{Button, InputEvent};

use crate::screens::{Event, Screen};
use crate::strings::Language;

/// Input an application gets, in the terms of the C++ buttons: [`input`] maps the events of
/// its screen onto them (a short Power press is `Center`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppInput {
    Up,
    Down,
    Left,
    Right,
    Center,
    Back,
    /// A tap at a point of the screen.
    Tap {
        x: i32,
        y: i32,
    },
    /// A swipe from a point of the screen; `direction` is one of the four arrows.
    Swipe {
        direction: AppDirection,
        x: i32,
        y: i32,
    },
}

/// The direction of a swipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppDirection {
    Left,
    Up,
    Down,
    Right,
}

/// What an application knows of the device.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// The card, with the reader's data folder on it.
    pub storage: &'a dyn Storage,
    pub data_root: &'a Path,
    pub language: Language,
    pub has_touch: bool,
    pub theme: &'a paperust_ui::Theme,
}

/// The input of an application from an event of its screen: the buttons of the board, the
/// Back key, a tap, and a swipe as an arrow from where it started, as in C++.
pub(crate) fn input(event: &Event) -> Option<AppInput> {
    let short = |button| event.is_short(button);
    Some(match *event {
        Event::Button(InputEvent::Press(Button::Up)) => AppInput::Up,
        Event::Button(InputEvent::Press(Button::Down)) => AppInput::Down,
        Event::Button(InputEvent::Press(Button::Left)) => AppInput::Left,
        Event::Button(InputEvent::Press(Button::Right)) => AppInput::Right,
        _ if short(Button::Power) || short(Button::Confirm) => AppInput::Center,
        Event::Back => AppInput::Back,
        Event::Tap { x, y } => AppInput::Tap { x, y },
        Event::Swipe { from, to } => {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let direction = match (dx.abs() > dy.abs(), dx < 0, dy < 0) {
                (true, true, _) => AppDirection::Left,
                (true, false, _) => AppDirection::Right,
                (false, _, true) => AppDirection::Up,
                (false, _, false) => AppDirection::Down,
            };
            AppInput::Swipe { direction, x: from.0, y: from.1 }
        }
        _ => return None,
    })
}

/// The applications of the Apps screen, in its order.
pub const APPS: &[&str] = &["2048"];

/// Starts the application `index` of [`APPS`].
pub(crate) fn start(index: usize, context: &Context, seed: u64) -> Option<Box<dyn Screen>> {
    match index {
        0 => Some(Box::new(game2048::Game2048App::enter(context, seed))),
        _ => None,
    }
}

/// A small generator of random numbers (xorshift64*), for games: the C++ firmware takes
/// `esp_random`.
#[derive(Debug, Clone)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        // Any seed but zero; mixed so that close seeds differ at once.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
}

/// Writes `data` to `path` so that a power loss leaves the old or the new save (see
/// [`Storage::write_durable`]).
pub(crate) fn publish(storage: &dyn Storage, path: &Path, data: &[u8]) -> bool {
    storage.write_durable(path, data).is_ok()
}

/// Removes a save, its temporary file and its backup. False when one stays.
pub(crate) fn remove_save(storage: &dyn Storage, path: &Path) -> bool {
    storage.remove_durable(path).is_ok()
}

/// Reads a save of at most `limit` bytes: `None` when missing, `Some(Err)` when unreadable or
/// too long.
pub(crate) fn read_save(storage: &dyn Storage, path: &Path, limit: u64) -> Option<Result<Vec<u8>, ()>> {
    use std::io::Read;
    let file = match storage.open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(Err(())),
    };
    let mut data = Vec::new();
    match file.take(limit + 1).read_to_end(&mut data) {
        Ok(_) if data.len() as u64 <= limit => Some(Ok(data)),
        _ => Some(Err(())),
    }
}
