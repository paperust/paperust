//! The one-time import of the PapyriX settings (`/.papyrix/settings.bin`).
//!
//! On the first start, when the card has no Paperust data folder yet, the reading and power
//! settings that Paperust has an equivalent for are read and written to Paperust's
//! `settings.txt`. That write creates the data folder, which is the mark: the import never runs
//! again. Nothing else of PapyriX is read, and `/.papyrix` is never written.

use std::path::Path;

/// The PapyriX settings file, relative to the card.
const SETTINGS_FILE: &str = ".papyrix/settings.bin";

/// Larger files are not read: a version 19 file takes about 4 KiB.
const MAX_SETTINGS_BYTES: u64 = 16 * 1024;

/// What of `settings.bin` Paperust has a use for; the values are the PapyriX enums.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PapyrixSettings {
    sleep_screen: u8,
    orientation: u8,
    font_size: u8,
    alignment: u8,
    hyphenation: u8,
    anti_aliasing: u8,
    line_spacing: u8,
    /// `autoSleepMinutes`: 5, 10, 15, 30 minutes, never.
    auto_sleep: u8,
    /// `frontLightTimeout`: off, 30 s, 1, 2, 5 minutes.
    light_timer: u8,
    /// `smoothFrontLight`.
    smooth_light: u8,
}

impl Default for PapyrixSettings {
    /// The defaults of `Settings` in `PapyrixSettings.h`.
    fn default() -> Self {
        Self {
            sleep_screen: 0,
            orientation: 0,
            font_size: 2,
            alignment: 0,
            hyphenation: 1,
            anti_aliasing: 0,
            line_spacing: 1,
            auto_sleep: 1,
            light_timer: 0,
            smooth_light: 0,
        }
    }
}

fn take<'a>(data: &'a [u8], at: &mut usize, size: usize) -> Option<&'a [u8]> {
    let bytes = data.get(*at..at.checked_add(size)?)?;
    *at += size;
    Some(bytes)
}

/// `readSettingsFile`: a magic, a version (3 to 19) and how many fields follow (up to 34); a
/// field out of its range keeps the default, as `readPodValidated` does. The paths grew with
/// the versions. Only the fields up to the front light are read: the rest are of no use here.
fn parse_settings(data: &[u8]) -> Option<PapyrixSettings> {
    let mut at = 0;
    let magic = take(data, &mut at, 4)?;
    let header = take(data, &mut at, 2)?;
    let (version, count) = (header[0], header[1]);
    if magic != 0x5358_5050u32.to_le_bytes() || !(3..=19).contains(&version) || count > 34 {
        return None;
    }
    // The limit of each one-byte field, in file order, up to `lineSpacing`; the theme name
    // (32 bytes) follows.
    const LIMITS: [u8; 16] = [
        5, // sleepScreen
        3, // textLayout
        4, // shortPwrBtn
        4, // statusBar
        4, // orientation
        4, // fontSize
        6, // pagesPerRefresh
        2, // sideButtonLayout
        5, // autoSleepMinutes
        4, // paragraphAlignment
        2, // hyphenation
        2, // textAntiAliasing
        2, // showImages
        2, // startupBehavior
        2, // _reserved
        4, // lineSpacing
    ];
    let (path, dir, name) = match version {
        ..=10 => (256, 256, 128),
        11 | 12 => (512, 512, 256),
        _ => (1024, 1024 + 6 + 7, 256),
    };
    // The size of each field, from the first to `smoothFrontLight`.
    let sizes =
        std::iter::repeat_n(1, LIMITS.len()).chain([32, path, 1, 1, 1, dir, name, 2, 1, 1, 1, 1, 1, 1024, 1, 1]);
    let mut values = [None; 32];
    for (index, size) in sizes.take(usize::from(count)).enumerate() {
        let byte = take(data, &mut at, size)?[0];
        let limit = match index {
            0..16 => LIMITS[index],
            30 => 5,
            31 => 2,
            _ => 0,
        };
        values[index] = Some(byte).filter(|byte| *byte < limit);
    }
    let value = |index: usize, default: u8| values[index].unwrap_or(default);
    let defaults = PapyrixSettings::default();
    let mut font_size = value(5, defaults.font_size);
    // Before version 8 the font sizes started one lower.
    if version < 8 {
        font_size = font_size.saturating_add(1);
    }
    Some(PapyrixSettings {
        sleep_screen: value(0, defaults.sleep_screen),
        orientation: value(4, defaults.orientation),
        font_size,
        alignment: value(9, defaults.alignment),
        hyphenation: value(10, defaults.hyphenation),
        anti_aliasing: value(11, defaults.anti_aliasing),
        line_spacing: value(15, defaults.line_spacing),
        auto_sleep: value(8, defaults.auto_sleep),
        light_timer: value(30, defaults.light_timer),
        smooth_light: value(31, defaults.smooth_light),
    })
}

