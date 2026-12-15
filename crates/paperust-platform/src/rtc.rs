//! Calendar time and the real-time clocks on I2C that keep UTC while the device sleeps: the
//! BM8563 of Xteink X4 Pro and the DS3231 of Xteink X3.
//!
//! Ported from `RtcBackend.cpp` (the BM8563 and DS3231 branches) and `ClockPolicy.h` of the C++
//! firmware, with their tests.

/// I2C address of the BM8563.
pub const BM8563_ADDRESS: u8 = 0x51;
/// I2C address of the DS3231.
pub const DS3231_ADDRESS: u8 = 0x68;
/// 2000-01-01 00:00:00 UTC: earlier time means the clock was never set.
pub const EARLIEST_VALID_UTC: i64 = 946_684_800;

/// A UTC calendar time, as `board::DateTime`. `weekday` counts from Sunday = 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub weekday: u8,
}

pub const fn is_leap_year(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

pub const fn days_in_month(year: u16, month: u8) -> u8 {
    const DAYS: [u8; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    match month {
        2 if is_leap_year(year) => 29,
        1..=12 => DAYS[month as usize - 1],
        _ => 0,
    }
}

impl DateTime {
    /// `clock_policy::isValid`.
    pub const fn is_valid(&self) -> bool {
        self.year >= 1970
            && self.year <= 2099
            && self.month >= 1
            && self.month <= 12
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
            && self.weekday < 7
    }

    /// `clock_policy::toUnixSeconds`; `None` for an invalid time.
    pub const fn to_unix_seconds(&self) -> Option<i64> {
        if !self.is_valid() {
            return None;
        }
        let month = self.month as u32;
        let year = self.year as i64 - (month <= 2) as i64;
        let era = year / 400;
        let year_of_era = (year - era * 400) as u32;
        let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + self.day as u32 - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        let days = era * 146_097 + day_of_era as i64 - 719_468;
        Some(days * 86_400 + self.hour as i64 * 3600 + self.minute as i64 * 60 + self.second as i64)
    }

    /// The calendar time of `seconds` since 1970 (`gmtime_r`); `None` outside years 0 to 65535.
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        let days = seconds.div_euclid(86_400);
        let time = seconds.rem_euclid(86_400);
        // Days to civil date (H. Hinnant's algorithm).
        let z = days.checked_add(719_468)?;
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let mp = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = year_of_era.checked_add(era.checked_mul(400)?)? + i64::from(month <= 2);
        Some(Self {
            year: u16::try_from(year).ok()?,
            month: month as u8,
            day: day as u8,
            hour: (time / 3600) as u8,
            minute: (time / 60 % 60) as u8,
            second: (time % 60) as u8,
            // 1970-01-01 was a Thursday.
            weekday: (days + 4).rem_euclid(7) as u8,
        })
    }
}

pub const fn bcd_to_decimal(value: u8) -> u8 {
    (value >> 4) * 10 + (value & 0x0F)
}

pub const fn decimal_to_bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

/// Register access to the clock: `read` fills `out` from `register` on, `write` stores `data`
/// from `register` on; both `false` on a bus error.
pub trait RtcBus {
    fn read(&mut self, register: u8, out: &mut [u8]) -> bool;
    fn write(&mut self, register: u8, data: &[u8]) -> bool;
}

/// A clock that keeps UTC: what the firmware's wall clock needs of [`Bm8563`] and [`Ds3231`].
pub trait Rtc {
    /// True if the clock answers; sets it up to run.
    fn begin(&mut self) -> bool;
    /// The UTC seconds of a stored valid time.
    fn read_unix_seconds(&mut self) -> Option<i64>;
    /// Stores `value`; whether it took.
    fn write(&mut self, value: &DateTime) -> bool;
}

/// BM8563 (PCF8563 compatible).
pub struct Bm8563<B> {
    bus: B,
    available: bool,
}

impl<B: RtcBus> Bm8563<B> {
    pub fn new(bus: B) -> Self {
        Self { bus, available: false }
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// `RtcBackend::begin`: true if the clock answers; clears its control register (the clock
    /// runs, no test mode).
    pub fn begin(&mut self) -> bool {
        let mut status = [0];
        self.available = self.bus.read(0x00, &mut status);
        if self.available {
            self.bus.write(0x0D, &[0x00]);
        }
        self.available
    }

    /// `RtcBackend::read`: the stored UTC; `None` on a bus error or after the clock lost power
    /// (the VL bit). The result is not checked: see [`DateTime::is_valid`].
    pub fn read(&mut self) -> Option<DateTime> {
        if !self.available {
            return None;
        }
        let mut raw = [0u8; 7];
        if !self.bus.read(0x02, &mut raw) || raw[0] & 0x80 != 0 {
            return None;
        }
        Some(DateTime {
            second: bcd_to_decimal(raw[0] & 0x7F),
            minute: bcd_to_decimal(raw[1] & 0x7F),
            hour: bcd_to_decimal(raw[2] & 0x3F),
            day: bcd_to_decimal(raw[3] & 0x3F),
            weekday: raw[4] & 0x07,
            month: bcd_to_decimal(raw[5] & 0x1F),
            year: 2000 + u16::from(bcd_to_decimal(raw[6])),
        })
    }

    /// `RtcBackend::write`; clears the VL bit.
    pub fn write(&mut self, value: &DateTime) -> bool {
        if !self.available {
            return false;
        }
        let data = [
            decimal_to_bcd(value.second),
            decimal_to_bcd(value.minute),
            decimal_to_bcd(value.hour),
            decimal_to_bcd(value.day),
            decimal_to_bcd(value.weekday),
            decimal_to_bcd(value.month),
            decimal_to_bcd((value.year % 100) as u8),
        ];
        self.bus.write(0x02, &data)
    }

    /// `Clock::init` reading: the UTC seconds of a stored valid time.
    pub fn read_unix_seconds(&mut self) -> Option<i64> {
        self.read()?.to_unix_seconds()
    }
}

impl<B: RtcBus> Rtc for Bm8563<B> {
    fn begin(&mut self) -> bool {
        Bm8563::begin(self)
    }

    fn read_unix_seconds(&mut self) -> Option<i64> {
        Bm8563::read_unix_seconds(self)
    }

    fn write(&mut self, value: &DateTime) -> bool {
        Bm8563::write(self, value)
    }
}

/// DS3231 control register: `begin` writes [`DS3231_CONTROL`] to it.
const DS3231_CONTROL_REGISTER: u8 = 0x0E;
/// The oscillator runs on the backup battery, no square wave, the alarm interrupt pin in use
/// (INTCN set), as `RtcBackend::begin` sets it.
const DS3231_CONTROL: u8 = 0x04;
const DS3231_STATUS_REGISTER: u8 = 0x0F;
/// Status bit: the oscillator stopped (power lost) since the time was last set.
const DS3231_OSCILLATOR_STOPPED: u8 = 0x80;

/// DS3231 of Xteink X3. Weekdays are 1 to 7 in the chip, Sunday = 7.
pub struct Ds3231<B> {
    bus: B,
    available: bool,
}

impl<B: RtcBus> Ds3231<B> {
    pub fn new(bus: B) -> Self {
        Self { bus, available: false }
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// `RtcBackend::begin`: true if the status register reads; sets the control register.
    pub fn begin(&mut self) -> bool {
        let mut status = [0];
        self.available = self.bus.read(DS3231_STATUS_REGISTER, &mut status);
        if self.available {
            self.bus.write(DS3231_CONTROL_REGISTER, &[DS3231_CONTROL]);
        }
        self.available
    }

    /// `RtcBackend::read`: the stored UTC; `None` on a bus error or while the oscillator-stop
    /// flag says the clock lost its time. The result is not checked: see [`DateTime::is_valid`].
    pub fn read(&mut self) -> Option<DateTime> {
        if !self.available {
            return None;
        }
        let mut raw = [0u8; 7];
        let mut status = [0u8];
        if !self.bus.read(0x00, &mut raw)
            || !self.bus.read(DS3231_STATUS_REGISTER, &mut status)
            || status[0] & DS3231_OSCILLATOR_STOPPED != 0
        {
            return None;
        }
        Some(DateTime {
            second: bcd_to_decimal(raw[0] & 0x7F),
            minute: bcd_to_decimal(raw[1] & 0x7F),
            hour: bcd_to_decimal(raw[2] & 0x3F),
            weekday: bcd_to_decimal(raw[3] & 0x07) % 7,
            day: bcd_to_decimal(raw[4] & 0x3F),
            month: bcd_to_decimal(raw[5] & 0x1F),
            year: 2000 + u16::from(bcd_to_decimal(raw[6])),
        })
    }

    /// `RtcBackend::write`; clears the oscillator-stop flag after the time took.
    pub fn write(&mut self, value: &DateTime) -> bool {
        if !self.available {
            return false;
        }
        let data = [
            decimal_to_bcd(value.second),
            decimal_to_bcd(value.minute),
            decimal_to_bcd(value.hour),
            decimal_to_bcd(if value.weekday == 0 { 7 } else { value.weekday }),
            decimal_to_bcd(value.day),
            decimal_to_bcd(value.month),
            decimal_to_bcd((value.year % 100) as u8),
        ];
        if !self.bus.write(0x00, &data) {
            return false;
        }
        let mut status = [0u8];
        self.bus.read(DS3231_STATUS_REGISTER, &mut status)
            && self.bus.write(DS3231_STATUS_REGISTER, &[status[0] & !DS3231_OSCILLATOR_STOPPED])
    }

    /// The UTC seconds of a stored valid time.
    pub fn read_unix_seconds(&mut self) -> Option<i64> {
        self.read()?.to_unix_seconds()
    }
}

impl<B: RtcBus> Rtc for Ds3231<B> {
    fn begin(&mut self) -> bool {
        Ds3231::begin(self)
    }

    fn read_unix_seconds(&mut self) -> Option<i64> {
        Ds3231::read_unix_seconds(self)
    }

    fn write(&mut self, value: &DateTime) -> bool {
        Ds3231::write(self, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8, weekday: u8) -> DateTime {
        DateTime { year, month, day, hour, minute, second, weekday }
    }

    #[test]
    fn clock_policy_as_in_cpp() {
        assert!(at(2024, 2, 29, 23, 59, 59, 4).is_valid(), "a valid leap day");
        assert!(!at(2023, 2, 29, 0, 0, 0, 3).is_valid(), "an invalid leap day");
        assert!(!at(2024, 1, 1, 24, 0, 0, 1).is_valid(), "an invalid hour");
        assert_eq!(at(1970, 1, 1, 0, 0, 0, 4).to_unix_seconds(), Some(0));
        assert_eq!(at(2000, 2, 29, 0, 0, 0, 2).to_unix_seconds(), Some(951_782_400));
        assert_eq!(at(2100, 1, 1, 0, 0, 0, 5).to_unix_seconds(), None);
    }

    #[test]
    fn calendar_round_trips() {
        assert_eq!(DateTime::from_unix_seconds(1_772_892_309), Some(at(2026, 3, 7, 14, 5, 9, 6)));
        assert_eq!(DateTime::from_unix_seconds(4_102_444_799), Some(at(2099, 12, 31, 23, 59, 59, 4)));
        assert_eq!(DateTime::from_unix_seconds(-1), Some(at(1969, 12, 31, 23, 59, 59, 3)));
        assert_eq!(DateTime::from_unix_seconds(i64::MAX), None);
        assert_eq!(DateTime::from_unix_seconds(i64::MIN), None);
        for seconds in (0..4_102_444_800).step_by(86_400 * 7 + 3_607) {
            let time = DateTime::from_unix_seconds(seconds).unwrap();
            assert_eq!(time.to_unix_seconds(), Some(seconds), "{time:?}");
        }
    }

    #[test]
    fn bcd_as_in_cpp() {
        for value in 0..100 {
            assert_eq!(bcd_to_decimal(decimal_to_bcd(value)), value);
        }
        assert_eq!(bcd_to_decimal(0x23), 23);
        assert_eq!(decimal_to_bcd(59), 0x59);
    }

    #[derive(Default)]
    struct FakeChip {
        registers: [u8; 16],
        present: bool,
    }

    impl RtcBus for FakeChip {
        fn read(&mut self, register: u8, out: &mut [u8]) -> bool {
            let start = usize::from(register);
            let Some(source) = self.registers.get(start..start + out.len()).filter(|_| self.present) else {
                return false;
            };
            out.copy_from_slice(source);
            true
        }

        fn write(&mut self, register: u8, data: &[u8]) -> bool {
            let start = usize::from(register);
            let Some(target) = self.registers.get_mut(start..start + data.len()).filter(|_| self.present) else {
                return false;
            };
            target.copy_from_slice(data);
            true
        }
    }

    #[test]
    fn bm8563_as_in_cpp() {
        let mut absent = Bm8563::new(FakeChip::default());
        assert!(!absent.begin());
        assert_eq!(absent.read(), None);

        let mut rtc = Bm8563::new(FakeChip { present: true, ..FakeChip::default() });
        rtc.bus_mut().registers[0x0D] = 0x80;
        assert!(rtc.begin());
        assert_eq!(rtc.bus_mut().registers[0x0D], 0, "begin clears the control register");
        rtc.bus_mut().registers[0x02] = 0x80;
        assert_eq!(rtc.read(), None, "voltage loss invalidates saved time");
        let value = at(2026, 10, 25, 12, 34, 56, 0);
        assert!(rtc.write(&value), "new time repairs the invalid-time flag");
        assert_eq!(rtc.read(), Some(value), "Sunday and the day round-trip");
        assert_eq!(rtc.bus_mut().registers[0x02..0x09], [0x56, 0x34, 0x12, 0x25, 0x00, 0x10, 0x26]);
        assert_eq!(rtc.read_unix_seconds(), value.to_unix_seconds());
        rtc.bus_mut().registers[0x07] = 0x13;
        assert_eq!(rtc.read_unix_seconds(), None, "month 13 is not a time");
    }

    #[test]
    fn ds3231_as_in_cpp() {
        let mut absent = Ds3231::new(FakeChip::default());
        assert!(!absent.begin());
        assert_eq!(absent.read(), None);
        assert!(!absent.write(&at(2026, 1, 1, 0, 0, 0, 4)));

        let mut rtc = Ds3231::new(FakeChip { present: true, ..FakeChip::default() });
        assert!(rtc.begin());
        assert_eq!(rtc.bus_mut().registers[0x0E], 0x04, "begin sets the control register");
        rtc.bus_mut().registers[0x0F] = 0x88;
        assert_eq!(rtc.read(), None, "a stopped oscillator invalidates saved time");
        let sunday = at(2026, 10, 25, 12, 34, 56, 0);
        assert!(rtc.write(&sunday), "new time clears the oscillator-stop flag");
        assert_eq!(rtc.bus_mut().registers[0x0F], 0x08, "other status bits stay");
        assert_eq!(rtc.bus_mut().registers[0x00..0x07], [0x56, 0x34, 0x12, 0x07, 0x25, 0x10, 0x26]);
        assert_eq!(rtc.read(), Some(sunday), "Sunday is 7 in the chip and 0 here");
        let saturday = at(2099, 12, 31, 23, 59, 59, 6);
        assert!(rtc.write(&saturday));
        assert_eq!(rtc.read_unix_seconds(), saturday.to_unix_seconds());
        // Century and 12-hour bits are masked off as in C++.
        rtc.bus_mut().registers[0x05] = 0x81;
        assert_eq!(rtc.read().map(|time| time.month), Some(1));
        rtc.bus_mut().registers[0x05] = 0x13;
        assert_eq!(rtc.read_unix_seconds(), None, "month 13 is not a time");
    }
}
