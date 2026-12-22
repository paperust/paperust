//! Reading settings, shared by all books and kept in `/.config/paperust/settings.txt`.
//!
//! The file is `key=value` lines. Every setting is a typed field of [`Settings`]; the keys, in
//! the order they are written, are one table ([`Key::ALL`]) with how each is read and written.
//! A value is stored under its English name and shown in the language of the interface. The
//! first line, `v=2`, gives the version of the format; a reader that does not know a key or a
//! value ignores it, so the release before the line reads the file as well. Version 2 keeps the
//! time zone by its name in tzdata (`time_zone`) instead of whole hours east of UTC
//! (`utc_offset`), which is still read: once, into the fixed zone of those hours.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use paperust_builtin_fonts as builtin;
use paperust_gfx::{FontId, Orientation};
use paperust_hal::storage::Storage;
use paperust_layout::BlockStyle;

use crate::strings::{Language, Text};
use crate::time_zone::Zone;

/// A setting with a fixed list of values.
trait Choice: Copy + PartialEq + 'static {
    /// Every value in the order the settings screen goes through them: the value, its name in
    /// the file and its text on the screen.
    const VALUES: &'static [(Self, &'static str, Text)];
}

/// The name and the text of a value.
fn entry<C: Choice>(value: C) -> &'static (C, &'static str, Text) {
    // Every value is listed (`every_value_is_listed`): the first entry is never the fallback.
    C::VALUES.iter().find(|(listed, ..)| *listed == value).unwrap_or(&C::VALUES[0])
}

/// The value after `value`, from the last one back to the first.
fn next<C: Choice>(value: C) -> C {
    let index = C::VALUES.iter().position(|(listed, ..)| *listed == value).unwrap_or(0);
    C::VALUES[(index + 1) % C::VALUES.len()].0
}

/// The place of `value` in the order of the screen.
fn index_of<C: Choice>(value: C) -> usize {
    C::VALUES.iter().position(|(listed, ..)| *listed == value).unwrap_or(0)
}

/// The value stored under a name, whatever its case.
fn from_name<C: Choice>(name: &str) -> Option<C> {
    C::VALUES.iter().find(|(_, listed, _)| listed.eq_ignore_ascii_case(name)).map(|(value, ..)| *value)
}

/// Defines a [`Choice`]: an enum and its values with their names and texts, in screen order.
macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($(#[$doc:meta])* $variant:ident = $stored:literal, $text:ident;)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$doc])* $variant,)*
        }

        impl Choice for $name {
            const VALUES: &'static [(Self, &'static str, Text)] = &[$((Self::$variant, $stored, Text::$text),)*];
        }
    };
}

choice! {
    /// The size of the reader font.
    FontSize {
        ExtraSmall = "Extra small", ExtraSmall;
        Small = "Small", Small;
        Medium = "Medium", Medium;
        Large = "Large", Large;
    }
}

choice! {
    /// How the lines of a paragraph are aligned.
    Alignment {
        Justified = "Justified", Justified;
        Left = "Left", Left;
    }
}

choice! {
    /// The space between lines.
    LineSpacing {
        Tight = "Tight", Tight;
        Normal = "Normal", Normal;
        Wide = "Wide", Wide;
    }
}

choice! {
    /// The indent of the first line of a paragraph.
    Indent {
        None = "None", NoIndent;
        Small = "Small", SmallIndent;
        Normal = "Normal", NormalIndent;
        Large = "Large", LargeIndent;
    }
}

choice! {
    /// The left and right margins of the page.
    Margins {
        Narrow = "Narrow", Narrow;
        Normal = "Normal", NormalMargins;
        Wide = "Wide", WideMargins;
    }
}

choice! {
    /// What the sleep screen shows (`sleep_screen` in the file).
    SleepScreen {
        /// The cover of the last book, or the "Sleeping" text without one (`SleepCover`).
        Cover = "Cover", SleepCover;
        /// The "Sleeping" text.
        Text = "Text", SleepMessage;
        /// The picture uploaded through the web file manager ([`crate::sleep_image`]); without
        /// a usable one, what [`SleepScreen::Cover`] shows.
        CustomImage = "Custom image", SleepCustomImage;
    }
}

choice! {
    /// The clock shown asleep, as `use24h` of the C++ clock.
    ClockHours {
        H24 = "24h", Hours24;
        H12 = "12h", Hours12;
    }
}

choice! {
    /// The date of the clock, `dateFmt` of the C++ clock in its order.
    DateFormat {
        Ymd = "YYYY/MM/DD", DateYmd;
        Dmy = "DD/MM/YYYY", DateDmy;
        Mdy = "MM/DD/YYYY", DateMdy;
        DmyDots = "DD.MM.YYYY", DateDmyDots;
    }
}

choice! {
    /// Sleep after this long without input, as `autoSleepMinutes` of C++ with its values.
    AutoSleep {
        Minutes5 = "5 min", Minutes5;
        Minutes10 = "10 min", Minutes10;
        Minutes15 = "15 min", Minutes15;
        Minutes30 = "30 min", Minutes30;
        Never = "Never", Never;
    }
}

choice! {
    /// The clock asleep on battery, `powerMode` of the C++ clock with its values: "Normal" shows
    /// the sleep screen, "Power saving" the clock, woken by a timer every minute.
    BatteryClock {
        Normal = "Normal", Off;
        PowerSaving = "Power saving", PowerSaving;
    }
}

choice! {
    /// Dark shows every screen but the sleep screen inverted: white on black.
    Theme {
        Light = "Light", ThemeLight;
        Dark = "Dark", ThemeDark;
    }
}

choice! {
    /// The light timer (`getFrontLightTimeoutMs`): the light goes off after this long without
    /// input.
    LightTimer {
        Off = "Off", Off;
        Seconds30 = "30 s", Seconds30;
        Minute1 = "1 min", Minutes1;
        Minutes2 = "2 min", Minutes2;
        Minutes5 = "5 min", Minutes5;
    }
}

/// A setting that is on or off.
impl Choice for bool {
    const VALUES: &'static [(Self, &'static str, Text)] = &[(false, "Off", Text::Off), (true, "On", Text::On)];
}

/// The values and their order of `Settings::Orientation` in the C++ firmware.
impl Choice for Orientation {
    const VALUES: &'static [(Self, &'static str, Text)] = &[
        (Orientation::Portrait, "Portrait", Text::Portrait),
        (Orientation::LandscapeClockwise, "Landscape CW", Text::LandscapeClockwise),
        (Orientation::PortraitInverted, "Inverted", Text::Inverted),
        (Orientation::LandscapeCounterClockwise, "Landscape CCW", Text::LandscapeCounterClockwise),
    ];
}

