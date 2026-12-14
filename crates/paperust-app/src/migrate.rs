//! Moves the data of the C++ firmware (`/.papyrix`) into Paperust's folder (`/.config/paperust`),
//! for `paperust-migrate`. The C++ files are only read; a Paperust file that already exists is
//! kept, so running it twice changes nothing.
//!
//! Formats read, as the C++ stores write them: `settings.bin` (`readSettingsFile`, versions 3 to
//! 19), `recent.bin` (`RecentBooksStore`),
//! `reading-stats.bin` (`ReadingStatsStore`), `apps/2048.bin` (`Game2048Store`) and `wifi.bin`.

use std::path::{Path, PathBuf};

use paperust_formats::BookSource;

use crate::apps::game2048;
use crate::library::{RecentBook, RecentBooks, breaks_line, on_card};
use crate::stats::{self, Record};

/// The folder of the C++ firmware on the card.
pub const CPP_DIR: &str = ".papyrix";

/// Largest C++ file read: the largest `reading-stats.bin` (64 records of 1023-byte paths,
/// 66 242 bytes); `recent.bin` may have 64 KiB, the others are smaller.
const MAX_CPP_FILE: u64 = 2 + 64 * (2 + 1023 + 4 + 4 + 1 + 1);

/// The most recent books C++ keeps (`RecentBooksStore::MAX_STORED`).
const MAX_CPP_RECENT: usize = 10;

/// What became of one kind of data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing of this kind on the card.
    Absent,
    /// Moved (or, in a dry run, would be): how many entries.
    Moved(usize),
    /// Paperust already has this file; it is kept.
    Kept,
    /// The C++ file cannot be read or is damaged.
    Unreadable,
    /// Writing the Paperust file failed.
    WriteFailed,
}

/// One line of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The C++ file, relative to the card.
    pub source: String,
    /// The Paperust file, relative to the card.
    pub target: String,
    pub outcome: Outcome,
}

fn read(path: &Path) -> Option<Result<Vec<u8>, ()>> {
    crate::apps::read_save(path, MAX_CPP_FILE)
}

/// A path of the C++ firmware (`/books/a.epub`) as a book on the card.
fn book(sd_root: &Path, path: &[u8]) -> Option<BookSource> {
    let text = std::str::from_utf8(path).ok()?;
    let relative = text.strip_prefix('/').unwrap_or(text);
    // A line of a Paperust list could not hold it.
    if breaks_line(relative) {
        return None;
    }
    on_card(sd_root, relative).map(BookSource::file)
}

fn take<'a>(data: &'a [u8], at: &mut usize, size: usize) -> Option<&'a [u8]> {
    let bytes = data.get(*at..at.checked_add(size)?)?;
    *at += size;
    Some(bytes)
}

fn u32_at(data: &[u8], at: &mut usize) -> Option<u32> {
    take(data, at, 4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// A book of `recent.bin`: path, title and author, as bytes.
pub type CppRecent = (Vec<u8>, Vec<u8>, Vec<u8>);

/// `RecentBooksStore::deserializeList`: version 1, a count, then path, title and author, each
/// as a little-endian length and bytes.
pub fn parse_recent(data: &[u8]) -> Option<Vec<CppRecent>> {
    let (&1, &count) = (data.first()?, data.get(1)?) else { return None };
    let mut at = 2;
    let mut books = Vec::new();
    for _ in 0..count {
        let mut string = || {
            let size = u32_at(data, &mut at)? as usize;
            take(data, &mut at, size).map(<[u8]>::to_vec)
        };
        books.push((string()?, string()?, string()?));
    }
    Some(books)
}

/// A record of `reading-stats.bin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CppStats {
    pub path: Vec<u8>,
    pub seconds: u32,
    pub sessions: u32,
    pub progress: Option<u8>,
}

/// `readRecords` of `ReadingStatsStore`: version 1, up to 64 records of a path (1 to 1023
/// bytes), seconds, sessions, a flag and a percent; nothing may follow.
pub fn parse_stats(data: &[u8]) -> Option<Vec<CppStats>> {
    let (&1, &count) = (data.first()?, data.get(1)?) else { return None };
    if count > 64 {
        return None;
    }
    let mut at = 2;
    let mut records = Vec::new();
    for _ in 0..count {
        let length = take(data, &mut at, 2).map(|bytes| usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))?;
        if length == 0 || length > 1023 {
            return None;
        }
        let path = take(data, &mut at, length)?.to_vec();
        let seconds = u32_at(data, &mut at)?;
        let sessions = u32_at(data, &mut at)?;
        let fields = take(data, &mut at, 2)?;
        if fields[0] & !1 != 0 || (fields[0] & 1 != 0 && fields[1] > 100) {
            return None;
        }
        let progress = (fields[0] & 1 != 0).then_some(fields[1]);
        records.push(CppStats { path, seconds, sessions, progress });
    }
    (at == data.len()).then_some(records)
}

