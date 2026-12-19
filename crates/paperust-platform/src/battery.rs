//! The battery of the boards: the shown [`Status`], and the fuel gauges read as the boards show
//! them: the CW2017 of Xteink X4 Pro and the BQ27220 of Xteink X3. The X4, without a gauge,
//! estimates its battery from the ADC ([`crate::battery_estimate`]).
//!
//! The gauges' drivers, which set them up, restart them and load the design capacity, are
//! [`paperust_drivers::cw2017`] and [`paperust_drivers::bq27220`]; this module holds the battery
//! profile of X4 Pro and polls the drivers as `Cw2017Backend.cpp` and the BQ27220 branch of
//! `BatteryMonitor.cpp` of the C++ firmware do.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use paperust_drivers::bq27220::{Bq27220, Clock};
use paperust_drivers::cw2017::{Cw2017, Profile};

/// Battery profile of X4 Pro, as `kCw2017BatteryProfile`.
pub const X4PRO_PROFILE: Profile = [
    0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xaa, 0xbf, 0xb5, 0xb4, 0xa4, 0x9c, 0xeb, 0xe2, //
    0xdf, 0xe5, 0xca, 0xa0, 0x8a, 0x62, 0x53, 0x48, 0x40, 0x3a, 0x32, 0xb1, 0xae, 0xda, 0xb5, 0xff, //
    0xff, 0xff, 0xe8, 0xdb, 0xd9, 0xd6, 0xd4, 0xd2, 0xd0, 0xcb, 0xc3, 0xbc, 0x9e, 0x87, 0x7b, 0x71, //
    0x72, 0x7c, 0x8c, 0xa3, 0xb7, 0xc8, 0xa5, 0x4f, 0x00, 0x00, 0xab, 0x02, 0x00, 0x00, 0x00, 0x00, //
    0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x23,
];

/// What the gauge reported last; `None` until it gave a valid value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    pub percentage: Option<u16>,
    pub millivolts: Option<u16>,
}

/// How long a CW2017 value stands before the gauge is polled again.
pub const CW2017_POLL_MS: u32 = 1000;

/// One gauge value: the last good one and when it was polled.
#[derive(Debug, Clone, Copy, Default)]
struct Polled {
    at: Option<u32>,
    value: Option<u16>,
}

impl Polled {
    /// The value at `now_ms`: a new poll at most every [`CW2017_POLL_MS`], failed or not, and
    /// the last good value in between and after a poll without one.
    fn get(&mut self, now_ms: u32, poll: impl FnOnce() -> Option<u16>) -> Option<u16> {
        if self.at.is_none_or(|at| now_ms.wrapping_sub(at) >= CW2017_POLL_MS) {
            self.at = Some(now_ms);
            if let Some(value) = poll() {
                self.value = Some(value);
            }
        }
        self.value
    }
}

/// The CW2017 of X4 Pro, read as the board shows it: the charge and the voltage each polled at
/// most every [`CW2017_POLL_MS`], a poll without a value replaced by the last good one. The
/// polls also pace the driver's health checks and recovery.
pub struct Cw2017Monitor<I2C, D> {
    gauge: Cw2017<I2C, D>,
    percentage: Polled,
    millivolts: Polled,
}

impl<I2C: I2c, D: DelayNs> Cw2017Monitor<I2C, D> {
    pub fn new(gauge: Cw2017<I2C, D>) -> Self {
        Self { gauge, percentage: Polled::default(), millivolts: Polled::default() }
    }

    pub fn gauge_mut(&mut self) -> &mut Cw2017<I2C, D> {
        &mut self.gauge
    }

    /// Charge and voltage at `now_ms`, a millisecond clock that may wrap.
    pub fn read_status(&mut self, now_ms: u32) -> Status {
        let gauge = &mut self.gauge;
        let percentage = self.percentage.get(now_ms, || gauge.state_of_charge(now_ms).map(u16::from));
        let millivolts = self.millivolts.get(now_ms, || gauge.voltage(now_ms));
        Status { percentage, millivolts }
    }
}

/// How long a BQ27220 value stands before the gauge is read again (`kBqPollIntervalMs`).
pub const BQ27220_POLL_MS: u32 = 1000;
/// The plausible BQ27220 voltage, in millivolts; readings outside are bus noise.
const BQ27220_MILLIVOLTS: std::ops::RangeInclusive<u16> = 2500..=5000;
/// Pause before the second try of a BQ27220 current that never read (`isCharging`).
const BQ27220_RETRY_MS: u32 = 2;

/// What the X3 gauge gives: the battery and whether it charges, `None` until known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GaugeReading {
    pub status: Status,
    pub charging: Option<bool>,
}

/// One BQ27220 value: the last good one and when it was polled.
#[derive(Debug, Clone, Copy, Default)]
struct PolledUntilGood<T> {
    value: Option<T>,
    at: u32,
}

impl<T: Copy> PolledUntilGood<T> {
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
    percentage: PolledUntilGood<u16>,
    millivolts: PolledUntilGood<u16>,
    current: PolledUntilGood<i16>,
}

