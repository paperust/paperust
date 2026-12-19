//! The panel's device on the SPI bus it shares with the SD card (ESP32-C3): the bus held across
//! a window of transfers, and polling transfers inside it, which `SpiDeviceDriver` does not
//! offer.

use std::cell::Cell;
use std::sync::Arc;

use esp_idf_svc::hal::delay::BLOCK;
use esp_idf_svc::hal::spi::{SpiDeviceDriver, SpiDriver};
use esp_idf_svc::sys::{self, EspError};

/// A device driver and whether it holds the bus. Owning the driver keeps the device registered
/// on the bus for as long as any call below can be made.
pub struct BusDevice {
    driver: SpiDeviceDriver<'static, Arc<SpiDriver<'static>>>,
    held: Cell<bool>,
}

impl BusDevice {
    pub fn new(driver: SpiDeviceDriver<'static, Arc<SpiDriver<'static>>>) -> Self {
        Self { driver, held: Cell::new(false) }
    }

    /// `spi_device_acquire_bus`, unless this device holds the bus already: waits as long as a
    /// transfer of another device takes.
    pub fn acquire_bus(&self) -> Result<(), EspError> {
        if !self.held.get() {
            // SAFETY: the handle belongs to `self.driver`, registered while `self` lives.
            sys::esp!(unsafe { sys::spi_device_acquire_bus(self.driver.device(), BLOCK) })?;
            self.held.set(true);
        }
        Ok(())
    }

    /// If this device holds the bus: `before`, then `spi_device_release_bus`.
    pub fn release_bus(&self, before: impl FnOnce()) {
        if self.held.replace(false) {
            before();
            // SAFETY: the handle belongs to `self.driver`, which acquired the bus (`held`), as
            // the call requires.
            unsafe { sys::spi_device_release_bus(self.driver.device()) };
        }
    }

    /// `spi_device_polling_transmit` of `words` in one transaction.
    pub fn polling_transmit(&self, words: &[u8]) -> Result<(), EspError> {
        let mut transaction = sys::spi_transaction_t {
            length: words.len() * 8,
            __bindgen_anon_1: sys::spi_transaction_t__bindgen_ty_1 { tx_buffer: words.as_ptr().cast() },
            ..Default::default()
        };
        // SAFETY: the handle belongs to `self.driver`, registered while `self` lives; `words`
        // and the transaction outlive the call, which returns only when the transfer is done;
        // the driver copies a buffer DMA cannot reach (a table in flash) into one it can.
        sys::esp!(unsafe { sys::spi_device_polling_transmit(self.driver.device(), &mut transaction) })
    }
}