/// `readRecord` of `Game2048Store`: 26 bytes, `PX48`, version 1, the cells, the score and
/// whether the win was acknowledged.
pub fn parse_2048(data: &[u8]) -> Option<game2048::Game> {
    if data.len() != 26 || &data[..4] != b"PX48" || data[4] != 1 || data[25] > 1 {
        return None;
    }
    let mut cells = [0u8; 16];
    cells.copy_from_slice(&data[5..21]);
    let score = u32::from_le_bytes([data[21], data[22], data[23], data[24]]);
    let game = game2048::Game { cells, score, won_acknowledged: data[25] == 1 };
    let occupied = cells.iter().filter(|cell| **cell != 0).count();
    (occupied >= 2 && game.valid()).then_some(game)
}

/// What of `settings.bin` Paperust has a use for; the values are the C++ enums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CppSettings {
    pub sleep_screen: u8,
    pub text_layout: u8,
    pub orientation: u8,
    pub font_size: u8,
    pub alignment: u8,
    pub hyphenation: u8,
    pub anti_aliasing: u8,
    pub startup: u8,
    pub line_spacing: u8,
    /// `autoSleepMinutes`: 5, 10, 15, 30 minutes, never.
    pub auto_sleep: u8,
    /// `frontLightTimeout`: off, 30 s, 1, 2, 5 minutes.
    pub light_timer: u8,
    /// `smoothFrontLight`.
    pub smooth_light: u8,
    /// The book last read, `/books/a.epub`; empty without one.
    pub last_book: Vec<u8>,
    /// The book the firmware was restarting into (`pendingTransition` 2): it opens at start
    /// whatever `startupBehavior` says (`BootMode.cpp`).
    pub pending_book: Vec<u8>,
}

impl Default for CppSettings {
    /// The defaults of `Settings` in `PapyrixSettings.h`.
    fn default() -> Self {
        Self {
            sleep_screen: 0,
            text_layout: 1,
            orientation: 0,
            font_size: 2,
            alignment: 0,
            hyphenation: 1,
            anti_aliasing: 0,
            startup: 0,
            line_spacing: 1,
            auto_sleep: 1,
            light_timer: 0,
            smooth_light: 0,
            last_book: Vec::new(),
            pending_book: Vec::new(),
        }
    }
}

