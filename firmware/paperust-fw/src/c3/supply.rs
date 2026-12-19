//! Battery and external power of X3 and X4 (`Battery` and `Usb` of the C++ firmware for the
//! C3 profiles); the logic is in [`paperust_platform::battery`], [`paperust_platform::battery_estimate`]
//! and the boards' [`paperust_platform::power::PowerPolicy`], the gauge's driver in
//! [`paperust_drivers::bq27220`].
//!
//! X4: the battery voltage on the ADC of GPIO0, read by the input thread, which owns ADC1
//! ([`AdcSampler`]), and USB on GPIO20. X3: the BQ27220 gauge on the I2C bus (SDA GPIO20, SCL
//! GPIO0) it shares with the DS3231 clock; a charge current is the sign of a charger. On both, a
//! computer on the USB Serial/JTAG port counts as external power.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use embedded_hal::delay::DelayNs;
use esp_idf_svc::hal::gpio::{Input, PinDriver};
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys;
use paperust_drivers::bq27220::{self, Bq27220};
use paperust_platform::Board;
use paperust_platform::battery::{GaugeMonitor, Status};
use paperust_platform::battery_estimate::{AdcBattery, RetainedEstimate};
use paperust_platform::power::PowerSigns;

use crate::i2c::SharedI2c;

/// The BQ27220 transfer timeout (`kBqTimeoutMs`).
const GAUGE_TIMEOUT_MS: u64 = 6;
/// External power counts as gone only after this long without a sign of it, so that a glitch
/// does not end the clock shown on a charger.
const POWER_GONE_AFTER: Duration = Duration::from_secs(10);
/// "No value" in [`LAST`].
const UNKNOWN: u32 = 0xFFFF;

/// The X4 estimate kept through deep sleep (`RTC_NOINIT_ATTR retainedX4Estimate`): `.rtc.data`
/// is loaded anew, zeroed, at every reset other than a deep-sleep wake. C++ clears its estimate
/// only at a power-on reset and keeps it through a software restart; here such a restart
/// starts the estimate over.
#[unsafe(link_section = ".rtc.data")]
static RETAINED_MAGIC: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".rtc.data")]
static RETAINED_SCALED: AtomicU32 = AtomicU32::new(0);

/// The X4 battery published by the input thread: percentage in the high half, millivolts in
/// the low half, [`UNKNOWN`] for none.
static LAST: AtomicU32 = AtomicU32::new(UNKNOWN << 16 | UNKNOWN);

fn publish(status: Status) {
    let percentage = status.percentage.map_or(UNKNOWN, u32::from);
    let millivolts = status.millivolts.map_or(UNKNOWN, u32::from);
    LAST.store(percentage << 16 | millivolts, Ordering::Relaxed);
}

fn published() -> Status {
    let packed = LAST.load(Ordering::Relaxed);
    let known = |value: u32| (value != UNKNOWN).then_some(value as u16);
    Status { percentage: known(packed >> 16), millivolts: known(packed & 0xFFFF) }
}

/// The X4 battery on the ADC, for the input thread, which owns ADC1.
pub struct AdcSampler {
    battery: AdcBattery,
}

impl AdcSampler {
    pub fn new() -> Self {
        let retained = RetainedEstimate {
            magic: RETAINED_MAGIC.load(Ordering::Relaxed),
            scaled_percent: RETAINED_SCALED.load(Ordering::Relaxed) as u16,
        };
        Self { battery: AdcBattery::new(retained) }
    }

    /// Reads the battery when due; `sample` gives the pin voltage in millivolts.
    pub fn poll(&mut self, now_ms: u32, sample: impl FnOnce() -> Option<u16>) {
        publish(self.battery.read_status(now_ms, sample));
        let retained = self.battery.retained();
        RETAINED_MAGIC.store(retained.magic, Ordering::Relaxed);
        RETAINED_SCALED.store(u32::from(retained.scaled_percent), Ordering::Relaxed);
    }
}

/// The waits of the gauge and the clock of its design-capacity load.
pub struct GaugeTimer {
    /// The start, the zero of `millis()`.
    boot: Instant,
}

impl DelayNs for GaugeTimer {
    fn delay_ns(&mut self, nanoseconds: u32) {
        std::thread::sleep(Duration::from_nanos(nanoseconds.into()));
    }

