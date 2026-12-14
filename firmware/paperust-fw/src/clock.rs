//! Wall-clock time and external power of Xteink X4 Pro: the BM8563 real-time clock on the I2C
//! bus shared with the touch controller and the battery gauge, which keeps UTC while the device
//! is off, and the charge status of the charger on GPIO21 (`chargeStatusPin` of the C++ board
//! profile), as `Usb::readStatus` of the C++ firmware combines them.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::gpio::{Input, PinDriver};
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys;
use paperust_platform::rtc::{BM8563_ADDRESS, Bm8563, DateTime, RtcBus};

const TIMEOUT_MS: u64 = 10;
/// How often the clock is read again, against drift of the system timer (`RTC_POLL_MS` caches
/// reads in C++ too).
const RESYNC: Duration = Duration::from_secs(3600);
/// How often a clock without a valid time is tried again (`RTC_POLL_MS` of C++).
const RETRY: Duration = Duration::from_secs(10);
/// External power counts as gone only after this long without a sign of it, so that a glitch
/// of the charge status does not send the device to sleep.
const POWER_GONE_AFTER: Duration = Duration::from_secs(10);
/// Charge from which a battery counts as kept full by a charger.
pub const FULL_PERCENT: u16 = 99;
/// Charge down to which the clock stays on a full battery without a sign of charging.
pub const KEEP_PERCENT: u16 = 95;

pub struct RtcI2c<'d> {
    i2c: Arc<Mutex<I2cDriver<'d>>>,
}

impl RtcBus for RtcI2c<'_> {
    fn read(&mut self, register: u8, out: &mut [u8]) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write_read(BM8563_ADDRESS, &[register], out, timeout).is_ok()
    }

    fn write(&mut self, register: u8, data: &[u8]) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let mut frame = [0u8; 8];
        let Some(body) = frame.get_mut(1..1 + data.len()) else { return false };
        body.copy_from_slice(data);
        frame[0] = register;
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write(BM8563_ADDRESS, &frame[..1 + data.len()], timeout).is_ok()
    }
}

/// UTC from the real-time clock, carried forward by the system timer between reads.
pub struct WallClock<'d> {
    rtc: Bm8563<RtcI2c<'d>>,
    /// UTC seconds read last and when.
    read: Option<(i64, Instant)>,
    /// When the clock was tried last.
    tried: Instant,
    /// The time set by a sync did not reach the real-time clock: it is written again every
    /// [`RESYNC`] instead of read, so its stale time does not replace the synced one.
    unwritten: bool,
}

impl<'d> WallClock<'d> {
    /// Reads the clock once, as `Clock::init`; a clock that lost its time gives none.
    pub fn new(i2c: Arc<Mutex<I2cDriver<'d>>>) -> Self {
        let mut rtc = Bm8563::new(RtcI2c { i2c });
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

/// External power: the charger reports charging (high on GPIO21), or a computer is connected
/// to the USB port. X4 Pro has no pin that tells a charger that stopped at a full battery from
/// none, so, unlike C++, a full battery counts too: from [`FULL_PERCENT`] to show the clock,
/// down to [`KEEP_PERCENT`] to keep it, below which a connected charger starts again. A clock
/// left on an unplugged full battery stays until then.
pub struct ExternalPower<'d> {
    charge_status: PinDriver<'d, Input>,
    /// When external power was seen last.
    seen: Option<Instant>,
}

impl<'d> ExternalPower<'d> {
    pub fn new(charge_status: PinDriver<'d, Input>) -> Self {
        Self { charge_status, seen: None }
    }

    /// The raw signs of power, for the log: charging, USB host.
    pub fn signals(&self) -> (bool, bool) {
        // SAFETY: a plain query of the USB Serial/JTAG controller.
        (self.charge_status.is_high(), unsafe { sys::usb_serial_jtag_is_connected() })
    }

    /// `battery`: the charge in percent, if known; `clock_shown`: the clock is on the screen.
    pub fn connected(&mut self, battery: Option<u16>, clock_shown: bool) -> bool {
        // SAFETY: a plain query of the USB Serial/JTAG controller.
        let host = unsafe { sys::usb_serial_jtag_is_connected() };
        let full = battery.is_some_and(|percent| percent >= if clock_shown { KEEP_PERCENT } else { FULL_PERCENT });
        if self.charge_status.is_high() || host || full {
            self.seen = Some(Instant::now());
        }
        self.seen.is_some_and(|seen| seen.elapsed() < POWER_GONE_AFTER)
    }
}
