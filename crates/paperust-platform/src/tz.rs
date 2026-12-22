//! Time zones as POSIX `TZ` rules (`CET-1CEST,M3.5.0,M10.5.0/3`, the footer of a compiled tzdata
//! zone): the offset from UTC that a rule gives at a moment, daylight saving time included.
//!
//! The screens, the simulator and the time stamps of the firmware's files use this evaluation,
//! not the C library's. A rule is parsed into a few numbers, without allocating: names are checked and dropped.
//!
//! The grammar is POSIX's with the extensions of RFC 8536 that tzdata uses: names in `<...>`
//! (`<+03>-3`), and transition times from -167 to 167 hours (`M3.5.0/-2`).

/// A parsed rule: standard time and, if the zone has it, daylight saving time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// Seconds east of UTC in standard time.
    standard: i32,
    daylight: Option<Daylight>,
}

/// Daylight saving time: its offset and when it starts and ends each year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Daylight {
    /// Seconds east of UTC.
    offset: i32,
    /// Given in standard time.
    start: Change,
    /// Given in daylight saving time.
    end: Change,
}

/// A day of the year and the local time of a change on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Change {
    day: Day,
    /// Seconds after the local midnight of the day; may be negative or past a day.
    time: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Day {
    /// `Jn`: the day 1 to 365, February 29 never counted.
    Julian(u16),
    /// `n`: the day 0 to 365, February 29 counted in a leap year.
    Ordinal(u16),
    /// `Mm.w.d`: the weekday `d` (0 Sunday) of the week `w` (1 to 5, 5 the last) of the month
    /// `m`.
    Month { month: u8, week: u8, weekday: u8 },
}

/// The changes of `M3.2.0,M11.1.0`, which the C library of ESP-IDF (newlib) and glibc take for
/// a rule with daylight saving time and no changes: those of the United States.
const DEFAULT_CHANGES: (Change, Change) = (
    Change { day: Day::Month { month: 3, week: 2, weekday: 0 }, time: 7200 },
    Change { day: Day::Month { month: 11, week: 1, weekday: 0 }, time: 7200 },
);

impl Rule {
    /// UTC, all year.
    pub const UTC: Rule = Rule { standard: 0, daylight: None };

    /// The rule of a `TZ` text; `None` for anything POSIX and RFC 8536 do not allow.
    pub fn parse(text: &str) -> Option<Rule> {
        let mut cursor = Cursor { bytes: text.as_bytes(), at: 0 };
        cursor.name()?;
        let standard = -cursor.offset(24)?;
        if cursor.done() {
            return Some(Rule { standard, daylight: None });
        }
        cursor.name()?;
        let offset = if cursor.peek().is_some_and(|byte| byte.is_ascii_digit() || byte == b'+' || byte == b'-') {
            -cursor.offset(24)?
        } else {
            standard + 3600
        };
        let (start, end) = if cursor.done() {
            DEFAULT_CHANGES
        } else {
            cursor.expect(b',')?;
            let start = cursor.change()?;
            cursor.expect(b',')?;
            let end = cursor.change()?;
            (start, end)
        };
        cursor.done().then_some(Rule { standard, daylight: Some(Daylight { offset, start, end }) })
    }

    /// Seconds east of UTC at the UTC moment `utc` (Unix seconds).
    pub fn offset_at(&self, utc: i64) -> i32 {
        if self.is_daylight_at(utc) {
            self.daylight.map_or(self.standard, |daylight| daylight.offset)
        } else {
            self.standard
        }
    }

    /// Whether daylight saving time is in force at `utc`.
    pub fn is_daylight_at(&self, utc: i64) -> bool {
        let Some(daylight) = self.daylight else { return false };
        // No clock shows a year past these; the sums below stay far from the ends of an `i64`.
        let utc = utc.clamp(-MOMENTS, MOMENTS);
        // The year of the local standard time: the changes of the year it is there.
        let year = civil_from_days((utc + i64::from(self.standard)).div_euclid(86_400)).0;
        let start = daylight.start.utc(year, self.standard);
        let end = daylight.end.utc(year, daylight.offset);
        if start <= end { start <= utc && utc < end } else { utc < end || utc >= start }
    }

    /// Whether the zone changes to daylight saving time and back.
    pub fn has_daylight(&self) -> bool {
        self.daylight.is_some()
    }
}

/// The moments a rule is worked out for: some 30,000 years around 1970.
const MOMENTS: i64 = 1_000_000_000_000;

