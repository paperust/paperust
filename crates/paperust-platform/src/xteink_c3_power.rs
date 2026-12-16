//! Battery and external power of the ESP32-C3 boards: on X4 the battery voltage on the ADC of
//! GPIO0 behind a halving divider and USB on GPIO20; on X3 the BQ27220 fuel gauge on I2C, whose
//! charge current is also the sign of a charger. The gauge's driver, with its design-capacity
//! load, is [`paperust_drivers::bq27220`]; this module reads it as the board needs. Ported from
//! `BatteryMonitor.cpp` (the ADC and BQ27220 branches), `Battery.cpp`,
//! `BatteryEstimatePolicy.h`, `UsbPolicy.h` and the GPIO13 levels of `PowerPolicy.cpp`, with
//! the tests of `test/unit/battery`.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use paperust_drivers::bq27220::{Bq27220, Clock};

use crate::Board;
use crate::battery::Status;

/// How long an X4 battery reading stands before the ADC is read again (`kAdcPollIntervalMs`).
pub const ADC_POLL_MS: u32 = 5000;
/// How long a BQ27220 value stands before the gauge is read again (`kBqPollIntervalMs`).
pub const BQ27220_POLL_MS: u32 = 1000;
/// The plausible BQ27220 voltage, in millivolts; readings outside are bus noise.
const BQ27220_MILLIVOLTS: std::ops::RangeInclusive<u16> = 2500..=5000;
/// Pause before the second try of a BQ27220 current that never read (`isCharging`).
const BQ27220_RETRY_MS: u32 = 2;

/// The charge of a LiPo cell from its voltage (`percentageFromMillivolts`): a cubic fitted to
/// samples, clamped to 0..=100 and rounded.
pub fn adc_percentage(millivolts: u16) -> u16 {
    let volts = f64::from(millivolts) / 1000.0;
    let y = -144.9390 * volts * volts * volts + 1655.8629 * volts * volts - 6158.8520 * volts + 7501.3202;
    // In range after the clamp, so the cast is exact.
    y.clamp(0.0, 100.0).round() as u16
}

/// The battery voltage from the ADC pin voltage: the divider halves it.
pub fn adc_battery_millivolts(pin_millivolts: u16) -> u16 {
    pin_millivolts.saturating_mul(2)
}

/// The smoothed X4 charge, kept in RTC memory across deep sleep (`RetainedEstimate`): tenths of
/// a percent, with a magic word that tells it from leftover memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetainedEstimate {
    pub magic: u32,
    pub scaled_percent: u16,
}

impl RetainedEstimate {
    pub const MAGIC: u32 = 0x4241_5454;
    /// The most a kept estimate may differ from a new reading and still be used.
    pub const MAX_DELTA: u16 = 25;

    /// An estimate that starts at `raw_percent`.
    pub const fn seed(raw_percent: u16) -> Self {
        Self { magic: Self::MAGIC, scaled_percent: raw_percent.saturating_mul(10) }
    }

    /// The percentage shown.
    pub const fn display_percent(self) -> u16 {
        ((self.scaled_percent as u32 + 5) / 10) as u16
    }

    /// The estimate is whole and close enough to `raw_percent` to go on from.
    pub const fn is_usable(self, raw_percent: u16) -> bool {
        if self.magic != Self::MAGIC || self.scaled_percent > 1000 || raw_percent > 100 {
            return false;
        }
        self.display_percent().abs_diff(raw_percent) <= Self::MAX_DELTA
    }

    /// One step of the moving average towards `raw_percent`, or a new start from it.
    pub const fn update(self, raw_percent: u16) -> Self {
        if !self.is_usable(raw_percent) {
            return Self::seed(raw_percent);
        }
        let scaled = (self.scaled_percent as u32 * 9 + raw_percent as u32 * 10) / 10;
        Self { magic: Self::MAGIC, scaled_percent: scaled as u16 }
    }
}

/// The X4 battery: the ADC read at most every [`ADC_POLL_MS`], its percentage smoothed by a
/// [`RetainedEstimate`] (`Battery::readStatus` for `BatteryBackend::Adc`).
#[derive(Debug, Clone)]
pub struct AdcBattery {
    estimate: RetainedEstimate,
    /// The last status and when it was read.
    cached: Option<(u32, Status)>,
}

impl AdcBattery {
    /// Goes on from `retained`, the estimate kept in RTC memory (reset at a cold start).
    pub fn new(retained: RetainedEstimate) -> Self {
        Self { estimate: retained, cached: None }
    }

