//! The panel of the board found at start: SSD1677 on X4, UC8253 or UC8279 on X3 (the X3
//! controller from the probe, `selectPanel` of C++), on the SPI bus it shares with the card.

use std::rc::Rc;
use std::sync::Arc;

use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{
    AnyIOPin, Gpio4, Gpio5, Gpio6, Gpio7, Gpio8, Gpio10, Gpio21, Input, Output, PinDriver, Pull,
};
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{Dma, SPI2, SpiDeviceDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::sys::EspError;
use paperust_epd::x3_controller::Controller;
use paperust_epd::{AnyPanel, BusTiming, SpiPanelBus};
use paperust_platform::Board;

use crate::spi::{self, PanelCs, PanelSpi, Window};

/// The panel's bus on the shared SPI bus.
pub type C3Bus = SpiPanelBus<
    PanelSpi,
    PanelCs,
    PinDriver<'static, Output>,
    PinDriver<'static, Output>,
    PinDriver<'static, Input>,
    Delay,
>;

/// The SPI bus of the panel and the card, and the panel's part of it.
pub struct Opened {
    /// The bus, for the card driver.
    pub spi: Arc<SpiDriver<'static>>,
    pub bus: C3Bus,
    /// Closed after every panel operation, so the card gets the bus back.
    pub window: Rc<Window>,
}

/// The pins of the panel and the bus: SCLK 8, MOSI 10, MISO 7 (the card's), CS 21, DC 4,
/// RESET 5, BUSY 6.
pub struct Pins {
    pub spi: SPI2<'static>,
    pub sclk: Gpio8<'static>,
    pub mosi: Gpio10<'static>,
    pub miso: Gpio7<'static>,
    pub cs: Gpio21<'static>,
    pub dc: Gpio4<'static>,
    pub reset: Gpio5<'static>,
    pub busy: Gpio6<'static>,
}

/// Sets up the shared bus (with DMA, which the card driver needs for its blocks) and the
/// panel's bus on it with `timing`.
pub fn open(pins: Pins, timing: &BusTiming) -> Result<Opened, EspError> {
    let spi_driver = Arc::new(SpiDriver::new(
        pins.spi,
        pins.sclk,
        pins.mosi,
        Some(pins.miso),
        &DriverConfig::new().dma(Dma::Auto(spi::DMA_BYTES)),
    )?);
    let device = SpiDeviceDriver::new(
        spi_driver.clone(),
        AnyIOPin::none(),
        &SpiConfig::new().baudrate(Hertz(timing.spi_hz)).polling(true),
    )?;
    let panel_spi = PanelSpi::new(device);
    let window = panel_spi.window();
    let panel_cs = PanelCs::new(PinDriver::output(pins.cs)?, panel_spi.window());
    let mut bus = SpiPanelBus::new(
        panel_spi,
        panel_cs,
        PinDriver::output(pins.dc)?,
        PinDriver::output(pins.reset)?,
        PinDriver::input(pins.busy, Pull::Floating)?,
        Delay::new_default(),
        timing.reset_low_ms,
    );
    if timing.display_reset {
        bus = bus.with_display_reset();
    }
    if let Some(timeout_ms) = timing.busy_high_ms {
        bus = bus.with_busy_high(timeout_ms);
    }
    Ok(Opened { spi: spi_driver, bus, window })
}

/// The driver for `board`; on X3, for the controller chosen.
pub fn driver(board: Board, x3: Controller) -> AnyPanel {
    match board {
        Board::X3 => AnyPanel::for_x3(x3),
        Board::X4 | Board::X4Pro => AnyPanel::for_x4(),
    }
}
