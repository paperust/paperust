//! Application logic shared by the simulator and the firmware.
//!
//! [`Shell`] is the application: a file browser and a reader for the supported book formats. The platform feeds
//! it each [`Step`] (button events, the time, news from the radio) and carries out the
//! [`Effect`]s it returns: frames to show, requests to the radio, a firmware update.

mod apps;
pub mod book;
mod browser;
mod calibre_password;
mod catalog;
mod catalogs;
mod clock_sleep;
mod ctx;
mod error;
mod firmware_update;
mod fonts;
mod hyphen;
mod import;
mod library;
mod networks;
mod note_index;
mod page_store;
/// The page cache read from damaged files, for the fuzz target `book_pages`.
#[doc(hidden)]
pub use page_store::read_page_files as fuzz_page_files;
mod reader;
mod screens;
mod search;
pub mod secrets;
mod settings;
/// The text of `settings.txt` and its time zone, read from `text`, for the fuzz target
/// `settings`.
#[doc(hidden)]
pub fn fuzz_settings(text: &str) -> (String, Zone) {
    let settings = settings::Settings::parse(text);
    (settings.text(), settings.time_zone())
}
mod shell;
mod sleep_image;
mod stats;
#[cfg(test)]
mod storage_tests;
mod strings;
mod time_zone;
mod transfer;
pub mod wifi;

use std::ops::ControlFlow;

use paperust_hal::RefreshMode;
use paperust_hal::storage::{Kind, Storage};
use paperust_platform::InputEvent;

