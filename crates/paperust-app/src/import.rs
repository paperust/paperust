//! The one-time import of PapyriX data: its settings (`/.papyrix/settings.bin`) and its saved
//! Wi-Fi networks (`/.papyrix/wifi.bin`).
//!
//! On the first start, when the card has no Paperust data folder yet, the reading and power
//! settings that Paperust has an equivalent for are written to Paperust's `settings.txt`, and
//! the networks are added to its `wifi.txt`. When something was imported, the files read are
//! listed in [`PENDING_FILE`], and the shell asks once whether to erase them: erasing those files
//! is the only write ever made to `/.papyrix`, and the answer removes the list. Nothing else of
//! PapyriX is read.
//!
//! The data folder is the mark: the import never runs again once it is there. So that a power
//! loss cannot leave the mark without the import, the files are written to a folder of their own
//! next to it ([`STAGING_SUFFIX`]), flushed to the card, and that folder is renamed to the data
//! folder last. An import cut short leaves the staging folder, which the next start clears
//! before it imports again.

use std::io;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use paperust_hal::storage::Storage;

/// The PapyriX settings file, relative to the card.
const SETTINGS_FILE: &str = ".papyrix/settings.bin";
/// The PapyriX Wi-Fi networks, relative to the card, and the backup PapyriX falls back to.
const WIFI_FILE: &str = ".papyrix/wifi.bin";
const WIFI_BACKUP: &str = ".papyrix/wifi.bin.bak";
/// The PapyriX files the question can erase; the list in [`PENDING_FILE`] names no others.
const ERASABLE: [&str; 3] = [SETTINGS_FILE, WIFI_FILE, WIFI_BACKUP];

/// The PapyriX files imported and not yet asked about, in the data folder.
const PENDING_FILE: &str = "papyrix-import.txt";
const PENDING_HEADER: &str = "# PapyriX files read at the first start; Paperust asks once whether to erase them.\n";
const PENDING_KEY: &str = "file=";
/// Appended to the data folder's path for the folder the import writes to before it becomes
/// the data folder.
const STAGING_SUFFIX: &str = ".import";
/// Entries a staging folder holds: the three files with their temporary files and backups.
const MAX_STAGING_ENTRIES: usize = 16;

