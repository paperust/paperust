//! Hyphenation patterns from the card (G9): the pattern files of paperust-hyphen (`.hyph`) in
//! the `hyphen` folder of the reader's folder, named by their language (`pl.hyph`), for the
//! languages that are not built in.
//!
//! The patterns of a book's language are looked up in this order: built in, then a file of the
//! card, then none (only explicit hyphens break). The paginator asks for a file only for a tag
//! that names no built-in language ([`paperust_layout::Paginator::with_pattern_files`]); the tag
//! is normalised by paperust-hyphen (`pt-BR` and `por` are `pt`), and the Norwegian forms stand
//! in for each other (`nb`, `nn`, `no`). A file is read whole, after its size is checked against
//! the board's limit and, on [`Profile::Lite`](paperust_platform::Profile), the largest free
//! block, and checked before use; a missing, too large or invalid file gives no hyphenation and
//! a line in the log, never an error. The files read are kept: one on [`Profile::Lite`]
//! (released when the book closes), the last two used on [`Profile::Full`].
//!
//! The page cache of a book records which file each language it asked for found ([`PatternId`]:
//! its name, size and the hash of its contents, in `cache.txt`), whether it was used or not, and
//! pages are laid out again when that file changes, is added or is removed; the file is read
//! through a small buffer to hash it when such a book opens. A file that could not be used
//! (damaged, too large, no memory for it) counts by what it is too: the pages laid out without it
//! hold until it changes, so that a file that never loads does not lay the book out at each
//! opening.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use paperust_hal::storage::{Kind, Storage};
use paperust_hyphen::file::{Checksum, HEADER_LEN};
use paperust_hyphen::{PatternError, PatternFile, is_built_in, normalize_language, pattern_tags};
use paperust_platform::Limits;

/// The folder of the pattern files, in the reader's folder on the card.
pub const HYPHEN_DIR: &str = "hyphen";
/// The extension of a pattern file.
pub const EXTENSION: &str = "hyph";

/// What names a pattern file for the page cache: its name, its size and the hash of its
/// contents after the header (the checksum of the format, which a valid file states in its
/// header).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternId {
    /// The tag of the file's name (`pl` for `pl.hyph`).
    pub name: String,
    pub len: u32,
    pub checksum: u32,
}

impl PatternId {
    /// As `cache.txt` keeps it: `name:len:checksum`.
    fn key(&self) -> String {
        format!("{}:{}:{:08x}", self.name, self.len, self.checksum)
    }
}

/// What the layout of a book found for a language that is not built in: the file, if there was
/// one, and whether its patterns were used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// The language, normalised.
    pub language: String,
    pub file: Option<PatternId>,
    pub used: bool,
}

/// The lookups of a book as `cache.txt` keeps them, separated by spaces: `pl=pl:16459:0a1b2c3d`
/// for a file used, `pl=-pl:16459:0a1b2c3d` for one that could not be, `cs=` for none.
pub fn lookups_key(lookups: &[Lookup]) -> String {
    let entries: Vec<String> = lookups
        .iter()
        .map(|lookup| {
            let mark = if lookup.used || lookup.file.is_none() { "" } else { "-" };
            format!("{}={mark}{}", lookup.language, lookup.file.as_ref().map(PatternId::key).unwrap_or_default())
        })
        .collect();
    entries.join(" ")
}

/// The most lookups a book keeps: a book names one language, an FB2 book may name two.
const MAX_LOOKUPS: usize = 4;

/// The size and modification time of a file, to tell that it changed.
type FileState = (u64, Option<std::time::SystemTime>);

/// A file that did not give patterns, as it was then: it is not read again until it changes.
#[derive(Debug, Clone, PartialEq)]
struct Failed {
    language: String,
    /// The file tried first, `None` if there was none.
    file: Option<FileState>,
}

/// A file read and kept.
struct Loaded {
    language: String,
    id: PatternId,
    state: FileState,
    file: Arc<PatternFile>,
}