impl Choice for Language {
    const VALUES: &'static [(Self, &'static str, Text)] =
        &[(Language::English, "English", Text::English), (Language::Russian, "Russian", Text::Russian)];
}

impl FontSize {
    /// The keys of the reader font family of each size, as the `[fonts]` section of a C++
    /// theme.
    const FAMILY_KEYS: [&'static str; 4] =
        ["reader_font_xsmall", "reader_font_small", "reader_font_medium", "reader_font_large"];

    fn index(self) -> usize {
        self as usize
    }
}

impl AutoSleep {
    /// Minutes without input before sleep; `None` for never.
    fn minutes(self) -> Option<u64> {
        match self {
            AutoSleep::Minutes5 => Some(5),
            AutoSleep::Minutes10 => Some(10),
            AutoSleep::Minutes15 => Some(15),
            AutoSleep::Minutes30 => Some(30),
            AutoSleep::Never => None,
        }
    }
}

impl LightTimer {
    /// Seconds without input before the light goes off; 0 for never.
    fn seconds(self) -> u64 {
        match self {
            LightTimer::Off => 0,
            LightTimer::Seconds30 => 30,
            LightTimer::Minute1 => 60,
            LightTimer::Minutes2 => 120,
            LightTimer::Minutes5 => 300,
        }
    }
}

/// Defines [`Setting`], the settings of the screen with a fixed list of values: each with its
/// field of [`Settings`], its key in the file and its label, in the order of the screen.
macro_rules! settings_of_the_screen {
    ($($setting:ident: $field:ident: $ty:ty, $key:literal, $label:ident;)*) => {
        /// A setting of the settings screen with a fixed list of values.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Setting {
            $($setting,)*
        }

        impl Setting {
            /// Every one, in the order of the file, for the tests.
            #[cfg(test)]
            pub const ALL: &'static [Setting] = &[$(Setting::$setting,)*];

            /// Its key in the file.
            fn key(self) -> &'static str {
                match self {
                    $(Setting::$setting => $key,)*
                }
            }

            fn label(self) -> Text {
                match self {
                    $(Setting::$setting => Text::$label,)*
                }
            }

            /// How many values it has.
            pub fn value_count(self) -> usize {
                match self {
                    $(Setting::$setting => <$ty as Choice>::VALUES.len(),)*
                }
            }

            /// The text of its value at `index` in the order of the screen; empty past the
            /// last one.
            pub fn value_text(self, index: usize, language: Language) -> &'static str {
                let text = match self {
                    $(Setting::$setting => <$ty as Choice>::VALUES.get(index).map(|(_, _, text)| *text),)*
                };
                text.map_or("", |text| text.get(language))
            }

            /// Its label on the settings screen.
            pub fn label_text(self, language: Language) -> &'static str {
                self.label().get(language)
            }
        }

        impl Settings {
            /// The name in the file and the text of the value of a setting.
            fn value_of(&self, setting: Setting) -> (&'static str, Text) {
                match setting {
                    $(Setting::$setting => {
                        let (_, name, text) = entry(self.$field);
                        (name, *text)
                    })*
                }
            }

            /// Sets a setting to the value stored under `name`; a name it does not have keeps
            /// the value.
            fn set_named(&mut self, setting: Setting, name: &str) {
                match setting {
                    $(Setting::$setting => {
                        if let Some(value) = from_name(name) {
                            self.$field = value;
                        }
                    })*
                }
            }

            /// Switches a setting to its next value, wrapping around.
            pub fn cycle(&mut self, setting: Setting) {
                match setting {
                    $(Setting::$setting => self.$field = next(self.$field),)*
                }
            }

            /// The place of the value of a setting in the order of the screen.
            pub fn index_of(&self, setting: Setting) -> usize {
                match setting {
                    $(Setting::$setting => index_of(self.$field),)*
                }
            }

            /// Sets a setting to its value at `index` in the order of the screen; an index past
            /// the last value keeps the value.
            pub fn set_index(&mut self, setting: Setting, index: usize) {
                match setting {
                    $(Setting::$setting => {
                        if let Some((value, ..)) = <$ty as Choice>::VALUES.get(index) {
                            self.$field = *value;
                        }
                    })*
                }
            }
        }
    };
}

settings_of_the_screen! {
    FontSize: font_size: FontSize, "font_size", FontSize;
    Alignment: alignment: Alignment, "alignment", Alignment;
    LineSpacing: line_spacing: LineSpacing, "line_spacing", LineSpacing;
    Indent: indent: Indent, "indent", Indent;
    Hyphenation: hyphenation: bool, "hyphenation", Hyphenation;
    Margins: margins: Margins, "margins", Margins;
    TextSmoothing: text_smoothing: bool, "text_smoothing", Smoothing;
    Orientation: orientation: Orientation, "orientation", Orientation;
    Language: language: Language, "language", LanguageSetting;
    SleepScreen: sleep_screen: SleepScreen, "sleep_screen", SleepScreen;
    Clock: clock: ClockHours, "clock", ClockFormat;
    DateFormat: date_format: DateFormat, "date_format", DateFormat;
    AutoSleep: auto_sleep: AutoSleep, "auto_sleep", AutoSleep;
    BatteryClock: battery_clock: BatteryClock, "clock_on_battery", ClockOnBattery;
    Theme: theme: Theme, "theme", Theme;
}

/// How a setting is changed on the settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Switched between its two values in place.
    Toggle,
    /// Chosen in a list of its values over the screen.
    Picker,
}

impl Setting {
    /// How the settings screen changes it: a setting of two values toggles, unless its list
    /// can grow (the languages); any other opens the list of its values.
    pub fn control(self) -> Control {
        if self.value_count() == 2 && self != Setting::Language { Control::Toggle } else { Control::Picker }
    }
}

