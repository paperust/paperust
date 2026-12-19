//! Which board the image runs on (`selectBoard` and `selectPanel` of C++ for the C3 image).
//!
//! The choice kept in NVS wins, in Paperust's namespace `paperust_hw` (`board_choice`,
//! `board_found`, and for the X3 controller `epd_choice`, `epd_found`, `epd_version`). A key
//! missing there is read once from PapyriX's namespace `papyrix_hw`, opened read-only, and stored
//! in `paperust_hw` (D2), so a device keeps the choice it had before the update. Without one,
//! X3 has a BQ27220 gauge, a DS3231 clock and a QMI8658 motion sensor on I2C (SDA GPIO20, SCL
//! GPIO0) and X4 has none of them (`runC3Probe`); a clear answer is stored. The panel probe checks the result: SSD1677 waveforms never go to a panel that looks
//! like a UC controller, and an unclear I2C probe is decided by the panel for this start only,
//! or not at all ([`xteink_c3::choose_board`]).

use std::time::Duration;

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::gpio::{Gpio0, Gpio20};
use esp_idf_svc::hal::i2c::{I2C0, I2cConfig, I2cDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};
use esp_idf_svc::sys::{self, EspError};
use paperust_epd::probe::{Report, Verdict};
use paperust_epd::x3_controller::{self, Controller};
use paperust_platform::Board;
use paperust_platform::board::I2cPins;
use paperust_platform::xteink_c3::{self, PanelLooks, ProbePass, Selection, StoredKey};

/// `kI2cTimeoutMs` of C++: a missing part must not hold the start.
const TIMEOUT_MS: u64 = 6;
/// `kInterPassDelayMs`.
const BETWEEN_PASSES: Duration = Duration::from_millis(2);
/// The probe's bus: the I2C bus of X3, the USB detection and the battery ADC of X4.
const PROBE_BUS: I2cPins = Board::X3.pins().i2c.expect("the X3 has its parts on I2C");
const I2C_SDA: i32 = PROBE_BUS.sda as i32;
const I2C_SCL: i32 = PROBE_BUS.scl as i32;
/// The panel's BUSY line: UC controllers hold it high when idle, SSD1677 low.
const BUSY: i32 = crate::C3_PINS.display.busy as i32;

fn read(i2c: &mut I2cDriver<'_>, address: u8, register: u8, out: &mut [u8]) -> bool {
    i2c.write_read(address, &[register], out, TickType::new_millis(TIMEOUT_MS).ticks()).is_ok()
}

fn read_u16(i2c: &mut I2cDriver<'_>, address: u8, register: u8) -> Option<u16> {
    let mut bytes = [0u8; 2];
    read(i2c, address, register, &mut bytes).then(|| u16::from_le_bytes(bytes))
}

fn pass(i2c: &mut I2cDriver<'_>) -> ProbePass {
    let bq27220 = read_u16(i2c, xteink_c3::BQ27220_ADDRESS, xteink_c3::BQ27220_SOC_REGISTER)
        .zip(read_u16(i2c, xteink_c3::BQ27220_ADDRESS, xteink_c3::BQ27220_VOLTAGE_REGISTER))
        .is_some_and(|(charge, millivolts)| xteink_c3::bq27220_plausible(charge, millivolts));
    let mut seconds = [0u8];
    let ds3231 = read(i2c, xteink_c3::DS3231_ADDRESS, xteink_c3::DS3231_SECONDS_REGISTER, &mut seconds)
        && xteink_c3::ds3231_seconds_plausible(seconds[0]);
    let qmi8658 = xteink_c3::QMI8658_ADDRESSES.into_iter().any(|address| {
        let mut identity = [0u8];
        read(i2c, address, xteink_c3::QMI8658_WHO_AM_I_REGISTER, &mut identity)
            && identity[0] == xteink_c3::QMI8658_WHO_AM_I
    });
    ProbePass { bq27220, ds3231, qmi8658 }
}

/// The I2C bus of X3 (`i2cHz` 400 kHz of the profile): the gauge and the clock.
pub fn i2c_bus(i2c: I2C0<'static>, sda: Gpio20<'static>, scl: Gpio0<'static>) -> Result<I2cDriver<'static>, EspError> {
    I2cDriver::new(i2c, sda, scl, &I2cConfig::new().baudrate(Hertz(400_000)))
}

/// Probes the I2C bus twice; `None` when the answer is unclear. The pins are plain inputs
/// without pulls afterwards, as `runC3Probe` leaves them (on X4 they are the battery ADC and
/// the USB detection), and the peripherals are free again.
pub fn probe_i2c(i2c: &mut I2C0<'static>, sda: &mut Gpio20<'static>, scl: &mut Gpio0<'static>) -> Option<Board> {
    let config = I2cConfig::new().baudrate(Hertz(400_000));
    // SAFETY: the driver made of the reborrowed peripherals is dropped at the end of this
    // function, never forgotten, so the peripherals are free again afterwards.
    let (i2c, sda, scl) = unsafe { (i2c.reborrow(), sda.reborrow(), scl.reborrow()) };
    let board = match I2cDriver::new(i2c, sda, scl, &config) {
        Ok(mut driver) => {
            let first = pass(&mut driver);
            std::thread::sleep(BETWEEN_PASSES);
            let second = pass(&mut driver);
            let board = xteink_c3::classify(first, second);
            log::info!("board probe: {first:?} {second:?} -> {board:?}");
            board
        }
        Err(error) => {
            log::error!("board: no I2C for the probe: {error}");
            None
        }
    };
    // SAFETY: GPIO calls with pin numbers that exist on the chip; the I2C driver that owned
    // them is gone.
    unsafe {
        for pin in [I2C_SDA, I2C_SCL] {
            sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_INPUT);
            sys::gpio_pullup_dis(pin);
            sys::gpio_pulldown_dis(pin);
        }
    }
    board
}

