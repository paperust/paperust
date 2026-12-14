//! The clock frame kept in RTC memory for a timer wake (`ResumeRecord` of `ClockStandby.cpp`),
//! and the delay of that wake.
//!
//! RTC memory holds only [`FRAME_WORDS`] words, sealed by [`ClockFrame::to_words`] and checked
//! by [`ClockFrame::from_words`]; every start takes them out, so a stale frame never draws.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use paperust_app::{ClockFrame, FRAME_WORDS, next_minute_delay};

#[unsafe(link_section = ".rtc.data")]
static FRAME: [AtomicU32; FRAME_WORDS] = [const { AtomicU32::new(0) }; FRAME_WORDS];

/// Added to the timer delay: the RC timer of deep sleep may run a little fast.
const WAKE_MARGIN: Duration = Duration::from_secs(1);

/// Keeps `frame` for the timer wake.
pub fn keep(frame: &ClockFrame) {
    for (word, value) in FRAME.iter().zip(frame.to_words()) {
        word.store(value, Ordering::Relaxed);
    }
}

/// The frame kept before the sleep, if it is one; the words are cleared either way.
pub fn take() -> Option<ClockFrame> {
    let words: [u32; FRAME_WORDS] = std::array::from_fn(|index| FRAME[index].swap(0, Ordering::Relaxed));
    ClockFrame::from_words(&words)
}

/// The timer delay to the start of the minute after `utc_seconds`, read `spent` ago.
pub fn timer_delay(utc_seconds: i64, spent: Duration) -> Duration {
    // The RC timer drifts: a second of margin wakes after the minute turned, not before it.
    let delay = Duration::from_secs(next_minute_delay(utc_seconds).unwrap_or(60)) + WAKE_MARGIN;
    // At least a moment: a minute that passed meanwhile is drawn at once.
    delay.saturating_sub(spent).max(Duration::from_millis(100))
}
