//! The panel driver of the board found at start: SSD1677 on X4, UC8253 or UC8279 on X3 (the
//! X3 controller from the probe, `selectPanel` of C++), with the bus timing of each.

use paperust_epd::ssd1677::Ssd1677Driver;
use paperust_epd::uc8253_x3::Uc8253Driver;
use paperust_epd::uc8279_x3::Uc8279X3;
use paperust_epd::x3_controller::Controller;
use paperust_epd::{Bus, Panel, RefreshMode};
use paperust_platform::Board;

/// The driver and how its bus is set up.
pub enum C3Panel {
    Ssd1677(Ssd1677Driver),
    Uc8253(Uc8253Driver),
    Uc8279(Uc8279X3),
}

/// SPI clock, RESET pulse and BUSY polarity of a controller (`DisplayConfig::spiHz` of the
/// C++ profiles, `resetDisplay` of `Display.cpp`).
pub struct BusTiming {
    pub spi_hz: u32,
    pub reset_low_ms: u16,
    /// `Display::resetDisplay` timing (20 ms edges) rather than the UC8279 driver's own.
    pub display_reset: bool,
    /// BUSY high while working and the longest wait for it, in milliseconds (SSD1677).
    pub busy_high_ms: Option<u32>,
}

impl C3Panel {
    /// The driver for `board`; on X3, for the controller chosen.
    pub fn new(board: Board, x3: Controller) -> Self {
        match (board, x3) {
            (Board::X3, Controller::Uc8279X3) => Self::Uc8279(Uc8279X3::default()),
            (Board::X3, Controller::Uc8253) => Self::Uc8253(Uc8253Driver::default()),
            _ => {
                let (width, height) = Board::X4.panel_size();
                Self::Ssd1677(Ssd1677Driver::new(width, height))
            }
        }
    }

    pub fn timing(&self) -> BusTiming {
        match self {
            Self::Ssd1677(_) => {
                BusTiming { spi_hz: 10_000_000, reset_low_ms: 2, display_reset: true, busy_high_ms: Some(10_000) }
            }
            Self::Uc8253(_) => {
                BusTiming { spi_hz: 10_000_000, reset_low_ms: 10, display_reset: true, busy_high_ms: None }
            }
            Self::Uc8279(_) => {
                BusTiming { spi_hz: 20_000_000, reset_low_ms: 10, display_reset: false, busy_high_ms: None }
            }
        }
    }

    /// Resets and configures the controller; `false` if it does not answer.
    pub fn begin(&mut self, bus: &mut impl Bus) -> bool {
        match self {
            Self::Ssd1677(driver) => driver.begin(bus),
            Self::Uc8253(driver) => driver.begin(bus),
            Self::Uc8279(driver) => {
                driver.begin(bus);
                true
            }
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Ssd1677(_) => "SSD1677",
            Self::Uc8253(_) => "UC8253",
            Self::Uc8279(_) => "UC8279 (X3)",
        }
    }
}

macro_rules! delegate {
    ($self:ident, $driver:ident => $call:expr) => {
        match $self {
            C3Panel::Ssd1677($driver) => $call,
            C3Panel::Uc8253($driver) => $call,
            C3Panel::Uc8279($driver) => $call,
        }
    };
}

impl Panel for C3Panel {
    fn supports_grayscale(&self) -> bool {
        delegate!(self, driver => Panel::supports_grayscale(driver))
    }

    fn display(&mut self, bus: &mut impl Bus, frame: &[u8], mode: RefreshMode, turn_off: bool) -> bool {
        delegate!(self, driver => Panel::display(driver, bus, frame, mode, turn_off))
    }

    fn request_resync(&mut self) {
        delegate!(self, driver => Panel::request_resync(driver));
    }

    fn copy_grayscale_lsb(&mut self, bus: &mut impl Bus, plane: &[u8]) -> bool {
        delegate!(self, driver => Panel::copy_grayscale_lsb(driver, bus, plane))
    }

    fn copy_grayscale_msb(&mut self, bus: &mut impl Bus, plane: &[u8]) -> bool {
        delegate!(self, driver => Panel::copy_grayscale_msb(driver, bus, plane))
    }

    fn display_gray(&mut self, bus: &mut impl Bus, turn_off: bool) -> bool {
        delegate!(self, driver => Panel::display_gray(driver, bus, turn_off))
    }

    fn cleanup_grayscale(&mut self, bus: &mut impl Bus, bw_frame: &[u8]) -> bool {
        delegate!(self, driver => Panel::cleanup_grayscale(driver, bus, bw_frame))
    }

    fn deep_sleep(&mut self, bus: &mut impl Bus) -> bool {
        delegate!(self, driver => Panel::deep_sleep(driver, bus))
    }
}
