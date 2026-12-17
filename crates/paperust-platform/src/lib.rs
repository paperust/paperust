//! Board facts and hardware logic shared by the simulator and the firmware.
//!
//! Boards and the memory profile they give, the frame buffer, input decoding, the reading of the
//! battery and the clock, and the firmware image rules, all without ESP-IDF so that they are
//! tested on a PC. The drivers of the I2C chips are in paperust-drivers; the hardware traits the
//! application uses are in paperust-hal.

pub mod battery;
pub mod board;
pub mod firmware;
pub mod framebuffer;
pub mod frontlight;
pub mod input;
pub mod profile;
pub mod rtc;
pub mod testcard;
pub mod touch;
pub mod xteink_c3;
pub mod xteink_c3_power;

pub use board::Board;
pub use framebuffer::{Color, Framebuffer};
pub use input::{Button, ButtonTracker, InputEvent, REPEAT_MS};
pub use profile::{Limits, Profile};
