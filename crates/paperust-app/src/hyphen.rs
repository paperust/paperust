//! Hyphenation patterns from the card (G9): the pattern files of paperust-hyphen (`.hyph`) in
//! the `hyphen` folder of the reader's folder, named by their language (`pl.hyph`), for the
//! languages that are not built in.
//!
//! The patterns of a book's language are looked up in this order: built in, then a file of the
//! card, then none (only explicit hyphens break). The paginator asks for a file only for a tag
//! that names no built-in language ([`paperust_layout::Paginator::with_pattern_files`]); the tag
//! is normalised by paperust-hyphen (`pt-BR` and `por` are `pt`), and the Norwegian forms stand
//! in for each other (`nb`, `nn`, `no`). Only a language of 2 to 8 ASCII lower-case letters
//! ([`is_valid_tag`]) is looked up, used in a path or written to `cache.txt`: a tag from a book
//! such as `../x`, `a b` or `pl=x` names no file. A file is read whole, after its size is
//! checked against the board's limit and, on [`Profile::Lite`](paperust_platform::Profile), the
//! largest free block, and checked before use; a missing, too large or invalid file gives no
//! hyphenation and a line in the log, never an error. The files read are kept: one on
//! [`Profile::Lite`] (released when the book closes), the last two used on [`Profile::Full`].
//!
//! On [`Profile::Lite`] a file is loaded with a marker on the card (`hyphen-loading.txt` in the
//! reader's folder) that stays until the layout that loaded it has finished a batch
//! ([`HyphenPatterns::settle`]): if the memory runs out meanwhile and the reader restarts, the
//! marker names the file, which is then not loaded again until it changes, so that the last book,
//! opened again at the start, cannot fail the same way at every start.
//!
//! The page cache of a book records which file each language it asked for found ([`PatternId`]:
//! its name, size, time and a hash of its whole contents, in `cache.txt`), whether it was used or
//! not, and pages are laid out again when that file changes, is added or is removed. A file of
//! the same size and time counts as the same; otherwise it is hashed through a small buffer. A
//! file that could not be used (damaged, too large, no memory for it) counts by what it is too:
//! the pages laid out without it hold until it changes, so that a file that never loads does not
//! lay the book out at each opening.
//!
//! A file replaced while its book is laid out (the web server of the X4 Pro, which keeps the book
//! open) is read again at the next language event: the pages laid out before keep the old
//! patterns while `cache.txt` names the new file. Leaving the transfer screen checks the files of
//! the open book and opens it again when they changed ([`HyphenPatterns::still_holds`]); only a
//! change that this misses (a replacement while the radio runs and the reader is in the book)
//! leaves pages of both files until the next change of the settings or the files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;

use paperust_hal::storage::{Kind, Storage};
use paperust_hyphen::file::{Checksum, HEADER_LEN};
use paperust_hyphen::{PatternError, PatternFile, is_built_in, is_valid_tag, normalize_language, pattern_tags};
use paperust_platform::Limits;

/// The folder of the pattern files, in the reader's folder on the card.
pub const HYPHEN_DIR: &str = "hyphen";
/// The extension of a pattern file.
pub const EXTENSION: &str = "hyph";
/// The marker of a file being loaded on [`Profile::Lite`](paperust_platform::Profile), in the
/// reader's folder.
const LOADING_MARKER: &str = "hyphen-loading.txt";
/// The checksum field of the header, left out of the hash that names a file: the hash covers
/// every other byte, the minimum letters and the tag among them.
const CHECKSUM_FIELD: std::ops::Range<usize> = 20..24;
/// The largest file hashed to name it: a larger one is named by its size and time alone.
const MAX_HASHED_BYTES: u64 = 4 << 20;

/// What names a pattern file for the page cache: its name, its size, its modification time in
/// seconds (0 when the card does not say) and a hash of its contents with the checksum field of
/// the header left out (0 for a file not read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternId {
    /// The tag of the file's name (`pl` for `pl.hyph`), a valid tag.
    pub name: String,
    pub len: u64,
    pub modified: u64,
    pub hash: u32,
}

impl PatternId {
    /// As `cache.txt` keeps it: `name:len:modified:hash`.
    fn key(&self) -> String {
        format!("{}:{}:{}:{:08x}", self.name, self.len, self.modified, self.hash)
    }