/// `settings.txt` for the PapyriX settings. Paperust has fewer choices: centred and
/// right-aligned text becomes left-aligned, the widest line spacing wide, every sleep screen but
/// the cover the text one.
fn settings_text(papyrix: &PapyrixSettings) -> String {
    let font_size = ["Extra small", "Small", "Medium", "Large"][usize::from(papyrix.font_size.min(3))];
    let alignment = if papyrix.alignment == 0 { "Justified" } else { "Left" };
    let line_spacing = ["Tight", "Normal", "Wide", "Wide"][usize::from(papyrix.line_spacing.min(3))];
    let on_off = |value: u8| if value == 0 { "Off" } else { "On" };
    let orientation =
        ["Portrait", "Landscape CW", "Inverted", "Landscape CCW"][usize::from(papyrix.orientation.min(3))];
    let sleep_screen = if papyrix.sleep_screen == 3 { "Cover" } else { "Text" };
    let auto_sleep = ["5 min", "10 min", "15 min", "30 min", "Never"][usize::from(papyrix.auto_sleep.min(4))];
    let light_timer = ["Off", "30 s", "1 min", "2 min", "5 min"][usize::from(papyrix.light_timer.min(4))];
    format!(
        "font_size={font_size}\nalignment={alignment}\nline_spacing={line_spacing}\nhyphenation={}\n\
         text_smoothing={}\norientation={orientation}\nsleep_screen={sleep_screen}\nauto_sleep={auto_sleep}\n\
         light_timer={light_timer}\nsmooth_light={}\n",
        on_off(papyrix.hyphenation),
        on_off(papyrix.anti_aliasing),
        on_off(papyrix.smooth_light),
    )
}

