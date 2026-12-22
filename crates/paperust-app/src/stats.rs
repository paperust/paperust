//! Reading statistics of each book: the time read, the sessions, how far the reader got and
//! the pages turned. A port of `ReadingSessionTracker` and `ReadingStatsStore` of the C++
//! firmware; the file is text, as the other files of `.config/paperust`.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_formats::BookSource;
use paperust_hal::storage::Storage;

use crate::library::{breaks_line, on_card};

/// A pause between two moves in a book counts as reading for at most this long.
pub const MAX_IDLE_MS: u64 = 90 * 1000;
/// Books with statistics; the one read longest ago is dropped for a new one.
pub const MAX_RECORDS: usize = 64;
/// Longest path or archive entry kept, as `MAX_PATH_BYTES` of the C++ store; with it every
/// file the store writes fits [`MAX_FILE_BYTES`].
const MAX_PATH_BYTES: usize = 1023;
const MAX_FILE_BYTES: u64 = 192 * 1024;

/// What is known of one book.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    pub seconds: u32,
    pub sessions: u32,
    /// How far into the book, in percent, once its length is known.
    pub progress: Option<u8>,
    pub pages: u32,
}

impl Record {
    /// The saved record with a session not saved yet added, as the C++ statistics view does.
    pub fn with_live(&self, live: &Snapshot) -> Record {
        Record {
            seconds: self.seconds.saturating_add(live.seconds),
            sessions: self.sessions.saturating_add(u32::from(live.seconds > 0)),
            progress: live.progress.or(self.progress),
            pages: self.pages.saturating_add(live.pages),
        }
    }
}

/// A session as it stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub seconds: u32,
    pub progress: Option<u8>,
    pub pages: u32,
}

/// The time spent in the open book: each pause between moves counts up to [`MAX_IDLE_MS`].
#[derive(Debug, Default)]
pub struct Session {
    book: Option<BookSource>,
    last_activity_ms: u64,
    accumulated_ms: u64,
    progress: Option<u8>,
    pages: u32,
}

impl Session {
    pub fn begin(&mut self, book: &BookSource, now_ms: u64) {
        *self = Session { book: Some(book.clone()), last_activity_ms: now_ms, ..Session::default() };
    }

    pub fn is_active(&self) -> bool {
        self.book.is_some()
    }

    /// The reader moved in the book; a turned page also counts in the pages.
    pub fn on_activity(&mut self, now_ms: u64, page_turned: bool) {
        if self.book.is_none() {
            return;
        }
        let elapsed = now_ms.saturating_sub(self.last_activity_ms);
        self.accumulated_ms = self.accumulated_ms.saturating_add(elapsed.min(MAX_IDLE_MS));
        self.last_activity_ms = now_ms;
        self.pages = self.pages.saturating_add(u32::from(page_turned));
    }

    pub fn update_progress(&mut self, percent: u8) {
        if self.book.is_some() {
            self.progress = Some(percent.min(100));
        }
    }

    pub fn snapshot(&self, now_ms: u64) -> Snapshot {
        if self.book.is_none() {
            return Snapshot::default();
        }
        let elapsed = now_ms.saturating_sub(self.last_activity_ms).min(MAX_IDLE_MS);
        let seconds = self.accumulated_ms.saturating_add(elapsed) / 1000;
        Snapshot { seconds: u32::try_from(seconds).unwrap_or(u32::MAX), progress: self.progress, pages: self.pages }
    }

    /// Ends the session: the book and what was read in it, if one was open.
    pub fn end(&mut self, now_ms: u64) -> Option<(BookSource, Snapshot)> {
        let snapshot = self.snapshot(now_ms);
        std::mem::take(self).book.map(|book| (book, snapshot))
    }
}

