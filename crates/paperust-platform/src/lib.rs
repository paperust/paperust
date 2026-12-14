//! Platform contracts shared by the simulator and the firmware.
//!
//! Application logic depends only on these types and traits. The PC simulator and the ESP-IDF
//! firmware provide the implementations.

pub mod battery;
pub mod board;
pub mod display;
pub mod firmware;
pub mod framebuffer;
pub mod frontlight;
pub mod input;
pub mod rtc;
pub mod testcard;
pub mod touch;
pub mod xteink_c3;
pub mod xteink_c3_power;

pub use board::Board;
pub use display::{Display, RefreshMode};
pub use framebuffer::{Color, Framebuffer};
pub use input::{Button, ButtonTracker, InputEvent, REPEAT_MS};

/// Monotonic time source. Logic must not read time any other way.
pub trait Clock {
    /// Milliseconds since boot.
    fn now_ms(&self) -> u64;
}