impl<I2C: I2c, T: DelayNs + Clock> GaugeMonitor<I2C, T> {
    pub fn new(gauge: Bq27220<I2C, T>) -> Self {
        Self {
            gauge,
            percentage: PolledUntilGood::default(),
            millivolts: PolledUntilGood::default(),
            current: PolledUntilGood::default(),
        }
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

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};
    use paperust_drivers::cw2017::{ADDRESS, Config};

    use super::*;

    const SOC: u8 = 0x04;

    /// A gauge of registers; `present` false refuses every transfer.
    struct FakeGauge {
        present: bool,
        registers: [u8; 256],
        reads: usize,
        writes: usize,
    }

    impl FakeGauge {
        /// `primeHealthyGauge`: running, the X4 Pro profile stored, 4096 mV, the given charge.
        fn healthy(soc: u8) -> Self {
            let mut registers = [0; 256];
            registers[0x00] = 0x0D;
            registers[0x0B] = 0x80;
            registers[0x10..0x60].copy_from_slice(&X4PRO_PROFILE);
            registers[0x02] = 0x33;
            registers[0x03] = 0x33;
            registers[usize::from(SOC)] = soc;
            Self { present: true, registers, reads: 0, writes: 0 }
        }
    }

    impl ErrorType for FakeGauge {
        type Error = ErrorKind;
    }

    impl I2c for FakeGauge {
        fn transaction(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            assert_eq!(address, ADDRESS);
            if !self.present {
                return Err(ErrorKind::Other);
            }
            match operations {
                [Operation::Write(register), Operation::Read(value)] => {
                    self.reads += 1;
                    value[0] = self.registers[usize::from(register[0])];
                }
                [Operation::Write(data)] => {
                    self.writes += 1;
                    self.registers[usize::from(data[0])] = data[1];
                }
                _ => panic!("the CW2017 has only one-byte register reads and writes"),
            }
            Ok(())
        }
    }

    /// The driver never waits with a healthy gauge.
    struct NoWaits;

    impl DelayNs for NoWaits {
        fn delay_ns(&mut self, _: u32) {
            panic!("a healthy gauge needs no wait");
        }
    }

    const PRO: Config = Config { profile: Some(&X4PRO_PROFILE), allow_configuration: true };

    fn bus(gauge: &mut Cw2017Monitor<FakeGauge, NoWaits>) -> &mut FakeGauge {
        gauge.gauge_mut().i2c_mut()
    }

    #[test]
    fn samples_are_cached_and_kept_through_failures() {
        let mut gauge = Cw2017Monitor::new(Cw2017::new(FakeGauge::healthy(75), NoWaits, PRO));
        assert_eq!(gauge.read_status(100), Status { percentage: Some(75), millivolts: Some(4096) });
        bus(&mut gauge).registers[usize::from(SOC)] = 10;
        let reads = bus(&mut gauge).reads;
        assert_eq!(gauge.read_status(100).percentage, Some(75), "rapid reads reuse the cached sample");
        assert_eq!(gauge.read_status(1099).percentage, Some(75));
        assert_eq!(bus(&mut gauge).reads, reads, "the gauge is polled at most once a second");
        bus(&mut gauge).present = false;
        assert_eq!(gauge.read_status(1100), Status { percentage: Some(75), millivolts: Some(4096) }, "a NACK keeps it");
        bus(&mut gauge).present = true;
        bus(&mut gauge).registers[0x10] = 0x12;
        bus(&mut gauge).registers[usize::from(SOC)] = 40;
        assert_eq!(gauge.read_status(2100).percentage, Some(40), "polling resumes after a transient failure");
        assert_eq!(bus(&mut gauge).registers[0x10], 0x12, "a sample failure does not rewrite the profile");
        bus(&mut gauge).registers[usize::from(SOC)] = 255;
        assert_eq!(gauge.read_status(3100).percentage, Some(40), "an invalid SOC keeps the last good sample");
        assert_eq!(bus(&mut gauge).writes, 0);
    }

    #[test]
    fn a_failed_first_poll_is_polled_again_a_second_later() {
        let mut absent = FakeGauge::healthy(75);
        absent.present = false;
        let mut gauge = Cw2017Monitor::new(Cw2017::new(absent, NoWaits, PRO));
        assert_eq!(gauge.read_status(100), Status::default());
        bus(&mut gauge).present = true;
        assert_eq!(gauge.read_status(1099), Status::default(), "unknown until the next poll");
        assert_eq!(gauge.read_status(1100), Status { percentage: Some(75), millivolts: Some(4096) });
    }

    /// The BQ27220 of X3, read through its driver on a fake bus.
    mod bq27220 {
        use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

        use super::super::*;
        use crate::xteink_c3::{
            BQ27220_ADDRESS, BQ27220_CURRENT_REGISTER, BQ27220_SOC_REGISTER, BQ27220_VOLTAGE_REGISTER,
        };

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
    }
}
