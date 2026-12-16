//! The I2C bus that the chips of a board share, as the `embedded-hal` bus of their drivers in
//! paperust-drivers.
//!
//! `I2cDriver` implements the `embedded-hal` traits itself, but waits without a timeout there;
//! here each transfer locks the shared bus and has the timeout of the chip it talks to.

use std::sync::{Arc, Mutex};

use embedded_hal::i2c::{self, ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys::{ESP_FAIL, EspError, TickType_t};

/// The shared bus with the transfer timeout of one chip.
#[derive(Clone)]
pub struct SharedI2c<'d> {
    i2c: Arc<Mutex<I2cDriver<'d>>>,
    timeout_ms: u64,
}

impl<'d> SharedI2c<'d> {
    pub fn new(i2c: Arc<Mutex<I2cDriver<'d>>>, timeout_ms: u64) -> Self {
        Self { i2c, timeout_ms }
    }

    /// Runs one transfer with the bus locked.
    fn transfer(
        &mut self,
        run: impl FnOnce(&mut I2cDriver<'d>, TickType_t) -> Result<(), EspError>,
    ) -> Result<(), BusError> {
        let mut i2c = self.i2c.lock().map_err(|_| BusError::Poisoned)?;
        run(&mut i2c, TickType::new_millis(self.timeout_ms).ticks()).map_err(BusError::Esp)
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
