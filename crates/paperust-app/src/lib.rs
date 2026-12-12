//! Application logic shared by the simulator and the firmware.
//!
//! [`Shell`] is the application: a file browser and a reader for the supported book formats. The platform feeds
//! it button events and carries out the [`Action`] it returns.

mod browser;
mod library;
mod list;
mod reader;
mod screens;
mod settings;
mod shell;

use paperust_platform::RefreshMode;

pub use shell::Shell;

/// What the platform must do after the application handled an event. The frame to show is in
/// the renderer's framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send the framebuffer to the panel.
    Refresh(RefreshMode),
    /// Show the framebuffer (the sleep screen), then power down until the power button wakes
    /// the device.
    Sleep,
}
