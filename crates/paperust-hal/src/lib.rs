//! The hardware traits that the application, the firmware and the simulator share.
//!
//! The panel drivers live in paperust-epd; its [`RefreshMode`] is the one refresh mode of the
//! application and of every panel. The card the application keeps its files on is a
//! [`storage::Storage`]; secrets are drawn from an [`Rng`]. The board facts, input decoding and
//! the firmware image rules (with the `UpdateSlot` an update is written to) stay in
//! paperust-platform.

use std::time::Instant;

pub use paperust_epd::RefreshMode;

pub mod storage;

/// Monotonic time source. Logic must not read time any other way.
pub trait Clock {
    /// Milliseconds since boot.
    fn now_ms(&self) -> u64;
}

/// The device clock: the milliseconds since the instant taken at boot.
impl Clock for Instant {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// A source of random bytes for secrets and tokens: the hardware generator on the device
/// (`esp_fill_random` through the firmware's `esp_sys_ext`), [`SystemRng`] on a PC. Closures
/// that fill a slice are sources too, for tests.
///
/// On the ESP32 family the hardware generator is truly random only while the radio (Wi-Fi or
/// Bluetooth) is on, or while an entropy source of the bootloader is enabled, which ESP-IDF
/// turns off before the application starts; at other times it gives pseudo-random numbers. A
/// secret must be drawn with the radio on.
pub trait Rng {
    /// Fills `out` with random bytes.
    fn fill(&mut self, out: &mut [u8]);
}

impl<F: FnMut(&mut [u8])> Rng for F {
    fn fill(&mut self, out: &mut [u8]) {
        self(out)
    }
}

/// The operating system's generator (`getrandom`), for the simulator, the tools and tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRng;

impl Rng for SystemRng {
    fn fill(&mut self, out: &mut [u8]) {
        // Every supported system fills or fails for good; a secret made of bytes that are not
        // random would be guessable.
        if let Err(error) = getrandom::fill(out) {
            panic!("the system random generator failed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Clock, Rng, SystemRng};

    #[test]
    fn the_system_generator_fills_the_slice() {
        let mut first = [0u8; 32];
        let mut second = [0u8; 32];
        SystemRng.fill(&mut first);
        SystemRng.fill(&mut second);
        assert_ne!(first, second);
        assert_ne!(first, [0; 32]);
    }

    #[test]
    fn the_instant_clock_counts_from_its_instant() {
        // An instant before the start of the system clock cannot be made: nothing to check.
        let Some(boot) = Instant::now().checked_sub(Duration::from_millis(1500)) else { return };
        assert!((1500..60_000).contains(&boot.now_ms()));
    }
}
