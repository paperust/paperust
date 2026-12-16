//! Application logic shared by the simulator and the firmware.
//!
//! [`Shell`] is the application: a file browser and a reader for the supported book formats. The platform feeds
//! it button events and carries out the [`Action`] it returns.

pub mod apps;
mod browser;
mod calibre_password;
mod clock_sleep;
mod firmware_update;
mod fonts;
mod import;
mod library;
mod list;
mod networks;
mod page_store;
mod reader;
mod screens;
pub mod secrets;
mod settings;
mod shell;
mod stats;
mod store;
mod strings;
mod transfer;
pub mod wifi;

use paperust_platform::RefreshMode;

pub use calibre_password::CalibrePassword;
pub use clock_sleep::{ClockFrame, FRAME_WORDS, draw_clock_frame, next_minute_delay};
pub use firmware_update::{FORCED_FILE as FORCED_FIRMWARE_FILE, FirmwareResult, ForcedEnd, forced_end};
/// Where and how the reader reads font families from the card, for the web server that takes
/// them.
pub use fonts::{
    BOLD as BOLD_FONT_FILE, FONTS_DIR, MAX_FAMILIES as MAX_FONT_FAMILIES, MAX_FONT_BYTES,
    MAX_NAME_BYTES as MAX_FONT_NAME_BYTES, REGULAR as REGULAR_FONT_FILE,
};
pub use shell::Shell;
pub use transfer::{
    CalibreFailure, CalibreStatus, HOTSPOT_SSID, LOCALSEND_ALIAS, LOCALSEND_FOLDER, LocalSendStatus, MAX_SCANNED,
    NetEvent, NetRequest, PRINTER_FOLDER, PRINTER_PORT, PrinterStatus, ScannedNetwork, Service, TimeStatus,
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
        migrate_old_data(&root);
        assert!(!root.join(".paperust").exists());
        assert_eq!(std::fs::read_to_string(root.join(DATA_DIR).join("last-book.txt")).unwrap(), "a.txt");
        assert!(root.join(DATA_DIR).join("cache/book/pages.bin").is_file());

        // Both folders: what the new one lacks moves, what it has stays new.
        std::fs::create_dir_all(root.join(".paperust")).unwrap();
        std::fs::write(root.join(".paperust/last-book.txt"), "old.txt").unwrap();
        std::fs::write(root.join(".paperust/settings.txt"), "language=Russian").unwrap();
        migrate_old_data(&root);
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
fn migrate_old_data(sd_root: &std::path::Path) {
    let old = sd_root.join(OLD_DATA_DIR);
    if !old.is_dir() {
        return;
    }
    let new = sd_root.join(DATA_DIR);
    if let Some(parent) = new.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if !new.exists() {
        let _ = std::fs::rename(&old, &new);
        return;
    }
    let Ok(entries) = std::fs::read_dir(&old) else { return };
    // The folder holds a few files and the cache folder; the bound only guards a strange card.
    for entry in entries.flatten().take(256) {
        let target = new.join(entry.file_name());
        if !target.exists() {
            let _ = std::fs::rename(entry.path(), target);
        }
    }
    // Removed only when everything moved.
    let _ = std::fs::remove_dir(&old);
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
    /// shows it in the order of `paperust_epd::gray::show_gray_frame` (with `pictures`, in two
    /// fast steps instead of `mode`), drawing every [`Plane`] with [`Shell::draw_plane`]; any
    /// other panel treats this as [`Action::Refresh`].
    RefreshGray {
        mode: RefreshMode,
        pictures: bool,
    },
    /// Show the framebuffer (the sleep screen), then power down until the power button wakes
    /// the device.
    Sleep,
}