/// A key of `settings.txt`: what it reads into the settings and writes from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// `v`, the version of the format: written first, read as nothing.
    Version,
    Setting(Setting),
    /// `books_folder`, from the card's root: `/` for the whole card.
    BooksFolder,
    /// `time_zone`: the name of a zone of tzdata ([`crate::time_zone`]).
    TimeZone,
    /// `utc_offset`, hours east of UTC: an integer without a plus sign, clamped; written by
    /// version 1 and read for a file without `time_zone`, never written.
    UtcOffset,
    /// `light_brightness` and `light_warmth`, percents.
    Brightness,
    Warmth,
    LightTimer,
    /// `smooth_light`: `On` or `Off`, in that case only.
    SmoothLight,
    /// `reader_font_<size>`: a family from the card; left out for the built-in font.
    Family(FontSize),
}

/// The version of the format the `v=` line gives.
const VERSION: u32 = 2;

impl Key {
    /// Every key, in the order of the file.
    const ALL: [Key; 27] = [
        Key::Version,
        Key::Setting(Setting::FontSize),
        Key::Setting(Setting::Alignment),
        Key::Setting(Setting::LineSpacing),
        Key::Setting(Setting::Indent),
        Key::Setting(Setting::Hyphenation),
        Key::Setting(Setting::Margins),
        Key::Setting(Setting::TextSmoothing),
        Key::Setting(Setting::Orientation),
        Key::Setting(Setting::Language),
        Key::Setting(Setting::SleepScreen),
        Key::Setting(Setting::Clock),
        Key::Setting(Setting::DateFormat),
        Key::Setting(Setting::AutoSleep),
        Key::Setting(Setting::BatteryClock),
        Key::Setting(Setting::Theme),
        Key::BooksFolder,
        Key::TimeZone,
        Key::UtcOffset,
        Key::Brightness,
        Key::Warmth,
        Key::LightTimer,
        Key::SmoothLight,
        Key::Family(FontSize::ExtraSmall),
        Key::Family(FontSize::Small),
        Key::Family(FontSize::Medium),
        Key::Family(FontSize::Large),
    ];

    fn name(self) -> &'static str {
        match self {
            Key::Version => "v",
            Key::Setting(setting) => setting.key(),
            Key::BooksFolder => "books_folder",
            Key::TimeZone => "time_zone",
            Key::UtcOffset => "utc_offset",
            Key::Brightness => "light_brightness",
            Key::Warmth => "light_warmth",
            Key::LightTimer => "light_timer",
            Key::SmoothLight => "smooth_light",
            Key::Family(size) => FontSize::FAMILY_KEYS[size.index()],
        }
    }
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
    timer: LightTimer,
    /// Fades on and off.
    smooth: bool,
}

impl Default for Light {
    /// The defaults of C++: off, half warm, no timer, no fading.
    fn default() -> Self {
        Self { brightness: 0, warmth: 50, timer: LightTimer::Off, smooth: false }
    }
}

/// A row of the front light, on the settings screen and (the first two) in the book menu: in
/// the order of C++'s screen settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightRow {
    Brightness,
    Warmth,
    Timer,
    Smooth,
}

/// A press on a light level row adds this many percent, from 100 back to 0.
pub const LIGHT_STEP: u8 = 10;

/// How many values the light timer has.
pub const LIGHT_TIMER_VALUES: usize = LightTimer::VALUES.len();

/// The range of `utc_offset` of version 1.
const MIN_UTC_OFFSET: i8 = -12;
const MAX_UTC_OFFSET: i8 = 14;

/// The books folder of a new card.
const DEFAULT_BOOKS_FOLDER: &str = "books";
const MAX_BOOKS_FOLDER_BYTES: usize = 255;

/// The hours of `utc_offset` of version 1, clamped as the C++ clock reads them: an `int`
/// without a plus sign.
fn read_utc_offset(value: &str) -> Option<i8> {
    let hours = value.parse::<i32>().ok().filter(|_| !value.starts_with('+'))?;
    Some(hours.clamp(MIN_UTC_OFFSET.into(), MAX_UTC_OFFSET.into()) as i8)
}

/// True for a folder of the card given relative to it: plain visible names, no way out.
pub fn valid_books_folder(folder: &str) -> bool {
    folder.len() <= MAX_BOOKS_FOLDER_BYTES
        && std::path::Path::new(folder).components().all(|component| match component {
            std::path::Component::Normal(name) => name.to_str().is_some_and(crate::fonts::valid_name_part),
            _ => false,
        })
}

/// The chosen value of every setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    font_size: FontSize,
    alignment: Alignment,
    line_spacing: LineSpacing,
    indent: Indent,
    hyphenation: bool,
    margins: Margins,
    text_smoothing: bool,
    orientation: Orientation,
    language: Language,
    sleep_screen: SleepScreen,
    clock: ClockHours,
    date_format: DateFormat,
    auto_sleep: AutoSleep,
    battery_clock: BatteryClock,
    theme: Theme,
    /// Reader font family from the card for each font size; empty for the built-in font.
    families: [String; 4],
    /// Folder of the books, relative to the card; empty for the whole card.
    books_folder: String,
    /// The time zone of the clock and of the files written.
    time_zone: Zone,
    light: Light,
}

impl Default for Settings {
    /// The defaults of the first release; text smoothing is off, as in the C++ firmware, and the
    /// auto-sleep is the default of C++.
    fn default() -> Self {
        Self {
            font_size: FontSize::Small,
            alignment: Alignment::Justified,
            line_spacing: LineSpacing::Normal,
            indent: Indent::None,
            hyphenation: true,
            margins: Margins::Normal,
            text_smoothing: false,
            orientation: Orientation::Portrait,
            language: Language::English,
            sleep_screen: SleepScreen::Cover,
            clock: ClockHours::H24,
            date_format: DateFormat::Ymd,
            auto_sleep: AutoSleep::Minutes10,
            battery_clock: BatteryClock::Normal,
            theme: Theme::Light,
            families: Default::default(),
            books_folder: DEFAULT_BOOKS_FOLDER.to_string(),
            time_zone: Zone::utc(),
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

    /// The settings of the text of `settings.txt`: a line without `=`, an unknown key and a
    /// value a key does not have are ignored; of a key given twice, the last value counts.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        // The hours of version 1 and whether a zone was read: the hours count only without one.
        let (mut hours, mut zone) = (None, false);
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let Some(key) = Key::ALL.into_iter().find(|known| known.name() == key.trim()) else { continue };
            match key {
                Key::UtcOffset => hours = read_utc_offset(value.trim()).or(hours),
                Key::TimeZone => zone |= settings.read_time_zone(value.trim()),
                key => settings.read(key, value.trim()),
            }
        }
        if let Some(hours) = hours.filter(|_| !zone) {
            settings.time_zone = Zone::fixed(hours).unwrap_or(settings.time_zone);
        }
        settings
    }

