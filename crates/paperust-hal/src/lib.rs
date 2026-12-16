//! The hardware traits that the application, the firmware and the simulator share.
//!
//! The panel drivers live in paperust-epd; its [`RefreshMode`] is the one refresh mode of the
//! application and of every panel. The card the application keeps its files on is a
//! [`storage::Storage`]. The board facts, input decoding and the firmware image rules
//! (with the `UpdateSlot` an update is written to) stay in paperust-platform.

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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Clock;

    #[test]
    fn the_instant_clock_counts_from_its_instant() {
        // An instant before the start of the system clock cannot be made: nothing to check.
        let Some(boot) = Instant::now().checked_sub(Duration::from_millis(1500)) else { return };
        assert!((1500..60_000).contains(&boot.now_ms()));
    }
}