/// Adds a session to the records, newest first. False if nothing changed.
pub fn apply_session(records: &mut Vec<(BookSource, Record)>, book: &BookSource, session: &Snapshot) -> bool {
    if session.seconds == 0 && session.progress.is_none() && session.pages == 0 {
        return false;
    }
    let mut changed = false;
    match records.iter().position(|(source, _)| source == book) {
        None => {
            records.truncate(MAX_RECORDS - 1);
            records.insert(0, (book.clone(), Record::default()));
            changed = true;
        }
        Some(0) => {}
        Some(index) => {
            records[..=index].rotate_right(1);
            changed = true;
        }
    }
    let record = &mut records[0].1;
    let before = record.clone();
    if session.seconds > 0 {
        record.seconds = record.seconds.saturating_add(session.seconds);
        record.sessions = record.sessions.saturating_add(1);
    }
    if let Some(progress) = session.progress {
        record.progress = Some(progress.min(100));
    }
    record.pages = record.pages.saturating_add(session.pages);
    changed || *record != before
}

/// The statistics file: `/.config/paperust/reading-stats.txt`, one book a line,
/// `path⇥entry⇥seconds⇥sessions⇥progress or -⇥pages`, newest first.
pub struct Store {
    storage: Arc<dyn Storage>,
    path: PathBuf,
    sd_root: PathBuf,
}

impl Store {
    pub fn new(storage: Arc<dyn Storage>, data_root: &Path, sd_root: &Path) -> Self {
        Self { storage, path: data_root.join("reading-stats.txt"), sd_root: sd_root.to_path_buf() }
    }

    /// The records; damaged lines are skipped, a damaged file reads as empty.
    pub fn load(&self) -> Vec<(BookSource, Record)> {
        let mut bytes = Vec::new();
        let read = self
            .storage
            .open_durable(&self.path)
            .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes));
        if read.is_err() || bytes.len() as u64 > MAX_FILE_BYTES {
            return Vec::new();
        }
        let Ok(text) = String::from_utf8(bytes) else { return Vec::new() };
        let mut records: Vec<(BookSource, Record)> = Vec::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.splitn(7, '\t').collect();
            let [path, entry, seconds, sessions, progress, pages] = fields[..] else { continue };
            let (Ok(seconds), Ok(sessions), Ok(pages)) = (seconds.parse(), sessions.parse(), pages.parse()) else {
                continue;
            };
            let progress = match progress {
                "-" => None,
                percent => match percent.parse::<u8>() {
                    Ok(percent) if percent <= 100 => Some(percent),
                    _ => continue,
                },
            };
            let Some(path) = on_card(&self.sd_root, path) else { continue };
            let source = BookSource { path, entry: (!entry.is_empty()).then(|| entry.to_string()) };
            if records.iter().any(|(known, _)| *known == source) {
                continue;
            }
            records.push((source, Record { seconds, sessions, progress, pages }));
            if records.len() == MAX_RECORDS {
                break;
            }
        }
        records
    }

    pub fn find(&self, book: &BookSource) -> Option<Record> {
        self.load().into_iter().find(|(source, _)| source == book).map(|(_, record)| record)
    }

    /// Adds a session of a book and saves. A book whose path cannot be a field is not kept.
    pub fn record(&self, book: &BookSource, session: &Snapshot) -> io::Result<()> {
        if self.relative(book).is_none() {
            return Ok(());
        }
        let mut records = self.load();
        if !apply_session(&mut records, book, session) {
            return Ok(());
        }
        self.save(&records)
    }

    /// Writes the records, newest first; a book whose path cannot be a field is left out.
    pub fn save(&self, records: &[(BookSource, Record)]) -> io::Result<()> {
        let mut content = String::new();
        for (source, record) in records {
            let Some(path) = self.relative(source) else { continue };
            let progress = record.progress.map_or_else(|| "-".to_string(), |percent| percent.to_string());
            content.push_str(&format!(
                "{path}\t{}\t{}\t{}\t{progress}\t{}\n",
                source.entry.as_deref().unwrap_or(""),
                record.seconds,
                record.sessions,
                record.pages
            ));
        }
        self.storage.write_durable(&self.path, content.as_bytes())
    }

    /// The path of a book on the card, if a line can hold it.
    fn relative(&self, book: &BookSource) -> Option<String> {
        let relative = book.path.strip_prefix(&self.sd_root).ok()?.to_string_lossy().into_owned();
        let fits = relative.len() <= MAX_PATH_BYTES
            && book.entry.as_ref().is_none_or(|entry| entry.len() <= MAX_PATH_BYTES)
            && on_card(&self.sd_root, &relative).is_some()
            && !breaks_line(&relative)
            && !book.entry.as_deref().is_some_and(breaks_line);
        fits.then_some(relative)
    }
}

