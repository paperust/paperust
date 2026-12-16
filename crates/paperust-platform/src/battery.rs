//! The battery of the boards: the shown [`Status`], and the CW2017 gauge of Xteink X4 Pro read
//! as the board shows it.
//!
//! The gauge's driver, which sets it up and restarts it, is [`paperust_drivers::cw2017`]; this
//! module holds the battery profile of X4 Pro and polls the driver as `Cw2017Backend.cpp` of
//! the C++ firmware does.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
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
}
