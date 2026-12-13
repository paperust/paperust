//! Mini-applications (`src/apps`, `MiniApps.h` in C++): small programs opened from the Apps
//! screen, which own the screen until they leave. Each keeps its saves in
//! `/.config/paperust/apps/`.

pub mod game2048;

use std::path::Path;

use paperust_gfx::Renderer;
use paperust_platform::RefreshMode;

use crate::strings::Language;

/// Input an application gets, in the terms of the C++ buttons: the shell maps the buttons of
/// the board onto them (a short Power press is `Center`).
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

/// What the shell does after an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    Nothing,
    Redraw,
    /// Leave for the Apps screen; the application has saved what it keeps.
    Exit,
    /// Go to sleep, which was refused before because the save failed and is now done or
    /// given up.
    Sleep,
}

/// What an application knows of the device.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub data_root: &'a Path,
    pub language: Language,
    pub has_touch: bool,
}

/// A mini-application (`miniapps::App`).
pub trait MiniApp: std::fmt::Debug {
    /// `renderer` is the screen as last drawn, for the touch areas.
    fn handle(&mut self, input: AppInput, renderer: &Renderer, context: &Context) -> AppAction;
    /// Draws the screen and tells how to refresh the panel.
    fn draw(&mut self, renderer: &mut Renderer, context: &Context) -> RefreshMode;
    /// Saves before the device sleeps (`prepareExit` to sleep). False keeps the device awake
    /// with the application asking what to do; its answer then ends in [`AppAction::Sleep`].
    fn prepare_sleep(&mut self, context: &Context) -> bool;
}

/// The applications of the Apps screen, in its order.
pub const APPS: &[&str] = &["2048"];

/// Starts the application `index` of [`APPS`].
pub fn start(index: usize, context: &Context, seed: u64) -> Option<Box<dyn MiniApp>> {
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

/// Writes `data` to `path` through a temporary file, keeping the previous file as `.bak` until
/// the new one is in place (`publishCheckedFile`).
pub(crate) fn publish(path: &Path, data: &[u8]) -> bool {
    let Some(dir) = path.parent() else { return false };
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let temporary = path.with_extension("tmp");
    let backup = path.with_extension("bak");
    if std::fs::write(&temporary, data).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    if path.exists() {
        let _ = std::fs::remove_file(&backup);
        if std::fs::rename(path, &backup).is_err() {
            let _ = std::fs::remove_file(&temporary);
            return false;
        }
    }
    if std::fs::rename(&temporary, path).is_err() {
        let _ = std::fs::rename(&backup, path);
        return false;
    }
    let _ = std::fs::remove_file(&backup);
    true
}

/// Removes a save, its temporary file and its backup. False when one stays.
pub(crate) fn remove_save(path: &Path) -> bool {
    [path.with_extension("tmp"), path.with_extension("bak"), path.to_path_buf()].iter().all(|file| {
        match std::fs::remove_file(file) {
            Ok(()) => true,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    })
}

/// Reads a save of at most `limit` bytes: `None` when missing, `Some(Err)` when unreadable or
/// too long.
pub(crate) fn read_save(path: &Path, limit: u64) -> Option<Result<Vec<u8>, ()>> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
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
