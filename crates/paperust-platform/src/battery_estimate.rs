//! The battery estimate of X4: the cell voltage on the ADC of GPIO0 behind a halving divider,
//! turned into a charge by a curve and smoothed by an estimate kept across deep sleep. Ported
//! from the ADC branch of `BatteryMonitor.cpp`, `Battery.cpp` and `BatteryEstimatePolicy.h` of
//! the C++ firmware, with the tests of `test/unit/battery`.

use crate::battery::Status;

/// How long an X4 battery reading stands before the ADC is read again (`kAdcPollIntervalMs`).
pub const ADC_POLL_MS: u32 = 5000;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
