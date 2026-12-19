//! The SPI bus the panel shares with the SD card on X3 and X4 (SCLK GPIO8, MOSI GPIO10, MISO
//! GPIO7), as `SPI.begin(sclk, miso, mosi, cs)` of the C++ firmware does for both.
//!
//! The panel's chip select is driven by hand ([`paperust_epd::SpiPanelBus`] switches DC inside a
//! window), so the bus is held for the whole window: [`PanelCs`] acquires it when the panel is
//! selected and releases it when it is deselected. A card transfer from another thread (a
//! receiver writing a book) waits for the window to end and never clocks while the panel
//! listens; the panel waits for a card transfer the same way. Inside the window [`PanelSpi`]
//! sends polling transactions of at most [`CHUNK`] bytes, each one transaction, so the driver
//! never asks for the bus lock it already holds.
//!
//! Invariant: a held bus always ends with the panel deselected and the bus released. The
//! [`Window`] both types share ends on a failed transfer and on a failed chip select, since
//! [`paperust_epd::SpiPanelBus`] stops a window at the first error and would never raise CS; and
//! the main loop ends it after every panel operation ([`Window::close`]), whatever failed in
//! between. A card transfer can therefore wait for at most one panel operation.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use embedded_hal::digital::ErrorKind;
use esp_idf_svc::hal::delay::BLOCK;
use esp_idf_svc::hal::gpio::{Output, PinDriver};
use esp_idf_svc::hal::spi::{SpiDeviceDriver, SpiDriver};
use esp_idf_svc::sys::{self, EspError};

/// The largest transfer of one transaction; below the DMA buffer of the bus.
pub const CHUNK: usize = 4092;
/// The DMA buffer the bus is set up with: the SD card driver needs DMA for its 512-byte blocks.
pub const DMA_BYTES: usize = 4096;

/// The panel's chip select.
const PANEL_CS: i32 = crate::C3_PINS.display.cs as i32;

/// The panel's hold on the bus, from chip select low to chip select high.
pub struct Window {
    device: sys::spi_device_handle_t,
    held: Cell<bool>,
}

impl Window {
    fn open(&self) -> Result<(), EspError> {
        if !self.held.get() {
            // SAFETY: the handle belongs to the panel device, registered for as long as the
            // `PanelSpi` that made this window; waiting forever only waits for a card transfer.
            sys::esp!(unsafe { sys::spi_device_acquire_bus(self.device, BLOCK) })?;
            self.held.set(true);
        }
        Ok(())
    }

    /// Ends the window, if one is open: the panel deselected, the bus released.
    pub fn close(&self) {
        if self.held.replace(false) {
            // SAFETY: a GPIO write to the panel's chip select, an output since `PanelCs` took
            // it; the bus was acquired by this device in `open`.
            unsafe {
                sys::gpio_set_level(PANEL_CS, 1);
                sys::spi_device_release_bus(self.device);
            }
        }
    }
}

/// The panel's device on the shared bus, without a hardware chip select.
pub struct PanelSpi {
    device: SpiDeviceDriver<'static, Arc<SpiDriver<'static>>>,
    window: Rc<Window>,
}

impl PanelSpi {
    pub fn new(device: SpiDeviceDriver<'static, Arc<SpiDriver<'static>>>) -> Self {
        let window = Rc::new(Window { device: device.device(), held: Cell::new(false) });
        Self { device, window }
    }

    /// The window [`PanelCs`] opens and the main loop closes.
    pub fn window(&self) -> Rc<Window> {
        self.window.clone()
    }

    fn send(&mut self, words: &[u8]) -> Result<(), EspError> {
        for chunk in words.chunks(CHUNK) {
            let mut transaction = sys::spi_transaction_t {
                length: chunk.len() * 8,
                __bindgen_anon_1: sys::spi_transaction_t__bindgen_ty_1 { tx_buffer: chunk.as_ptr().cast() },
                ..Default::default()
            };
            // SAFETY: the device is registered on the bus for the life of `self`, the buffer
            // outlives the call, which returns only when the transfer is done; the driver copies a
            // buffer DMA cannot reach (a table in flash) into one it can.
            sys::esp!(unsafe { sys::spi_device_polling_transmit(self.device.device(), &mut transaction) })?;
        }
        Ok(())
    }
}

impl embedded_hal::spi::ErrorType for PanelSpi {
    type Error = embedded_hal::spi::ErrorKind;
}

impl embedded_hal::spi::SpiBus for PanelSpi {
    fn read(&mut self, _words: &mut [u8]) -> Result<(), Self::Error> {
        // The panel drivers only write; reading is not wired for the panel device.
        Err(embedded_hal::spi::ErrorKind::Other)
    }

    fn write(&mut self, words: &[u8]) -> Result<(), Self::Error> {
        self.send(words).map_err(|_| {
            // `SpiPanelBus` stops the window here; it must not keep the bus.
            self.window.close();
            embedded_hal::spi::ErrorKind::Other
        })
    }

    fn transfer(&mut self, _read: &mut [u8], _write: &[u8]) -> Result<(), Self::Error> {
        Err(embedded_hal::spi::ErrorKind::Other)
    }

    fn transfer_in_place(&mut self, _words: &mut [u8]) -> Result<(), Self::Error> {
        Err(embedded_hal::spi::ErrorKind::Other)
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        // Polling transactions are complete when they return.
        Ok(())
    }
}

/// The panel's chip select (GPIO21), which holds the shared bus while it is low.
pub struct PanelCs {
    pin: PinDriver<'static, Output>,
    window: Rc<Window>,
}

impl PanelCs {
    pub fn new(pin: PinDriver<'static, Output>, window: Rc<Window>) -> Self {
        Self { pin, window }
    }
}

impl embedded_hal::digital::ErrorType for PanelCs {
    type Error = ErrorKind;
}

impl embedded_hal::digital::OutputPin for PanelCs {
    fn set_low(&mut self) -> Result<(), Self::Error> {
        self.window.open().map_err(|_| ErrorKind::Other)?;
        self.pin.set_low().map_err(|_| {
            self.window.close();
            ErrorKind::Other
        })
    }

    fn set_high(&mut self) -> Result<(), Self::Error> {
        let result = self.pin.set_high();
        self.window.close();
        result.map_err(|_| ErrorKind::Other)
    }
}