/// The pattern files of the card read so far, and what the open book asked for.
pub struct HyphenPatterns {
    storage: Rc<dyn Storage>,
    dir: PathBuf,
    /// The files kept, the last used last.
    loaded: Vec<Loaded>,
    failed: Vec<Failed>,
    /// The lookups since the reader last took them ([`HyphenPatterns::take_lookups`]).
    lookups: Vec<Lookup>,
    keep: usize,
    max_bytes: usize,
    /// The free block a file of `n` bytes needs on top of its own: `None` where memory is no
    /// concern.
    reserve: Option<usize>,
    largest_free_block: Option<Rc<dyn Fn() -> usize>>,
}

impl std::fmt::Debug for HyphenPatterns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let loaded: Vec<&str> = self.loaded.iter().map(|loaded| loaded.language.as_str()).collect();
        f.debug_struct("HyphenPatterns").field("dir", &self.dir).field("loaded", &loaded).finish()
    }
}

impl HyphenPatterns {
    /// The pattern files in the `hyphen` folder of `data_root`, kept and read within `limits`.
    pub fn new(storage: Rc<dyn Storage>, data_root: &Path, limits: &Limits) -> Self {
        let mut patterns = Self {
            storage,
            dir: data_root.join(HYPHEN_DIR),
            loaded: Vec::new(),
            failed: Vec::new(),
            lookups: Vec::new(),
            keep: 1,
            max_bytes: 0,
            reserve: None,
            largest_free_block: None,
        };
        patterns.set_limits(limits);
        patterns
    }

    pub fn set_limits(&mut self, limits: &Limits) {
        self.keep = limits.hyphen_files.max(1);
        self.max_bytes = limits.hyphen_file_bytes;
        self.reserve = limits.hyphen_reserve;
        self.loaded.truncate(self.keep);
    }

    pub fn set_largest_free_block(&mut self, probe: Option<Rc<dyn Fn() -> usize>>) {
        self.largest_free_block = probe;
    }

    fn path(&self, tag: &str) -> PathBuf {
        self.dir.join(format!("{tag}.{EXTENSION}"))
    }