/// Larger lists are not read: three names take well under a hundred bytes.
const MAX_PENDING_BYTES: u64 = 1024;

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
/// right-aligned text becomes left-aligned, the widest line spacing wide, the custom sleep
/// screen the custom image (a picture uploaded anew: the BMP files of PapyriX's `/sleep` folder
/// are not read) and every other sleep screen but the cover the text one.
fn settings_text(papyrix: &PapyrixSettings) -> String {
    let font_size = ["Extra small", "Small", "Medium", "Large"][usize::from(papyrix.font_size.min(3))];
    let alignment = if papyrix.alignment == 0 { "Justified" } else { "Left" };
    let line_spacing = ["Tight", "Normal", "Wide", "Wide"][usize::from(papyrix.line_spacing.min(3))];
    let on_off = |value: u8| if value == 0 { "Off" } else { "On" };
    let orientation =
        ["Portrait", "Landscape CW", "Inverted", "Landscape CCW"][usize::from(papyrix.orientation.min(3))];
    let sleep_screen = match papyrix.sleep_screen {
        2 => "Custom image",
        3 => "Cover",
        _ => "Text",
    };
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

/// Imports the PapyriX settings. True when they were written, false when there are none that
/// read; an error when they could not be written.
fn import_settings(storage: &dyn Storage, sd_root: &Path, data_root: &Path) -> io::Result<bool> {
    let Some(Ok(data)) = crate::apps::read_save(storage, &sd_root.join(SETTINGS_FILE), MAX_SETTINGS_BYTES) else {
        return Ok(false);
    };
    let Some(papyrix) = parse_settings(&data) else { return Ok(false) };
    crate::settings::Settings::parse(&settings_text(&papyrix)).save(storage, data_root)?;
    Ok(true)
}

/// Larger files are not read: eight networks take well under a kilobyte.
const MAX_WIFI_BYTES: u64 = 16 * 1024;
/// The key of the passwords in `wifi.bin`; it hides them from a glance, nothing more.
const WIFI_KEY: [u8; 7] = *b"Papyrix";

/// The networks of a PapyriX `wifi.bin` (version 1: count, then length-prefixed names and
/// XOR-masked passwords), or `None` if it is damaged, as `loadFromFile` decides.
fn parse_wifi(data: &[u8]) -> Option<Vec<crate::wifi::Credential>> {
    use crate::wifi::{Credential, MAX_NETWORKS, MAX_PASSWORD_BYTES, MAX_SSID_BYTES};
    let mut bytes = data.iter().copied();
    if bytes.next()? != 1 {
        return None;
    }
    let count = usize::from(bytes.next()?);
    if count > MAX_NETWORKS {
        return None;
    }
    let mut credentials = Vec::with_capacity(count);
    for _ in 0..count {
        let ssid_len = usize::from(bytes.next()?);
        if ssid_len == 0 || ssid_len > MAX_SSID_BYTES {
            return None;
        }
        let ssid: Vec<u8> = bytes.by_ref().take(ssid_len).collect();
        let password_len = usize::from(bytes.next().filter(|_| ssid.len() == ssid_len)?);
        if password_len > MAX_PASSWORD_BYTES {
            return None;
        }
        let password: Vec<u8> =
            bytes.by_ref().take(password_len).enumerate().map(|(i, byte)| byte ^ WIFI_KEY[i % 7]).collect();
        if password.len() != password_len || !crate::wifi::valid(&ssid, &password) {
            return None;
        }
        // PapyriX keeps a repeated name and finds the first; so does this, by keeping only it.
        if !credentials.iter().any(|known: &Credential| known.ssid == ssid) {
            credentials.push(Credential { ssid, password });
        }
    }
    Some(credentials)
}

/// Imports the PapyriX networks Paperust does not have yet, from `wifi.bin` or, when that does
/// not read, its backup. When networks were added, the files to offer for erasing: the file
/// read, and with `wifi.bin` its backup if there is one, which holds the same kind of passwords
/// and which PapyriX would fall back to. An error when networks to add could not be written.
fn import_wifi(storage: &Arc<dyn Storage>, sd_root: &Path, data_root: &Path) -> io::Result<Vec<&'static str>> {
    let Some((file, credentials)) = [WIFI_FILE, WIFI_BACKUP].into_iter().find_map(|file| {
        let Some(Ok(data)) = crate::apps::read_save(&**storage, &sd_root.join(file), MAX_WIFI_BYTES) else {
            return None;
        };
        Some((file, parse_wifi(&data)?))
    }) else {
        return Ok(Vec::new());
    };
    if !crate::wifi::add_unsaved(Arc::clone(storage), data_root, &credentials) {
        // Every network read is valid: none to add, or a failed write.
        return if credentials.is_empty() { Ok(Vec::new()) } else { Err(io::ErrorKind::Other.into()) };
    }
    let mut files = vec![file];
    if file == WIFI_FILE && storage.is_file(&sd_root.join(WIFI_BACKUP)) {
        files.push(WIFI_BACKUP);
    }
    Ok(files)
}

/// Imports the PapyriX settings and Wi-Fi networks when the card has no Paperust data folder
/// yet, and lists the files read for [`pending`]. True when something was imported.
pub(crate) fn import(storage: &Arc<dyn Storage>, sd_root: &Path) -> bool {
    let data_root = sd_root.join(crate::DATA_DIR);
    // A card that cannot say whether the folder is there counts as having it.
    // The folder of earlier Paperust versions still there means its move failed: its settings
    // come over at a later start and must not meet imported ones.
    let old_data = sd_root.join(crate::OLD_DATA_DIR);
    let present = |path: &Path| storage.try_exists(path).unwrap_or(true);
    // Never clear the staging folder when the data folder is there: a power loss in the rename
    // can leave FatFs with both names on the same clusters, and clearing one would empty the
    // other.
    if present(&data_root) || present(&old_data) {
        return false;
    }
    let mut staging = data_root.clone().into_os_string();
    staging.push(STAGING_SUFFIX);
    let staging = std::path::PathBuf::from(staging);
    // What an import cut short left; a folder that cannot be cleared is tried at the next start.
    if let Err(error) = clear(&**storage, &staging) {
        log::warn!("PapyriX import: cannot clear {}: {error}", staging.display());
        return false;
    }
    let staged = (|| -> io::Result<bool> {
        let mut imported = Vec::new();
        if import_settings(&**storage, sd_root, &staging)? {
            imported.push(SETTINGS_FILE);
        }
        imported.extend(import_wifi(storage, sd_root, &staging)?);
        if imported.is_empty() {
            return Ok(false);
        }
        let mut text = PENDING_HEADER.to_string();
        for file in imported {
            text.push_str(&format!("{PENDING_KEY}{file}\n"));
        }
        storage.write_durable(&staging.join(PENDING_FILE), text.as_bytes())?;
        // The mark, last: the files are on the card already, flushed by their writes.
        storage.rename(&staging, &data_root)?;
        Ok(true)
    })();
    if !matches!(staged, Ok(true)) {
        // Nothing to import, or a write that failed: no data folder, so the import runs again at
        // the next start.
        if let Err(error) = clear(&**storage, &staging) {
            log::warn!("PapyriX import: cannot clear {}: {error}", staging.display());
        }
        return false;
    }
    true
}

