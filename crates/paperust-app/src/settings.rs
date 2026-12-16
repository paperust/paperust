//! Reading settings, shared by all books and kept in `/.config/paperust/settings.txt`.

use std::path::{Path, PathBuf};

use paperust_builtin_fonts as builtin;
use paperust_gfx::Orientation;
use paperust_hal::storage::Storage;
use paperust_layout::BlockStyle;

use crate::strings::{Language, Text};

/// One setting with a fixed list of values. A value is stored in the file under its English
/// name and shown in the language of the interface.
struct Choice {
    key: &'static str,
    label: Text,
    values: &'static [(&'static str, Text)],
    default: usize,
}

const CHOICES: [Choice; 15] = [
    Choice {
        key: "font_size",
        label: Text::FontSize,
        values: &[
            ("Extra small", Text::ExtraSmall),
            ("Small", Text::Small),
            ("Medium", Text::Medium),
            ("Large", Text::Large),
        ],
        default: 1,
    },
    Choice {
        key: "alignment",
        label: Text::Alignment,
        values: &[("Justified", Text::Justified), ("Left", Text::Left)],
        default: 0,
    },
    Choice {
        key: "line_spacing",
        label: Text::LineSpacing,
        values: &[("Tight", Text::Tight), ("Normal", Text::Normal), ("Wide", Text::Wide)],
        default: 1,
    },
    Choice {
        key: "indent",
        label: Text::Indent,
        values: &[
            ("None", Text::NoIndent),
            ("Small", Text::SmallIndent),
            ("Normal", Text::NormalIndent),
            ("Large", Text::LargeIndent),
        ],
        default: 0,
    },
    Choice {
        key: "hyphenation",
        label: Text::Hyphenation,
        values: &[("On", Text::On), ("Off", Text::Off)],
        default: 0,
    },
    Choice {
        key: "margins",
        label: Text::Margins,
        values: &[("Narrow", Text::Narrow), ("Normal", Text::NormalMargins), ("Wide", Text::WideMargins)],
        default: 1,
    },
    // Off by default, as in the C++ firmware.
    Choice {
        key: "text_smoothing",
        label: Text::Smoothing,
        values: &[("Off", Text::Off), ("On", Text::On)],
        default: 0,
    },
    // The values and their order of `Settings::Orientation` in the C++ firmware.
    Choice {
        key: "orientation",
        label: Text::Orientation,
        values: &[
            ("Portrait", Text::Portrait),
            ("Landscape CW", Text::LandscapeClockwise),
            ("Inverted", Text::Inverted),
            ("Landscape CCW", Text::LandscapeCounterClockwise),
        ],
        default: 0,
    },
    Choice {
        key: "language",
        label: Text::LanguageSetting,
        values: &[("English", Text::English), ("Russian", Text::Russian)],
        default: 0,
    },
    // [`SleepScreen`], in its order.
    Choice {
        key: "sleep_screen",
        label: Text::SleepScreen,
        values: &[("Cover", Text::SleepCover), ("Text", Text::SleepMessage), ("Custom image", Text::SleepCustomImage)],
        default: 0,
    },
    // The clock shown asleep on external power, as `use24h` and `dateFmt` of the C++ clock.
    Choice {
        key: "clock",
        label: Text::ClockFormat,
        values: &[("24h", Text::Hours24), ("12h", Text::Hours12)],
        default: 0,
    },
    Choice {
        key: "date_format",
        label: Text::DateFormat,
        values: &[
            ("YYYY/MM/DD", Text::DateYmd),
            ("DD/MM/YYYY", Text::DateDmy),
            ("MM/DD/YYYY", Text::DateMdy),
            ("DD.MM.YYYY", Text::DateDmyDots),
        ],
        default: 0,
    },
    // Sleep after this long without input, as `autoSleepMinutes` of C++ with its values and
    // its default.
    Choice {
        key: "auto_sleep",
        label: Text::AutoSleep,
        values: &[
            ("5 min", Text::Minutes5),
            ("10 min", Text::Minutes10),
            ("15 min", Text::Minutes15),
            ("30 min", Text::Minutes30),
            ("Never", Text::Never),
        ],
        default: 1,
    },
    // The clock asleep on battery, `powerMode` of the C++ clock with its values: "Normal" shows
    // the sleep screen, "Power saving" the clock, woken by a timer every minute.
    Choice {
        key: "clock_on_battery",
        label: Text::ClockOnBattery,
        values: &[("Normal", Text::Off), ("Power saving", Text::PowerSaving)],
        default: 0,
    },
    // Dark shows every screen but the sleep screen inverted: white on black.
    Choice {
        key: "theme",
        label: Text::Theme,
        values: &[("Light", Text::ThemeLight), ("Dark", Text::ThemeDark)],
        default: 0,
    },
];

