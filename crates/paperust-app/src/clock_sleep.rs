//! The clock asleep on battery (the "Power saving" mode of the C++ clock, `ClockPower.cpp` and
//! `ClockStandby.cpp`): the device sleeps deeply and a timer wakes it at every new minute; the
//! platform then draws the clock again without starting the reader and sleeps on.
//!
//! [`ClockFrame`] is all a timer wake needs: the platform keeps it between sleeps (in RTC
//! memory on the device) as a few words with a magic, a version and a checksum
//! ([`ClockFrame::to_words`], [`ClockFrame::from_words`]), and draws it with
//! [`draw_clock_frame`], which needs neither the card nor the settings.

use paperust_gfx::{Canvas, Orientation, Renderer};
use paperust_platform::rtc::EARLIEST_VALID_UTC;

use crate::strings::{Language, Text};
use crate::time_zone::Zone;

/// Words of a frame kept between sleeps.
pub const FRAME_WORDS: usize = 5;
const MAGIC: u32 = 0x5043_4C4B;
/// Version 2 keeps the time zone instead of hours east of UTC.
const VERSION: u32 = 2;
/// Latest time a frame holds: year 9999, past any clock of the device.
const LATEST_UTC: i64 = 253_402_300_799;
/// The bits of the zone in the fields of a frame.
const ZONE_MASK: u32 = 0x3FF;
// Every zone fits the ten bits of a frame.
const _: () = assert!(Zone::COUNT <= ZONE_MASK as usize + 1);

/// One picture of the clock asleep: its time and what the settings and the battery said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockFrame {
    /// UTC seconds of the time shown.
    pub utc_seconds: i64,
    /// The time zone of the clock, whose offset at each minute drawn its rule gives: daylight
    /// saving time starts and ends while the device sleeps.
    pub zone: Zone,
    pub use_24h: bool,
    /// 0..=3, as [`crate::settings::Settings::date_format`].
    pub date_format: u8,
    pub russian: bool,
    /// 0..=100, or -1 when unknown.
    pub battery_percent: i8,
}