/// Time read as the C++ firmware shows it: `5s`, `12m`, `1h 3m`; none read is `—`. The unit
/// names come in the interface language, after a space if `spaced` (`1 ч 3 мин`).
pub fn format_duration(seconds: u32, units: [&str; 3], spaced: bool) -> String {
    let [second, minute, hour] = units;
    let gap = if spaced { " " } else { "" };
    match seconds {
        0 => "—".to_string(),
        1..60 => format!("{seconds}{gap}{second}"),
        60..3600 => format!("{}{gap}{minute}", seconds / 60),
        _ => format!("{}{gap}{hour} {}{gap}{minute}", seconds / 3600, seconds % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use paperust_hal::storage::StdStorage;

    fn book(name: &str) -> BookSource {
        BookSource::file(format!("/sd/{name}"))
    }

    // Ported from ReadingSessionTrackerTest.cpp.
    #[test]
    fn a_session_counts_pauses_up_to_the_limit() {
        let mut session = Session::default();
        assert_eq!(session.snapshot(5000), Snapshot::default());
        assert_eq!(session.end(5000), None);

        session.begin(&book("a.txt"), 1000);
        session.on_activity(31_000, true);
        assert_eq!(session.snapshot(31_000).seconds, 30);
        // A long pause counts as 90 s, also while it lasts.
        assert_eq!(session.snapshot(1_000_000).seconds, 120);
        session.on_activity(1_000_000, true);
        session.on_activity(1_010_500, false);
        session.update_progress(150);
        let (source, snapshot) = session.end(1_010_500).unwrap();
        assert_eq!(source, book("a.txt"));
        assert_eq!(snapshot, Snapshot { seconds: 130, progress: Some(100), pages: 2 });
        assert!(!session.is_active());
        // A clock that goes back counts nothing.
        session.begin(&book("a.txt"), 5000);
        session.on_activity(1000, true);
        assert_eq!(session.snapshot(1000).seconds, 0);
    }

    // Ported from ReadingStatsStoreTest.cpp.
    #[test]
    fn sessions_add_up_and_move_the_book_first() {
        let mut records = Vec::new();
        let nothing = Snapshot::default();
        assert!(!apply_session(&mut records, &book("a"), &nothing));
        assert!(records.is_empty());

        let read = Snapshot { seconds: 60, progress: None, pages: 3 };
        assert!(apply_session(&mut records, &book("a"), &read));
        assert!(apply_session(&mut records, &book("b"), &Snapshot { seconds: 0, progress: Some(40), pages: 0 }));
        assert_eq!(records[1].1, Record { seconds: 60, sessions: 1, progress: None, pages: 3 });
        assert_eq!(records[0].1, Record { seconds: 0, sessions: 0, progress: Some(40), pages: 0 });
        // The same progress again changes nothing.
        assert!(!apply_session(&mut records, &book("b"), &Snapshot { seconds: 0, progress: Some(40), pages: 0 }));
        assert!(apply_session(&mut records, &book("a"), &read));
        assert_eq!(records[0], (book("a"), Record { seconds: 120, sessions: 2, progress: None, pages: 6 }));

        // Full: the book read longest ago goes.
        let mut records: Vec<(BookSource, Record)> =
            (0..MAX_RECORDS).map(|index| (book(&index.to_string()), Record::default())).collect();
        assert!(apply_session(&mut records, &book("new"), &read));
        assert_eq!(records.len(), MAX_RECORDS);
        assert_eq!(records[0].0, book("new"));
        assert_eq!(records[MAX_RECORDS - 1].0, book(&(MAX_RECORDS - 2).to_string()));

        let mut saturated =
            vec![(book("a"), Record { seconds: u32::MAX - 1, sessions: u32::MAX, ..Record::default() })];
        assert!(apply_session(&mut saturated, &book("a"), &Snapshot { seconds: 10, ..Snapshot::default() }));
        assert_eq!((saturated[0].1.seconds, saturated[0].1.sessions), (u32::MAX, u32::MAX));
    }

    // Ported from BookStatsViewTest.cpp.
    #[test]
    fn durations_read_as_in_cpp() {
        assert_eq!(format_duration(3 * 3600 + 25 * 60, ["с", "мин", "ч"], true), "3 ч 25 мин");
        let units = ["s", "m", "h"];
        assert_eq!(format_duration(0, units, false), "—");
        assert_eq!(format_duration(59, units, false), "59s");
        assert_eq!(format_duration(60, units, false), "1m");
        assert_eq!(format_duration(3599, units, false), "59m");
        assert_eq!(format_duration(3600, units, false), "1h 0m");
        assert_eq!(format_duration(3 * 3600 + 25 * 60 + 9, units, false), "3h 25m");
    }

    #[test]
    fn the_file_keeps_records_and_ignores_damage() {
        let root = std::env::temp_dir().join(format!("paperust-stats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join(crate::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        let store = Store::new(Arc::new(StdStorage), &data, &root);
        let a = BookSource::file(root.join("a.txt"));
        let zipped = BookSource::zip_entry(root.join("b.zip"), "dir/b.fb2");
        assert_eq!(store.find(&a), None);
        store.record(&a, &Snapshot { seconds: 30, progress: Some(5), pages: 2 }).unwrap();
        store.record(&zipped, &Snapshot { seconds: 0, progress: None, pages: 1 }).unwrap();
        store.record(&a, &Snapshot { seconds: 30, progress: Some(9), pages: 2 }).unwrap();
        assert_eq!(store.find(&a), Some(Record { seconds: 60, sessions: 2, progress: Some(9), pages: 4 }));
        assert_eq!(store.find(&zipped), Some(Record { seconds: 0, sessions: 0, progress: None, pages: 1 }));
        let text = std::fs::read_to_string(data.join("reading-stats.txt")).unwrap();
        assert_eq!(text, "a.txt\t\t60\t2\t9\t4\nb.zip\tdir/b.fb2\t0\t0\t-\t1\n");

        // Damaged lines, paths leaving the card, repeats: skipped.
        std::fs::write(
            data.join("reading-stats.txt"),
            "a.txt\t\t1\t1\t-\t1\n/etc/x\t\t1\t1\t-\t1\n../x\t\t1\t1\t-\t1\nc.txt\t\t1\t1\t101\t1\n\
             d.txt\t\tx\t1\t-\t1\ne.txt\t\t1\t1\t-\nf.txt\t\t1\t1\t-\t1\textra\na.txt\t\t9\t9\t-\t9\n",
        )
        .unwrap();
        let records = store.load();
        assert_eq!(records, [(a.clone(), Record { seconds: 1, sessions: 1, progress: None, pages: 1 })]);
        // Non-text or huge: empty.
        std::fs::write(data.join("reading-stats.txt"), [0xff, 0xfe, b'\n']).unwrap();
        assert!(store.load().is_empty());
        std::fs::write(data.join("reading-stats.txt"), "a.txt\t\t1\t1\t-\t1\n".repeat(20_000)).unwrap();
        assert!(store.load().is_empty());
        // A name too long for a line of bounded size is not kept.
        std::fs::remove_file(data.join("reading-stats.txt")).unwrap();
        let long = BookSource::zip_entry(root.join("b.zip"), "x".repeat(MAX_PATH_BYTES + 1));
        store.record(&long, &Snapshot { seconds: 5, ..Snapshot::default() }).unwrap();
        assert!(store.load().is_empty());
        // A book off the card is not kept.
        store.record(&BookSource::file("/elsewhere/x.txt"), &Snapshot { seconds: 5, ..Snapshot::default() }).unwrap();
        assert!(!data.join("reading-stats.txt").exists() || store.load().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
