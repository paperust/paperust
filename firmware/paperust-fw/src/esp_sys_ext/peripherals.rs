//! Peripherals the C3 image uses again after a driver made of them is gone (ESP32-C3).
//!
//! esp-idf-hal hands out each peripheral once. The board probe needs the I2C controller and its
//! pins for a driver that must not keep them, and the radio driver started on demand needs the
//! modem each time it starts. Both are safe here: the probe's driver is built and dropped
//! inside [`with_i2c_driver`], and [`take_modem`] hands the modem out only while no driver has
//! it.

use std::sync::atomic::{AtomicBool, Ordering};

use esp_idf_svc::hal::gpio::{Gpio0, Gpio20};
use esp_idf_svc::hal::i2c::{I2C0, I2cConfig, I2cDriver};
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::sys::EspError;

/// Builds an I2C driver of the controller and its pins, lends it to `use_driver` and drops it
/// before returning, so that the peripherals are free again (the board probe at start). The
/// error of a driver that does not build.
pub fn with_i2c_driver<R>(
    i2c: &mut I2C0<'static>,
    sda: &mut Gpio20<'static>,
    scl: &mut Gpio0<'static>,
    config: &I2cConfig,
    use_driver: impl FnOnce(&mut I2cDriver<'_>) -> R,
) -> Result<R, EspError> {
    // SAFETY: the reborrowed peripherals go into the driver built here, which `use_driver` only
    // borrows; it is dropped before this returns, so nothing made of them outlives the borrows
    // of `i2c`, `sda` and `scl`.
    let (i2c, sda, scl) = unsafe { (i2c.reborrow(), sda.reborrow(), scl.reborrow()) };
    let mut driver = I2cDriver::new(i2c, sda, scl, config)?;
    Ok(use_driver(&mut driver))
}

/// Whether an instance of the modem is in use: `main`'s until [`give_up_modem`], then the one
/// [`take_modem`] handed out, until its [`ModemOut`] drops.
static MODEM_OUT: AtomicBool = AtomicBool::new(true);

/// Gives up the modem `main` took from the peripherals: from now on [`take_modem`] hands it to
/// the radio drivers.
pub fn give_up_modem(modem: Modem<'static>) {
    drop(modem);
    MODEM_OUT.store(false, Ordering::Release);
}

/// The claim on the modem [`take_modem`] handed out: the modem is free again when it drops.
/// Kept by the radio built of the modem, after the driver, so that it drops after it.
#[must_use = "the modem is free again as soon as this drops"]
pub struct ModemOut(());

impl Drop for ModemOut {
    fn drop(&mut self) {
        MODEM_OUT.store(false, Ordering::Release);
    }
}

/// The modem for a radio driver, and the claim on it; `None` while an instance is in use.
pub fn take_modem() -> Option<(Modem<'static>, ModemOut)> {
    if MODEM_OUT.swap(true, Ordering::AcqRel) {
        return None;
    }
    // SAFETY: the flag was clear: `main` gave its instance up, and every instance handed out
    // before went with its claim, which drops after the driver made of it.
    Some((unsafe { Modem::steal() }, ModemOut(())))
}