/// The level of BUSY now; call right after the panel probe, which leaves the controller reset
/// and idle and BUSY an input.
pub fn busy_idle_high() -> bool {
    // SAFETY: a GPIO read of a pin that exists on the chip; the probe made it an input.
    unsafe { sys::gpio_get_level(BUSY) != 0 }
}

/// What the panel looks like from the probe report and the BUSY level.
pub fn panel_looks(report: &Report, busy_high: bool) -> PanelLooks {
    xteink_c3::panel_looks(
        report.verdict == Verdict::Uc8279Confirmed,
        report.verdict != Verdict::Inconclusive,
        busy_high,
    )
}

/// The board choice and the X3 controller choice kept in NVS.
pub struct Stored {
    nvs: Option<EspNvs<NvsDefault>>,
    /// D2 one-time read: PapyriX's namespace, read-only, for keys missing from `nvs`.
    papyrix: Option<EspNvs<NvsDefault>>,
}

impl Stored {
    pub fn open(partition: Option<EspDefaultNvsPartition>) -> Self {
        let Some(partition) = partition else { return Self { nvs: None, papyrix: None } };
        let nvs = match EspNvs::new(partition.clone(), xteink_c3::NVS_NAMESPACE, true) {
            Ok(nvs) => Some(nvs),
            Err(error) => {
                log::warn!("board: NVS {} not open: {error}", xteink_c3::NVS_NAMESPACE);
                None
            }
        };
        // Read-only: Paperust never writes or erases PapyriX's namespace. Missing on a device
        // that never ran PapyriX, which is fine.
        let papyrix = EspNvs::new(partition, xteink_c3::PAPYRIX_NVS_NAMESPACE, false).ok();
        Self { nvs, papyrix }
    }

    /// A byte, or "auto" when missing or unreadable. A key missing from Paperust's namespace is
    /// taken from PapyriX's and stored in Paperust's (D2 one-time read).
    fn byte(&self, key: StoredKey) -> u8 {
        let get = |nvs: Option<&EspNvs<NvsDefault>>, name: &str| nvs.and_then(|nvs| nvs.get_u8(name).ok().flatten());
        let read =
            xteink_c3::read_stored(key, |name| get(self.nvs.as_ref(), name), |name| get(self.papyrix.as_ref(), name));
        if read.carry_over {
            let stored = self.nvs.as_ref().is_some_and(|nvs| nvs.set_u8(key.key, read.value).is_ok());
            log::info!(
                "board: {} = {} from PapyriX's {}{}",
                key.key,
                read.value,
                key.papyrix_key,
                if stored { "" } else { " (not stored)" }
            );
        }
        read.value
    }

    fn write(&self, key: StoredKey, value: u8) -> bool {
        let Some(nvs) = self.nvs.as_ref() else { return false };
        nvs.get_u8(key.key).ok().flatten() == Some(value) || nvs.set_u8(key.key, value).is_ok()
    }

    /// The stored board, if one decides.
    pub fn board(&self) -> Option<Selection> {
        let (override_value, cache_value) = (self.byte(xteink_c3::BOARD_OVERRIDE), self.byte(xteink_c3::BOARD_CACHE));
        let (selection, invalid_override, invalid_cache) = xteink_c3::resolve_stored(override_value, cache_value);
        if invalid_override {
            log::warn!("board: invalid override {override_value}");
        }
        if invalid_cache {
            log::warn!("board: invalid cache {cache_value}");
        }
        selection
    }

    /// Keeps a clear probe's answer.
    pub fn keep_board(&self, selection: &Selection) {
        if selection.write_cache && !self.write(xteink_c3::BOARD_CACHE, selection.stored_value) {
            log::warn!("board: cache write failed");
        }
    }

    /// The X3 controller: the stored one, else the probe's, which is kept when it is clear
    /// (`selectPanel`).
    pub fn x3_controller(&self, verdict: Verdict) -> Controller {
        let override_value = self.byte(xteink_c3::CONTROLLER_OVERRIDE);
        let cache_value = self.byte(xteink_c3::CONTROLLER_CACHE);
        let version = self.byte(xteink_c3::CONTROLLER_VERSION);
        let stored = x3_controller::resolve_stored(override_value, cache_value, version);
        if stored.invalid_override {
            log::warn!("panel: invalid override {override_value}");
        }
        if stored.invalid_cache {
            log::warn!("panel: invalid cache {cache_value} version {version}");
        }
        let decision = if stored.resolved { stored } else { x3_controller::resolve_probed(verdict) };
        let cached = decision.write_cache
            && self.write(xteink_c3::CONTROLLER_CACHE, decision.stored_value)
            && self.write(xteink_c3::CONTROLLER_VERSION, x3_controller::CACHE_VERSION);
        log::info!(
            "panel: {:?} ({}{})",
            decision.controller,
            decision.source.name(),
            if cached { ", cached" } else { "" }
        );
        decision.controller
    }
}
