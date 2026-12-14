//! CW2017 battery gauge of Xteink X4 Pro on the I2C bus it shares with the touch controller.
//!
//! As the C++ firmware at start, the gauge is repaired when it needs it: a battery profile
//! that differs from X4 Pro's is written to its memory, and a gauge that stopped is restarted.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::i2c::I2cDriver;
use paperust_platform::battery::{CW2017_ADDRESS, Cw2017, Cw2017Config, GaugeBus, Status, X4PRO_PROFILE};

const TIMEOUT_MS: u64 = 10;
/// The last status, packed: charge in the high half, millivolts in the low one, `UNKNOWN` for
/// a value the gauge has not given.
static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
const UNKNOWN: u32 = 0xFFFF;

pub struct GaugeI2c<'d> {
    i2c: Arc<Mutex<I2cDriver<'d>>>,
}

impl GaugeBus for GaugeI2c<'_> {
    fn read(&mut self, register: u8) -> Option<u8> {
        let mut i2c = self.i2c.lock().ok()?;
        let mut value = [0u8];
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write_read(CW2017_ADDRESS, &[register], &mut value, timeout).ok()?;
        Some(value[0])
    }

    fn write(&mut self, register: u8, value: u8) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write(CW2017_ADDRESS, &[register, value], timeout).is_ok()
    }

    fn delay_ms(&mut self, milliseconds: u32) {
        std::thread::sleep(Duration::from_millis(u64::from(milliseconds)));
    }
}

/// The gauge of X4 Pro, which may be repaired.
pub fn gauge(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Cw2017<GaugeI2c<'_>> {
    Cw2017::new(GaugeI2c { i2c }, Cw2017Config { profile: Some(&X4PRO_PROFILE), allow_configuration: true })
}

/// The gauge read once, without repairs, which can take a second: the clock asleep on battery.
pub fn quick_gauge(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Cw2017<GaugeI2c<'_>> {
    Cw2017::new(GaugeI2c { i2c }, Cw2017Config { profile: Some(&X4PRO_PROFILE), allow_configuration: false })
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
