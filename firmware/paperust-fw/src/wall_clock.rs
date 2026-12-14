//! Wall-clock time from a real-time clock on I2C (BM8563 on X4 Pro, DS3231 on X3), carried
//! forward by the system timer between reads, as `Clock` of the C++ firmware keeps it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::i2c::I2cDriver;
use paperust_platform::rtc::{DateTime, Rtc, RtcBus};

const TIMEOUT_MS: u64 = 10;
/// How often the clock is read again, against drift of the system timer (`RTC_POLL_MS` caches
/// reads in C++ too).
const RESYNC: Duration = Duration::from_secs(3600);
/// How often a clock without a valid time is tried again (`RTC_POLL_MS` of C++).
const RETRY: Duration = Duration::from_secs(10);

/// The clock's registers on a shared I2C bus.
pub struct RtcI2c<'d> {
    i2c: Arc<Mutex<I2cDriver<'d>>>,
    address: u8,
}

impl<'d> RtcI2c<'d> {
    pub fn new(i2c: Arc<Mutex<I2cDriver<'d>>>, address: u8) -> Self {
        Self { i2c, address }
    }
}

impl RtcBus for RtcI2c<'_> {
    fn read(&mut self, register: u8, out: &mut [u8]) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write_read(self.address, &[register], out, timeout).is_ok()
    }

    fn write(&mut self, register: u8, data: &[u8]) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let mut frame = [0u8; 8];
        let Some(body) = frame.get_mut(1..1 + data.len()) else { return false };
        body.copy_from_slice(data);
        frame[0] = register;
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write(self.address, &frame[..1 + data.len()], timeout).is_ok()
    }
}

/// UTC from the real-time clock, carried forward by the system timer between reads.
pub struct WallClock<R> {
    rtc: R,
    /// UTC seconds read last and when.
    read: Option<(i64, Instant)>,
    /// When the clock was tried last.
    tried: Instant,
    /// The time set by a sync did not reach the real-time clock: it is written again every
    /// [`RESYNC`] instead of read, so its stale time does not replace the synced one.
    unwritten: bool,
}

impl<R: Rtc> WallClock<R> {
    /// Reads the clock once, as `Clock::init`; a clock that lost its time gives none.
    pub fn new(mut rtc: R) -> Self {
        let available = rtc.begin();
        let mut clock = Self { rtc, read: None, tried: Instant::now(), unwritten: false };
        clock.resync();
        log::info!("rtc: available {available}, utc {:?}", clock.read.map(|(utc, _)| utc));
        clock
    }

    fn resync(&mut self) {
        self.tried = Instant::now();
        if let Some(utc) = self.rtc.read_unix_seconds() {
            self.read = Some((utc, Instant::now()));
        }
    }

    /// Writes `utc` to the real-time clock; whether it took.
    fn write(&mut self, utc: i64) -> bool {
        self.tried = Instant::now();
        let written = DateTime::from_unix_seconds(utc).is_some_and(|time| self.rtc.write(&time));
        self.unwritten = !written;
        if written {
            log::info!("rtc: set to utc {utc}");
        } else {
            log::warn!("rtc: write of the synced time failed; tried again in an hour");
        }
        written
    }

    /// Sets the time to `unix_ms` UTC (`Clock::updateFromSystem`), to the nearest second: from
    /// now on, and in the real-time clock. Gives the second set. If the clock cannot be
    /// written, the synced time is kept and written again every [`RESYNC`] until it takes.
    pub fn set(&mut self, unix_ms: i64) -> i64 {
        let utc = (unix_ms + 500).div_euclid(1000);
        self.read = Some((utc, Instant::now()));
        self.write(utc);
        utc
    }

    /// UTC seconds now; `None` while the clock has no valid time.
    pub fn now(&mut self) -> Option<i64> {
        if self.unwritten {
            if self.tried.elapsed() >= RESYNC
                && let Some((utc, at)) = self.read
            {
                self.write(utc + at.elapsed().as_secs() as i64);
            }
        } else {
            let due = self.read.is_none_or(|(_, at)| at.elapsed() >= RESYNC);
            if due && self.tried.elapsed() >= RETRY {
                self.resync();
            }
        }
        let (utc, at) = self.read?;
        Some(utc + at.elapsed().as_secs() as i64)
    }
}