    /// The status at `now_ms`; `sample` reads the ADC pin in millivolts, `None` on an error.
    /// A failed sample gives the last status and is tried again at the next call.
    pub fn read_status(&mut self, now_ms: u32, sample: impl FnOnce() -> Option<u16>) -> Status {
        if let Some((at, status)) = self.cached
            && now_ms.wrapping_sub(at) < ADC_POLL_MS
        {
            return status;
        }
        let Some(pin_millivolts) = sample() else {
            return self.cached.map(|(_, status)| status).unwrap_or_default();
        };
        let millivolts = adc_battery_millivolts(pin_millivolts);
        self.estimate = self.estimate.update(adc_percentage(millivolts));
        let status = Status { percentage: Some(self.estimate.display_percent()), millivolts: Some(millivolts) };
        self.cached = Some((now_ms, status));
        status
    }

    /// The estimate to keep in RTC memory.
    pub fn retained(&self) -> RetainedEstimate {
        self.estimate
    }
}

/// The design capacity of the X3 cell (`designCapacityMah` of the X3 profile), which the
/// firmware loads into the gauge with [`Bq27220::with_design_capacity`].
pub const X3_DESIGN_CAPACITY_MAH: u16 = 650;

/// What the X3 gauge gives: the battery and whether it charges, `None` until known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GaugeReading {
    pub status: Status,
    pub charging: Option<bool>,
}

/// One gauge value: the last good one and when it was polled.
#[derive(Debug, Clone, Copy, Default)]
struct Polled<T> {
    value: Option<T>,
    at: u32,
}

impl<T: Copy> Polled<T> {
    /// The value at `now_ms`: the last good one within [`BQ27220_POLL_MS`] of its poll, else a
    /// new reading, else the last good one. Nothing good yet: read every time.
    fn get(&mut self, now_ms: u32, read: impl FnOnce() -> Option<T>) -> Option<T> {
        if self.value.is_some() && now_ms.wrapping_sub(self.at) < BQ27220_POLL_MS {
            return self.value;
        }
        self.at = now_ms;
        if let Some(value) = read() {
            self.value = Some(value);
        }
        self.value
    }
}

/// The BQ27220 of X3, read as `BatteryMonitor` reads it: charge, voltage and current each
/// polled at most every [`BQ27220_POLL_MS`], a failed or implausible reading replaced by the
/// last good one. Unlike C++, which shows 100 % and 4100 mV until the first good reading, the
/// values stay `None` until then, which the shell shows as unknown.
pub struct GaugeMonitor<I2C, T> {
    gauge: Bq27220<I2C, T>,
    percentage: Polled<u16>,
    millivolts: Polled<u16>,
    current: Polled<i16>,
}

impl<I2C: I2c, T: DelayNs + Clock> GaugeMonitor<I2C, T> {
    pub fn new(gauge: Bq27220<I2C, T>) -> Self {
        Self { gauge, percentage: Polled::default(), millivolts: Polled::default(), current: Polled::default() }
    }

    /// The driver, for the design-capacity load.
    pub fn gauge_mut(&mut self) -> &mut Bq27220<I2C, T> {
        &mut self.gauge
    }

    /// The gauge at `now_ms`. Charging means a positive current; a current that never read is
    /// tried twice, 2 ms apart (`isCharging`).
    pub fn read(&mut self, now_ms: u32) -> GaugeReading {
        let gauge = &mut self.gauge;
        let percentage = self.percentage.get(now_ms, || gauge.state_of_charge().ok().filter(|percent| *percent <= 100));
        let millivolts =
            self.millivolts.get(now_ms, || gauge.voltage().ok().filter(|mv| BQ27220_MILLIVOLTS.contains(mv)));
        let current = self.current.get(now_ms, || {
            gauge.current().ok().or_else(|| {
                gauge.timer_mut().delay_ms(BQ27220_RETRY_MS);
                gauge.current().ok()
            })
        });
        GaugeReading { status: Status { percentage, millivolts }, charging: current.map(|milliamps| milliamps > 0) }
    }
}

/// The signs of external power the board has (`UsbPolicy::Inputs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerSigns {
    /// X4: GPIO20 high.
    pub detect_pin_high: bool,
    /// X3: the gauge reports a charge current.
    pub gauge_charging: Option<bool>,
    /// A computer on the USB Serial/JTAG port.
    pub usb_host: bool,
}

/// External power (`UsbPolicy::evaluate` with the C3 profiles): on X3 the gauge charging (a
/// charger that stopped at a full battery does not count), on X4 the detect pin; on both a
/// computer on the USB port.
pub fn external_power(board: Board, signs: PowerSigns) -> bool {
    let board_sign = match board {
        Board::X3 => signs.gauge_charging == Some(true),
        _ => signs.detect_pin_high,
    };
    board_sign || signs.usb_host
}

