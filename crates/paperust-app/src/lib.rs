//! Application logic shared by the simulator and the firmware.
//!
//! [`Shell`] is the application: a file browser and a reader for the supported book formats. The platform feeds
//! it button events and carries out the [`Action`] it returns.

mod browser;
mod fonts;
mod library;
mod list;
mod reader;
mod screens;
mod settings;
mod shell;
mod stats;
mod strings;

use paperust_platform::RefreshMode;

pub use shell::Shell;

/// Folder of the reader's own files on the card: settings, the place in each book, caches
/// and the fonts the reader may choose from (`fonts`).
pub const DATA_DIR: &str = ".config/paperust";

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
