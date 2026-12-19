//! Peripherals taken again after the driver that owned them is gone (ESP32-C3).
//!
//! esp-idf-hal hands out each peripheral once; these take one again where the C3 image needs it
//! after a driver. Their safety rests on a condition the compiler cannot see, written in each
//! `Precondition`: at most one live driver per peripheral. Each has one caller.

use esp_idf_svc::hal::gpio::{Gpio0, Gpio20};
use esp_idf_svc::hal::i2c::I2C0;
use esp_idf_svc::hal::modem::Modem;

/// Lends the I2C controller and its pins to `probe`, and has them back when it returns, for a
/// driver that must not keep them (the board probe at start).
///
/// # Precondition
///
/// `probe` must not `mem::forget` a driver made of the lent peripherals: the peripherals would
/// then be free to the caller while that driver still holds them. The lifetime of the lent
/// values keeps them, and anything made of them, from outliving `probe`.
pub fn lend_i2c<R>(
    i2c: &mut I2C0<'static>,
    sda: &mut Gpio20<'static>,
    scl: &mut Gpio0<'static>,
    probe: impl for<'a> FnOnce(I2C0<'a>, Gpio20<'a>, Gpio0<'a>) -> R,
) -> R {
    // SAFETY: the reborrowed peripherals live only as long as `probe`, which, by the
    // precondition, drops every driver it makes of them.
    let (i2c, sda, scl) = unsafe { (i2c.reborrow(), sda.reborrow(), scl.reborrow()) };
    probe(i2c, sda, scl)
}

/// GPIO0 again, for a second ADC channel after the first one failed to build.
///
/// # Precondition
///
/// The driver that took GPIO0 failed to build and is gone, and nothing else holds the pin.
pub fn gpio0_after_failed_driver() -> Gpio0<'static> {
    // SAFETY: by the precondition, this is the only instance of GPIO0 in use.
    unsafe { Gpio0::steal() }
}

/// The modem, for a radio driver started on demand.
///
/// # Precondition
///
/// No other radio driver exists: `main` keeps the modem it took and never uses it, and a radio
/// driver that was dropped has released it.
pub fn modem_for_new_radio() -> Modem<'static> {
    // SAFETY: by the precondition, this is the only instance of the modem in use.
    unsafe { Modem::steal() }
}