/// The level GPIO13 holds through deep sleep (`prepareSleepPins`): the X4 battery latch stays
/// on with external power and for a timer wake (the board would lose power otherwise); the X3
/// card power stays on only for a timer wake, which needs it high to start the chip.
pub fn gpio13_high_in_sleep(board: Board, external_power: bool, timer_wake: bool) -> bool {
    match board {
        Board::X3 => timer_wake,
        _ => external_power || timer_wake,
    }
}

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

    use super::*;
    use crate::xteink_c3::{BQ27220_ADDRESS, BQ27220_CURRENT_REGISTER, BQ27220_SOC_REGISTER, BQ27220_VOLTAGE_REGISTER};

    #[test]
    fn adc_curve_as_in_cpp() {
        for (millivolts, percent) in [(3500, 15), (3700, 41), (3800, 55), (3900, 70), (4000, 84), (4100, 96)] {
            assert_eq!(adc_percentage(millivolts), percent, "{millivolts} mV");
        }
        let mut previous = adc_percentage(3500);
        for millivolts in 3501..=4150 {
            let percent = adc_percentage(millivolts);
            assert!(percent >= previous, "monotonic at {millivolts} mV");
            previous = percent;
        }
        for millivolts in [4150, 4200, 4500] {
            assert_eq!(adc_percentage(millivolts), 100);
        }
        assert_eq!(adc_percentage(5000), 0, "the cubic clamps low");
        assert!((0..=u16::MAX).all(|millivolts| adc_percentage(millivolts) <= 100));
        assert_eq!(adc_battery_millivolts(2000), 4000);
        assert_eq!(adc_battery_millivolts(u16::MAX), u16::MAX);
    }

    #[test]
    fn estimate_as_in_cpp() {
        let initial = RetainedEstimate::seed(86);
        assert!(initial.is_usable(86));
        assert_eq!(initial.display_percent(), 86);
        let retained94 = RetainedEstimate::seed(94);
        assert!(retained94.is_usable(86), "a plausible kept estimate survives a restart");
        let filtered = retained94.update(86);
        assert_eq!(filtered.display_percent(), 93, "the average moves gradually");
        assert_eq!(filtered.update(85).display_percent(), 92);
        assert!(!RetainedEstimate { magic: 0, ..retained94 }.is_usable(86), "bad magic");
        assert!(!RetainedEstimate { scaled_percent: 1001, ..retained94 }.is_usable(86), "out of range");
        assert!(!RetainedEstimate::seed(100).is_usable(40), "too far from the reading");
        assert_eq!(RetainedEstimate::seed(100).update(40).display_percent(), 40);
        assert!(!RetainedEstimate::default().is_usable(0), "zeroed memory is no estimate");
        let garbage = RetainedEstimate { magic: RetainedEstimate::MAGIC, scaled_percent: u16::MAX };
        assert_eq!(garbage.update(50).display_percent(), 50);
        assert_eq!(garbage.display_percent(), 6554, "no overflow");
    }

    /// `BatteryAdcResumeTest`: minute wakes track the charge, polling stays bounded, a cold
    /// start starts over.
    #[test]
    fn adc_battery_as_in_cpp() {
        let mut battery = AdcBattery::new(RetainedEstimate::default());
        assert_eq!(battery.read_status(0, || Some(4150 / 2)).percentage, Some(100));
        let mut retained = battery.retained();
        let mut percentage = 100;
        for _minute in 0..60 {
            let mut woke = AdcBattery::new(retained);
            let mut reads = 0;
            let status = woke.read_status(0, || {
                reads += 1;
                Some(2000)
            });
            assert_eq!(reads, 1);
            assert_eq!(status.millivolts, Some(4000));
            let shown = status.percentage.unwrap();
            assert!(shown <= percentage && shown >= 84);
            percentage = shown;
            retained = woke.retained();
        }
        assert_eq!(percentage, 84);

        let mut awake = AdcBattery::new(retained);
        assert_eq!(awake.read_status(0, || Some(2000)).percentage, Some(84));
        assert_eq!(awake.read_status(4999, || Some(1750)).percentage, Some(84), "cached");
        assert_eq!(awake.read_status(5000, || Some(1750)).percentage, Some(15), "far off: starts over");
        assert_eq!(awake.read_status(10_000, || None).percentage, Some(15), "a failed sample keeps the last");
        assert_eq!(AdcBattery::new(RetainedEstimate::default()).read_status(0, || None), Status::default());

        let mut cold = AdcBattery::new(RetainedEstimate::default());
        assert_eq!(cold.read_status(0, || Some(4150 / 2)).percentage, Some(100));
        // The clock of milliseconds wraps.
        let mut wrapping = AdcBattery::new(RetainedEstimate::default());
        wrapping.read_status(u32::MAX - 10, || Some(2000));
        assert_eq!(wrapping.read_status(100, || Some(1750)).millivolts, Some(4000), "within the poll");
    }

    /// The gauge's registers, each readable or failing; every read counted.
    #[derive(Default)]
    struct FakeGauge {
        soc: Option<u16>,
        millivolts: Option<u16>,
        current: Option<u16>,
        reads: usize,
    }

    impl ErrorType for FakeGauge {
        type Error = ErrorKind;
    }

    impl I2c for FakeGauge {
        fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            assert_eq!(address, BQ27220_ADDRESS);
            let [Operation::Write([register]), Operation::Read(word)] = operations else {
                return Err(ErrorKind::Other);
            };
            self.reads += 1;
            let value = match *register {
                BQ27220_SOC_REGISTER => self.soc,
                BQ27220_VOLTAGE_REGISTER => self.millivolts,
                BQ27220_CURRENT_REGISTER => self.current,
                _ => None,
            };
            word.copy_from_slice(&value.ok_or(ErrorKind::Other)?.to_le_bytes());
            Ok(())
        }
    }

    /// The waits, added up.
    #[derive(Default)]
    struct Waits(u32);

    impl DelayNs for Waits {
        fn delay_ns(&mut self, nanoseconds: u32) {
            self.0 += nanoseconds / 1_000_000;
        }
    }

    impl Clock for Waits {
        fn now_ms(&mut self) -> u32 {
            self.0
        }
    }

    #[test]
    fn bq27220_as_in_cpp() {
        let mut gauge = GaugeMonitor::new(Bq27220::new(FakeGauge::default(), Waits::default()));
        assert_eq!(gauge.read(0), GaugeReading::default(), "nothing before the first good reading");
        assert_eq!(gauge.gauge_mut().i2c_mut().reads, 4, "the current is tried twice");
        assert_eq!(gauge.gauge_mut().timer_mut().0, 2);
        assert_eq!(gauge.read(1).status, Status::default(), "no reading: read again at once");

        *gauge.gauge_mut().i2c_mut() =
            FakeGauge { soc: Some(80), millivolts: Some(3900), current: Some(150), ..FakeGauge::default() };
        fn bus(gauge: &mut GaugeMonitor<FakeGauge, Waits>) -> &mut FakeGauge {
            gauge.gauge_mut().i2c_mut()
        }

        let reading = gauge.read(10);
        assert_eq!(reading.status, Status { percentage: Some(80), millivolts: Some(3900) });
        assert_eq!(reading.charging, Some(true));
        bus(&mut gauge).soc = Some(79);
        assert_eq!(gauge.read(1009).status.percentage, Some(80), "polled at most once a second");
        assert_eq!(gauge.read(1010).status.percentage, Some(79));

        // Implausible or failed readings keep the last good value.
        bus(&mut gauge).soc = Some(101);
        bus(&mut gauge).millivolts = Some(5001);
        bus(&mut gauge).current = None;
        let reading = gauge.read(2100);
        assert_eq!(reading.status, Status { percentage: Some(79), millivolts: Some(3900) });
        assert_eq!(reading.charging, Some(true));
        bus(&mut gauge).millivolts = Some(2499);
        assert_eq!(gauge.read(3200).status.millivolts, Some(3900));

        // A negative current: discharging; zero: a charger that stopped.
        bus(&mut gauge).current = Some((-120i16) as u16);
        assert_eq!(gauge.read(4300).charging, Some(false));
        bus(&mut gauge).current = Some(0);
        assert_eq!(gauge.read(5400).charging, Some(false));
    }

    #[test]
    fn external_power_as_in_cpp() {
        let host = PowerSigns { usb_host: true, ..PowerSigns::default() };
        let pin = PowerSigns { detect_pin_high: true, ..PowerSigns::default() };
        let charging = PowerSigns { gauge_charging: Some(true), ..PowerSigns::default() };
        assert!(external_power(Board::X3, host) && external_power(Board::X4, host));
        assert!(external_power(Board::X4, pin) && !external_power(Board::X3, pin), "X3 has no detect pin");
        assert!(external_power(Board::X3, charging) && !external_power(Board::X4, charging), "X4 has no gauge");
        assert!(!external_power(Board::X3, PowerSigns { gauge_charging: Some(false), ..PowerSigns::default() }));
        assert!(!external_power(Board::X4, PowerSigns::default()));
    }

    #[test]
    fn gpio13_as_in_cpp() {
        assert!(!gpio13_high_in_sleep(Board::X4, false, false), "on battery the latch switches X4 off");
        assert!(gpio13_high_in_sleep(Board::X4, true, false), "external power keeps the latch");
        assert!(gpio13_high_in_sleep(Board::X4, false, true));
        assert!(!gpio13_high_in_sleep(Board::X3, true, false), "the X3 card loses power");
        assert!(gpio13_high_in_sleep(Board::X3, false, true), "the timer wake needs it high");
    }
}