const FONT_SIZE: usize = 0;
const ALIGNMENT: usize = 1;
const LINE_SPACING: usize = 2;
const INDENT: usize = 3;
const HYPHENATION: usize = 4;
const MARGINS: usize = 5;
const TEXT_SMOOTHING: usize = 6;
const ORIENTATION: usize = 7;
const LANGUAGE: usize = 8;
const SLEEP_SCREEN: usize = 9;
const CLOCK: usize = 10;
const DATE_FORMAT: usize = 11;
const AUTO_SLEEP: usize = 12;
const CLOCK_ON_BATTERY: usize = 13;
const THEME: usize = 14;
/// Minutes of each value of the auto-sleep setting; `None` for "Never".
const AUTO_SLEEP_MINUTES: [Option<u64>; 5] = [Some(5), Some(10), Some(15), Some(30), None];

/// Keys of the reader font family of each font size, as the `[fonts]` section of a C++ theme.
const FAMILY_KEYS: [&str; 4] = ["reader_font_xsmall", "reader_font_small", "reader_font_medium", "reader_font_large"];

/// What the sleep screen shows (`sleep_screen` in the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepScreen {
    /// The cover of the last book, or the "Sleeping" text without one (`SleepCover`).
    Cover,
    /// The "Sleeping" text.
    Text,
    /// The picture uploaded through the web file manager ([`crate::sleep_image`]); without a
    /// usable one, what [`SleepScreen::Cover`] shows.
    CustomImage,
}

/// The chosen value of every setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    chosen: [usize; CHOICES.len()],
    /// Reader font family from the card for each font size; empty for the built-in font.
    families: [String; 4],
    /// Folder of the books, relative to the card; empty for the whole card.
    books_folder: String,
    /// Hours east of UTC of the clock, from [`MIN_UTC_OFFSET`] to [`MAX_UTC_OFFSET`].
    utc_offset: i8,
    light: Light,
}

/// The front light (`FrontLight` and `frontLightTimeout`, `smoothFrontLight` of C++).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Light {
    /// Percent, 0 for off. C++ keeps brightness and warmth in NVS (`frontlight/x4pro_b`,
    /// `x4pro_w`), not in `settings.bin`; the import of the PapyriX settings does not bring
    /// them over (the owner's decision, 2026-12-14).
    brightness: u8,
    /// Percent of warm light.
    warmth: u8,
    /// Index of [`LIGHT_TIMERS`].
    timer: usize,
    /// Fades on and off.
    smooth: bool,
}

impl Default for Light {
    /// The defaults of C++: off, half warm, no timer, no fading.
    fn default() -> Self {
        Self { brightness: 0, warmth: 50, timer: 0, smooth: false }
    }
}

const LIGHT_BRIGHTNESS_KEY: &str = "light_brightness";
const LIGHT_WARMTH_KEY: &str = "light_warmth";
const LIGHT_TIMER_KEY: &str = "light_timer";
const SMOOTH_LIGHT_KEY: &str = "smooth_light";
/// The values of the light timer (`getFrontLightTimeoutMs`): its name in the file, its text
/// and the seconds without input after which the light goes off; 0 for never.
const LIGHT_TIMERS: [(&str, Text, u64); 5] = [
    ("Off", Text::Off, 0),
    ("30 s", Text::Seconds30, 30),
    ("1 min", Text::Minutes1, 60),
    ("2 min", Text::Minutes2, 120),
    ("5 min", Text::Minutes5, 300),
];
/// A press on a light level row adds this many percent, from 100 back to 0.
const LIGHT_STEP: u8 = 10;
/// The rows of the front light on the settings screen.
pub const LIGHT_ROWS: usize = 4;

/// Key of the time zone of the clock, `utcOffset` of the C++ clock.
const UTC_OFFSET_KEY: &str = "utc_offset";
pub const MIN_UTC_OFFSET: i8 = -12;
pub const MAX_UTC_OFFSET: i8 = 14;

/// Key of the books folder in the file; `/` stands for the whole card.
const BOOKS_FOLDER_KEY: &str = "books_folder";
/// The books folder of a new card.
const DEFAULT_BOOKS_FOLDER: &str = "books";
const MAX_BOOKS_FOLDER_BYTES: usize = 255;

/// True for a folder of the card given relative to it: plain visible names, no way out.
pub fn valid_books_folder(folder: &str) -> bool {
    folder.len() <= MAX_BOOKS_FOLDER_BYTES
        && std::path::Path::new(folder).components().all(|component| match component {
            std::path::Component::Normal(name) => name.to_str().is_some_and(crate::fonts::valid_name_part),
            _ => false,
        })
}