/// `readSettingsFile`: a magic, a version (3 to 19) and how many fields follow (up to 34); a
/// field out of its range keeps the default, as `readPodValidated` does. The paths grew with
/// the versions. Only the fields up to the front light are read: the rest are of no use here.
pub fn parse_settings(data: &[u8]) -> Option<CppSettings> {
    const FILE_PATH: usize = 1024;
    let mut at = 0;
    let magic = u32_at(data, &mut at)?;
    let header = take(data, &mut at, 2)?;
    let (version, count) = (header[0], header[1]);
    if magic != 0x5358_5050 || !(3..=19).contains(&version) || count > 34 {
        return None;
    }
    let path_size = match version {
        ..=10 => 256,
        11 | 12 => 512,
        _ => FILE_PATH,
    };
    // Size of each field and the limit of its value; 0 for text.
    let fields: [(usize, u8); 17] = [
        (1, 5),  // sleepScreen
        (1, 3),  // textLayout
        (1, 4),  // shortPwrBtn
        (1, 4),  // statusBar
        (1, 4),  // orientation
        (1, 4),  // fontSize
        (1, 6),  // pagesPerRefresh
        (1, 2),  // sideButtonLayout
        (1, 5),  // autoSleepMinutes
        (1, 4),  // paragraphAlignment
        (1, 2),  // hyphenation
        (1, 2),  // textAntiAliasing
        (1, 2),  // showImages
        (1, 2),  // startupBehavior
        (1, 2),  // _reserved
        (1, 4),  // lineSpacing
        (32, 0), // themeName
    ];
    let mut values = [None; 16];
    let mut read = 0;
    for (index, (size, limit)) in fields.into_iter().enumerate() {
        if read == count {
            break;
        }
        read += 1;
        let bytes = take(data, &mut at, size)?;
        if limit > 0 && bytes[0] < limit {
            values[index] = Some(bytes[0]);
        }
    }
    let mut settings = CppSettings::default();
    // A C string of `size` bytes whose last byte is always cleared.
    let text = |bytes: &[u8]| {
        let bytes = &bytes[..bytes.len().min(FILE_PATH - 1)];
        bytes[..bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len())].to_vec()
    };
    // The fields after the theme, as far as the front light: (size, what).
    let (dir_size, name_size) = match version {
        ..=10 => (256, 128),
        11 | 12 => (512, 256),
        _ => (FILE_PATH + 6 + 7, 256),
    };
    let mut transition = 0;
    let rest = [path_size, 1, 1, 1, dir_size, name_size, 2, 1, 1, 1, 1, 1, FILE_PATH, 1, 1];
    for (index, size) in rest.into_iter().enumerate() {
        if read == count {
            break;
        }
        read += 1;
        let bytes = take(data, &mut at, size)?;
        match index {
            0 => settings.last_book = text(bytes),
            // `pendingTransition`, read when below 3.
            1 if bytes[0] < 3 => transition = bytes[0],
            12 => settings.pending_book = text(bytes),
            // `frontLightTimeout` and `smoothFrontLight`, read when in range.
            13 if bytes[0] < 5 => settings.light_timer = bytes[0],
            14 if bytes[0] < 2 => settings.smooth_light = bytes[0],
            _ => {}
        }
    }
    if transition != 2 {
        settings.pending_book.clear();
    } else if version < 16 {
        // Before version 16 the last book stood for the pending one.
        settings.pending_book = std::mem::take(&mut settings.last_book);
    }
    let set = |value: Option<u8>, field: &mut u8| {
        if let Some(value) = value {
            *field = value;
        }
    };
    set(values[0], &mut settings.sleep_screen);
    set(values[1], &mut settings.text_layout);
    set(values[4], &mut settings.orientation);
    set(values[8], &mut settings.auto_sleep);
    set(values[5], &mut settings.font_size);
    set(values[9], &mut settings.alignment);
    set(values[10], &mut settings.hyphenation);
    set(values[11], &mut settings.anti_aliasing);
    set(values[13], &mut settings.startup);
    set(values[15], &mut settings.line_spacing);
    // Before version 8 the font sizes started one lower.
    if version < 8 {
        settings.font_size = settings.font_size.saturating_add(1);
    }
    Some(settings)
}

/// `settings.txt` for the C++ settings. Paperust has fewer choices: centred and right-aligned
/// text becomes left-aligned, the widest line spacing wide, every sleep screen but the cover
/// the text one; the margins, the language and the books folder keep Paperust's defaults.
pub fn settings_text(cpp: &CppSettings) -> String {
    let font_size = ["Extra small", "Small", "Medium", "Large"][usize::from(cpp.font_size.min(3))];
    let alignment = if cpp.alignment == 0 { "Justified" } else { "Left" };
    let line_spacing = ["Tight", "Normal", "Wide", "Wide"][usize::from(cpp.line_spacing.min(3))];
    // `getIndentLevel`: compact 0, standard 2, large 3.
    let indent = ["None", "Normal", "Large"][usize::from(cpp.text_layout.min(2))];
    let hyphenation = if cpp.hyphenation == 0 { "Off" } else { "On" };
    let smoothing = if cpp.anti_aliasing == 0 { "Off" } else { "On" };
    let orientation = ["Portrait", "Landscape CW", "Inverted", "Landscape CCW"][usize::from(cpp.orientation.min(3))];
    let sleep_screen = if cpp.sleep_screen == 3 { "Cover" } else { "Text" };
    let auto_sleep = ["5 min", "10 min", "15 min", "30 min", "Never"][usize::from(cpp.auto_sleep.min(4))];
    let light_timer = ["Off", "30 s", "1 min", "2 min", "5 min"][usize::from(cpp.light_timer.min(4))];
    let smooth_light = if cpp.smooth_light == 0 { "Off" } else { "On" };
    format!(
        "font_size={font_size}\nalignment={alignment}\nline_spacing={line_spacing}\nindent={indent}\n\
         hyphenation={hyphenation}\ntext_smoothing={smoothing}\norientation={orientation}\n\
         sleep_screen={sleep_screen}\nauto_sleep={auto_sleep}\nlight_timer={light_timer}\n\
         smooth_light={smooth_light}\n"
    )
}