/// Removes the files of a staging folder and the folder; nothing there is no error.
fn clear(storage: &dyn Storage, folder: &Path) -> io::Result<()> {
    let mut names = Vec::new();
    let listed = storage.list(folder, &mut |name, _| {
        names.push(name.to_os_string());
        if names.len() < MAX_STAGING_ENTRIES { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    });
    match listed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        listed => listed?,
    }
    for name in names {
        storage.remove_file(&folder.join(name))?;
    }
    storage.remove_dir(folder)
}

/// The PapyriX files imported and not yet asked about. Only the names of [`ERASABLE`] count,
/// whatever else the list holds.
pub(crate) fn pending(storage: &dyn Storage, data_root: &Path) -> Vec<&'static str> {
    let path = data_root.join(PENDING_FILE);
    let Some(Ok(data)) = crate::apps::read_save(storage, &path, MAX_PENDING_BYTES) else { return Vec::new() };
    let text = String::from_utf8_lossy(&data);
    let listed: Vec<&str> = text.lines().filter_map(|line| line.trim().strip_prefix(PENDING_KEY)).collect();
    ERASABLE.into_iter().filter(|file| listed.contains(file)).collect()
}

/// The answer to the question: erases the imported PapyriX files if `erase`, then forgets
/// them, so that the question is not asked again. A list that cannot be removed is emptied
/// instead; if that fails too, it stays, and the shell asks only once per start.
pub(crate) fn answer(storage: &dyn Storage, sd_root: &Path, data_root: &Path, erase: bool) {
    if erase {
        for file in pending(storage, data_root) {
            // A file that cannot be erased stays; the question is not asked again for it.
            let _ = storage.remove_file(&sd_root.join(file));
        }
    }
    let path = data_root.join(PENDING_FILE);
    if storage.remove_durable(&path).is_err() {
        let _ = storage.write_durable(&path, PENDING_HEADER.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use paperust_hal::storage::{StdStorage, Storage};

    fn storage() -> Arc<dyn Storage> {
        Arc::new(StdStorage)
    }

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
        assert!(import(&storage(), &root));
        let data_root = root.join(crate::DATA_DIR);
        let expected = "font_size=Large\nalignment=Left\nline_spacing=Wide\nhyphenation=Off\ntext_smoothing=On\n\
                        orientation=Landscape CCW\nsleep_screen=Cover\nauto_sleep=30 min\nlight_timer=2 min\n\
                        smooth_light=On\n";
        assert_eq!(
            crate::settings::Settings::load(&StdStorage, &data_root),
            crate::settings::Settings::parse(expected)
        );
        assert_eq!(std::fs::read(root.join(SETTINGS_FILE)).unwrap(), current, "PapyriX's file stays");
        assert_eq!(std::fs::read_dir(root.join(".papyrix")).unwrap().count(), 1, "nothing is written there");
        assert_eq!(pending(&StdStorage, &data_root), [SETTINGS_FILE]);

        // The data folder is the mark: settings changed since are kept.
        crate::settings::Settings::default().save(&StdStorage, &data_root).unwrap();
        assert!(!import(&storage(), &root));
        assert_eq!(crate::settings::Settings::load(&StdStorage, &data_root), crate::settings::Settings::default());

        // No PapyriX settings, or damaged ones: nothing is written.
        let empty = card("empty");
        assert!(!import(&storage(), &empty));
        std::fs::write(empty.join(SETTINGS_FILE), &current[..100]).unwrap();
        assert!(!import(&storage(), &empty));
        assert!(!empty.join(crate::DATA_DIR).exists());

        // A folder of earlier Paperust versions that did not move: no import.
        let old = card("old-data");
        std::fs::write(old.join(SETTINGS_FILE), &current).unwrap();
        std::fs::create_dir_all(old.join(crate::OLD_DATA_DIR)).unwrap();
        assert!(!import(&storage(), &old));
        assert!(!old.join(crate::DATA_DIR).exists());
        for root in [root, empty, old] {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    fn wifi_record(ssid: &[u8], password: &[u8]) -> Vec<u8> {
        let mut data = vec![ssid.len() as u8];
        data.extend_from_slice(ssid);
        data.push(password.len() as u8);
        data.extend(password.iter().enumerate().map(|(i, byte)| byte ^ WIFI_KEY[i % 7]));
        data
    }

    /// The damaged files of `WifiCredentialOrderTest.cpp` of PapyriX.
    #[test]
    fn wifi_files_read_as_papyrix_reads_them() {
        use crate::wifi::Credential;
        let valid = [vec![1, 1], wifi_record(b"Keep", b"pass")].concat();
        assert_eq!(parse_wifi(&valid).unwrap(), [Credential { ssid: b"Keep".to_vec(), password: b"pass".to_vec() }]);
        let damaged: Vec<Vec<u8>> = vec![
            vec![],
            vec![1],
            vec![2, 0],
            vec![1, 9],
            vec![1, 1],
            vec![1, 1, 0],
            [vec![1, 1], wifi_record(&[b'S'; 33], b"pass")].concat(),
            b"\x01\x01\x04Ke".to_vec(),
            valid[..7].to_vec(),
            [vec![1, 1], wifi_record(b"Keep", &[b'P'; 65])].concat(),
            valid[..valid.len() - 1].to_vec(),
            [vec![1, 2], wifi_record(b"Other", b"changed")].concat(),
            [vec![1, 1], wifi_record(b"A\0B", b"pass")].concat(),
            [vec![1, 1], wifi_record(b"Keep", b"a\0b")].concat(),
        ];
        for data in damaged {
            assert!(parse_wifi(&data).is_none(), "{data:?}");
        }
        let repeated = [vec![1, 2], wifi_record(b"Home", b"a"), wifi_record(b"Home", b"b")].concat();
        let parsed = parse_wifi(&repeated).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].password, b"a", "the first of a repeated name, as PapyriX finds it");
        let boundary = [vec![1, 2], wifi_record(&[b'S'; 32], &[b'P'; 64]), wifi_record(b"Open", b"")].concat();
        let parsed = parse_wifi(&boundary).unwrap();
        assert_eq!(parsed[0].password, [b'P'; 64]);
        assert!(parsed[1].password.is_empty());
        // Every cut parses or is refused without panic.
        for cut in 0..boundary.len() {
            let _ = parse_wifi(&boundary[..cut]);
        }
    }

    #[test]
    fn the_networks_are_imported_once_and_the_files_read_are_listed() {
        let root = card("wifi");
        let data_root = root.join(crate::DATA_DIR);
        let wifi = [vec![1, 2], wifi_record(b"Home", b"secret"), wifi_record(b"Cafe", b"")].concat();
        std::fs::write(root.join(WIFI_FILE), &wifi).unwrap();
        std::fs::write(root.join(SETTINGS_FILE), golden("settings.bin")).unwrap();
        assert!(import(&storage(), &root));
        let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &data_root);
        assert!(store.load());
        assert_eq!(store.credentials().len(), 2);
        assert_eq!(store.find(b"Home").unwrap().password, b"secret");
        assert_eq!(std::fs::read(root.join(WIFI_FILE)).unwrap(), wifi, "PapyriX's file stays");
        assert_eq!(pending(&StdStorage, &data_root), [SETTINGS_FILE, WIFI_FILE]);
        assert!(!import(&storage(), &root), "once");

        // "No": the list goes, the files stay.
        answer(&StdStorage, &root, &data_root, false);
        assert!(pending(&StdStorage, &data_root).is_empty());
        assert!(root.join(WIFI_FILE).is_file() && root.join(SETTINGS_FILE).is_file());

        // Only the networks, from the backup when wifi.bin does not read; "Yes" erases the
        // backup that was read, and nothing else.
        let backup = card("wifi-backup");
        let backup_data = backup.join(crate::DATA_DIR);
        std::fs::write(backup.join(WIFI_FILE), [1, 1, 0]).unwrap();
        std::fs::write(backup.join(WIFI_BACKUP), &wifi).unwrap();
        std::fs::write(backup.join(".papyrix/other.bin"), b"kept").unwrap();
        assert!(import(&storage(), &backup));
        assert_eq!(pending(&StdStorage, &backup_data), [WIFI_BACKUP]);
        answer(&StdStorage, &backup, &backup_data, true);
        assert!(!backup.join(WIFI_BACKUP).exists());
        assert!(backup.join(WIFI_FILE).is_file() && backup.join(".papyrix/other.bin").is_file());
        assert!(pending(&StdStorage, &backup_data).is_empty());

        // A list edited on a computer erases nothing outside the PapyriX files.
        std::fs::write(backup.join("book.txt"), b"kept").unwrap();
        let list = format!("{PENDING_HEADER}{PENDING_KEY}book.txt\n{PENDING_KEY}.papyrix/other.bin\n");
        StdStorage.write_durable(&backup_data.join(PENDING_FILE), list.as_bytes()).unwrap();
        assert!(pending(&StdStorage, &backup_data).is_empty());
        answer(&StdStorage, &backup, &backup_data, true);
        assert!(backup.join("book.txt").is_file() && backup.join(".papyrix/other.bin").is_file());

        // With wifi.bin, its backup is listed too, and "Yes" erases both.
        let both = card("wifi-both");
        let both_data = both.join(crate::DATA_DIR);
        std::fs::write(both.join(WIFI_FILE), &wifi).unwrap();
        std::fs::write(both.join(WIFI_BACKUP), &wifi).unwrap();
        assert!(import(&storage(), &both));
        assert_eq!(pending(&StdStorage, &both_data), [WIFI_FILE, WIFI_BACKUP]);
        answer(&StdStorage, &both, &both_data, true);
        assert_eq!(std::fs::read_dir(both.join(".papyrix")).unwrap().count(), 0);

        // A list that can be neither removed nor emptied (here a folder is in the way of its
        // backup) stays: the shell asks only once per start.
        let stuck = card("wifi-stuck");
        let stuck_data = stuck.join(crate::DATA_DIR);
        std::fs::write(stuck.join(WIFI_FILE), &wifi).unwrap();
        assert!(import(&storage(), &stuck));
        let in_the_way = paperust_hal::storage::backup_path(&stuck_data.join(PENDING_FILE));
        std::fs::create_dir_all(in_the_way.join("x")).unwrap();
        answer(&StdStorage, &stuck, &stuck_data, false);
        assert_eq!(pending(&StdStorage, &stuck_data), [WIFI_FILE]);
        std::fs::remove_dir_all(&in_the_way).unwrap();
        answer(&StdStorage, &stuck, &stuck_data, false);
        assert!(pending(&StdStorage, &stuck_data).is_empty());

        // An empty wifi.bin imports nothing and makes no folder.
        let empty = card("wifi-empty");
        std::fs::write(empty.join(WIFI_FILE), [1, 0]).unwrap();
        assert!(!import(&storage(), &empty));
        assert!(!empty.join(crate::DATA_DIR).exists());
        for root in [root, backup, both, stuck, empty] {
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
        assert!(text.contains("\nsleep_screen=Text\n"), "{text}");
        let custom = settings_text(&PapyrixSettings { sleep_screen: 2, ..PapyrixSettings::default() });
        let custom = crate::settings::Settings::parse(&custom);
        assert_eq!(custom.sleep_screen(), crate::settings::SleepScreen::CustomImage);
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

    /// The import writes the settings the release before the typed settings wrote for the
    /// same PapyriX files (`testdata/settings/unversioned/papyrix-*.txt`), with the version line.
    #[test]
    fn the_import_writes_what_the_release_before_wrote() {
        for name in ["settings.bin", "settings-v7.bin"] {
            let root = card(&format!("before-{name}"));
            std::fs::write(root.join(SETTINGS_FILE), golden(name)).unwrap();
            assert!(import(&storage(), &root));
            let written = std::fs::read_to_string(root.join(crate::DATA_DIR).join("settings.txt")).unwrap();
            let before = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("testdata/settings/unversioned")
                .join(format!("papyrix-{}.txt", name.trim_end_matches(".bin")));
            let before = std::fs::read_to_string(before).unwrap();
            assert_eq!(written, crate::settings::tests::as_written_now(&before), "{name}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }
}