    /// Reads the zone of a name; whether it is one.
    fn read_time_zone(&mut self, name: &str) -> bool {
        Zone::by_name(name).map(|zone| self.time_zone = zone).is_some()
    }

    /// Reads the value of a key, trimmed.
    fn read(&mut self, key: Key, value: &str) {
        let percent = || value.parse::<u8>().ok().filter(|percent| *percent <= 100);
        match key {
            // Every version so far reads the same keys.
            Key::Version => {}
            Key::Setting(setting) => self.set_named(setting, value),
            Key::BooksFolder => {
                let folder = value.trim_matches('/');
                if valid_books_folder(folder) {
                    // `a//b` and `a/./b` are kept as `a/b`.
                    let parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
                    self.books_folder = parts.join("/");
                }
            }
            Key::TimeZone => {
                self.read_time_zone(value);
            }
            // Read by `parse`, after the other keys.
            Key::UtcOffset => {}
            Key::Brightness => self.light.brightness = percent().unwrap_or(self.light.brightness),
            Key::Warmth => self.light.warmth = percent().unwrap_or(self.light.warmth),
            Key::LightTimer => self.light.timer = from_name(value).unwrap_or(self.light.timer),
            Key::SmoothLight => match value {
                "On" => self.light.smooth = true,
                "Off" => self.light.smooth = false,
                _ => {}
            },
            Key::Family(size) => {
                if crate::fonts::valid_name(value) {
                    self.families[size.index()] = value.to_string();
                }
            }
        }
    }

    /// The value of a key in the file; `None` leaves its line out.
    fn write(&self, key: Key) -> Option<String> {
        let on_off = |on: bool| if on { "On" } else { "Off" };
        Some(match key {
            Key::Version => VERSION.to_string(),
            Key::Setting(setting) => self.value_of(setting).0.to_string(),
            Key::BooksFolder => format!("/{}", self.books_folder),
            Key::TimeZone => self.time_zone.name().to_string(),
            Key::UtcOffset => return None,
            Key::Brightness => self.light.brightness.to_string(),
            Key::Warmth => self.light.warmth.to_string(),
            Key::LightTimer => entry(self.light.timer).1.to_string(),
            Key::SmoothLight => on_off(self.light.smooth).to_string(),
            Key::Family(size) => {
                let name = &self.families[size.index()];
                return (!name.is_empty()).then(|| name.clone());
            }
        })
    }

    /// The text of `settings.txt`.
    pub fn text(&self) -> String {
        Key::ALL.into_iter().filter_map(|key| Some(format!("{}={}\n", key.name(), self.write(key)?))).collect()
    }

    pub fn save(&self, storage: &dyn Storage, data_root: &Path) -> std::io::Result<()> {
        storage.write_durable(&Self::path(data_root), self.text().as_bytes())
    }

    /// Label and current value of a setting, for the settings screen.
    pub fn row(&self, setting: Setting, language: Language) -> (&'static str, &'static str) {
        (setting.label().get(language), self.value_of(setting).1.get(language))
    }

    /// Language of the interface.
    pub fn language(&self) -> Language {
        self.language
    }

