//! Wall-clock time and external power of Xteink X4 Pro: the BM8563 real-time clock on the I2C
//! bus shared with the touch controller and the battery gauge, which keeps UTC while the device
//! is off, and the charge status of the charger on GPIO21 (`chargeStatusPin` of the C++ board
//! profile), as `Usb::readStatus` of the C++ firmware combines them.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::gpio::{Input, PinDriver};
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys;
use paperust_drivers::rtc::Bm8563;

use crate::i2c::SharedI2c;
use crate::wall_clock::{RTC_TIMEOUT_MS, WallClock};

/// External power counts as gone only after this long without a sign of it, so that a glitch
/// of the charge status does not send the device to sleep.
const POWER_GONE_AFTER: Duration = Duration::from_secs(10);
/// Charge from which a battery counts as kept full by a charger.
pub const FULL_PERCENT: u16 = 99;
/// Charge down to which the clock stays on a full battery without a sign of charging.
pub const KEEP_PERCENT: u16 = 95;

/// The wall clock of X4 Pro.
pub type Clock<'d> = WallClock<Bm8563<SharedI2c<'d>>>;

/// The BM8563 on `i2c`, read once.
pub fn wall_clock(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Clock<'_> {
    WallClock::new(Bm8563::new(SharedI2c::new(i2c, RTC_TIMEOUT_MS)))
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