fn relative(sd_root: &Path, path: &Path) -> String {
    path.strip_prefix(sd_root).unwrap_or(path).to_string_lossy().into_owned()
}

/// A conversion: how many entries, and the write.
type Converted<'a> = Option<(usize, Box<dyn FnOnce() -> bool + 'a>)>;

/// Runs one kind: reads the C++ file, or its backup `backup` when the file is missing or
/// damaged (as the C++ stores load), converts, and writes unless dry or Paperust already has
/// the file or its backup `kept`.
fn step<'a>(
    sd_root: &Path,
    source: PathBuf,
    backup: Option<PathBuf>,
    target: PathBuf,
    kept: Option<PathBuf>,
    dry_run: bool,
    convert: impl Fn(&[u8]) -> Converted<'a>,
) -> Step {
    let report = |outcome| Step { source: relative(sd_root, &source), target: relative(sd_root, &target), outcome };
    // A card that cannot say whether a file is there counts as having it.
    if std::iter::once(&target).chain(&kept).any(|path| path.try_exists().unwrap_or(true)) {
        let present = source.exists() || backup.as_ref().is_some_and(|backup| backup.exists());
        return report(if present { Outcome::Kept } else { Outcome::Absent });
    }
    let attempt = |path: &Path| match read(path) {
        None => Err(Outcome::Absent),
        Some(Err(())) => Err(Outcome::Unreadable),
        Some(Ok(data)) => convert(&data).ok_or(Outcome::Unreadable),
    };
    let converted = match attempt(&source) {
        Ok(converted) => Ok(converted),
        Err(first) => match backup.as_deref().map_or(Err(Outcome::Absent), attempt) {
            Ok(converted) => Ok(converted),
            Err(Outcome::Absent) => Err(first),
            Err(_) if first == Outcome::Absent => Err(Outcome::Unreadable),
            Err(_) => Err(first),
        },
    };
    report(match converted {
        Err(outcome) => outcome,
        Ok((count, _)) if dry_run => Outcome::Moved(count),
        Ok((count, write)) => {
            if write() {
                Outcome::Moved(count)
            } else {
                Outcome::WriteFailed
            }
        }
    })
}

/// `name` with `suffix` added: `2048.bin` → `2048.bin.bak`.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Longest `apps/clock.txt` read; `loadSettings` of the C++ clock reads 320 bytes.
const MAX_CLOCK_SETTINGS: u64 = 4096;

/// The lines of `settings.txt` for the clock settings of the C++ clock app (`decodeSettings`):
/// the time zone clamped to -12..14, the 24-hour clock, the date format and the power mode;
/// anything else is skipped.
pub fn clock_settings_text(text: &[u8]) -> String {
    let mut out = String::new();
    for line in text.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(separator) = line.iter().position(|byte| *byte == b'=') else { continue };
        let (key, value) = (&line[..separator], &line[separator + 1..]);
        // `std::from_chars` into an `int`: the whole value, an optional minus, no plus.
        let Some(number) = std::str::from_utf8(value)
            .ok()
            .filter(|value| !value.starts_with('+'))
            .and_then(|value| value.parse::<i32>().ok())
        else {
            continue;
        };
        match (key, number) {
            (b"utcOffset", hours) => out.push_str(&format!("utc_offset={}\n", hours.clamp(-12, 14))),
            (b"use24h", 0) => out.push_str("clock=12h\n"),
            (b"use24h", 1) => out.push_str("clock=24h\n"),
            (b"powerMode", 0) => out.push_str("clock_on_battery=Normal\n"),
            (b"powerMode", 1) => out.push_str("clock_on_battery=Power saving\n"),
            (b"dateFmt", 0..=3) => {
                let format = ["YYYY/MM/DD", "DD/MM/YYYY", "MM/DD/YYYY", "DD.MM.YYYY"][number as usize];
                out.push_str(&format!("date_format={format}\n"));
            }
            _ => {}
        }
    }
    out
}

