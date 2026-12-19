//! The firmware's one door to the C API of ESP-IDF and to what the compiler cannot check
//! (architecture review P7): every `unsafe` of the firmware is in this module, behind safe
//! functions, each with the invariant that makes it safe written next to it. Both crate roots
//! deny `unsafe_code`, and only this module is allowed it.
//!
//! The functions mirror the ESP-IDF calls they wrap, with the same names less the prefix, the
//! same arguments in Rust types and the same answer: an `esp_err_t` where a caller looks at it,
//! nothing where every caller ignored it. So the call sequences, and the registers they write,
//! are those of the calls they replace.
//!
//! What holds for the whole module:
//! - ESP-IDF validates the plain values it is given (GPIO numbers, LEDC modes and channels,
//!   capability masks) and answers an invalid one with an error, so no value of these types
//!   makes a call touch memory it should not. The GPIOs are those the board descriptors name
//!   ([`gpio`]), never a line of the flash or the PSRAM; driving a pin that a driver owns
//!   would still be a logic error: each caller says why the pin is free.
//! - Pointers handed to ESP-IDF point to locals or borrowed buffers that live through the
//!   call, which does not keep them.
//! - A peripheral is used again after its driver only where this module sees the driver go
//!   ([`peripherals`]): no safe function rests on a condition its caller must keep.

pub mod gpio;
pub mod heap;
pub mod image;
pub mod ota;
pub mod retained;
pub mod sleep;
pub mod system;

#[cfg(feature = "esp32c3")]
pub mod adc;
#[cfg(feature = "esp32s3")]
pub mod alloc;
#[cfg(feature = "esp32s3")]
pub mod ledc;
#[cfg(feature = "esp32c3")]
pub mod peripherals;
#[cfg(feature = "esp32c3")]
pub mod spi;