    /// The font row of the settings screen: its label; the family of the current font size is
    /// written into `value`.
    pub fn font_row(&self, language: Language, value: &mut String) -> &'static str {
        let name = self.font_family();
        value.push_str(if name.is_empty() { Text::BuiltInFont.get(language) } else { name });
        Text::Font.get(language)
    }

    /// Reader font family from the card for the current font size; empty for the built-in one.
    pub fn font_family(&self) -> &str {
        &self.families[self.font_size.index()]
    }

    /// The families of the four font sizes; empty for the built-in one.
    pub(crate) fn font_families(&self) -> &[String] {
        &self.families
    }

    /// The place of the family of the current font size in the list of the settings screen:
    /// 0 for the built-in font, then `available` from 1; `None` for a family that is gone.
    pub fn font_index(&self, available: &[String]) -> Option<usize> {
        let current = self.font_family();
        if current.is_empty() {
            return Some(0);
        }
        available.iter().position(|name| name == current).map(|index| index + 1)
    }

    /// Sets the family of the current font size to its place in the list of
    /// [`Settings::font_index`]; past the end keeps it.
    pub fn set_font_index(&mut self, available: &[String], index: usize) {
        let family = match index.checked_sub(1) {
            None => String::new(),
            Some(index) => match available.get(index) {
                Some(name) => name.clone(),
                None => return,
            },
        };
        self.families[self.font_size.index()] = family;
    }

    /// The place of the books folder in the list of the settings screen: 0 for the whole card,
    /// then `available` (folders at the top of the card) from 1; `None` for a folder deeper
    /// in the card or gone. The card's file system ignores case.
    pub fn books_folder_index(&self, available: &[String]) -> Option<usize> {
        if self.books_folder.is_empty() {
            return Some(0);
        }
        let current = self.books_folder.to_lowercase();
        available.iter().position(|name| name.to_lowercase() == current).map(|index| index + 1)
    }

    /// Sets the books folder to its place in the list of [`Settings::books_folder_index`];
    /// past the end keeps it.
    pub fn set_books_folder_index(&mut self, available: &[String], index: usize) {
        match index.checked_sub(1) {
            None => self.books_folder.clear(),
            Some(index) => {
                if let Some(name) = available.get(index) {
                    self.books_folder = name.clone();
                }
            }
        }
    }

    /// Folder of the books relative to the card; empty for the whole card.
    pub fn books_folder(&self) -> &str {
        &self.books_folder
    }

    /// The books folder row of the settings screen: its label; the folder is written into
    /// `value`.
    pub fn books_row(&self, value: &mut String) -> Text {
        value.push('/');
        value.push_str(&self.books_folder);
        Text::BooksFolder
    }

    /// The time zone row of the settings screen: its label; the place of the zone is written
    /// into `value`, the last part of its city ("New Salem" of "North Dakota/New Salem").
    pub fn time_zone_row(&self, value: &mut String) -> Text {
        let mut city = String::new();
        self.time_zone.write_city(&mut city);
        value.push_str(city.rsplit('/').next().unwrap_or_default());
        Text::TimeZone
    }

    /// The time zone of the clock and of the files written.
    pub fn time_zone(&self) -> Zone {
        self.time_zone
    }

    pub fn set_time_zone(&mut self, zone: Zone) {
        self.time_zone = zone;
    }

    /// Moves the time zone to the next zone of the table or the one before it (by region and
    /// city), not past the first or the last one; whether it moved.
    pub fn step_time_zone(&mut self, forward: bool) -> bool {
        let index = self.time_zone.index();
        let next = if forward { index.checked_add(1) } else { index.checked_sub(1) };
        match next.and_then(Zone::at) {
            Some(zone) => {
                self.time_zone = zone;
                true
            }
            None => false,
        }
    }

    /// The label of a front light row; its value is written into `value`.
    pub fn light_row(&self, row: LightRow, language: Language, value: &mut String) -> &'static str {
        let light = self.light;
        let label = match row {
            LightRow::Brightness => {
                let _ = write!(value, "{} %", light.brightness);
                Text::Brightness
            }
            LightRow::Warmth => {
                let _ = write!(value, "{} %", light.warmth);
                Text::Warmth
            }
            LightRow::Timer => {
                value.push_str(entry(light.timer).2.get(language));
                Text::LightTimer
            }
            LightRow::Smooth => {
                value.push_str((if light.smooth { Text::On } else { Text::Off }).get(language));
                Text::SmoothLight
            }
        };
        label.get(language)
    }

    /// Steps a front light row: a level by [`LIGHT_STEP`] percent, from 100 back to 0; the
    /// timer to its next value; smoothing on or off.
    pub fn step_light(&mut self, row: LightRow) {
        let step = |percent: u8| if percent >= 100 { 0 } else { (percent + LIGHT_STEP).min(100) };
        let light = &mut self.light;
        match row {
            LightRow::Brightness => light.brightness = step(light.brightness),
            LightRow::Warmth => light.warmth = step(light.warmth),
            LightRow::Timer => light.timer = next(light.timer),
            LightRow::Smooth => light.smooth = !light.smooth,
        }
    }

    /// The percent of a level row of the front light: brightness or warmth; 0 for the others.
    pub fn light_level(&self, row: LightRow) -> u8 {
        match row {
            LightRow::Brightness => self.light.brightness,
            LightRow::Warmth => self.light.warmth,
            LightRow::Timer | LightRow::Smooth => 0,
        }
    }

    /// Sets brightness or warmth to `percent`, at most 100; the other rows have no level.
    pub fn set_light_level(&mut self, row: LightRow, percent: u8) {
        let percent = percent.min(100);
        match row {
            LightRow::Brightness => self.light.brightness = percent,
            LightRow::Warmth => self.light.warmth = percent,
            LightRow::Timer | LightRow::Smooth => {}
        }
    }

    /// The text of the light timer's value at `index`; empty past the last one.
    pub fn light_timer_text(index: usize, language: Language) -> &'static str {
        LightTimer::VALUES.get(index).map_or("", |(_, _, text)| text.get(language))
    }

    /// The place of the light timer among its values ([`Settings::light_timer_text`]).
    pub fn light_timer_index(&self) -> usize {
        index_of(self.light.timer)
    }

    /// Sets the light timer to its value at `index`; past the last one keeps it.
    pub fn set_light_timer_index(&mut self, index: usize) {
        if let Some((timer, ..)) = LightTimer::VALUES.get(index) {
            self.light.timer = *timer;
        }
    }

    pub fn set_smooth_light(&mut self, smooth: bool) {
        self.light.smooth = smooth;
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
        Some(self.light.timer.seconds() * 1000).filter(|ms| *ms > 0)
    }

    /// The light fades on and off (`smoothFrontLight`).
    pub fn smooth_light(&self) -> bool {
        self.light.smooth
    }

    /// The clock shows 24 hours rather than AM and PM.
    pub fn use_24h(&self) -> bool {
        self.clock == ClockHours::H24
    }

    /// Asleep on battery, the clock shows and a timer wakes the device every minute to move it
    /// on (`PowerMode::PowerSaving` of the C++ clock).
    pub fn clock_on_battery(&self) -> bool {
        self.battery_clock == BatteryClock::PowerSaving
    }

    /// `dateFmt` of the C++ clock: 0 `YYYY/MM/DD`, 1 `DD/MM/YYYY`, 2 `MM/DD/YYYY`, 3 `DD.MM.YYYY`.
    pub fn date_format(&self) -> u8 {
        self.date_format as u8
    }

    /// Identifier of the built-in reader font of the current size.
    pub fn font_id(&self) -> FontId {
        match self.font_size {
            FontSize::ExtraSmall => builtin::READER_XSMALL,
            FontSize::Small => builtin::READER_SMALL,
            FontSize::Medium => builtin::READER_MEDIUM,
            FontSize::Large => builtin::READER_LARGE,
        }
    }

    pub fn alignment(&self) -> BlockStyle {
        match self.alignment {
            Alignment::Justified => BlockStyle::Justified,
            Alignment::Left => BlockStyle::Left,
        }
    }

    /// Factor applied to the font's line height.
    pub fn line_compression(&self) -> f32 {
        match self.line_spacing {
            LineSpacing::Tight => 0.9,
            LineSpacing::Normal => 1.0,
            LineSpacing::Wide => 1.15,
        }
    }

    /// Indent level of the layout: 0 none to 3 large.
    pub fn indent_level(&self) -> u8 {
        self.indent as u8
    }

    pub fn hyphenation(&self) -> bool {
        self.hyphenation
    }

    /// Whether the text of the book is drawn with gray edges.
    pub fn text_smoothing(&self) -> bool {
        self.text_smoothing
    }

    /// How the device is held while reading; lists and messages stay in portrait, as in the
    /// C++ firmware.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// How long without input the device goes to sleep (`getAutoSleepTimeoutMs`); `None`:
    /// never.
    pub fn auto_sleep_ms(&self) -> Option<u64> {
        self.auto_sleep.minutes().map(|minutes| minutes * 60_000)
    }

    /// Whether the two differ in a setting that changes the layout of the pages. Turning the
    /// page by 180 degrees keeps its size.
    pub fn changes_layout(&self, other: &Settings) -> bool {
        let landscape = |settings: &Settings| {
            matches!(settings.orientation, Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise)
        };
        landscape(self) != landscape(other)
            || self.font_family() != other.font_family()
            || self.font_size != other.font_size
            || self.alignment != other.alignment
            || self.line_spacing != other.line_spacing
            || self.indent != other.indent
            || self.hyphenation != other.hyphenation
            || self.margins != other.margins
    }

    /// What the sleep screen shows.
    pub fn sleep_screen(&self) -> SleepScreen {
        self.sleep_screen
    }

    /// The dark theme: the screens go to the panel inverted, white on black.
    pub fn dark(&self) -> bool {
        self.theme == Theme::Dark
    }

    /// Left and right margin of the page in pixels; the top and bottom ones do not change.
    pub fn side_margin(&self) -> i32 {
        match self.margins {
            Margins::Narrow => 4,
            Margins::Normal => 8,
            Margins::Wide => 16,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The value a row writes.
    fn value_of<T>(row: impl FnOnce(&mut String) -> T) -> String {
        let mut value = String::new();
        row(&mut value);
        value
    }
    use paperust_hal::storage::StdStorage;

    #[test]
    fn the_front_light_settings_are_kept() {
        let mut settings = Settings::default();
        assert_eq!((settings.brightness(), settings.warmth()), (0, 50));
        assert_eq!((settings.light_timer_ms(), settings.smooth_light()), (None, false));
        let before = settings.clone();
        settings.step_light(LightRow::Brightness);
        settings.step_light(LightRow::Warmth);
        settings.step_light(LightRow::Warmth);
        for _ in 0..3 {
            settings.step_light(LightRow::Timer);
        }
        settings.step_light(LightRow::Smooth);
        assert_eq!((settings.brightness(), settings.warmth()), (10, 70));
        assert_eq!((settings.light_timer_ms(), settings.smooth_light()), (Some(120_000), true));
        let mut value = String::new();
        assert_eq!(settings.light_row(LightRow::Brightness, Language::English, &mut value), "Brightness");
        assert_eq!(value, "10 %");
        value.clear();
        settings.light_row(LightRow::Timer, Language::Russian, &mut value);
        assert_eq!(value, "2 мин");
        assert!(!settings.changes_layout(&before));
        assert_eq!(Settings::parse(&settings.text()), settings);
        // From 100 back to 0; a value off the steps goes on to the next.
        let mut levels = Settings::parse("light_brightness=95\nlight_warmth=101\nlight_timer=7 min\n");
        assert_eq!((levels.brightness(), levels.warmth(), levels.light_timer_ms()), (95, 50, None));
        levels.step_light(LightRow::Brightness);
        assert_eq!(levels.brightness(), 100);
        levels.step_light(LightRow::Brightness);
        assert_eq!(levels.brightness(), 0);
        levels.step_light(LightRow::Timer);
        levels.step_light(LightRow::Timer);
        levels.step_light(LightRow::Timer);
        levels.step_light(LightRow::Timer);
        levels.step_light(LightRow::Timer);
        assert_eq!(levels.light_timer_ms(), None, "back to off");
    }

    /// Every setting of the screen is set by its place among its values, in the order of the
    /// screen.
    #[test]
    fn settings_are_set_by_their_place() {
        let mut settings = Settings::default();
        for setting in Setting::ALL {
            let count = setting.value_count();
            assert!(count >= 2, "{setting:?}");
            let mut cycled = Settings::default();
            cycled.set_index(*setting, 0);
            for index in 0..count {
                settings.set_index(*setting, index);
                assert_eq!(settings.index_of(*setting), index, "{setting:?}");
                assert_eq!(settings.row(*setting, Language::Russian), cycled.row(*setting, Language::Russian));
                cycled.cycle(*setting);
            }
            settings.set_index(*setting, count);
            assert_eq!(settings.index_of(*setting), count - 1, "past the end keeps the value");
        }
    }

    #[test]
    fn the_light_and_the_lists_are_set_by_value() {
        let mut settings = Settings::default();
        settings.set_light_level(LightRow::Brightness, 130);
        settings.set_light_level(LightRow::Warmth, 20);
        settings.set_light_level(LightRow::Timer, 70);
        assert_eq!((settings.light_level(LightRow::Brightness), settings.light_level(LightRow::Warmth)), (100, 20));
        assert_eq!(settings.light_level(LightRow::Smooth), 0);
        settings.set_light_timer_index(4);
        settings.set_light_timer_index(LIGHT_TIMER_VALUES);
        assert_eq!((settings.light_timer_index(), settings.light_timer_ms()), (4, Some(300_000)));
        settings.set_smooth_light(true);
        assert!(settings.smooth_light());

        let fonts = ["Noto".to_string(), "Serif".to_string()];
        assert_eq!(settings.font_index(&fonts), Some(0));
        settings.set_font_index(&fonts, 2);
        assert_eq!((settings.font_family(), settings.font_index(&fonts)), ("Serif", Some(2)));
        settings.set_font_index(&fonts, 3);
        assert_eq!(settings.font_family(), "Serif", "past the end keeps it");
        assert_eq!(settings.font_index(&fonts[..1]), None, "gone");
        settings.set_font_index(&fonts, 0);
        assert_eq!(settings.font_family(), "");

        let folders = ["Books".to_string(), "Комиксы".to_string()];
        assert_eq!(settings.books_folder_index(&folders), Some(1), "whatever its case");
        settings.set_books_folder_index(&folders, 2);
        assert_eq!(settings.books_folder(), "Комиксы");
        settings.set_books_folder_index(&folders, 0);
        assert_eq!((settings.books_folder(), settings.books_folder_index(&folders)), ("", Some(0)));
        let deep = Settings::parse("books_folder=/a/b\n");
        assert_eq!(deep.books_folder_index(&folders), None);
    }

    #[test]
    fn auto_sleep_has_the_values_of_cpp() {
        let mut settings = Settings::default();
        assert_eq!(settings.auto_sleep_ms(), Some(600_000), "10 min by default");
        let before = settings.clone();
        let mut seen = Vec::new();
        for _ in 0..5 {
            settings.cycle(Setting::AutoSleep);
            seen.push(settings.auto_sleep_ms());
        }
        assert_eq!(seen, [Some(900_000), Some(1_800_000), None, Some(300_000), Some(600_000)]);
        settings.cycle(Setting::AutoSleep);
        assert!(!settings.changes_layout(&before));
        settings.cycle(Setting::BatteryClock);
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
        assert_eq!(value_of(|value| settings.books_row(value)), "/books");
        let available = ["books".to_string(), "Комиксы".to_string()];
        assert_eq!(settings.books_folder_index(&available), Some(1));
        settings.set_books_folder_index(&available, 2);
        assert_eq!(settings.books_folder(), "Комиксы");
        let upper = Settings::default();
        assert_eq!(upper.books_folder_index(&["Books".to_string()]), Some(1), "the folder is found whatever its case");
        assert_eq!(upper.books_folder_index(&["Comics".to_string()]), None, "a folder that is gone");
        let before = settings.clone();
        settings.set_books_folder_index(&available, 0);
        assert_eq!(value_of(|value| settings.books_row(value)), "/", "the whole card");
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
        let mut value = String::new();
        assert_eq!(settings.font_row(Language::English, &mut value), "Font");
        assert_eq!(value, "Built-in");
        settings.set_font_index(&available, 1);
        assert_eq!(settings.font_family(), "Noto");
        let before = settings.clone();
        settings.set_font_index(&available, 2);
        assert!(settings.changes_layout(&before));
        settings.set_font_index(&available, 3);
        assert_eq!(settings.font_family(), "Serif", "past the end keeps the family");
        settings.set_font_index(&available, 0);
        assert_eq!(settings.font_family(), "", "the built-in font");
        settings.set_font_index(&available, 1);
        // Another size has its own family.
        settings.cycle(Setting::FontSize);
        assert_eq!(settings.font_family(), "");
        assert!(settings.changes_layout(&before));
        settings.set_font_index(&available[1..], 1);
        settings.save(&StdStorage, &root).unwrap();
        let loaded = Settings::load(&StdStorage, &root);
        assert_eq!(loaded, settings);
        assert_eq!(loaded.font_family(), "Serif");
        // A family that is gone is offered no more; a bad name in the file is ignored.
        assert_eq!(settings.font_index(&[]), None);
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
        let view = renderer.view(Orientation::Portrait);
        let room = view.screen_width() - 2 * paperust_ui::list::MARGIN - 8;
        let width = |text: &str| view.text_width(builtin::UI, text, Style::Regular);
        for language in [Language::English, Language::Russian] {
            for setting in Setting::ALL {
                // Every value: none has more than five.
                let mut settings = Settings::default();
                for _ in 0..5 {
                    let (label, value) = settings.row(*setting, language);
                    assert!(width(label) + width(value) <= room, "{label} {value}");
                    settings.cycle(*setting);
                }
            }
        }
    }

    #[test]
    fn the_language_is_shown_and_stored() {
        let mut settings = Settings::default();
        settings.cycle(Setting::Language);
        assert_eq!(settings.language(), Language::Russian);
        assert_eq!(settings.row(Setting::Language, Language::English), ("Language", "Русский"));
        assert_eq!(settings.row(Setting::FontSize, Language::Russian), ("Размер шрифта", "Мелкий"));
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
            seen.push((settings.row(Setting::Orientation, Language::English).1, settings.orientation()));
            settings.cycle(Setting::Orientation);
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
            (0..times).for_each(|_| other.cycle(Setting::Orientation));
            other
        };
        assert!(turned(1).changes_layout(&Settings::default()));
        assert!(!turned(2).changes_layout(&Settings::default()), "inverted has the same page size");
        assert!(!turned(3).changes_layout(&turned(1)));
    }

    #[test]
    fn text_smoothing_does_not_change_the_layout() {
        let mut settings = Settings::default();
        settings.cycle(Setting::TextSmoothing);
        assert_eq!(settings.row(Setting::TextSmoothing, Language::English), ("Text smoothing", "On"));
        assert!(settings.text_smoothing());
        assert!(!settings.changes_layout(&Settings::default()));
        settings.cycle(Setting::Margins);
        assert!(settings.changes_layout(&Settings::default()));
    }

    #[test]
    fn margins_are_narrow_normal_or_wide() {
        let mut settings = Settings::default();
        assert_eq!(settings.row(Setting::Margins, Language::English), ("Page margins", "Normal"));
        settings.cycle(Setting::Margins);
        assert_eq!((settings.row(Setting::Margins, Language::English).1, settings.side_margin()), ("Wide", 16));
        settings.cycle(Setting::Margins);
        assert_eq!((settings.row(Setting::Margins, Language::English).1, settings.side_margin()), ("Narrow", 4));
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
        settings.cycle(Setting::FontSize);
        settings.cycle(Setting::FontSize);
        settings.cycle(Setting::Alignment);
        settings.cycle(Setting::Hyphenation);
        assert_eq!(settings.row(Setting::FontSize, Language::English), ("Font size", "Large"));
        assert_eq!(settings.font_id(), builtin::READER_LARGE);
        settings.save(&StdStorage, &dir).unwrap();
        assert_eq!(Settings::load(&StdStorage, &dir), settings);

        // The last value wraps to the first.
        settings.cycle(Setting::FontSize);
        assert_eq!(settings.row(Setting::FontSize, Language::English).1, "Extra small");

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
            seen.push((settings.row(Setting::SleepScreen, Language::English).1, settings.sleep_screen()));
            settings.cycle(Setting::SleepScreen);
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
        assert_eq!(custom.row(Setting::SleepScreen, Language::Russian).1, "Своя картинка");
    }

    #[test]
    fn the_theme_is_light_or_dark_and_keeps_the_pages() {
        let mut settings = Settings::default();
        assert!(!settings.dark(), "light by default");
        assert_eq!(settings.row(Setting::Theme, Language::English), ("Theme", "Light"));
        settings.cycle(Setting::Theme);
        assert!(settings.dark());
        assert_eq!(settings.row(Setting::Theme, Language::Russian), ("Тема", "Тёмная"));
        assert!(!settings.changes_layout(&Settings::default()), "the same pages, inverted");
        assert!(settings.text().contains("theme=Dark\n"));
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert!(Settings::parse("theme=dark\n").dark());
        assert!(!Settings::parse("theme=Sepia\n").dark());
        settings.cycle(Setting::Theme);
        assert!(!settings.dark());
    }

    #[test]
    fn the_clock_settings_read_as_the_cpp_clock_does() {
        let zone = |settings: &Settings| settings.time_zone().name();
        let settings = Settings::default();
        assert_eq!((zone(&settings), settings.use_24h(), settings.date_format()), ("Etc/UTC", true, 0));
        assert_eq!(value_of(|value| settings.time_zone_row(value)), "UTC");
        let settings = Settings::parse("clock=12h\ndate_format=DD.MM.YYYY\ntime_zone=Europe/Berlin\n");
        assert_eq!((zone(&settings), settings.use_24h(), settings.date_format()), ("Europe/Berlin", false, 3));
        assert_eq!(value_of(|value| settings.time_zone_row(value)), "Berlin");
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert!(settings.text().contains("time_zone=Europe/Berlin\n") && !settings.text().contains("utc_offset"));
        // A zone tzdata does not have keeps the default.
        assert_eq!(zone(&Settings::parse("time_zone=Mars/Olympus\n")), "Etc/UTC");
        // The changes of the clock do not lay the pages out again.
        let mut changed = settings.clone();
        changed.cycle(Setting::Clock);
        changed.cycle(Setting::DateFormat);
        changed.set_time_zone(Zone::fixed(3).unwrap());
        assert!(!changed.changes_layout(&settings));
    }

    /// `utc_offset` of version 1 is read once, into the fixed zone of its hours, unless the
    /// file names a zone: then the hours are ignored. Out of range clamps, as `decodeSettings`;
    /// anything else keeps the default.
    #[test]
    fn hours_east_of_utc_become_a_fixed_zone() {
        let zone = |text: &str| Settings::parse(text).time_zone().name();
        assert_eq!(zone("utc_offset=3\n"), "Etc/GMT-3");
        assert_eq!(zone("utc_offset=-5\n"), "Etc/GMT+5");
        assert_eq!(zone("utc_offset=0\n"), "Etc/UTC");
        assert_eq!(zone("utc_offset=-30"), "Etc/GMT+12");
        assert_eq!(zone("utc_offset=15"), "Etc/GMT-14");
        for kept in ["utc_offset=99999999999999999999", "utc_offset=+5", "utc_offset=3000000000", "utc_offset=3h"] {
            assert_eq!(zone(kept), "Etc/UTC", "{kept}");
        }
        assert_eq!(zone("utc_offset=3\ntime_zone=Asia/Tokyo\n"), "Asia/Tokyo");
        assert_eq!(zone("time_zone=Asia/Tokyo\nutc_offset=3\n"), "Asia/Tokyo", "in any order");
        assert_eq!(zone("time_zone=Nowhere\nutc_offset=3\n"), "Etc/GMT-3", "no zone read");
        let migrated = Settings::parse("utc_offset=3\n");
        let mut value = String::new();
        migrated.time_zone_row(&mut value);
        assert_eq!(value, "UTC+3", "shown as before");
        assert!(migrated.text().contains("time_zone=Etc/GMT-3\n"));
        assert_eq!(Settings::parse(&migrated.text()), migrated);
        // Stepped through the table, not past its ends.
        let mut stepped = migrated.clone();
        assert!(stepped.step_time_zone(true));
        assert_ne!(stepped, migrated);
        assert!(stepped.step_time_zone(false));
        assert_eq!(stepped, migrated);
        let mut last = Settings::default();
        last.set_time_zone(Zone::at(Zone::COUNT - 1).unwrap());
        assert!(!last.step_time_zone(true));
        last.set_time_zone(Zone::at(0).unwrap());
        assert!(!last.step_time_zone(false));
    }

    /// The text a settings file of version 1 is written as now: the version line, and the zone
    /// of its hours in place of them.
    pub(crate) fn as_written_now(before: &str) -> String {
        let mut text = format!("v={VERSION}\n");
        for line in before.lines() {
            match line.strip_prefix("utc_offset=") {
                Some(hours) => {
                    let zone = Zone::fixed(read_utc_offset(hours).unwrap()).unwrap();
                    text.push_str(&format!("time_zone={}\n", zone.name()));
                }
                None => {
                    text.push_str(line);
                    text.push('\n');
                }
            }
        }
        text
    }

    /// The samples of `testdata/settings`: files written by hand or by a release.
    fn samples() -> (PathBuf, Vec<String>) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/settings");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".txt"))
            .collect();
        names.sort();
        (dir, names)
    }

    /// Every sample loads as the release before the typed settings and the `v=` line loaded it:
    /// `unversioned/` holds what that release (dd92e4a) wrote back for it. The same values, so
    /// the text is the same after the version line, but for the time zone, now named.
    #[test]
    fn files_load_as_the_release_before_loaded_them() {
        let (dir, names) = samples();
        assert_eq!(names.len(), 6, "{names:?}");
        let card = std::env::temp_dir().join(format!("paperust-settings-samples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&card);
        std::fs::create_dir_all(&card).unwrap();
        for name in &names {
            std::fs::copy(dir.join(name), card.join("settings.txt")).unwrap();
            let loaded = Settings::load(&StdStorage, &card);
            let before = std::fs::read_to_string(dir.join("unversioned").join(name)).unwrap();
            assert_eq!(loaded.text(), as_written_now(&before), "{name}");
            assert_eq!(Settings::parse(&before), loaded, "{name}: what that release wrote reads the same");
        }
        std::fs::remove_dir_all(&card).unwrap();
    }

    #[test]
    fn the_version_line_comes_first_and_reads_as_nothing() {
        let text = Settings::default().text();
        assert!(text.starts_with("v=2\nfont_size=Small\n"), "{text}");
        assert_eq!(Settings::parse("v=2\nfont_size=Large\n"), Settings::parse("font_size=Large\n"));
        assert_eq!(Settings::parse("v=x\n"), Settings::default());
    }

    /// Every value of every setting has its own name, and the file has every setting of the
    /// screen once, in the order of the screen.
    #[test]
    fn every_value_is_listed() {
        fn check<C: Choice + std::fmt::Debug>() {
            for (index, (value, name, _)) in C::VALUES.iter().enumerate() {
                assert_eq!(entry(*value).1, *name);
                assert_eq!(from_name::<C>(name), Some(*value));
                assert_eq!(next(*value), C::VALUES[(index + 1) % C::VALUES.len()].0);
            }
        }
        check::<FontSize>();
        check::<Alignment>();
        check::<LineSpacing>();
        check::<Indent>();
        check::<bool>();
        check::<Margins>();
        check::<Orientation>();
        check::<Language>();
        check::<SleepScreen>();
        check::<ClockHours>();
        check::<DateFormat>();
        check::<AutoSleep>();
        check::<BatteryClock>();
        check::<Theme>();
        check::<LightTimer>();
        let in_file: Vec<Setting> = Key::ALL
            .into_iter()
            .filter_map(|key| match key {
                Key::Setting(setting) => Some(setting),
                _ => None,
            })
            .collect();
        assert_eq!(in_file, Setting::ALL);
        let mut names: Vec<&str> = Key::ALL.into_iter().map(Key::name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Key::ALL.len(), "no key twice");
    }
}
