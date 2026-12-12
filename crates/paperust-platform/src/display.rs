//! Display contract.

use crate::framebuffer::Framebuffer;

/// Panel refresh waveform, as in the C++ firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshMode {
    /// Full waveform with flashing; clears ghosting.
    Full,
    /// Shorter full-screen waveform.
    Half,
    /// Differential update against the previous frame.
    Fast,
}

/// An e-paper panel that shows a one-bit framebuffer.
pub trait Display {
    type Error;

    /// The framebuffer that the next refresh sends to the panel.
    fn framebuffer(&mut self) -> &mut Framebuffer;

    /// Sends the framebuffer to the panel and blocks until the refresh ends.
    fn refresh(&mut self, mode: RefreshMode) -> Result<(), Self::Error>;
}