    /// The identity `key` gave, if it is one.
    fn from_key(key: &str) -> Option<Self> {
        let mut parts = key.split(':');
        let name = parts.next().filter(|name| is_valid_tag(name))?.to_string();
        let len = parts.next()?.parse().ok()?;
        let modified = parts.next()?.parse().ok()?;
        let hash = u32::from_str_radix(parts.next()?, 16).ok()?;
        parts.next().is_none().then_some(Self { name, len, modified, hash })
    }

    fn state(&self) -> FileState {
        (self.len, self.modified)
    }
}

/// What the layout of a book found for a language that is not built in: the file, if there was
/// one, and whether its patterns were used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// The language, normalised: a valid tag.
    pub language: String,
    pub file: Option<PatternId>,
    pub used: bool,
}

impl Lookup {
    /// As `cache.txt` keeps it: `pl=pl:16459:1766300000:0a1b2c3d` for a file used,
    /// `pl=-pl:…` for one that could not be, `cs=` for none. `None` for a language that is not
    /// a valid tag, which is never written.
    pub fn key(&self) -> Option<String> {
        if !is_valid_tag(&self.language) || self.file.as_ref().is_some_and(|id| !is_valid_tag(&id.name)) {
            return None;
        }
        let mark = if self.used || self.file.is_none() { "" } else { "-" };
        Some(format!("{}={mark}{}", self.language, self.file.as_ref().map(PatternId::key).unwrap_or_default()))
    }
}

/// The most lookups a book keeps: a book names one language, an FB2 book may name two.
const MAX_LOOKUPS: usize = 4;

/// The size and modification time (seconds) of a file, to tell that it changed.
type FileState = (u64, u64);

/// A file that did not give patterns, as it was then: it is not read again until it changes.
#[derive(Debug, Clone, PartialEq)]
struct Failed {
    language: String,
    /// The file tried first, with what names it (hashed once), `None` if there was none.
    file: Option<PatternId>,
}

/// A file read and kept.
struct Loaded {
    language: String,
    id: PatternId,
    file: Arc<PatternFile>,
}

/// The hash that names a file: of its bytes, the checksum field of the header left out.
fn contents_hash(bytes: &[u8]) -> u32 {
    let mut hash = Checksum::new();
    let field = CHECKSUM_FIELD.start.min(bytes.len())..CHECKSUM_FIELD.end.min(bytes.len());
    hash.update(&bytes[..field.start]);
    hash.update(&[0; 4][..field.len()]);
    hash.update(&bytes[field.end..]);
    hash.value()
}

/// The pattern files of the card read so far, and what the open book asked for.
pub struct HyphenPatterns {
    storage: Arc<dyn Storage>,
    dir: PathBuf,
    marker: PathBuf,
    /// The files kept, the last used last.
    loaded: Vec<Loaded>,
    failed: Vec<Failed>,
    /// The lookups since the reader last took them ([`HyphenPatterns::take_lookups`]).
    lookups: Vec<Lookup>,
    keep: usize,
    max_bytes: usize,
    /// The free block a file needs on top of its own: `None` where memory is no concern, and
    /// no marker is kept then either.
    reserve: Option<usize>,
    largest_free_block: Option<Arc<dyn Fn() -> usize + Send + Sync>>,
    /// A marker of a file loaded is on the card, to go once its layout has gone on.
    marker_pending: bool,
}

impl std::fmt::Debug for HyphenPatterns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let loaded: Vec<&str> = self.loaded.iter().map(|loaded| loaded.language.as_str()).collect();
        f.debug_struct("HyphenPatterns").field("dir", &self.dir).field("loaded", &loaded).finish()
    }
}

impl HyphenPatterns {
    /// The pattern files in the `hyphen` folder of `data_root`, kept and read within `limits`.
    pub fn new(storage: Arc<dyn Storage>, data_root: &Path, limits: &Limits) -> Self {
        let mut patterns = Self {
            storage,
            dir: data_root.join(HYPHEN_DIR),
            marker: data_root.join(LOADING_MARKER),
            loaded: Vec::new(),
            failed: Vec::new(),
            lookups: Vec::new(),
            keep: 1,
            max_bytes: 0,
            reserve: None,
            largest_free_block: None,
            marker_pending: false,
        };
        patterns.set_limits(limits);
        patterns
    }

    /// The limits of the board; the files kept past the new count go, the oldest first.
    pub fn set_limits(&mut self, limits: &Limits) {
        self.keep = limits.hyphen_files.max(1);
        self.max_bytes = limits.hyphen_file_bytes;
        self.reserve = limits.hyphen_reserve;
        let excess = self.loaded.len().saturating_sub(self.keep);
        self.loaded.drain(..excess);
    }