    fn delay_ms(&mut self, milliseconds: u32) {
        std::thread::sleep(Duration::from_millis(milliseconds.into()));
    }
}

impl bq27220::Clock for GaugeTimer {
    fn now_ms(&mut self) -> u32 {
        self.boot.elapsed().as_millis() as u32
    }
}

/// The BQ27220 on the I2C bus it shares with the DS3231.
type X3Gauge = GaugeMonitor<SharedI2c<'static>, GaugeTimer>;

fn gauge_bus(i2c: Arc<Mutex<I2cDriver<'static>>>) -> SharedI2c<'static> {
    SharedI2c::new(i2c, GAUGE_TIMEOUT_MS)
}

/// A computer on the USB Serial/JTAG port.
pub fn usb_host() -> bool {
    // SAFETY: a plain query of the USB Serial/JTAG controller.
    unsafe { sys::usb_serial_jtag_is_connected() }
}

/// Where the battery and the signs of power come from.
pub enum Sensors {
    /// X3: the gauge.
    Gauge(X3Gauge),
    /// X4: the USB detect pin; the battery comes from the input thread.
    Detect(PinDriver<'static, Input>),
    /// The bus or the pin did not start: no battery, only the USB host.
    Absent,
}

impl Sensors {
    /// The gauge, read only (`allowConfiguration` false), as on a timer wake.
    pub fn gauge(i2c: Arc<Mutex<I2cDriver<'static>>>, boot: Instant) -> Self {
        Self::Gauge(GaugeMonitor::new(Bq27220::new(gauge_bus(i2c), GaugeTimer { boot })))
    }

    /// The gauge with the load of the design capacity of the board's cell, 650 mAh on X3
    /// (`allowConfiguration`).
    pub fn configured_gauge(i2c: Arc<Mutex<I2cDriver<'static>>>, boot: Instant, design_capacity_mah: u16) -> Self {
        let gauge = Bq27220::with_design_capacity(gauge_bus(i2c), GaugeTimer { boot }, design_capacity_mah);
        Self::Gauge(GaugeMonitor::new(gauge))
    }

    /// One short step of the design-capacity load, from the main loop
    /// (`serviceDesignCapacity`).
    pub fn service_design_capacity(&mut self, now_ms: u32) {
        if let Self::Gauge(gauge) = self {
            gauge.gauge_mut().service_design_capacity(now_ms);
        }
    }

    /// Before sleep (`finishDesignCapacity`): leaves the gauge sealed and out of CONFIG UPDATE.
    /// A failure is logged and the device sleeps anyway, as in C++; the next start reads the
    /// gauge and closes it.
    pub fn finish_design_capacity(&mut self) {
        if let Self::Gauge(gauge) = self
            && !gauge.gauge_mut().finish_design_capacity()
        {
            log::error!("gauge: close-out of the capacity load failed; sleeping anyway");
        }
    }

    /// The battery and the signs of external power at `now_ms`.
    pub fn read(&mut self, now_ms: u32) -> (Status, PowerSigns) {
        let usb_host = usb_host();
        match self {
            Self::Gauge(gauge) => {
                let reading = gauge.read(now_ms);
                (reading.status, PowerSigns { gauge_charging: reading.charging, usb_host, ..PowerSigns::default() })
            }
            Self::Detect(pin) => {
                (published(), PowerSigns { detect_pin_high: pin.is_high(), usb_host, ..PowerSigns::default() })
            }
            Self::Absent => (Status::default(), PowerSigns { usb_host, ..PowerSigns::default() }),
        }
    }
}

/// External power as the clock on a charger needs it: it counts as gone only after
/// [`POWER_GONE_AFTER`] without a sign of it.
pub struct ExternalPower {
    board: Board,
    /// When external power was seen last.
    seen: Option<Instant>,
}

impl ExternalPower {
    pub fn new(board: Board) -> Self {
        Self { board, seen: None }
    }

    /// Whether external power is on, given the signs now.
    pub fn connected(&mut self, signs: PowerSigns) -> bool {
        if self.board.power().external_power(signs) {
            self.seen = Some(Instant::now());
        }
        self.seen.is_some_and(|seen| seen.elapsed() < POWER_GONE_AFTER)
    }
}
