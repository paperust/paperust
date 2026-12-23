//! The I2C bus that the chips of a board share, as the `embedded-hal` bus of their drivers in
//! paperust-drivers.
//!
//! `I2cDriver` implements the `embedded-hal` traits itself, but waits without a timeout there;
//! here each transfer locks the shared bus and has a timeout, [`TIMEOUT_MS`].

use std::sync::{Arc, Mutex};

use embedded_hal::i2c::{self, ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys::{ESP_ERR_TIMEOUT, ESP_FAIL, EspError, TickType_t};

/// The timeout of a transfer, for a bus that hangs: a chip that does not answer ends it at once.
///
/// It must outlast the erase of a flash sector, which holds up the interrupts of the bus for
/// tens of milliseconds, and 400 ms at worst. After a timeout the driver of ESP-IDF 5.5 resets
/// the bus: it stops
/// the clock of the peripheral (`i2c_hw_disable`), and an interrupt that is pending then never
/// ends, until the watchdog restarts the device. With 10 ms this broke firmware updates.
const TIMEOUT_MS: u64 = 1000;

/// The shared bus.
#[derive(Clone)]
pub struct SharedI2c<'d> {
    i2c: Arc<Mutex<I2cDriver<'d>>>,
}

impl<'d> SharedI2c<'d> {
    pub fn new(i2c: Arc<Mutex<I2cDriver<'d>>>) -> Self {
        Self { i2c }
    }

    /// Runs one transfer with the bus locked.
    fn transfer(
        &mut self,
        run: impl FnOnce(&mut I2cDriver<'d>, TickType_t) -> Result<(), EspError>,
    ) -> Result<(), BusError> {
        let mut i2c = self.i2c.lock().map_err(|_| BusError::Poisoned)?;
        let done = run(&mut i2c, TickType::new_millis(TIMEOUT_MS).ticks());
        if let Err(error) = &done
            && error.code() == ESP_ERR_TIMEOUT
        {
            log::warn!("i2c: a transfer timed out");
        }
        done.map_err(BusError::Esp)
    }
}

#[derive(Debug)]
pub enum BusError {
    /// A thread panicked while it held the bus.
    Poisoned,
    Esp(EspError),
}

impl i2c::Error for BusError {
    fn kind(&self) -> ErrorKind {
        match self {
            // As esp-idf-hal reads it: no acknowledgement.
            Self::Esp(error) if error.code() == ESP_FAIL => ErrorKind::NoAcknowledge(NoAcknowledgeSource::Unknown),
            _ => ErrorKind::Other,
        }
    }
}

impl ErrorType for SharedI2c<'_> {
    type Error = BusError;
}

impl i2c::I2c for SharedI2c<'_> {
    fn read(&mut self, address: u8, read: &mut [u8]) -> Result<(), BusError> {
        self.transfer(|i2c, timeout| i2c.read(address, read, timeout))
    }

    fn write(&mut self, address: u8, write: &[u8]) -> Result<(), BusError> {
        self.transfer(|i2c, timeout| i2c.write(address, write, timeout))
    }

    fn write_read(&mut self, address: u8, write: &[u8], read: &mut [u8]) -> Result<(), BusError> {
        self.transfer(|i2c, timeout| i2c.write_read(address, write, read, timeout))
    }

    fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), BusError> {
        // `I2cDriver::transaction` needs at least one operation.
        if operations.is_empty() {
            return Ok(());
        }
        self.transfer(|i2c, timeout| i2c.transaction(address, operations, timeout))
    }
}