impl Change {
    /// The UTC moment of the change in `year`, its local time being `offset` seconds east.
    fn utc(&self, year: i64, offset: i32) -> i64 {
        let first = days_from_civil(year, 1, 1);
        let leap = is_leap(year);
        let day = match self.day {
            Day::Julian(day) => first + i64::from(day) - 1 + i64::from(leap && day >= 60),
            Day::Ordinal(day) => first + i64::from(day),
            Day::Month { month, week, weekday } => {
                let start = days_from_civil(year, month, 1);
                // 1970-01-01 was a Thursday.
                let first_weekday = (start + 4).rem_euclid(7);
                let mut day = (i64::from(weekday) - first_weekday).rem_euclid(7) + 7 * (i64::from(week) - 1);
                let length = month_length(year, month);
                while day >= length {
                    day -= 7;
                }
                start + day
            }
        };
        day * 86_400 + i64::from(self.time) - i64::from(offset)
    }
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_length(year: i64, month: u8) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar (`days_from_civil` of
/// Howard Hinnant's date algorithms).
fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day of a count of days from 1970-01-01 (`civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u8;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 } as u8;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Reads a rule byte by byte.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn done(&self) -> bool {
        self.at == self.bytes.len()
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.at += 1)
    }

    /// A name: three letters or more, or three or more letters, digits and signs in `<...>`.
    fn name(&mut self) -> Option<()> {
        let quoted = self.expect(b'<').is_some();
        let start = self.at;
        while let Some(byte) = self.peek() {
            let allowed =
                byte.is_ascii_alphabetic() || (quoted && (byte.is_ascii_digit() || byte == b'+' || byte == b'-'));
            if !allowed {
                break;
            }
            self.at += 1;
        }
        let long_enough = self.at - start >= 3;
        if quoted {
            self.expect(b'>')?;
        }
        long_enough.then_some(())
    }

    /// A number of at most `digits` digits.
    fn number(&mut self, digits: usize) -> Option<i32> {
        let start = self.at;
        let mut value = 0i32;
        while let Some(byte) = self.peek().filter(u8::is_ascii_digit) {
            if self.at - start == digits {
                return None;
            }
            value = value * 10 + i32::from(byte - b'0');
            self.at += 1;
        }
        (self.at > start).then_some(value)
    }

    /// `[+-]hh[:mm[:ss]]` in seconds, the hours at most `max_hours`.
    fn offset(&mut self, max_hours: i32) -> Option<i32> {
        let sign = match self.peek() {
            Some(b'-') => {
                self.at += 1;
                -1
            }
            Some(b'+') => {
                self.at += 1;
                1
            }
            _ => 1,
        };
        let hours = self.number(3).filter(|hours| *hours <= max_hours)?;
        let mut seconds = hours * 3600;
        for unit in [60, 1] {
            if self.expect(b':').is_none() {
                break;
            }
            seconds += self.number(2).filter(|part| *part < 60)? * unit;
        }
        Some(sign * seconds)
    }

    /// `date[/time]`.
    fn change(&mut self) -> Option<Change> {
        let day = match self.peek()? {
            b'J' => {
                self.at += 1;
                Day::Julian(self.number(3).filter(|day| (1..=365).contains(day))? as u16)
            }
            b'M' => {
                self.at += 1;
                let month = self.number(2).filter(|month| (1..=12).contains(month))?;
                self.expect(b'.')?;
                let week = self.number(1).filter(|week| (1..=5).contains(week))?;
                self.expect(b'.')?;
                let weekday = self.number(1).filter(|weekday| *weekday <= 6)?;
                Day::Month { month: month as u8, week: week as u8, weekday: weekday as u8 }
            }
            _ => Day::Ordinal(self.number(3).filter(|day| *day <= 365)? as u16),
        };
        let time = if self.expect(b'/').is_some() { self.offset(167)? } else { 7200 };
        Some(Change { day, time })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds of a UTC date and time.
    fn utc(year: i64, month: u8, day: u8, hour: i64, minute: i64) -> i64 {
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60
    }

    /// The offsets just before and at a change.
    fn around(rule: &Rule, at: i64) -> (i32, i32) {
        (rule.offset_at(at - 1), rule.offset_at(at))
    }

    #[test]
    fn the_calendar_counts_days_both_ways() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        for days in [-800_000, -1, 0, 59, 10_957, 20_000, 2_932_896] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn central_europe_changes_on_the_last_sundays() {
        let rule = Rule::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        assert!(rule.has_daylight());
        assert_eq!(around(&rule, utc(2026, 3, 29, 1, 0)), (3600, 7200));
        assert_eq!(around(&rule, utc(2026, 10, 25, 1, 0)), (7200, 3600));
        assert_eq!(rule.offset_at(utc(2027, 1, 1, 0, 0)), 3600);
        assert_eq!(around(&rule, utc(2027, 3, 28, 1, 0)), (3600, 7200));
    }

    #[test]
    fn the_united_states_change_in_march_and_november() {
        let rule = Rule::parse("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(around(&rule, utc(2026, 3, 8, 7, 0)), (-5 * 3600, -4 * 3600));
        assert_eq!(around(&rule, utc(2026, 11, 1, 6, 0)), (-4 * 3600, -5 * 3600));
        // Without the changes, those of the United States.
        assert_eq!(Rule::parse("EST5EDT"), Some(rule));
    }

    #[test]
    fn the_south_keeps_daylight_time_over_the_new_year() {
        let rule = Rule::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!(rule.offset_at(utc(2026, 1, 1, 0, 0)), 11 * 3600);
        assert_eq!(around(&rule, utc(2026, 4, 4, 16, 0)), (11 * 3600, 10 * 3600));
        assert_eq!(around(&rule, utc(2026, 10, 3, 16, 0)), (10 * 3600, 11 * 3600));
        assert_eq!(rule.offset_at(utc(2026, 12, 31, 23, 59)), 11 * 3600);
    }

    #[test]
    fn negative_daylight_time_and_odd_times_and_offsets() {
        // Ireland: summer time is its standard time, GMT the "daylight" one in winter.
        let dublin = Rule::parse("IST-1GMT0,M10.5.0,M3.5.0/1").unwrap();
        assert_eq!(dublin.offset_at(utc(2026, 1, 15, 12, 0)), 0);
        assert_eq!(dublin.offset_at(utc(2026, 7, 15, 12, 0)), 3600);
        assert_eq!(around(&dublin, utc(2026, 3, 29, 1, 0)), (0, 3600));
        assert_eq!(around(&dublin, utc(2026, 10, 25, 1, 0)), (3600, 0));
        // Greenland: changes at -1:00 and 0:00 local time.
        let nuuk = Rule::parse("<-02>2<-01>,M3.5.0/-1,M10.5.0/0").unwrap();
        assert_eq!(around(&nuuk, utc(2026, 3, 29, 1, 0)), (-7200, -3600));
        assert_eq!(around(&nuuk, utc(2026, 10, 25, 1, 0)), (-3600, -7200));
        // Lord Howe Island: half an hour of daylight time.
        let lord_howe = Rule::parse("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0").unwrap();
        assert_eq!(lord_howe.offset_at(utc(2026, 7, 1, 0, 0)), 37_800);
        assert_eq!(lord_howe.offset_at(utc(2026, 1, 1, 0, 0)), 39_600);
        // India and Nepal, all year.
        assert_eq!(Rule::parse("IST-5:30").unwrap().offset_at(0), 19_800);
        assert_eq!(Rule::parse("<+0545>-5:45").unwrap().offset_at(0), 20_700);
        assert_eq!(Rule::parse("<-03>3").unwrap().offset_at(0), -10_800);
        assert_eq!(Rule::parse("UTC0"), Some(Rule::UTC));
        // Daylight time all year, as tzdata writes it.
        let always = Rule::parse("<-03>3<-02>,0/0,J365/25").unwrap();
        for month in 1..=12 {
            assert_eq!(always.offset_at(utc(2026, month, 1, 0, 0)), -7200, "{month}");
        }
        // Julian days skip February 29; ordinal days do not.
        let julian = Rule::parse("AAA0BBB,J60/0,J61/0").unwrap();
        assert!(julian.is_daylight_at(utc(2028, 3, 1, 12, 0)), "March 1 is J60 in a leap year");
        let ordinal = Rule::parse("AAA0BBB,59/0,60/0").unwrap();
        assert!(ordinal.is_daylight_at(utc(2028, 2, 29, 12, 0)), "day 59 is February 29 in a leap year");
    }

    #[test]
    fn malformed_rules_are_refused() {
        for text in [
            "",
            "CE-1",
            "CET",
            "CET-25",
            "CET-1:60",
            "<+0>-1",
            "<+03-3",
            "CET-1CEST,M13.5.0,M10.5.0",
            "CET-1CEST,M3.6.0,M10.5.0",
            "CET-1CEST,M3.5.7,M10.5.0",
            "CET-1CEST,M3.5.0",
            "CET-1CEST,M3.5.0,M10.5.0/168",
            "CET-1CEST,J0,J365",
            "CET-1CEST,366,0",
            "CET-1 ",
            "CET-1CEST,M3.5.0,M10.5.0x",
            "CET-1234",
        ] {
            assert_eq!(Rule::parse(text), None, "{text:?}");
        }
    }

    /// The ends of an `i64`, which a damaged clock or a fuzzer may give: an offset, no overflow.
    #[test]
    fn a_moment_far_from_any_year_has_an_offset() {
        for text in ["AEST-10AEDT,M10.1.0,M4.1.0/3", "CET-1CEST,M3.5.0,M10.5.0/3", "UTC0"] {
            let rule = Rule::parse(text).unwrap();
            for utc in [i64::MIN, i64::MAX] {
                assert!(rule.offset_at(utc).abs() <= 11 * 3600, "{text} at {utc}");
            }
        }
    }
}