/// `UTC+3`, `UTC-5`, `UTC`.
pub fn utc_offset_text(hours: i8) -> String {
    match hours {
        0 => "UTC".to_string(),
        hours if hours > 0 => format!("UTC+{hours}"),
        hours => format!("UTC{hours}"),
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            chosen: CHOICES.each_ref().map(|choice| choice.default),
            families: Default::default(),
            books_folder: DEFAULT_BOOKS_FOLDER.to_string(),
            utc_offset: 0,
            light: Light::default(),
        }
    }
}

impl Settings {
    fn path(data_root: &Path) -> PathBuf {
        data_root.join("settings.txt")
    }

    /// Reads the settings; anything missing or unknown keeps its default.
    pub fn load(storage: &dyn Storage, data_root: &Path) -> Self {
        Self::parse(&storage.read_durable_to_string(&Self::path(data_root)).unwrap_or_default())
    }

    /// The settings of the text of `settings.txt`.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if key.trim() == BOOKS_FOLDER_KEY {
                let folder = value.trim().trim_matches('/');
                if valid_books_folder(folder) {
                    // `a//b` and `a/./b` are kept as `a/b`.
                    let parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
                    settings.books_folder = parts.join("/");
                }
                continue;
            }
            if key.trim() == UTC_OFFSET_KEY {
                // Clamped, as the C++ clock reads it: an `int` without a plus sign.
                let value = value.trim();
                if let Ok(hours) = value.parse::<i32>()
                    && !value.starts_with('+')
                {
                    settings.utc_offset = hours.clamp(MIN_UTC_OFFSET.into(), MAX_UTC_OFFSET.into()) as i8;
                }
                continue;
            }
            let percent = || value.trim().parse::<u8>().ok().filter(|percent| *percent <= 100);
            match key.trim() {
                LIGHT_BRIGHTNESS_KEY => {
                    settings.light.brightness = percent().unwrap_or(settings.light.brightness);
                    continue;
                }
                LIGHT_WARMTH_KEY => {
                    settings.light.warmth = percent().unwrap_or(settings.light.warmth);
                    continue;
                }
                LIGHT_TIMER_KEY => {
                    let found = LIGHT_TIMERS.iter().position(|(name, ..)| name.eq_ignore_ascii_case(value.trim()));
                    settings.light.timer = found.unwrap_or(settings.light.timer);
                    continue;
                }
                SMOOTH_LIGHT_KEY => {
                    match value.trim() {
                        "On" => settings.light.smooth = true,
                        "Off" => settings.light.smooth = false,
                        _ => {}
                    }
                    continue;
                }
                _ => {}
            }
            if let Some(size) = FAMILY_KEYS.iter().position(|family| *family == key.trim()) {
                let name = value.trim();
                if crate::fonts::valid_name(name) {
                    settings.families[size] = name.to_string();
                }
                continue;
            }
            let found = CHOICES.iter().position(|choice| choice.key == key.trim()).and_then(|index| {
                let value =
                    CHOICES[index].values.iter().position(|(name, _)| name.eq_ignore_ascii_case(value.trim()))?;
                Some((index, value))
            });
            if let Some((index, value)) = found {
                settings.chosen[index] = value;
            }
        }
        settings
    }

    /// The text of `settings.txt`.
    pub fn text(&self) -> String {
        let mut content: String = CHOICES
            .iter()
            .zip(self.chosen)
            .map(|(choice, value)| format!("{}={}\n", choice.key, choice.values[value].0))
            .collect();
        content.push_str(&format!("{BOOKS_FOLDER_KEY}=/{}\n", self.books_folder));
        content.push_str(&format!("{UTC_OFFSET_KEY}={}\n", self.utc_offset));
        let light = self.light;
        content.push_str(&format!("{LIGHT_BRIGHTNESS_KEY}={}\n", light.brightness));
        content.push_str(&format!("{LIGHT_WARMTH_KEY}={}\n", light.warmth));
        content.push_str(&format!("{LIGHT_TIMER_KEY}={}\n", LIGHT_TIMERS[light.timer].0));
        content.push_str(&format!("{SMOOTH_LIGHT_KEY}={}\n", if light.smooth { "On" } else { "Off" }));
        for (key, name) in FAMILY_KEYS.iter().zip(&self.families) {
            if !name.is_empty() {
                content.push_str(&format!("{key}={name}\n"));
            }
        }
        content
    }

    pub fn save(&self, storage: &dyn Storage, data_root: &Path) -> std::io::Result<()> {
        storage.write_durable(&Self::path(data_root), self.text().as_bytes())
    }

    /// Number of settings.
    pub fn len(&self) -> usize {
        CHOICES.len()
    }

    /// Label and current value of a setting, for the settings screen.
    pub fn row(&self, index: usize, language: Language) -> (&'static str, &'static str) {
        (CHOICES[index].label.get(language), CHOICES[index].values[self.chosen[index]].1.get(language))
    }

    /// Language of the interface.
    pub fn language(&self) -> Language {
        [Language::English, Language::Russian][self.chosen[LANGUAGE]]
    }

    /// Switches a setting to its next value, wrapping around.
    pub fn cycle(&mut self, index: usize) {
        self.chosen[index] = (self.chosen[index] + 1) % CHOICES[index].values.len();
    }

    /// The font row of the settings screen: its label and the family of the current font size.
    pub fn font_row(&self, language: Language) -> (&'static str, String) {
        let name = self.font_family();
        let value = if name.is_empty() { Text::BuiltInFont.get(language).to_string() } else { name.to_string() };
        (Text::Font.get(language), value)
    }

    /// Reader font family from the card for the current font size; empty for the built-in one.
    pub fn font_family(&self) -> &str {
        &self.families[self.chosen[FONT_SIZE]]
    }

    /// Switches the family of the current font size to the next one of `available`, after them
    /// back to the built-in font.
    pub fn cycle_font(&mut self, available: &[String]) {
        let current = self.font_family();
        let next = match available.iter().position(|name| name == current) {
            Some(index) => available.get(index + 1).cloned().unwrap_or_default(),
            None if current.is_empty() => available.first().cloned().unwrap_or_default(),
            // A family that is gone: back to the built-in font.
            None => String::new(),
        };
        self.families[self.chosen[FONT_SIZE]] = next;
    }

    /// Folder of the books relative to the card; empty for the whole card.
    pub fn books_folder(&self) -> &str {
        &self.books_folder
    }

    /// The books folder row of the settings screen.
    pub fn books_row(&self) -> (Text, String) {
        (Text::BooksFolder, format!("/{}", self.books_folder))
    }

    /// The time zone row of the settings screen.
    pub fn time_zone_row(&self) -> (Text, String) {
        (Text::TimeZone, utc_offset_text(self.utc_offset))
    }

    /// Moves the time zone an hour east, from the last one back to the first.
    pub fn cycle_time_zone(&mut self) {
        self.utc_offset = if self.utc_offset >= MAX_UTC_OFFSET { MIN_UTC_OFFSET } else { self.utc_offset + 1 };
    }

    /// Label and value of the front light row `row` (0 to [`LIGHT_ROWS`]): brightness,
    /// warmth, the light timer and smoothing, in the order of C++'s screen settings.
    pub fn light_row(&self, row: usize, language: Language) -> (&'static str, String) {
        let light = self.light;
        let (label, value) = match row {
            0 => (Text::Brightness, format!("{} %", light.brightness)),
            1 => (Text::Warmth, format!("{} %", light.warmth)),
            2 => (Text::LightTimer, LIGHT_TIMERS[light.timer].1.get(language).to_string()),
            _ => (Text::SmoothLight, (if light.smooth { Text::On } else { Text::Off }).get(language).to_string()),
        };
        (label.get(language), value)
    }

    /// Steps the front light row `row`: a level by [`LIGHT_STEP`] percent, from 100 back to
    /// 0; the timer to its next value; smoothing on or off.
    pub fn step_light(&mut self, row: usize) {
        let step = |percent: u8| if percent >= 100 { 0 } else { (percent + LIGHT_STEP).min(100) };
        let light = &mut self.light;
        match row {
            0 => light.brightness = step(light.brightness),
            1 => light.warmth = step(light.warmth),
            2 => light.timer = (light.timer + 1) % LIGHT_TIMERS.len(),
            _ => light.smooth = !light.smooth,
        }
    }

    /// Brightness of the front light in percent; 0 is off.
    pub fn brightness(&self) -> u8 {
        self.light.brightness
    }

    /// Percent of warm light.
    pub fn warmth(&self) -> u8 {
        self.light.warmth
    }

    /// How long without input the light goes off (`getFrontLightTimeoutMs`); `None`: never.
    pub fn light_timer_ms(&self) -> Option<u64> {
        Some(LIGHT_TIMERS[self.light.timer].2 * 1000).filter(|ms| *ms > 0)
    }

    /// The light fades on and off (`smoothFrontLight`).
    pub fn smooth_light(&self) -> bool {
        self.light.smooth
    }

    /// Hours east of UTC of the clock.
    pub fn utc_offset(&self) -> i8 {
        self.utc_offset
    }

    /// The clock shows 24 hours rather than AM and PM.
    pub fn use_24h(&self) -> bool {
        self.chosen[CLOCK] == 0
    }

    /// Asleep on battery, the clock shows and a timer wakes the device every minute to move it
    /// on (`PowerMode::PowerSaving` of the C++ clock).
    pub fn clock_on_battery(&self) -> bool {
        self.chosen[CLOCK_ON_BATTERY] == 1
    }

    /// `dateFmt` of the C++ clock: 0 `YYYY/MM/DD`, 1 `DD/MM/YYYY`, 2 `MM/DD/YYYY`, 3 `DD.MM.YYYY`.
    pub fn date_format(&self) -> u8 {
        self.chosen[DATE_FORMAT] as u8
    }

    /// Switches the books folder to the next of `available` (folders at the top of the card),
    /// after them to the whole card.
    pub fn cycle_books_folder(&mut self, available: &[String]) {
        // The card's file system ignores case: `Books` on the card is the folder `books`.
        let current = self.books_folder.to_lowercase();
        self.books_folder = match available.iter().position(|name| name.to_lowercase() == current) {
            Some(index) => available.get(index + 1).cloned().unwrap_or_default(),
            None if current.is_empty() => available.first().cloned().unwrap_or_default(),
            None => String::new(),
        };
    }

    /// Identifier of the built-in reader font of the current size.
    pub fn font_id(&self) -> i32 {
        [builtin::READER_XSMALL, builtin::READER_SMALL, builtin::READER_MEDIUM, builtin::READER_LARGE]
            [self.chosen[FONT_SIZE]]
    }

    pub fn alignment(&self) -> BlockStyle {
        [BlockStyle::Justified, BlockStyle::Left][self.chosen[ALIGNMENT]]
    }

    /// Factor applied to the font's line height.
    pub fn line_compression(&self) -> f32 {
        [0.9, 1.0, 1.15][self.chosen[LINE_SPACING]]
    }

    /// Indent level of the layout: 0 none to 3 large.
    pub fn indent_level(&self) -> u8 {
        self.chosen[INDENT] as u8
    }

    pub fn hyphenation(&self) -> bool {
        self.chosen[HYPHENATION] == 0
    }

    /// Whether the text of the book is drawn with gray edges.
    pub fn text_smoothing(&self) -> bool {
        self.chosen[TEXT_SMOOTHING] == 1
    }

    /// How the device is held while reading; lists and messages stay in portrait, as in the
    /// C++ firmware.
    pub fn orientation(&self) -> Orientation {
        [
            Orientation::Portrait,
            Orientation::LandscapeClockwise,
            Orientation::PortraitInverted,
            Orientation::LandscapeCounterClockwise,
        ][self.chosen[ORIENTATION]]
    }

    /// How long without input the device goes to sleep (`getAutoSleepTimeoutMs`); `None`:
    /// never.
    pub fn auto_sleep_ms(&self) -> Option<u64> {
        AUTO_SLEEP_MINUTES.get(self.chosen[AUTO_SLEEP]).copied().flatten().map(|minutes| minutes * 60_000)
    }

    /// Whether the two differ in a setting that changes the layout of the pages. Turning the
    /// page by 180 degrees keeps its size.
    pub fn changes_layout(&self, other: &Settings) -> bool {
        let landscape = |settings: &Settings| settings.chosen[ORIENTATION] % 2 == 1;
        landscape(self) != landscape(other)
            || self.font_family() != other.font_family()
            || (0..CHOICES.len()).any(|index| {
                ![
                    TEXT_SMOOTHING,
                    ORIENTATION,
                    LANGUAGE,
                    SLEEP_SCREEN,
                    CLOCK,
                    DATE_FORMAT,
                    AUTO_SLEEP,
                    CLOCK_ON_BATTERY,
                    THEME,
                ]
                .contains(&index)
                    && self.chosen[index] != other.chosen[index]
            })
    }

    /// What the sleep screen shows.
    pub fn sleep_screen(&self) -> SleepScreen {
        [SleepScreen::Cover, SleepScreen::Text, SleepScreen::CustomImage][self.chosen[SLEEP_SCREEN]]
    }

    /// The dark theme: the screens go to the panel inverted, white on black.
    pub fn dark(&self) -> bool {
        self.chosen[THEME] == 1
    }

    /// Left and right margin of the page in pixels; the top and bottom ones do not change.
    pub fn side_margin(&self) -> i32 {
        [4, 8, 16][self.chosen[MARGINS]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::StdStorage;

    #[test]
    fn the_front_light_settings_are_kept() {
        let mut settings = Settings::default();
        assert_eq!((settings.brightness(), settings.warmth()), (0, 50));
        assert_eq!((settings.light_timer_ms(), settings.smooth_light()), (None, false));
        let before = settings.clone();
        settings.step_light(0);
        settings.step_light(1);
        settings.step_light(1);
        for _ in 0..3 {
            settings.step_light(2);
        }
        settings.step_light(3);
        assert_eq!((settings.brightness(), settings.warmth()), (10, 70));
        assert_eq!((settings.light_timer_ms(), settings.smooth_light()), (Some(120_000), true));
        assert_eq!(settings.light_row(0, Language::English), ("Brightness", "10 %".to_string()));
        assert_eq!(settings.light_row(2, Language::Russian).1, "2 мин");
        assert!(!settings.changes_layout(&before));
        assert_eq!(Settings::parse(&settings.text()), settings);
        // From 100 back to 0; a value off the steps goes on to the next.
        let mut levels = Settings::parse("light_brightness=95\nlight_warmth=101\nlight_timer=7 min\n");
        assert_eq!((levels.brightness(), levels.warmth(), levels.light_timer_ms()), (95, 50, None));
        levels.step_light(0);
        assert_eq!(levels.brightness(), 100);
        levels.step_light(0);
        assert_eq!(levels.brightness(), 0);
        levels.step_light(2);
        levels.step_light(2);
        levels.step_light(2);
        levels.step_light(2);
        levels.step_light(2);
        assert_eq!(levels.light_timer_ms(), None, "back to off");
    }

    #[test]
    fn auto_sleep_has_the_values_of_cpp() {
        let mut settings = Settings::default();
        assert_eq!(settings.auto_sleep_ms(), Some(600_000), "10 min by default");
        let before = settings.clone();
        let mut seen = Vec::new();
        for _ in 0..5 {
            settings.cycle(AUTO_SLEEP);
            seen.push(settings.auto_sleep_ms());
        }
        assert_eq!(seen, [Some(900_000), Some(1_800_000), None, Some(300_000), Some(600_000)]);
        settings.cycle(AUTO_SLEEP);
        assert!(!settings.changes_layout(&before));
        settings.cycle(CLOCK_ON_BATTERY);
        assert!(!settings.changes_layout(&before), "the clock on battery does not lay pages out again");
        assert_eq!(
            Settings::parse(
                "auto_sleep=Never
"
            )
            .auto_sleep_ms(),
            None
        );
        assert_eq!(
            Settings::parse(
                "auto_sleep=5 min
"
            )
            .auto_sleep_ms(),
            Some(300_000)
        );
        assert_eq!(
            Settings::parse(
                "auto_sleep=7 min
"
            )
            .auto_sleep_ms(),
            Some(600_000)
        );
    }

    #[test]
    fn the_books_folder_is_kept_and_checked() {
        let root = std::env::temp_dir().join(format!("paperust-settings-books-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut settings = Settings::default();
        assert_eq!(settings.books_folder(), "books");
        assert_eq!(settings.books_row().1, "/books");
        let available = ["books".to_string(), "Комиксы".to_string()];
        settings.cycle_books_folder(&available);
        assert_eq!(settings.books_folder(), "Комиксы");
        let mut upper = Settings::default();
        upper.cycle_books_folder(&["Books".to_string(), "Комиксы".to_string()]);
        assert_eq!(upper.books_folder(), "Комиксы", "the folder is found whatever its case");
        let before = settings.clone();
        settings.cycle_books_folder(&available);
        assert_eq!(settings.books_row().1, "/", "the whole card");
        assert!(!settings.changes_layout(&before));
        settings.save(&StdStorage, &root).unwrap();
        assert_eq!(Settings::load(&StdStorage, &root).books_folder(), "");
        for (line, folder) in [
            ("books_folder=/a/b/\n", "a/b"),
            ("books_folder=../x\n", "books"),
            ("books_folder=/.config\n", "books"),
            ("books_folder=a//..\n", "books"),
            ("books_folder=/a//./b\n", "a/b"),
        ] {
            std::fs::write(root.join("settings.txt"), line).unwrap();
            assert_eq!(Settings::load(&StdStorage, &root).books_folder(), folder, "{line}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_font_size_has_its_family() {
        let root = std::env::temp_dir().join(format!("paperust-settings-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let available = ["Noto".to_string(), "Serif".to_string()];
        let mut settings = Settings::default();
        assert_eq!(settings.font_row(Language::English), ("Font", "Built-in".to_string()));
        settings.cycle_font(&available);
        assert_eq!(settings.font_family(), "Noto");
        let before = settings.clone();
        settings.cycle_font(&available);
        assert!(settings.changes_layout(&before));
        settings.cycle_font(&available);
        assert_eq!(settings.font_family(), "", "after the last family, the built-in font");
        settings.cycle_font(&available);
        // Another size has its own family.
        settings.cycle(FONT_SIZE);
        assert_eq!(settings.font_family(), "");
        assert!(settings.changes_layout(&before));
        settings.cycle_font(&available[1..]);
        settings.save(&StdStorage, &root).unwrap();
        let loaded = Settings::load(&StdStorage, &root);
        assert_eq!(loaded, settings);
        assert_eq!(loaded.font_family(), "Serif");
        // A family that is gone is offered no more; a bad name in the file is ignored.
        settings.cycle_font(&[]);
        assert_eq!(settings.font_family(), "");
        std::fs::write(root.join("settings.txt"), "reader_font_small=../x\nreader_font_medium=.h\n").unwrap();
        assert_eq!(Settings::load(&StdStorage, &root), Settings::default());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn defaults_match_the_first_release() {
        let settings = Settings::default();
        assert_eq!(settings.font_id(), builtin::READER_SMALL);
        assert_eq!(settings.alignment(), BlockStyle::Justified);
        assert_eq!(settings.line_compression(), 1.0);
        assert_eq!(settings.indent_level(), 0);
        assert!(settings.hyphenation());
        assert_eq!(settings.side_margin(), 8);
        assert!(!settings.text_smoothing());
        assert_eq!(settings.orientation(), Orientation::Portrait);
        assert_eq!(settings.language(), Language::English);
    }

    /// Every label and value fits a row of the settings screen in both languages: the value
    /// is drawn at the right edge over the label.
    #[test]
    fn settings_rows_fit_the_screen() {
        use paperust_fonts::Style;
        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        // The list's margins and the gap the value keeps from the label.
        let room = renderer.screen_width() - 2 * crate::list::MARGIN - 8;
        let width = |text: &str| renderer.text_width(builtin::UI, text, Style::Regular);
        for language in [Language::English, Language::Russian] {
            for choice in &CHOICES {
                for (_, value) in choice.values {
                    let (label, value) = (choice.label.get(language), value.get(language));
                    assert!(width(label) + width(value) <= room, "{label} {value}");
                }
            }
        }
    }

    #[test]
    fn the_language_is_shown_and_stored() {
        let mut settings = Settings::default();
        settings.cycle(LANGUAGE);
        assert_eq!(settings.language(), Language::Russian);
        assert_eq!(settings.row(LANGUAGE, Language::English), ("Language", "Русский"));
        assert_eq!(settings.row(FONT_SIZE, Language::Russian), ("Размер шрифта", "Мелкий"));
        assert!(!settings.changes_layout(&Settings::default()));
        let dir = std::env::temp_dir().join(format!("paperust-settings-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        settings.save(&StdStorage, &dir).unwrap();
        // Stored under the English name.
        assert!(std::fs::read_to_string(dir.join("settings.txt")).unwrap().contains("language=Russian\n"));
        assert_eq!(Settings::load(&StdStorage, &dir).language(), Language::Russian);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn orientations_follow_the_cpp_order() {
        let mut settings = Settings::default();
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push((settings.row(ORIENTATION, Language::English).1, settings.orientation()));
            settings.cycle(ORIENTATION);
        }
        assert_eq!(
            seen,
            [
                ("Portrait", Orientation::Portrait),
                ("Landscape CW", Orientation::LandscapeClockwise),
                ("Inverted", Orientation::PortraitInverted),
                ("Landscape CCW", Orientation::LandscapeCounterClockwise),
            ]
        );
        let turned = |times: usize| {
            let mut other = Settings::default();
            (0..times).for_each(|_| other.cycle(ORIENTATION));
            other
        };
        assert!(turned(1).changes_layout(&Settings::default()));
        assert!(!turned(2).changes_layout(&Settings::default()), "inverted has the same page size");
        assert!(!turned(3).changes_layout(&turned(1)));
    }

    #[test]
    fn text_smoothing_does_not_change_the_layout() {
        let mut settings = Settings::default();
        settings.cycle(TEXT_SMOOTHING);
        assert_eq!(settings.row(TEXT_SMOOTHING, Language::English), ("Text smoothing", "On"));
        assert!(settings.text_smoothing());
        assert!(!settings.changes_layout(&Settings::default()));
        settings.cycle(MARGINS);
        assert!(settings.changes_layout(&Settings::default()));
    }

    #[test]
    fn margins_are_narrow_normal_or_wide() {
        let mut settings = Settings::default();
        assert_eq!(settings.row(MARGINS, Language::English), ("Page margins", "Normal"));
        settings.cycle(MARGINS);
        assert_eq!((settings.row(MARGINS, Language::English).1, settings.side_margin()), ("Wide", 16));
        settings.cycle(MARGINS);
        assert_eq!((settings.row(MARGINS, Language::English).1, settings.side_margin()), ("Narrow", 4));
        let dir = std::env::temp_dir().join(format!("paperust-settings-margins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        settings.save(&StdStorage, &dir).unwrap();
        assert_eq!(Settings::load(&StdStorage, &dir).side_margin(), 4);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn values_cycle_and_survive_a_round_trip() {
        let dir = std::env::temp_dir().join(format!("paperust-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Settings::load(&StdStorage, &dir), Settings::default(), "no file gives the defaults");

        let mut settings = Settings::default();
        settings.cycle(FONT_SIZE);
        settings.cycle(FONT_SIZE);
        settings.cycle(ALIGNMENT);
        settings.cycle(HYPHENATION);
        assert_eq!(settings.row(FONT_SIZE, Language::English), ("Font size", "Large"));
        assert_eq!(settings.font_id(), builtin::READER_LARGE);
        settings.save(&StdStorage, &dir).unwrap();
        assert_eq!(Settings::load(&StdStorage, &dir), settings);

        // The last value wraps to the first.
        settings.cycle(FONT_SIZE);
        assert_eq!(settings.row(FONT_SIZE, Language::English).1, "Extra small");

        // Unknown keys and values are ignored, case does not matter.
        std::fs::write(dir.join("settings.txt"), "font_size=MEDIUM\nalignment=diagonal\ncolour=red\nnonsense\n")
            .unwrap();
        let loaded = Settings::load(&StdStorage, &dir);
        assert_eq!(loaded.font_id(), builtin::READER_MEDIUM);
        assert_eq!(loaded.alignment(), BlockStyle::Justified);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_sleep_screen_has_three_choices() {
        let mut settings = Settings::default();
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push((settings.row(SLEEP_SCREEN, Language::English).1, settings.sleep_screen()));
            settings.cycle(SLEEP_SCREEN);
        }
        assert_eq!(
            seen,
            [("Cover", SleepScreen::Cover), ("Text", SleepScreen::Text), ("Custom image", SleepScreen::CustomImage)]
        );
        assert_eq!(settings.sleep_screen(), SleepScreen::Cover, "back to the first");
        let custom = Settings::parse("sleep_screen=Custom image\n");
        assert_eq!(custom.sleep_screen(), SleepScreen::CustomImage);
        assert!(custom.text().contains("sleep_screen=Custom image\n"));
        assert_eq!(Settings::parse(&custom.text()), custom);
        assert!(!custom.changes_layout(&Settings::default()));
        assert_eq!(custom.row(SLEEP_SCREEN, Language::Russian).1, "Своя картинка");
    }

    #[test]
    fn the_theme_is_light_or_dark_and_keeps_the_pages() {
        let mut settings = Settings::default();
        assert!(!settings.dark(), "light by default");
        assert_eq!(settings.row(THEME, Language::English), ("Theme", "Light"));
        settings.cycle(THEME);
        assert!(settings.dark());
        assert_eq!(settings.row(THEME, Language::Russian), ("Тема", "Тёмная"));
        assert!(!settings.changes_layout(&Settings::default()), "the same pages, inverted");
        assert!(settings.text().contains("theme=Dark\n"));
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert!(Settings::parse("theme=dark\n").dark());
        assert!(!Settings::parse("theme=Sepia\n").dark());
        settings.cycle(THEME);
        assert!(!settings.dark());
    }

    #[test]
    fn the_clock_settings_read_as_the_cpp_clock_does() {
        let settings = Settings::default();
        assert_eq!((settings.utc_offset(), settings.use_24h(), settings.date_format()), (0, true, 0));
        assert_eq!(settings.time_zone_row().1, "UTC");
        let settings = Settings::parse("utc_offset=3\nclock=12h\ndate_format=DD.MM.YYYY\n");
        assert_eq!((settings.utc_offset(), settings.use_24h(), settings.date_format()), (3, false, 3));
        assert_eq!(Settings::parse(&settings.text()), settings);
        // Out of range clamps, as `decodeSettings`; anything else keeps the default.
        assert_eq!(Settings::parse("utc_offset=-30").utc_offset(), MIN_UTC_OFFSET);
        assert_eq!(Settings::parse("utc_offset=99999999999999999999").utc_offset(), 0);
        assert_eq!(Settings::parse("utc_offset=15").utc_offset(), MAX_UTC_OFFSET);
        assert_eq!(Settings::parse("utc_offset=+5").utc_offset(), 0);
        assert_eq!(Settings::parse("utc_offset=3000000000").utc_offset(), 0);
        assert_eq!(Settings::parse("utc_offset=3h").utc_offset(), 0);

        let mut settings = Settings::parse("utc_offset=13");
        settings.cycle_time_zone();
        assert_eq!(settings.time_zone_row().1, "UTC+14");
        settings.cycle_time_zone();
        assert_eq!(settings.time_zone_row().1, "UTC-12");
        // The clock does not change the pages.
        let mut changed = settings.clone();
        changed.cycle(CLOCK);
        changed.cycle(DATE_FORMAT);
        changed.cycle_time_zone();
        assert!(!changed.changes_layout(&settings));
    }
}
