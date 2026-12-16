//! The hardware traits that the application, the firmware and the simulator share.
//!
//! The panel drivers live in paperust-epd; its [`RefreshMode`] is the one refresh mode of the
//! application and of every panel. The board facts, input decoding and the firmware image rules
//! stay in paperust-platform.

use std::io;
use std::time::Instant;

pub use paperust_epd::RefreshMode;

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

/// The spare application slot an update is written to (`EspOtaUpdate` on the device).
pub trait UpdateSlot {
    /// The next bytes of the image, in order.
    fn write(&mut self, data: &[u8]) -> io::Result<()>;
    /// The whole image is written and verified: the slot becomes the boot slot.
    fn activate(self) -> io::Result<()>;
    /// The update failed: the slot is left unfinished and the boot slot stays.
    fn abort(self);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Clock;

    #[test]
    fn the_instant_clock_counts_from_its_instant() {
        let boot = Instant::now() - Duration::from_millis(1500);
        assert!((1500..60_000).contains(&boot.now_ms()));
    }
}
