//! Moves the data of the C++ firmware (`/.papyrix`) into Paperust's folder (`/.config/paperust`),
//! for `paperust-migrate`. The C++ files are only read; a Paperust file that already exists is
//! kept, so running it twice changes nothing.
//!
//! Formats read, as the C++ stores write them: `recent.bin` (`RecentBooksStore`),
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

/// Moves everything it knows; `dry_run` only tells what would be moved.
pub fn migrate(sd_root: &Path, dry_run: bool) -> Vec<Step> {
    let cpp = sd_root.join(CPP_DIR);
    let data_root = sd_root.join(crate::DATA_DIR);
    let mut steps = Vec::new();

    let source = cpp.join("recent.bin");
    let target = data_root.join("recent.txt");
    // `RecentBooksStore` keeps no backup, nor does Paperust's list.
    steps.push(step(sd_root, source, None, target, None, dry_run, |data| {
        let mut books: Vec<RecentBook> = Vec::new();
        // C++ shows the first ten; a book listed twice counts once.
        for (path, title, _author) in parse_recent(data)?.into_iter().take(MAX_CPP_RECENT) {
            let Some(source) = book(sd_root, &path) else { continue };
            if books.iter().all(|known| known.source != source) {
                // C++ keeps no page; the book opens where its progress says.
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
        Some((records.len(), Box::new(move || store.save(&records).is_ok())))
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
    fn the_files_of_the_cpp_firmware_move_over() {
        let root = card("full");
        let data_root = root.join(crate::DATA_DIR);
        let before = std::fs::read(root.join(".papyrix/recent.bin")).unwrap();

        // A dry run writes nothing.
        let dry = migrate(&root, true);
        assert_eq!(
            outcomes(&dry),
            [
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
        assert!(again[..3].iter().all(|step| step.outcome == Outcome::Kept), "{again:?}");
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
        assert!(steps[..3].iter().all(|step| step.outcome == Outcome::Unreadable), "{steps:?}");
        assert!(!root.join(crate::DATA_DIR).join("recent.txt").exists());

        // The backup of a C++ file stands in for it, as the C++ stores load.
        let good_2048 = std::fs::read(card("backup").join(".papyrix/apps/2048.bin")).unwrap();
        std::fs::remove_file(cpp.join("apps/2048.bin")).unwrap();
        std::fs::write(cpp.join("apps/2048.bin.bak"), &good_2048).unwrap();
        assert_eq!(migrate(&root, true)[2].outcome, Outcome::Moved(1));
        // A Paperust backup counts as Paperust's file.
        std::fs::create_dir_all(root.join(crate::DATA_DIR).join("apps")).unwrap();
        std::fs::write(root.join(crate::DATA_DIR).join("apps/2048.bak"), "").unwrap();
        assert_eq!(migrate(&root, false)[2].outcome, Outcome::Kept);

        // Paths that leave the card, or that a line cannot hold, and repeats are dropped.
        let mut escaping = vec![1u8, 4];
        for path in [b"/../outside.epub".as_slice(), b"/a\tb.epub", b"/ok.epub", b"/ok.epub"] {
            for field in [path, b"t", b""] {
                escaping.extend_from_slice(&(field.len() as u32).to_le_bytes());
                escaping.extend_from_slice(field);
            }
        }
        std::fs::write(cpp.join("recent.bin"), &escaping).unwrap();
        assert_eq!(migrate(&root, true)[0].outcome, Outcome::Moved(1));
    }
}
