//! Calendar time: the UTC [`DateTime`] of the real-time clocks, whose drivers (the BM8563 of
//! Xteink X4 Pro, the DS3231 of Xteink X3) are in [`paperust_drivers::rtc`], and the earliest
//! time that counts as set.

pub use paperust_drivers::rtc::DateTime;

/// 2000-01-01 00:00:00 UTC: earlier time means the clock was never set.
pub const EARLIEST_VALID_UTC: i64 = 946_684_800;