/// Imports the PapyriX settings when the card has no Paperust data folder yet. True when
/// settings were written.
pub(crate) fn import_settings(sd_root: &Path) -> bool {
    let data_root = sd_root.join(crate::DATA_DIR);
    // A card that cannot say whether the folder is there counts as having it.
    // The folder of earlier Paperust versions still there means its move failed: its settings
    // come over at a later start and must not meet imported ones.
    let old_data = sd_root.join(crate::OLD_DATA_DIR);
    if data_root.try_exists().unwrap_or(true) || old_data.try_exists().unwrap_or(true) {
        return false;
    }
    let Some(Ok(data)) = crate::apps::read_save(&sd_root.join(SETTINGS_FILE), MAX_SETTINGS_BYTES) else {
        return false;
    };
    let Some(papyrix) = parse_settings(&data) else { return false };
    if crate::settings::Settings::parse(&settings_text(&papyrix)).save(&data_root).is_ok() {
        return true;
    }
    // The folder is the mark: a failed write leaves none, so the import runs again at the next
    // start. Only an empty folder is removed.
    let _ = std::fs::remove_dir(&data_root);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/papyrix").join(name);
        std::fs::read(path).unwrap()
    }

    fn card(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-import-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".papyrix")).unwrap();
        root
    }

    #[test]
    fn the_settings_are_imported_once() {
        let root = card("once");
        let current = golden("settings.bin");
        std::fs::write(root.join(SETTINGS_FILE), &current).unwrap();
        assert!(import_settings(&root));
        let data_root = root.join(crate::DATA_DIR);
        let expected = "font_size=Large\nalignment=Left\nline_spacing=Wide\nhyphenation=Off\ntext_smoothing=On\n\
                        orientation=Landscape CCW\nsleep_screen=Cover\nauto_sleep=30 min\nlight_timer=2 min\n\
                        smooth_light=On\n";
        assert_eq!(crate::settings::Settings::load(&data_root), crate::settings::Settings::parse(expected));
        assert_eq!(std::fs::read(root.join(SETTINGS_FILE)).unwrap(), current, "PapyriX's file stays");
        assert_eq!(std::fs::read_dir(root.join(".papyrix")).unwrap().count(), 1, "nothing is written there");

        // The data folder is the mark: settings changed since are kept.
        crate::settings::Settings::default().save(&data_root).unwrap();
        assert!(!import_settings(&root));
        assert_eq!(crate::settings::Settings::load(&data_root), crate::settings::Settings::default());

        // No PapyriX settings, or damaged ones: nothing is written.
        let empty = card("empty");
        assert!(!import_settings(&empty));
        std::fs::write(empty.join(SETTINGS_FILE), &current[..100]).unwrap();
        assert!(!import_settings(&empty));
        assert!(!empty.join(crate::DATA_DIR).exists());

        // A folder of earlier Paperust versions that did not move: no import.
        let old = card("old-data");
        std::fs::write(old.join(SETTINGS_FILE), &current).unwrap();
        std::fs::create_dir_all(old.join(crate::OLD_DATA_DIR)).unwrap();
        assert!(!import_settings(&old));
        assert!(!old.join(crate::DATA_DIR).exists());
        for root in [root, empty, old] {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn settings_files_read_as_papyrix_reads_them() {
        let old = parse_settings(&golden("settings-v7.bin")).unwrap();
        // Version 7: Small then is Medium now; the later fields keep their defaults.
        assert_eq!(old.font_size, 2);
        assert_eq!((old.alignment, old.line_spacing), (2, 0));
        assert_eq!((old.sleep_screen, old.auto_sleep), (0, 1));
        let text = settings_text(&old);
        assert!(text.starts_with("font_size=Medium\nalignment=Left\nline_spacing=Tight\n"), "{text}");

        let current = golden("settings.bin");
        let read = parse_settings(&current).unwrap();
        assert_eq!((read.light_timer, read.smooth_light), (3, 1));
        // Out-of-range values keep the defaults.
        let mut wild = current.clone();
        wild[6..22].fill(0xEE);
        assert_eq!(
            parse_settings(&wild).unwrap(),
            PapyrixSettings { light_timer: 3, smooth_light: 1, ..PapyrixSettings::default() }
        );
        // The front light out of range keeps its defaults.
        let mut dark = current.clone();
        // Header, sixteen fields, theme, book, three, folder, name, index, five, pending book.
        let light = 6 + 16 + 32 + 1024 + 3 + (1024 + 13) + 256 + 2 + 5 + 1024;
        assert_eq!(current[light..light + 2], [3, 1]);
        dark[light..light + 2].fill(0xEE);
        let read = parse_settings(&dark).unwrap();
        assert_eq!((read.light_timer, read.smooth_light), (0, 0));
        // Every cut parses or is refused without panic.
        for cut in 0..current.len() {
            let _ = parse_settings(&current[..cut]);
        }
        // Fewer fields: the rest keep their defaults.
        let mut short = current[..6 + 16].to_vec();
        short[5] = 16;
        assert_eq!(parse_settings(&short).unwrap().light_timer, 0);
        let mut future = current.clone();
        future[4] = 20;
        assert!(parse_settings(&future).is_none());
        let mut many = current;
        many[5] = 35;
        assert!(parse_settings(&many).is_none());
    }
}