/// `apps/clock.txt` of the C++ clock, or its backup, as `settings.txt` lines; empty without one.
fn read_clock_settings(cpp: &Path) -> String {
    use std::io::Read as _;
    let path = cpp.join("apps/clock.txt");
    for path in [path.clone(), with_suffix(&path, ".bak")] {
        let mut text = Vec::new();
        if let Ok(file) = std::fs::File::open(&path)
            && file.take(MAX_CLOCK_SETTINGS).read_to_end(&mut text).is_ok()
        {
            return clock_settings_text(&text);
        }
    }
    String::new()
}

/// Moves everything it knows; `dry_run` only tells what would be moved.
pub fn migrate(sd_root: &Path, dry_run: bool) -> Vec<Step> {
    let cpp = sd_root.join(CPP_DIR);
    let data_root = sd_root.join(crate::DATA_DIR);
    let mut steps = Vec::new();

    // `Settings::load` reads no backup either.
    let source = cpp.join("settings.bin");
    let target = data_root.join("settings.txt");
    steps.push(step(sd_root, source.clone(), None, target, None, dry_run, |data| {
        let text = settings_text(&parse_settings(data)?) + &read_clock_settings(&cpp);
        let root = data_root.clone();
        Some((1, Box::new(move || crate::settings::Settings::parse(&text).save(&root).is_ok())))
    }));
    // The book read last opens at start, as `StartupLastDocument` does in C++.
    let target = data_root.join("last-book.txt");
    steps.push(step(sd_root, source, None, target, None, dry_run, |data| {
        let settings = parse_settings(data)?;
        let pending = book(sd_root, &settings.pending_book).filter(|book| book.path.is_file());
        let last = || book(sd_root, &settings.last_book).filter(|book| settings.startup == 0 && book.path.is_file());
        let book = pending.or_else(last);
        let Some(book) = book else { return Some((0, Box::new(|| true))) };
        let last = crate::library::LastBook::new(&data_root, sd_root);
        Some((1, Box::new(move || last.save(&book).is_ok())))
    }));

    let source = cpp.join("recent.bin");
    let target = data_root.join("recent.txt");
    // `RecentBooksStore` keeps no backup, nor does Paperust's list.
    steps.push(step(sd_root, source, None, target, None, dry_run, |data| {
        let mut books: Vec<RecentBook> = Vec::new();
        // C++ shows the first ten; a book listed twice counts once.
        for (path, title, _author) in parse_recent(data)?.into_iter().take(MAX_CPP_RECENT) {
            let Some(source) = book(sd_root, &path) else { continue };
            if books.iter().all(|known| known.source != source) {
                // C++ keeps no page here; the book opens where its progress says.
                let title = String::from_utf8_lossy(&title).into_owned();
                books.push(RecentBook { source, title, page: 1, total: 0 });
            }
        }
        let store = RecentBooks::new(&data_root, sd_root);
        Some((books.len(), Box::new(move || store.save(&books).is_ok())))
    }));

    let source = cpp.join("reading-stats.bin");
    let target = data_root.join("reading-stats.txt");
    steps.push(step(sd_root, source, None, target, None, dry_run, |data| {
        let mut records: Vec<(BookSource, Record)> = Vec::new();
        for record in parse_stats(data)? {
            let Some(source) = book(sd_root, &record.path) else { continue };
            if records.iter().all(|(known, _)| *known != source) {
                let converted =
                    Record { seconds: record.seconds, sessions: record.sessions, progress: record.progress, pages: 0 };
                records.push((source, converted));
            }
        }
        let store = stats::Store::new(&data_root, sd_root);
        let root = data_root.clone();
        Some((
            records.len(),
            Box::new(move || {
                // A book opens where its progress says; the C++ place itself is not moved.
                // Every place is tried, and the statistics come last: their file marks the
                // step done, so a rerun retries what failed.
                let mut placed = true;
                for (source, record) in &records {
                    let percent = record.progress.filter(|percent| *percent > 0);
                    if let Some(percent) = percent.filter(|_| source.path.is_file()) {
                        placed &= crate::library::write_start_percent(&root, source, percent).is_ok();
                    }
                }
                placed && store.save(&records).is_ok()
            }),
        ))
    }));

    let source = cpp.join("apps").join("2048.bin");
    let target = game2048::save_path(&data_root);
    let (backup, kept) = (Some(with_suffix(&source, ".bak")), Some(target.with_extension("bak")));
    steps.push(step(sd_root, source, backup, target, kept, dry_run, |data| {
        let game = parse_2048(data)?;
        // A finished game is not kept, as the C++ store clears it on loading.
        if game.is_stuck() {
            return Some((0, Box::new(|| true)));
        }
        let root = data_root.clone();
        Some((1, Box::new(move || game2048::save(&root, &game))))
    }));

    // The reader also does this when it starts (`wifi::migrate_cpp`).
    let source = sd_root.join(crate::wifi::CPP_FILE);
    let target = data_root.join(crate::wifi::FILE);
    let (backup, kept) = (Some(with_suffix(&source, ".bak")), Some(with_suffix(&target, ".bak")));
    steps.push(step(sd_root, source, backup, target, kept, dry_run, |data| {
        let count = crate::wifi::parse_cpp(data)?.len();
        let root = data_root.clone();
        Some((count, Box::new(move || count == 0 || crate::wifi::migrate_cpp(sd_root, &root))))
    }));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy of the card the C++ oracle wrote (`just oracle migrate`).
    fn card(name: &str) -> PathBuf {
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/golden/migrate/card");
        let root = std::env::temp_dir().join(format!("paperust-migrate-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        copy(&golden, &root);
        root
    }

    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    fn outcomes(steps: &[Step]) -> Vec<(&str, Outcome)> {
        steps.iter().map(|step| (step.source.as_str(), step.outcome.clone())).collect()
    }

    #[test]
    fn clock_settings_read_as_decode_settings() {
        let text = clock_settings_text(b"utcOffset=-20\r\nuse24h=1\ndateFmt=2\nface=9\npowerMode=1\n");
        assert_eq!(text, "utc_offset=-12\nclock=24h\ndate_format=MM/DD/YYYY\nclock_on_battery=Power saving\n");
        assert_eq!(clock_settings_text(b"powerMode=0\npowerMode=2"), "clock_on_battery=Normal\n");
        let skipped = b"utcOffset=+3\nutcOffset= 3\nutcOffset=3000000000\nuse24h=2\ndateFmt=4\nnonsense\n=\n\xff=1";
        assert_eq!(clock_settings_text(skipped), "");
        assert_eq!(clock_settings_text(b"utcOffset=99"), "utc_offset=14\n");
    }
    #[test]
    fn the_files_of_the_cpp_firmware_move_over() {
        let root = card("full");
        let data_root = root.join(crate::DATA_DIR);
        let before = std::fs::read(root.join(".papyrix/recent.bin")).unwrap();

        // A dry run writes nothing.
        let dry = migrate(&root, true);
        assert_eq!(
            outcomes(&dry),
            [
                (".papyrix/settings.bin", Outcome::Moved(1)),
                // The last book is not on this card.
                (".papyrix/settings.bin", Outcome::Moved(0)),
                (".papyrix/recent.bin", Outcome::Moved(3)),
                (".papyrix/reading-stats.bin", Outcome::Moved(2)),
                (".papyrix/apps/2048.bin", Outcome::Moved(1)),
                (".papyrix/wifi.bin", Outcome::Absent),
            ]
        );
        assert!(!data_root.exists());

        let steps = migrate(&root, false);
        assert_eq!(outcomes(&steps), outcomes(&dry));
        assert_eq!(std::fs::read(root.join(".papyrix/recent.bin")).unwrap(), before, "the C++ files stay");

        // No place is kept for a book that is not on the card.
        let alice = BookSource::file(root.join("books/Alice.epub"));
        assert!(!crate::library::book_dir(&data_root, &alice).exists());

        let settings = crate::settings::Settings::load(&data_root);
        let expected = "font_size=Large\nalignment=Left\nline_spacing=Wide\nindent=Large\nhyphenation=Off\n\
                        margins=Normal\ntext_smoothing=On\norientation=Landscape CCW\nlanguage=English\n\
                        sleep_screen=Cover\nclock=12h\ndate_format=DD.MM.YYYY\nauto_sleep=30 min\n\
                        clock_on_battery=Power saving\nbooks_folder=/books\nutc_offset=3\nlight_brightness=0\nlight_warmth=50\n\
                        light_timer=2 min\nsmooth_light=On\n";
        assert_eq!(settings, crate::settings::Settings::parse(expected));
        assert_eq!(std::fs::read_to_string(data_root.join("settings.txt")).unwrap(), expected);

        let recent = RecentBooks::new(&data_root, &root).load();
        let titles: Vec<&str> = recent.iter().map(|book| book.title.as_str()).collect();
        assert_eq!(titles, ["Alice's Adventures in Wonderland", "notes", "Псионик 2"]);
        assert_eq!(recent[0].source, BookSource::file(root.join("books/Alice.epub")));
        assert_eq!(recent[2].source, BookSource::file(root.join("books/Псионик 2.fb2")));

        let stats = stats::Store::new(&data_root, &root).load();
        assert_eq!(stats.len(), 2);
        // Newest first, as C++ keeps them.
        assert_eq!(stats[0].0, BookSource::file(root.join("notes.md")));
        assert_eq!(stats[0].1, Record { seconds: 15, sessions: 1, progress: None, pages: 0 });
        assert_eq!(stats[1].1, Record { seconds: 3785, sessions: 2, progress: Some(47), pages: 0 });

        let game2048::Load::Loaded(game) = game2048::load(&data_root) else { panic!("no game") };
        assert_eq!(game.cells, [1, 2, 0, 3, 0, 0, 11, 0, 0, 0, 0, 0, 4, 0, 0, 1]);
        assert_eq!((game.score, game.won_acknowledged), (2148, true));

        // Again: everything is there already and stays.
        let again = migrate(&root, false);
        assert!(
            again.iter().all(|step| matches!(step.outcome, Outcome::Kept | Outcome::Absent | Outcome::Moved(0))),
            "{again:?}"
        );
    }

    #[test]
    fn the_book_read_last_opens_at_start() {
        let root = card("last");
        std::fs::create_dir_all(root.join("books")).unwrap();
        std::fs::write(root.join("books/Alice.epub"), "").unwrap();
        assert_eq!(migrate(&root, false)[1].outcome, Outcome::Moved(1));
        let last = crate::library::LastBook::new(&root.join(crate::DATA_DIR), &root);
        assert_eq!(last.load(), Some(BookSource::file(root.join("books/Alice.epub"))));
        // Only the progress of the C++ book is known: it opens at that percent.
        let alice = BookSource::file(root.join("books/Alice.epub"));
        let position = crate::library::book_dir(&root.join(crate::DATA_DIR), &alice).join("position.txt");
        assert_eq!(std::fs::read_to_string(position).unwrap(), "percent=47\n");
    }

    #[test]
    fn old_settings_files_read_as_cpp_reads_them() {
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/golden/migrate");
        let old = std::fs::read(golden.join("old-settings/.papyrix/settings.bin")).unwrap();
        let settings = parse_settings(&old).unwrap();
        // Version 7: Small then is Medium now; the later fields keep their defaults.
        assert_eq!(settings.font_size, 2);
        assert_eq!((settings.alignment, settings.line_spacing, settings.text_layout), (2, 0, 0));
        assert!(settings.last_book.is_empty());
        assert_eq!((settings.sleep_screen, settings.auto_sleep), (0, 1));
        let text = settings_text(&settings);
        assert!(text.contains("font_size=Medium\nalignment=Left\nline_spacing=Tight\nindent=None\n"), "{text}");

        let current = std::fs::read(golden.join("card/.papyrix/settings.bin")).unwrap();
        assert_eq!(parse_settings(&current).unwrap().last_book, b"/books/Alice.epub");
        // Out-of-range values keep the defaults; cuts and other versions are refused or read.
        let mut wild = current.clone();
        wild[6..22].fill(0xEE);
        let read = parse_settings(&current).unwrap();
        assert_eq!((read.light_timer, read.smooth_light), (3, 1));
        assert_eq!(
            parse_settings(&wild).unwrap(),
            CppSettings {
                last_book: b"/books/Alice.epub".to_vec(),
                light_timer: 3,
                smooth_light: 1,
                ..CppSettings::default()
            }
        );
        // The front light out of range keeps its defaults.
        let mut dark = current.clone();
        // Header, sixteen fields, theme, book, three, folder, name, index, five, pending book.
        let light = 6 + 16 + 32 + 1024 + 3 + (1024 + 13) + 256 + 2 + 5 + 1024;
        assert_eq!(current[light..light + 2], [3, 1]);
        dark[light..light + 2].fill(0xEE);
        let read = parse_settings(&dark).unwrap();
        assert_eq!((read.light_timer, read.smooth_light), (0, 0));
        for cut in 0..current.len() {
            let _ = parse_settings(&current[..cut]);
        }
        let mut future = current.clone();
        future[4] = 20;
        assert!(parse_settings(&future).is_none());
        let mut pending = current.clone();
        pending[4] = 15;
        let transition = 6 + 16 + 32 + 1024;
        pending[transition] = 2;
        let moved = parse_settings(&pending).unwrap();
        assert!(moved.last_book.is_empty());
        assert_eq!(moved.pending_book, b"/books/Alice.epub", "moved to the pending book");
        // The path as the last field read: nothing after it is needed.
        let mut short = pending[..transition].to_vec();
        short[5] = 18;
        assert_eq!(parse_settings(&short).unwrap().last_book, b"/books/Alice.epub");
        let mut many = current;
        many[5] = 35;
        assert!(parse_settings(&many).is_none());
    }

    #[test]
    fn damaged_files_are_reported_and_never_panic() {
        let root = card("damaged");
        let cpp = root.join(".papyrix");
        let good_recent = std::fs::read(cpp.join("recent.bin")).unwrap();
        let good_stats = std::fs::read(cpp.join("reading-stats.bin")).unwrap();
        // Every cut of the files, and every byte flipped, parses or is refused without panic.
        for data in [&good_recent, &good_stats] {
            for cut in 0..data.len() {
                let _ = (parse_recent(&data[..cut]), parse_stats(&data[..cut]), parse_2048(&data[..cut]));
            }
            for index in 0..data.len() {
                let mut flipped = data.clone();
                flipped[index] ^= 0xFF;
                let _ = (parse_recent(&flipped), parse_stats(&flipped));
            }
        }
        assert!(parse_stats(&good_stats[..good_stats.len() - 1]).is_none(), "a short file is refused");
        let mut trailing = good_stats.clone();
        trailing.push(0);
        assert!(parse_stats(&trailing).is_none(), "nothing may follow the records");
        // A huge count with little data.
        assert!(parse_recent(&[1, 255, 0xFF, 0xFF, 0xFF, 0xFF]).is_none());

        std::fs::write(cpp.join("recent.bin"), [2, 0]).unwrap();
        std::fs::write(cpp.join("apps/2048.bin"), b"PX48").unwrap();
        std::fs::write(cpp.join("reading-stats.bin"), vec![1; 70 * 1024]).unwrap();
        let steps = migrate(&root, false);
        assert!(steps[2..5].iter().all(|step| step.outcome == Outcome::Unreadable), "{steps:?}");
        assert!(!root.join(crate::DATA_DIR).join("recent.txt").exists());

        // The backup of a C++ file stands in for it, as the C++ stores load.
        let good_2048 = std::fs::read(card("backup").join(".papyrix/apps/2048.bin")).unwrap();
        std::fs::remove_file(cpp.join("apps/2048.bin")).unwrap();
        std::fs::write(cpp.join("apps/2048.bin.bak"), &good_2048).unwrap();
        assert_eq!(migrate(&root, true)[4].outcome, Outcome::Moved(1));
        // A Paperust backup counts as Paperust's file.
        std::fs::create_dir_all(root.join(crate::DATA_DIR).join("apps")).unwrap();
        std::fs::write(root.join(crate::DATA_DIR).join("apps/2048.bak"), "").unwrap();
        assert_eq!(migrate(&root, false)[4].outcome, Outcome::Kept);

        // Paths that leave the card, or that a line cannot hold, and repeats are dropped.
        let mut escaping = vec![1u8, 4];
        for path in [b"/../outside.epub".as_slice(), b"/a\tb.epub", b"/ok.epub", b"/ok.epub"] {
            for field in [path, b"t", b""] {
                escaping.extend_from_slice(&(field.len() as u32).to_le_bytes());
                escaping.extend_from_slice(field);
            }
        }
        std::fs::write(cpp.join("recent.bin"), &escaping).unwrap();
        assert_eq!(migrate(&root, true)[2].outcome, Outcome::Moved(1));
    }
}
