//! Words kept in RTC memory through deep sleep: `.rtc.data` is loaded anew, zeroed, at every
//! reset other than a deep-sleep wake. Atomics, so reading and writing them is safe; only
//! their placement needs `unsafe`.
//
// SAFETY (`link_section`, every static below): atomics whose initial value is all zeros, in the
// section ESP-IDF's linker script maps to RTC slow memory and initialises from the image; no
// other code places anything there by hand.

use std::sync::atomic::AtomicU32;

use paperust_app::FRAME_WORDS;

/// The clock frame kept for a timer wake (`kept_frame`).
#[unsafe(link_section = ".rtc.data")]
pub static CLOCK_FRAME: [AtomicU32; FRAME_WORDS] = [const { AtomicU32::new(0) }; FRAME_WORDS];

/// The X4 battery estimate (`RTC_NOINIT_ATTR retainedX4Estimate`): its magic word.
#[cfg(feature = "esp32c3")]
#[unsafe(link_section = ".rtc.data")]
pub static BATTERY_ESTIMATE_MAGIC: AtomicU32 = AtomicU32::new(0);
/// The X4 battery estimate: its charge in tenths of a percent.
#[cfg(feature = "esp32c3")]
#[unsafe(link_section = ".rtc.data")]
pub static BATTERY_ESTIMATE_SCALED: AtomicU32 = AtomicU32::new(0);