/// CRC-32 (IEEE) of the words before the last, as `uzlib_crc32` of the C++ record.
fn checksum(words: &[u32]) -> u32 {
    let mut crc = u32::MAX;
    for byte in words.iter().flat_map(|word| word.to_le_bytes()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

impl ClockFrame {
    fn valid(&self) -> bool {
        (EARLIEST_VALID_UTC..=LATEST_UTC).contains(&self.utc_seconds)
            && self.zone.index() < Zone::COUNT
            && self.date_format <= 3
            && (-1..=100).contains(&self.battery_percent)
    }

    /// The same frame at `utc_seconds` with the battery at `battery_percent` (`None` unknown).
    pub fn at(&self, utc_seconds: i64, battery_percent: Option<u16>) -> Self {
        let battery_percent = battery_percent.map_or(-1, |percent| percent.min(100) as i8);
        Self { utc_seconds, battery_percent, ..*self }
    }

    /// The words kept between sleeps; [`ClockFrame::from_words`] reads them back.
    pub fn to_words(&self) -> [u32; FRAME_WORDS] {
        // The zone in ten bits, which every zone fits (checked above).
        let fields = (self.zone.index() as u32 & ZONE_MASK)
            | u32::from(self.use_24h) << 10
            | u32::from(self.date_format) << 11
            | u32::from(self.russian) << 13
            | u32::from(self.battery_percent as u8) << 16;
        let utc = self.utc_seconds as u64;
        let mut words = [MAGIC, VERSION << 24 | fields, utc as u32, (utc >> 32) as u32, 0];
        words[FRAME_WORDS - 1] = checksum(&words[..FRAME_WORDS - 1]);
        words
    }

    /// The frame of words kept between sleeps; `None` for anything [`ClockFrame::to_words`]
    /// did not write: memory left by another image, a cold start, a damaged word.
    pub fn from_words(words: &[u32; FRAME_WORDS]) -> Option<Self> {
        if words[0] != MAGIC
            || words[1] >> 24 != VERSION
            || words[FRAME_WORDS - 1] != checksum(&words[..FRAME_WORDS - 1])
        {
            return None;
        }
        let fields = words[1];
        // The bits between the fields are never set.
        if fields & 0xC000 != 0 {
            return None;
        }
        let frame = Self {
            utc_seconds: (u64::from(words[3]) << 32 | u64::from(words[2])) as i64,
            zone: Zone::at((fields & ZONE_MASK) as usize)?,
            use_24h: fields >> 10 & 1 == 1,
            date_format: (fields >> 11 & 3) as u8,
            russian: fields >> 13 & 1 == 1,
            battery_percent: (fields >> 16) as u8 as i8,
        };
        frame.valid().then_some(frame)
    }
}

/// Seconds from `utc_seconds` to the start of the next minute (`nextMinuteDelayUs`), 1..=60;
/// `None` before the clock was set.
pub fn next_minute_delay(utc_seconds: i64) -> Option<u64> {
    (utc_seconds >= EARLIEST_VALID_UTC).then(|| (60 - utc_seconds.rem_euclid(60)) as u64)
}

/// Draws `frame` as the clock asleep, in portrait: the face of the clock on external power,
/// without the sign of charging. `external_power` adds it, for the clock that stays awake.
pub fn draw_clock_frame(renderer: &mut Renderer, frame: &ClockFrame, external_power: bool) {
    draw_clock(&mut renderer.canvas(Orientation::Portrait), frame, external_power);
}

/// [`draw_clock_frame`] on a canvas in portrait.
pub(crate) fn draw_clock(canvas: &mut Canvas, frame: &ClockFrame, external_power: bool) {
    debug_assert_eq!(canvas.orientation(), Orientation::Portrait);
    let language = if frame.russian { Language::Russian } else { Language::English };
    let t = |text: Text| text.get(language);
    let view = paperust_ui::ClockView {
        utc_seconds: frame.utc_seconds,
        offset_seconds: frame.zone.offset_at(frame.utc_seconds),
        use_24h: frame.use_24h,
        date_format: frame.date_format,
        battery_percent: i32::from(frame.battery_percent),
        external_power,
        weekdays: [
            Text::Sunday,
            Text::Monday,
            Text::Tuesday,
            Text::Wednesday,
            Text::Thursday,
            Text::Friday,
            Text::Saturday,
        ]
        .map(t),
        not_set: t(Text::TimeNotSet),
        hint: t(Text::HoldPowerToWake),
    };
    // Asleep the platform does not invert the frame: the clock is always black on white.
    paperust_ui::draw_clock(canvas, &paperust_ui::Theme::light(), &view);
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_765_713_600;

    fn frame() -> ClockFrame {
        ClockFrame {
            utc_seconds: NOON + 7,
            zone: Zone::by_name("America/New_York").unwrap(),
            use_24h: false,
            date_format: 3,
            russian: true,
            battery_percent: 42,
        }
    }

    #[test]
    fn a_frame_survives_the_words_and_damage_is_refused() {
        let words = frame().to_words();
        assert_eq!(ClockFrame::from_words(&words), Some(frame()));
        let last = Zone::at(Zone::COUNT - 1).unwrap();
        let unknown = ClockFrame { battery_percent: -1, zone: last, use_24h: true, russian: false, ..frame() };
        assert_eq!(ClockFrame::from_words(&unknown.to_words()), Some(unknown));
        assert_eq!(ClockFrame::from_words(&[0; FRAME_WORDS]), None, "a cold start");
        for index in 0..FRAME_WORDS {
            for bit in [0, 7, 31] {
                let mut damaged = words;
                damaged[index] ^= 1 << bit;
                assert_eq!(ClockFrame::from_words(&damaged), None, "word {index}, bit {bit}");
            }
        }
        // Sealed, but out of range: refused all the same.
        for bad in [
            ClockFrame { utc_seconds: EARLIEST_VALID_UTC - 1, ..frame() },
            ClockFrame { battery_percent: 101, ..frame() },
            ClockFrame { utc_seconds: -1, ..frame() },
        ] {
            assert_eq!(ClockFrame::from_words(&bad.to_words()), None, "{bad:?}");
        }
        // A zone past the table, sealed.
        let mut zone = words;
        zone[1] |= ZONE_MASK;
        zone[FRAME_WORDS - 1] = checksum(&zone[..FRAME_WORDS - 1]);
        assert_eq!(ClockFrame::from_words(&zone), None, "no such zone");
        let mut version = words;
        version[1] = (version[1] & 0x00FF_FFFF) | 1 << 24;
        version[FRAME_WORDS - 1] = checksum(&version[..FRAME_WORDS - 1]);
        assert_eq!(ClockFrame::from_words(&version), None, "the version before, with hours east of UTC");
    }

    #[test]
    fn the_timer_wakes_at_the_next_minute() {
        assert_eq!(next_minute_delay(NOON), Some(60));
        assert_eq!(next_minute_delay(NOON + 7), Some(53));
        assert_eq!(next_minute_delay(NOON + 59), Some(1));
        assert_eq!(next_minute_delay(EARLIEST_VALID_UTC - 1), None, "no clock, no timer");
        assert_eq!(
            frame().at(NOON + 60, Some(250)),
            ClockFrame { utc_seconds: NOON + 60, battery_percent: 100, ..frame() }
        );
        assert_eq!(frame().at(NOON, None).battery_percent, -1);
    }

    /// Asleep, the clock follows daylight saving time: the offset of each minute drawn is the
    /// one its zone has then.
    #[test]
    fn the_clock_asleep_changes_with_daylight_saving_time() {
        let mut renderer = Renderer::new(paperust_platform::Framebuffer::new(480, 800));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        // 2026-03-08 06:59 and 07:00 UTC: 01:59 EST, then 03:00 EDT in New York.
        let before = ClockFrame { utc_seconds: 1_772_953_140, use_24h: true, ..frame() };
        let fixed = ClockFrame { zone: Zone::fixed(-5).unwrap(), ..before };
        let mut drawn = |frame: &ClockFrame| {
            draw_clock_frame(&mut renderer, frame, false);
            renderer.framebuffer().clone()
        };
        assert!(drawn(&before) == drawn(&fixed), "01:59 in both");
        let after = before.at(before.utc_seconds + 60, Some(42));
        let three = drawn(&after);
        assert!(three != drawn(&fixed.at(fixed.utc_seconds + 60, Some(42))), "03:00, not 02:00");
        let mut summer = ClockFrame { zone: Zone::fixed(-4).unwrap(), ..after };
        summer.utc_seconds = after.utc_seconds;
        assert!(three == drawn(&summer), "03:00 as at UTC-4");
    }

    #[test]
    fn the_frame_draws_the_minute_it_holds() {
        let mut renderer = Renderer::new(paperust_platform::Framebuffer::new(480, 800));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        draw_clock_frame(&mut renderer, &frame(), false);
        let first = renderer.framebuffer().clone();
        draw_clock_frame(&mut renderer, &frame().at(NOON + 30, Some(42)), false);
        assert!(renderer.framebuffer() == &first, "the same minute");
        draw_clock_frame(&mut renderer, &frame().at(NOON + 60, Some(42)), false);
        assert!(renderer.framebuffer() != &first, "the next minute");
    }
}