pub use calibre_password::CalibrePassword;
pub use catalog::CatalogRequest;
pub use catalogs::Catalog;
pub use clock_sleep::{ClockFrame, FRAME_WORDS, draw_clock_frame, next_minute_delay};
pub use firmware_update::{
    FORCED_FILE as FORCED_FIRMWARE_FILE, FirmwareResult, ForcedEnd, UNSIGNED_HOLD_MS, UpdateRequest, forced_end,
};
/// Where and how the reader reads font families from the card, for the web server that takes
/// them.
pub use fonts::{
    BOLD as BOLD_FONT_FILE, FONTS_DIR, MAX_FAMILIES as MAX_FONT_FAMILIES, MAX_FONT_BYTES,
    MAX_NAME_BYTES as MAX_FONT_NAME_BYTES, REGULAR as REGULAR_FONT_FILE,
};
/// The pattern files of hyphenation from the card (G9), for the layouts of a book.
pub use hyphen::{CardPatterns, EXTENSION as HYPHEN_EXTENSION, HYPHEN_DIR};
pub use reader::LayoutThread;
pub use shell::Shell;
/// Where the reader reads the custom sleep image, for the web server that takes it.
pub use sleep_image::{
    FRAME_FILE as SLEEP_FRAME_FILE, IMAGE_FILE as SLEEP_IMAGE_FILE, SLEEP_DIR, STAMP_FILE as SLEEP_STAMP_FILE,
};
pub use time_zone::Zone;
pub use transfer::{
    CalibreFailure, CalibreStatus, HOTSPOT_SSID, LOCALSEND_ALIAS, LOCALSEND_FOLDER, LocalSendStatus, MAX_SCANNED,
    NetEvent, NetRequest, PRINTER_FOLDER, PRINTER_PORT, PrinterStatus, ReleaseFailure, ReleaseStatus, ScannedNetwork,
    Service, TimeStatus,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_data_folder_moves() {
        let root = std::env::temp_dir().join(format!("paperust-old-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".paperust/cache/book")).unwrap();
        std::fs::write(root.join(".paperust/last-book.txt"), "a.txt").unwrap();
        std::fs::write(root.join(".paperust/cache/book/pages.bin"), "pages").unwrap();
        migrate_old_data(&paperust_hal::storage::StdStorage, &root);
        assert!(!root.join(".paperust").exists());
        assert_eq!(std::fs::read_to_string(root.join(DATA_DIR).join("last-book.txt")).unwrap(), "a.txt");
        assert!(root.join(DATA_DIR).join("cache/book/pages.bin").is_file());

        // Both folders: what the new one lacks moves, what it has stays new.
        std::fs::create_dir_all(root.join(".paperust")).unwrap();
        std::fs::write(root.join(".paperust/last-book.txt"), "old.txt").unwrap();
        std::fs::write(root.join(".paperust/settings.txt"), "language=Russian").unwrap();
        migrate_old_data(&paperust_hal::storage::StdStorage, &root);
        assert_eq!(std::fs::read_to_string(root.join(DATA_DIR).join("last-book.txt")).unwrap(), "a.txt");
        assert_eq!(std::fs::read_to_string(root.join(DATA_DIR).join("settings.txt")).unwrap(), "language=Russian");
        assert!(root.join(".paperust/last-book.txt").is_file(), "the old folder keeps what did not move");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// Folder of the reader's own files on the card: settings, the place in each book, caches
/// and the fonts the reader may choose from (`fonts`).
pub const DATA_DIR: &str = ".config/paperust";

/// The data folder of earlier versions, moved to [`DATA_DIR`] at start.
pub(crate) const OLD_DATA_DIR: &str = ".paperust";

/// Moves the reader's files from the folder of earlier versions to [`DATA_DIR`]: the whole
/// folder when the new one does not exist yet, otherwise each entry the new one lacks. Entries
/// the new folder already has stay behind, as does the old folder then. Renames only, so the
/// page cache moves without being copied; a failure leaves the files where they were.
fn migrate_old_data(storage: &dyn Storage, sd_root: &std::path::Path) {
    let old = sd_root.join(OLD_DATA_DIR);
    if !storage.is_dir(&old) {
        return;
    }
    let new = sd_root.join(DATA_DIR);
    if let Some(parent) = new.parent() {
        let _ = storage.create_dir_all(parent);
    }
    if storage.metadata(&new).is_err() {
        let _ = storage.rename(&old, &new);
        return;
    }
    // The folder holds a few files and the cache folder; the bound only guards a strange card.
    let mut names = Vec::new();
    let _ = storage.list(&old, &mut |name, _: Kind| {
        names.push(name.to_os_string());
        if names.len() < 256 { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    });
    for name in names {
        let target = new.join(&name);
        if storage.metadata(&target).is_err() {
            let _ = storage.rename(&old.join(name), &target);
        }
    }
    // Removed only when everything moved.
    let _ = storage.remove_dir(&old);
}

/// A picture of the open page that the platform asks for while it shows a page with
/// anti-aliased text ([`Action::RefreshGray`]); see [`Shell::draw_plane`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plane {
    /// The black-and-white frame.
    Bw,
    /// The black-and-white frame with the area of the pictures left white.
    BwWithoutImages,
    /// The least significant grayscale plane.
    GrayLsb,
    /// The most significant grayscale plane.
    GrayMsb,
}

impl Plane {
    /// The mode the page is drawn in for the plane.
    pub(crate) fn render_mode(self) -> paperust_gfx::RenderMode {
        match self {
            Plane::Bw | Plane::BwWithoutImages => paperust_gfx::RenderMode::Bw,
            Plane::GrayLsb => paperust_gfx::RenderMode::GrayscaleLsb,
            Plane::GrayMsb => paperust_gfx::RenderMode::GrayscaleMsb,
        }
    }
}

/// The level the front light should have: [`Shell::front_light`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Light {
    /// Percent; 0 is off.
    pub brightness: u8,
    /// Percent of warm light.
    pub warmth: u8,
    /// Changes on and off fade, as `smoothFrontLight` of C++.
    pub smooth: bool,
}

/// What the platform must do after the application handled an event. The frame to show is in
/// the renderer's framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send the framebuffer to the panel.
    Refresh(RefreshMode),
    /// The framebuffer holds a page with anti-aliased text. A panel with grayscale waveforms
    /// shows it as `paperust_epd::FrameRef::Gray4` (with `pictures`, in two fast steps instead
    /// of `mode`), drawing every [`Plane`] with [`Shell::draw_plane`]; any other panel treats
    /// this as [`Action::Refresh`].
    RefreshGray {
        mode: RefreshMode,
        pictures: bool,
    },
    /// Show the framebuffer (the sleep screen), then power down until the power button wakes
    /// the device.
    Sleep,
}

/// What the platform tells the application, or asks it to go on with: the argument of
/// [`Shell::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Draw the first screen, also after waking from sleep; `now_ms` is the platform's clock,
    /// in milliseconds from any start, which times the reading.
    Start { now_ms: u64 },
    /// An input event at the platform's clock `now_ms`.
    Input { event: InputEvent, now_ms: u64 },
    /// Go on with long work that the last frame announced. The platform asks after showing every
    /// frame of [`Step::Start`] or [`Step::Input`], and again after showing what this returns,
    /// until it shows nothing: long work comes back now and then with the progress bar.
    Settle,
    /// Keep the clock on the screen current, while [`Shell::shows_clock`].
    Tick,
    /// Look at the auto-sleep at the platform's clock `now_ms`, once a pass of the platform's
    /// loop, after the input of the pass.
    IdleSleep { now_ms: u64 },
    /// News from the radio.
    Net(NetEvent),
    /// `done` of the `total` bytes of a firmware update are written.
    FirmwareProgress { done: u64, total: u64 },
    /// The firmware update of [`Effect::Update`] ended.
    FirmwareFinished(FirmwareResult),
    /// Draw the notice of the update at start from [`FORCED_FIRMWARE_FILE`], once the image
    /// passed its first check and before anything else.
    FirmwareNotice,
    /// Draw the message of [`ForcedEnd::FileKept`], before [`Step::Start`].
    FirmwareFileKept,
}

/// What the platform must do after a [`Step`], in the order [`Shell::step`] returns them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Bring the radio to this state and answer with [`Step::Net`]. A newer request replaces
    /// one the platform has not carried out yet. It goes before the frame of the same step, so
    /// that [`NetRequest::Stop`] comes before [`Action::Sleep`]; the platform carries it out
    /// after [`Step::Input`] and the auto-sleep of [`Step::IdleSleep`], and in every pass of
    /// its loop.
    Radio(NetRequest),
    /// Show the frame in the renderer's framebuffer, or sleep; never [`Action::None`]. Before
    /// every frame but the sleep, the platform gives the front light [`Shell::front_light`].
    Show(Action),
    /// Update the firmware from this image: after the frames of [`Step::Input`] and its long
    /// work, the platform verifies the image while writing it to the spare slot, reports with
    /// [`Step::FirmwareProgress`] and [`Step::FirmwareFinished`], and restarts after
    /// [`FirmwareResult::Updated`].
    Update(UpdateRequest),
}