    /// The patterns for the book tag `tag`: those of the file kept or read for its language,
    /// or none (a built-in language has none here).
    pub fn find(&mut self, tag: &str) -> Option<Arc<PatternFile>> {
        let language = normalize_language(tag);
        if language.is_empty() || is_built_in(&language) {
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
            Some((tag.to_string(), (meta.len, meta.modified)))
        })
    }

    /// The file kept for `language`, if it is still the one on the card.
    fn kept(&self, language: &str, present: Option<&(String, FileState)>) -> Option<usize> {
        let index = self.loaded.iter().position(|loaded| loaded.language == language)?;
        let loaded = &self.loaded[index];
        present.is_some_and(|(name, state)| *name == loaded.id.name && *state == loaded.state).then_some(index)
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
        let state = present.as_ref().map(|(_, state)| *state);
        if self.failed.iter().any(|failed| failed.language == language && failed.file == state) {
            return None;
        }
        let Some((name, (len, _))) = present else {
            log::info!("hyphenation: no pattern file for {language} in {}", self.dir.display());
            self.failed.retain(|failed| failed.language != language);
            self.failed.push(Failed { language: language.to_string(), file: None });
            return None;
        };
        let candidates: Vec<String> = pattern_tags(language).map(str::to_string).collect();
        match self.read(&name, len, &candidates) {
            Ok(file) => {
                let file = Arc::new(file);
                let header = file.header();
                let id = PatternId { name, len: header.len, checksum: header.checksum };
                self.failed.retain(|failed| failed.language != language);
                log::info!("hyphenation: {language} from {} ({} bytes)", self.path(&id.name).display(), id.len);
                self.loaded.push(Loaded {
                    language: language.to_string(),
                    id: id.clone(),
                    state: state.unwrap_or((len, None)),
                    file: Arc::clone(&file),
                });
                Some((id, file))
            }
            Err(error) => {
                log::warn!("hyphenation: {}: {error}; {language} is not hyphenated", self.path(&name).display());
                self.failed.retain(|failed| failed.language != language);
                self.failed.push(Failed { language: language.to_string(), file: state });
                None
            }
        }
    }

    /// Reads the file `name` of `len` bytes, whose tag must be one of `tags`.
    fn read(&mut self, name: &str, len: u64, tags: &[String]) -> Result<PatternFile, PatternError> {
        let bytes = usize::try_from(len).ok().filter(|bytes| *bytes <= self.max_bytes).ok_or(PatternError::TooLarge)?;
        // The file used longest ago goes first, to make room.
        while self.loaded.len() >= self.keep {
            self.loaded.remove(0);
        }
        if let (Some(reserve), Some(probe)) = (self.reserve, &self.largest_free_block)
            && probe() < bytes.saturating_add(reserve)
        {
            return Err(PatternError::OutOfMemory);
        }
        let mut file = self.storage.open(&self.path(name)).map_err(|error| PatternError::Io(error.kind()))?;
        let patterns = PatternFile::read(&mut file, len, self.max_bytes)?;
        if !tags.iter().any(|tag| tag == patterns.tag()) {
            return Err(PatternError::Malformed("the tag of the file is not its name"));
        }
        Ok(patterns)
    }

    /// The file of the language `language` on the card now, hashed through a small buffer: what
    /// a page cache made with a [`PatternId`] is checked against. A file kept is that file.
    pub fn current(&self, language: &str) -> Option<PatternId> {
        let present = self.present(language);
        if let Some(index) = self.kept(language, present.as_ref()) {
            return Some(self.loaded[index].id.clone());
        }
        let (name, (len, _)) = present?;
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        let checksum = self.hash(&name).unwrap_or(0);
        Some(PatternId { name, len, checksum })
    }

    /// The checksum of the bytes after the header of the file `name`.
    fn hash(&self, name: &str) -> Option<u32> {
        let mut file = self.storage.open(&self.path(name)).ok()?;
        let mut buffer = [0; 512];
        let mut header = [0; HEADER_LEN];
        std::io::Read::read_exact(&mut file, &mut header).ok()?;
        let mut checksum = Checksum::new();
        loop {
            match std::io::Read::read(&mut file, &mut buffer) {
                Ok(0) => return Some(checksum.value()),
                Ok(read) => checksum.update(&buffer[..read]),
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

    /// Whether the lookups a page cache recorded ([`lookups_key`]) hold now: every language
    /// finds the same file as then, or none as then, and a file that could not be used then
    /// still cannot (it is read to tell, and kept if it can be used now).
    pub fn still_holds(&mut self, recorded: &str) -> bool {
        recorded.split(' ').filter(|entry| !entry.is_empty()).all(|entry| {
            let (language, file) = entry.split_once('=').unwrap_or((entry, ""));
            let (unused, file) = match file.strip_prefix('-') {
                Some(file) => (true, file),
                None => (false, file),
            };
            self.current(language).map(|id| id.key()).unwrap_or_default() == file
                && !(unused && self.find_language(language).is_some())
        })
    }

    /// The lookups since the last call.
    pub fn take_lookups(&mut self) -> Vec<Lookup> {
        std::mem::take(&mut self.lookups)
    }

    /// The book closed: on a board that keeps one file, it is let go.
    pub fn book_closed(&mut self) {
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
pub struct CardPatterns(Option<Rc<RefCell<HyphenPatterns>>>);

impl CardPatterns {
    pub fn none() -> Self {
        Self(None)
    }

    pub(crate) fn new(patterns: HyphenPatterns) -> Self {
        Self(Some(Rc::new(RefCell::new(patterns))))
    }

    /// The pattern files in the `hyphen` folder of the reader's folder `data_root` on the card
    /// `storage`, read within `limits`.
    pub fn in_folder(storage: Rc<dyn Storage>, data_root: &Path, limits: &Limits) -> Self {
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
    pub fn finder(&self) -> Option<impl FnMut(&str) -> Option<Arc<PatternFile>> + 'static> {
        let patterns = self.0.clone()?;
        Some(move |tag: &str| patterns.borrow_mut().find(tag))
    }

    /// Runs `f` on the files, if there are any.
    pub fn with<T>(&self, f: impl FnOnce(&mut HyphenPatterns) -> T) -> Option<T> {
        self.0.as_ref().map(|patterns| f(&mut patterns.borrow_mut()))
    }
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

    fn patterns(root: &Path, profile: Profile) -> HyphenPatterns {
        HyphenPatterns::new(Rc::new(StdStorage), root, &profile.limits())
    }

    #[test]
    fn a_language_finds_its_file_by_any_of_its_tags() {
        let root = folder("tags", &[("pl.hyph", shipped("pl"))]);
        let mut patterns = patterns(&root, Profile::Full);
        for tag in ["pl", "pl-PL", "POL", "pl_pl"] {
            assert_eq!(patterns.find(tag).map(|file| file.tag().to_string()).as_deref(), Some("pl"), "{tag}");
        }
        let id =
            PatternId { name: "pl".into(), len: shipped("pl").len() as u32, checksum: patterns.loaded[0].id.checksum };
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
    fn a_damaged_or_too_large_file_gives_no_patterns_until_it_changes() {
        let mut damaged = shipped("pl");
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        let root = folder("damaged", &[("pl.hyph", damaged.clone()), ("nl.hyph", shipped("nl"))]);
        let mut patterns = patterns(&root, Profile::Lite);
        assert!(patterns.find("pl").is_none(), "the checksum does not match");
        let recorded = lookups_key(&patterns.take_lookups());
        assert!(recorded.starts_with("pl=-pl:"), "{recorded}");
        // The same damaged file: the pages laid out without it hold.
        assert!(patterns.still_holds(&recorded));
        // Mended (on the next start), with the same header: it is read to tell.
        std::fs::write(root.join(HYPHEN_DIR).join("pl.hyph"), shipped("pl")).unwrap();
        let mut patterns = super::HyphenPatterns::new(Rc::new(StdStorage), &root, &Profile::Lite.limits());
        assert!(!patterns.still_holds(&recorded), "the file was mended");
        assert!(patterns.find("pl").is_some());

        // Dutch is within the 96 KiB of the C3, but not within a smaller limit.
        assert!(patterns.find("nl").is_some());
        let limits = Limits { hyphen_file_bytes: 32 * 1024, ..Profile::Lite.limits() };
        let mut small = HyphenPatterns::new(Rc::new(StdStorage), &root, &limits);
        assert!(small.find("nl").is_none());
        assert!(lookups_key(&small.take_lookups()).starts_with("nl=-nl:"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_needs_a_free_block_on_the_lite_profile() {
        let root = folder("memory", &[("pl.hyph", shipped("pl"))]);
        let len = shipped("pl").len();
        let free = Rc::new(std::cell::Cell::new(len + 48 * 1024 - 1));
        let probe = Rc::clone(&free);
        let mut patterns = patterns(&root, Profile::Lite);
        patterns.set_largest_free_block(Some(Rc::new(move || probe.get())));
        assert!(patterns.find("pl").is_none(), "one byte short of the file and the reserve");
        free.set(len + 48 * 1024);
        // The failure is remembered until the file changes.
        assert!(patterns.find("pl").is_none());
        let mut patterns = super::HyphenPatterns::new(Rc::new(StdStorage), &root, &Profile::Lite.limits());
        let probe = Rc::clone(&free);
        patterns.set_largest_free_block(Some(Rc::new(move || probe.get())));
        assert!(patterns.find("pl").is_some());
        // The X4 Pro does not ask.
        let mut full = super::HyphenPatterns::new(Rc::new(StdStorage), &root, &Profile::Full.limits());
        full.set_largest_free_block(Some(Rc::new(|| 0)));
        assert!(full.find("pl").is_some());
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
        lite.find("nl");
        assert_eq!(kept(&lite), ["nl"]);
        assert_eq!(lite.bytes_kept(), shipped("nl").len());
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
        let mut patterns = patterns(&root, Profile::Lite);
        assert!(!patterns.any_file());
        assert_eq!(patterns.current("pl"), None);
        assert!(patterns.still_holds("pl=") && !patterns.still_holds("pl=pl:1:00000000"));
    }
}
