//! Board facts and hardware logic shared by the simulator and the firmware.
//!
//! Boards, the frame buffer, input decoding, the register protocols of the I2C chips and the
//! firmware image rules, all without ESP-IDF so that they are tested on a PC. The hardware
//! traits the application uses are in paperust-hal.

pub mod battery;
pub mod board;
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
pub use framebuffer::{Color, Framebuffer};
pub use input::{Button, ButtonTracker, InputEvent, REPEAT_MS};
