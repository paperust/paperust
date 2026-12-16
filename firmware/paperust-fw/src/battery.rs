//! CW2017 battery gauge of Xteink X4 Pro on the I2C bus it shares with the touch controller.
//!
//! As the C++ firmware at start, the gauge is repaired when it needs it: a battery profile
//! that differs from X4 Pro's is written to its memory, and a gauge that stopped is restarted.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use embedded_hal::delay::DelayNs;
use esp_idf_svc::hal::i2c::I2cDriver;
use paperust_drivers::cw2017::{Config, Cw2017};
use paperust_platform::battery::{Cw2017Monitor, Status, X4PRO_PROFILE};

use crate::i2c::SharedI2c;

const TIMEOUT_MS: u64 = 10;
/// The last status, packed: charge in the high half, millivolts in the low one, `UNKNOWN` for
/// a value the gauge has not given.
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
const UNKNOWN: u32 = 0xFFFF;

/// The waits of the gauge's restart: the thread sleeps.
pub struct Sleep;

impl DelayNs for Sleep {
    fn delay_ns(&mut self, nanoseconds: u32) {
        std::thread::sleep(Duration::from_nanos(nanoseconds.into()));
    }

    fn delay_ms(&mut self, milliseconds: u32) {
        std::thread::sleep(Duration::from_millis(milliseconds.into()));
    }
}

/// The CW2017 on the I2C bus it shares with the touch controller and the clock.
pub type Gauge<'d> = Cw2017Monitor<SharedI2c<'d>, Sleep>;

fn x4pro_gauge(i2c: Arc<Mutex<I2cDriver<'_>>>, allow_configuration: bool) -> Gauge<'_> {
    let config = Config { profile: Some(&X4PRO_PROFILE), allow_configuration };
    Cw2017Monitor::new(Cw2017::new(SharedI2c::new(i2c, TIMEOUT_MS), Sleep, config))
}

/// The gauge of X4 Pro, which may be repaired.
pub fn gauge(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Gauge<'_> {
    x4pro_gauge(i2c, true)
}

/// The gauge read once, without repairs, which can take a second: the clock asleep on battery.
pub fn quick_gauge(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Gauge<'_> {
    x4pro_gauge(i2c, false)
}

/// Keeps a status for `last`.
pub fn publish(status: Status) {
    let half = |value: Option<u16>| value.map_or(UNKNOWN, u32::from);
    LAST.store(half(status.percentage) << 16 | half(status.millivolts), Ordering::Relaxed);
}

/// The status published last.
pub fn last() -> Status {
    let packed = LAST.load(Ordering::Relaxed);
    let half = |value: u32| (value != UNKNOWN).then_some(value as u16);
    Status { percentage: half(packed >> 16), millivolts: half(packed & 0xFFFF) }
}