    pub fn set_largest_free_block(&mut self, probe: Option<Arc<dyn Fn() -> usize + Send + Sync>>) {
        self.largest_free_block = probe;
    }

    /// The path of the file of `tag`, a valid tag.
    fn path(&self, tag: &str) -> PathBuf {
        debug_assert!(is_valid_tag(tag));
        self.dir.join(format!("{tag}.{EXTENSION}"))
    }

    /// The patterns for the book tag `tag`: those of the file kept or read for its language,
    /// or none (a built-in language and a tag that is not valid have none here).
    pub fn find(&mut self, tag: &str) -> Option<Arc<PatternFile>> {
        let language = normalize_language(tag);
        if !is_valid_tag(&language) || is_built_in(&language) {
            return None;
        }
        let found = self.find_language(&language);
        let lookup = match &found {
            Some((id, _)) => Lookup { language, file: Some(id.clone()), used: true },
            None => Lookup { file: self.current(&language), language, used: false },
        };
        if !self.lookups.contains(&lookup) && self.lookups.len() < MAX_LOOKUPS {
            self.lookups.push(lookup);
        }
        found.map(|(_, file)| file)
    }

    /// The first file of `language` on the card, by the tags that stand in for it, with its
    /// state.
    fn present(&self, language: &str) -> Option<(String, FileState)> {
        pattern_tags(language).find_map(|tag| {
            let meta = self.storage.metadata(&self.path(tag)).ok().filter(|meta| meta.kind == Kind::File)?;
            let modified =
                meta.modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_secs());
            Some((tag.to_string(), (meta.len, modified)))
        })
    }

    /// The file kept for `language`, if it is still the one on the card.
    fn kept(&self, language: &str, present: Option<&(String, FileState)>) -> Option<usize> {
        let index = self.loaded.iter().position(|loaded| loaded.language == language)?;
        let id = &self.loaded[index].id;
        present.is_some_and(|(name, state)| *name == id.name && *state == id.state()).then_some(index)
    }

    /// The failure recorded for `language`, if the card still has what failed.
    fn failure(&self, language: &str, present: Option<&(String, FileState)>) -> Option<&Failed> {
        self.failed.iter().find(|failed| {
            failed.language == language
                && match (&failed.file, present) {
                    (None, None) => true,
                    (Some(id), Some((name, state))) => id.name == *name && id.state() == *state,
                    _ => false,
                }
        })
    }

    fn fail(&mut self, language: &str, file: Option<PatternId>) {
        self.failed.retain(|failed| failed.language != language);
        self.failed.push(Failed { language: language.to_string(), file });
    }

    fn find_language(&mut self, language: &str) -> Option<(PatternId, Arc<PatternFile>)> {
        let present = self.present(language);
        if let Some(index) = self.kept(language, present.as_ref()) {
            let loaded = self.loaded.remove(index);
            let found = (loaded.id.clone(), Arc::clone(&loaded.file));
            self.loaded.push(loaded);
            return Some(found);
        }
        // Changed or gone since it was read.
        self.loaded.retain(|loaded| loaded.language != language);
        if self.failure(language, present.as_ref()).is_some() {
            return None;
        }
        let Some((name, state)) = present else {
            log::info!("hyphenation: no pattern file for {language} in {}", self.dir.display());
            self.fail(language, None);
            return None;
        };
        let candidates: Vec<String> = pattern_tags(language).map(str::to_string).collect();
        match self.read(language, &name, state, &candidates) {
            Ok(file) => {
                let file = Arc::new(file);
                let id = PatternId { name, len: state.0, modified: state.1, hash: contents_hash(file.as_bytes()) };
                self.failed.retain(|failed| failed.language != language);
                log::info!("hyphenation: {language} from {} ({} bytes)", self.path(&id.name).display(), id.len);
                self.loaded.push(Loaded { language: language.to_string(), id: id.clone(), file: Arc::clone(&file) });
                Some((id, file))
            }
            Err(error) => {
                log::warn!("hyphenation: {}: {error}; {language} is not hyphenated", self.path(&name).display());
                let id = self.identify(&name, state);
                self.fail(language, Some(id));
                None
            }
        }
    }

    /// The line of the loading marker for the file `name` of `language` in the state `state`.
    fn marker_line(language: &str, name: &str, state: FileState) -> String {
        format!("{language} {name} {} {}", state.0, state.1)
    }

    /// Reads the file `name` of `language` in the state `state`, whose tag must be one of `tags`.
    fn read(
        &mut self,
        language: &str,
        name: &str,
        state: FileState,
        tags: &[String],
    ) -> Result<PatternFile, PatternError> {
        let len = state.0;
        let bytes = usize::try_from(len).ok().filter(|bytes| *bytes <= self.max_bytes).ok_or(PatternError::TooLarge)?;
        let marked = self.reserve.is_some();
        if marked {
            if let (Some(reserve), Some(probe)) = (self.reserve, &self.largest_free_block)
                && probe() < bytes.saturating_add(reserve)
            {
                return Err(PatternError::OutOfMemory);
            }
            // A load that a restart cut short (the memory ran out) is not tried again.
            let line = Self::marker_line(language, name, state);
            if self.storage.read_durable_to_string(&self.marker).is_ok_and(|marker| marker.trim_end() == line) {
                log::warn!("hyphenation: the reader stopped while {language} was loaded");
                return Err(PatternError::OutOfMemory);
            }
        }
        // The file used longest ago goes, to make room, once this one is to be read.
        while self.loaded.len() >= self.keep {
            self.loaded.remove(0);
        }
        if marked {
            let line = Self::marker_line(language, name, state);
            let _ = self.storage.write_durable(&self.marker, format!("{line}\n").as_bytes());
            self.marker_pending = true;
        }
        let read = (|| {
            let mut file = self.storage.open(&self.path(name)).map_err(|error| PatternError::Io(error.kind()))?;
            let patterns = PatternFile::read(&mut file, len, self.max_bytes)?;
            if !tags.iter().any(|tag| tag == patterns.tag()) {
                return Err(PatternError::Malformed("the tag of the file is not its name"));
            }
            Ok(patterns)
        })();
        if read.is_err() {
            self.settle();
        }
        read
    }

    /// The layout that loaded a file has gone on (a batch done, or the book closed): the marker
    /// of the load goes.
    pub fn settle(&mut self) {
        if std::mem::take(&mut self.marker_pending) {
            let _ = self.storage.remove_durable(&self.marker);
        }
    }

    /// What names the file `name` in the state `state`: hashed through a small buffer, unless it
    /// is larger than any file read (named then by its size and time alone, hash 0).
    fn identify(&self, name: &str, state: FileState) -> PatternId {
        let hash = if state.0 <= MAX_HASHED_BYTES { self.hash(name).unwrap_or(0) } else { 0 };
        PatternId { name: name.to_string(), len: state.0, modified: state.1, hash }
    }

    /// The file of the language `language` on the card now: what a page cache made with a
    /// [`PatternId`] is checked against. A file kept, or one that failed and has not changed,
    /// is not read again.
    pub fn current(&self, language: &str) -> Option<PatternId> {
        let present = self.present(language);
        if let Some(index) = self.kept(language, present.as_ref()) {
            return Some(self.loaded[index].id.clone());
        }
        if let Some(Failed { file: Some(id), .. }) = self.failure(language, present.as_ref()) {
            return Some(id.clone());
        }
        let (name, state) = present?;
        Some(self.identify(&name, state))
    }

    /// The hash ([`contents_hash`]) of the file `name`, read through a small buffer.
    fn hash(&self, name: &str) -> Option<u32> {
        let mut file = self.storage.open(&self.path(name)).ok()?;
        let mut buffer = [0; 512];
        let mut header = [0; HEADER_LEN];
        let mut filled = 0;
        while filled < HEADER_LEN {
            match std::io::Read::read(&mut file, &mut header[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        let mut hash = Checksum::new();
        let head = &mut header[..filled];
        for at in CHECKSUM_FIELD {
            if let Some(byte) = head.get_mut(at) {
                *byte = 0;
            }
        }
        hash.update(head);
        loop {
            match std::io::Read::read(&mut file, &mut buffer) {
                Ok(0) => return Some(hash.value()),
                Ok(read) => hash.update(&buffer[..read]),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
    }

    /// Whether the folder holds any pattern file: a page cache that does not say what it asked
    /// for (made before the pattern files) holds only while none is there.
    pub fn any_file(&self) -> bool {
        let mut any = false;
        let _ = self.storage.list(&self.dir, &mut |name, kind| {
            any = kind == Kind::File
                && Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION));
            if any { std::ops::ControlFlow::Break(()) } else { std::ops::ControlFlow::Continue(()) }
        });
        any
    }

    /// Whether the lookups a page cache recorded (entries of [`Lookup::key`]) hold now: every language
    /// finds the same file as then, or none as then. A file of the same size and time is the
    /// same; one that changed is hashed. A file that could not be used then counts by what it
    /// is: unchanged, the pages laid out without it hold. An entry that does not read (a
    /// language or a name that is not a valid tag) does not hold.
    pub fn still_holds(&self, recorded: &str) -> bool {
        recorded.split(' ').filter(|entry| !entry.is_empty()).all(|entry| {
            let Some((language, file)) = entry.split_once('=') else { return false };
            if !is_valid_tag(language) {
                return false;
            }
            let file = file.strip_prefix('-').unwrap_or(file);
            let present = self.present(language);
            if file.is_empty() {
                return present.is_none();
            }
            let (Some(id), Some((name, state))) = (PatternId::from_key(file), present) else { return false };
            if name != id.name {
                return false;
            }
            state == id.state()
                || self.current(language).is_some_and(|now| now.len == id.len && now.hash == id.hash && now.hash != 0)
        })
    }

    /// The lookups since the last call.
    pub fn take_lookups(&mut self) -> Vec<Lookup> {
        std::mem::take(&mut self.lookups)
    }

    /// The book closed: on a board that keeps one file, it is let go.
    pub fn book_closed(&mut self) {
        self.settle();
        if self.keep <= 1 {
            self.loaded.clear();
        }
        self.lookups.clear();
    }

    /// The bytes of the files kept.
    pub fn bytes_kept(&self) -> usize {
        self.loaded.iter().map(|loaded| loaded.file.len()).sum()
    }
}

/// The pattern files of the card as the layouts of a book use them: shared by the layout of the
/// book and the popups of its notes. [`CardPatterns::none`] has none, as in the tests.
#[derive(Debug, Clone, Default)]
pub struct CardPatterns(Option<Arc<Mutex<HyphenPatterns>>>);

impl CardPatterns {
    pub fn none() -> Self {
        Self(None)
    }

    pub(crate) fn new(patterns: HyphenPatterns) -> Self {
        Self(Some(Arc::new(Mutex::new(patterns))))
    }

    /// The pattern files in the `hyphen` folder of the reader's folder `data_root` on the card
    /// `storage`, read within `limits`.
    pub fn in_folder(storage: Arc<dyn Storage>, data_root: &Path, limits: &Limits) -> Self {
        Self::new(HyphenPatterns::new(storage, data_root, limits))
    }

    /// The languages that are not built in that the layouts asked for since the last call, each
    /// with the name of the file it found and whether that was used (`pl=pl` used, `cs=-cs`
    /// not used, `nl=` no file).
    pub fn take_lookups(&self) -> Vec<String> {
        let lookups = self.with(HyphenPatterns::take_lookups).unwrap_or_default();
        lookups
            .iter()
            .map(|lookup| {
                let mark = if lookup.used || lookup.file.is_none() { "" } else { "-" };
                format!("{}={mark}{}", lookup.language, lookup.file.as_ref().map_or("", |id| id.name.as_str()))
            })
            .collect()
    }

    /// The function the paginator asks for the file of a tag.
    pub fn finder(&self) -> Option<impl FnMut(&str) -> Option<Arc<PatternFile>> + Send + 'static> {
        let patterns = self.0.clone()?;
        Some(move |tag: &str| lock(&patterns).find(tag))
    }

    /// Runs `f` on the files, if there are any.
    pub fn with<T>(&self, f: impl FnOnce(&mut HyphenPatterns) -> T) -> Option<T> {
        self.0.as_ref().map(|patterns| f(&mut lock(patterns)))
    }
}

/// The pattern files, whatever a thread that held them did: each is checked as it is read.
fn lock(patterns: &Mutex<HyphenPatterns>) -> MutexGuard<'_, HyphenPatterns> {
    patterns.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets the file of a [`Profile::Lite`](paperust_platform::Profile) board go when the book
/// that holds it closes: a field of the reader.
#[derive(Debug, Default)]
pub struct ReleaseOnClose(pub CardPatterns);

impl Drop for ReleaseOnClose {
    fn drop(&mut self) {
        self.0.with(HyphenPatterns::book_closed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::StdStorage;
    use paperust_platform::Profile;
    use std::time::{Duration, SystemTime};

    /// A pattern file shipped by paperust-hyphen.
    fn shipped(tag: &str) -> Vec<u8> {
        let path = Path::new(env!("PAPERUST_HYPHEN_DIR")).join(format!("patterns/{tag}.hyph"));
        std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// A reader's folder with the pattern files `files` (name, bytes).
    fn folder(name: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-hyphen-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(HYPHEN_DIR)).unwrap();
        for (file, bytes) in files {
            std::fs::write(root.join(HYPHEN_DIR).join(file), bytes).unwrap();
        }
        root
    }

    /// Writes `bytes` as the pattern file `file` of `root` with the time `secs`.
    fn write_at(root: &Path, file: &str, bytes: &[u8], secs: u64) {
        let path = root.join(HYPHEN_DIR).join(file);
        std::fs::write(&path, bytes).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    /// The lookups as `cache.txt` keeps them ([`Lookup::key`]), separated by spaces.
    fn lookups_key(lookups: &[Lookup]) -> String {
        lookups.iter().filter_map(Lookup::key).collect::<Vec<_>>().join(" ")
    }

    fn patterns(root: &Path, profile: Profile) -> HyphenPatterns {
        HyphenPatterns::new(Arc::new(StdStorage), root, &profile.limits())
    }

    #[test]
    fn a_language_finds_its_file_by_any_of_its_tags() {
        let root = folder("tags", &[("pl.hyph", shipped("pl"))]);
        let mut patterns = patterns(&root, Profile::Full);
        for tag in ["pl", "pl-PL", "POL", "pl_pl"] {
            assert_eq!(patterns.find(tag).map(|file| file.tag().to_string()).as_deref(), Some("pl"), "{tag}");
        }
        let id = patterns.loaded[0].id.clone();
        assert_eq!((id.name.as_str(), id.len), ("pl", shipped("pl").len() as u64));
        assert_eq!(id.hash, contents_hash(&shipped("pl")));
        assert_eq!(patterns.take_lookups(), [Lookup { language: "pl".into(), file: Some(id.clone()), used: true }]);
        assert_eq!(patterns.current("pl"), Some(id.clone()));
        assert!(patterns.still_holds(&format!("pl={}", id.key())));
        assert!(!patterns.still_holds("pl="), "a file came");
        // Built-in languages and an empty tag are not looked up here.
        assert!(patterns.find("en-GB").is_none() && patterns.find("").is_none());
        assert!(patterns.take_lookups().is_empty());
        // A language without a file finds none, and says so.
        assert!(patterns.find("cs").is_none());
        assert_eq!(patterns.take_lookups(), [Lookup { language: "cs".into(), file: None, used: false }]);
        assert!(patterns.still_holds("cs="));
        assert!(patterns.any_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tags_that_are_no_language_name_no_file_and_are_never_recorded() {
        let root = folder("hostile", &[("pl.hyph", shipped("pl"))]);
        std::fs::write(root.join("x.hyph"), shipped("pl")).unwrap();
        let mut patterns = patterns(&root, Profile::Full);
        for tag in ["../x", "a b", "pl\nfoo=1", "pl=x", "x", "p.l", "../hyphen/pl"] {
            assert!(patterns.find(tag).is_none(), "{tag:?}");
        }
        assert!(patterns.take_lookups().is_empty(), "nothing to write to cache.txt");
        let hostile = Lookup { language: "pl\nfoo=1".into(), file: None, used: false };
        assert_eq!(hostile.key(), None);
        let id = PatternId { name: "../x".into(), len: 1, modified: 0, hash: 1 };
        assert_eq!(Lookup { language: "pl".into(), file: Some(id), used: true }.key(), None);
        assert_eq!(lookups_key(&[hostile, Lookup { language: "cs".into(), file: None, used: false }]), "cs=");
        // A cache.txt with such entries does not hold, and names no file.
        for recorded in ["../x=", "a b=", "pl=../x:1:2:00000000", "pl=pl:1", "pl", "pl=pl:x:2:00000000"] {
            assert!(!patterns.still_holds(recorded), "{recorded:?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn norwegian_forms_stand_in_for_each_other() {
        let mut no = shipped("pl");
        // The tag is in the header, outside the checksum.
        no[8..16].copy_from_slice(b"no\0\0\0\0\0\0");
        let root = folder("norwegian", &[("no.hyph", no.clone()), ("nn.hyph", shipped("pl"))]);
        let mut patterns = patterns(&root, Profile::Full);
        assert_eq!(patterns.find("nb-NO").map(|file| file.tag().to_string()).as_deref(), Some("no"));
        // nn.hyph comes first for Nynorsk, but its tag is pl: not used.
        assert!(patterns.find("nn").is_none());
        let lookups = patterns.take_lookups();
        assert_eq!(lookups[1].file.as_ref().map(|id| id.name.as_str()), Some("nn"));
        assert!(!lookups[1].used);
        assert!(lookups_key(&lookups).contains("nn=-nn:"), "{}", lookups_key(&lookups));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_name_of_a_file_covers_its_whole_contents_but_the_checksum() {
        let pl = shipped("pl");
        let mut minima = pl.clone();
        minima[6] += 1;
        assert_ne!(contents_hash(&minima), contents_hash(&pl), "the minimum letters count");
        let mut sum = pl.clone();
        sum[CHECKSUM_FIELD].copy_from_slice(&[1, 2, 3, 4]);
        assert_eq!(contents_hash(&sum), contents_hash(&pl), "the checksum field does not");
        // Streamed through the buffer as from memory.
        let root = folder("hash", &[]);
        write_at(&root, "pl.hyph", &minima, 1_000);
        let patterns = patterns(&root, Profile::Full);
        assert_eq!(patterns.hash("pl"), Some(contents_hash(&minima)));
        // Pages of the file before hold no more: same size, other minima, another time.
        let before = PatternId { name: "pl".into(), len: pl.len() as u64, modified: 1_000, hash: contents_hash(&pl) };
        write_at(&root, "pl.hyph", &minima, 2_000);
        assert!(!patterns.still_holds(&format!("pl={}", before.key())));
        // The same contents at another time hold, by their hash.
        write_at(&root, "pl.hyph", &pl, 3_000);
        assert!(patterns.still_holds(&format!("pl={}", before.key())));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_damaged_or_too_large_file_gives_no_patterns_until_it_changes() {
        let mut damaged = shipped("pl");
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        let root = folder("damaged", &[("nl.hyph", shipped("nl"))]);
        write_at(&root, "pl.hyph", &damaged, 1_000);
        let mut patterns = patterns(&root, Profile::Lite);
        assert!(patterns.find("pl").is_none(), "the checksum does not match");
        let recorded = lookups_key(&patterns.take_lookups());
        assert!(recorded.starts_with("pl=-pl:"), "{recorded}");
        // The same damaged file: the pages laid out without it hold, without reading it.
        assert!(patterns.still_holds(&recorded));
        let failed = patterns.failed.iter().find(|failed| failed.language == "pl").unwrap();
        assert_eq!(failed.file.as_ref().map(|id| id.hash), Some(contents_hash(&damaged)), "hashed once");
        // Mended (on the next start): another time, other contents.
        write_at(&root, "pl.hyph", &shipped("pl"), 2_000);
        let mut patterns = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Lite.limits());
        assert!(!patterns.still_holds(&recorded), "the file was mended");
        assert!(patterns.find("pl").is_some());

        // Dutch (64 KiB) is past the 32 KiB of the C3, within the 1 MiB of the X4 Pro.
        assert!(patterns.find("nl").is_none());
        assert!(lookups_key(&patterns.take_lookups()).contains("nl=-nl:"));
        assert!(super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Full.limits()).find("nl").is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_needs_a_free_block_on_the_lite_profile_and_keeps_the_last_until_then() {
        let root = folder("memory", &[("pl.hyph", shipped("pl")), ("pt.hyph", shipped("pt"))]);
        let len = shipped("pl").len();
        let reserve = Profile::Lite.limits().hyphen_reserve.unwrap();
        let free = Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX));
        let probe = Arc::clone(&free);
        let mut patterns = patterns(&root, Profile::Lite);
        patterns.set_largest_free_block(Some(Arc::new(move || probe.load(std::sync::atomic::Ordering::Relaxed))));
        assert!(patterns.find("pt").is_some());
        free.store(len + reserve - 1, std::sync::atomic::Ordering::Relaxed);
        assert!(patterns.find("pl").is_none(), "one byte short of the file and the reserve");
        assert_eq!(patterns.loaded.len(), 1, "the file kept stays when the next is refused");
        free.store(len + reserve, std::sync::atomic::Ordering::Relaxed);
        // The failure is remembered until the file changes.
        assert!(patterns.find("pl").is_none());
        let mut patterns = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Lite.limits());
        let probe = Arc::clone(&free);
        patterns.set_largest_free_block(Some(Arc::new(move || probe.load(std::sync::atomic::Ordering::Relaxed))));
        assert!(patterns.find("pl").is_some());
        // The X4 Pro does not ask.
        let mut full = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Full.limits());
        full.set_largest_free_block(Some(Arc::new(|| 0)));
        assert!(full.find("pl").is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_load_cut_short_by_a_restart_is_not_tried_again_until_the_file_changes() {
        let root = folder("marker", &[]);
        write_at(&root, "pl.hyph", &shipped("pl"), 1_000);
        let marker = root.join(LOADING_MARKER);
        let mut patterns = patterns(&root, Profile::Lite);
        assert!(patterns.find("pl").is_some());
        assert!(marker.exists(), "marked while its layout goes on");
        patterns.settle();
        assert!(!marker.exists(), "a batch done");
        patterns.book_closed();
        // Loaded again, and the reader stops before a batch is done.
        assert!(patterns.find("pl").is_some());
        drop(patterns);
        let mut patterns = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Lite.limits());
        assert!(patterns.find("pl").is_none(), "not loaded after the restart");
        assert!(lookups_key(&patterns.take_lookups()).starts_with("pl=-pl:"));
        assert!(marker.exists(), "kept for the starts after");
        write_at(&root, "pl.hyph", &shipped("pl"), 2_000);
        let mut patterns = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Lite.limits());
        assert!(patterns.find("pl").is_some(), "a file put there again is tried");
        // The X4 Pro keeps no marker.
        patterns.book_closed();
        assert!(!marker.exists());
        let mut full = super::HyphenPatterns::new(Arc::new(StdStorage), &root, &Profile::Full.limits());
        assert!(full.find("pl").is_some());
        assert!(!marker.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_lite_profile_keeps_one_file_and_the_full_profile_the_last_two() {
        let files = [("pl.hyph", shipped("pl")), ("nl.hyph", shipped("nl")), ("pt.hyph", shipped("pt"))];
        let root = folder("kept", &files);
        let kept = |patterns: &HyphenPatterns| {
            patterns.loaded.iter().map(|loaded| loaded.language.clone()).collect::<Vec<_>>()
        };
        let mut lite = patterns(&root, Profile::Lite);
        lite.find("pl");
        lite.find("pt");
        assert_eq!(kept(&lite), ["pt"]);
        assert_eq!(lite.bytes_kept(), shipped("pt").len());
        lite.book_closed();
        assert!(kept(&lite).is_empty(), "let go with the book");

        let mut full = patterns(&root, Profile::Full);
        full.find("pl");
        full.find("nl");
        full.find("pl");
        full.find("pt");
        assert_eq!(kept(&full), ["pl", "pt"], "the one used longest ago goes");
        full.book_closed();
        assert_eq!(kept(&full), ["pl", "pt"], "kept for the next book");
        full.set_limits(&Profile::Lite.limits());
        assert_eq!(kept(&full), ["pt"], "fewer kept: the newest stays");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_replaced_while_kept_is_read_again() {
        let root = folder("replaced", &[("pl.hyph", shipped("pl"))]);
        let mut patterns = patterns(&root, Profile::Full);
        let first = patterns.find("pl").unwrap();
        let recorded = lookups_key(&patterns.take_lookups());
        // Another file of another size, as the web server would put it there.
        let mut other = shipped("pt");
        other[8..16].copy_from_slice(b"pl\0\0\0\0\0\0");
        std::fs::write(root.join(HYPHEN_DIR).join("pl.hyph"), &other).unwrap();
        assert!(!patterns.still_holds(&recorded));
        let second = patterns.find("pl").unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(second.len(), other.len());
        std::fs::remove_file(root.join(HYPHEN_DIR).join("pl.hyph")).unwrap();
        assert!(patterns.find("pl").is_none(), "gone");
        assert_eq!(patterns.bytes_kept(), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_folder_no_files() {
        let root = std::env::temp_dir().join(format!("paperust-hyphen-{}-none", std::process::id()));
        let patterns = patterns(&root, Profile::Lite);
        assert!(!patterns.any_file());
        assert_eq!(patterns.current("pl"), None);
        assert!(patterns.still_holds("pl=") && !patterns.still_holds("pl=pl:1:0:00000000"));
    }
}
