//! The card the reader keeps its files on, behind [`Storage`].
//!
//! The application reaches the card only through a `Storage` it is given: [`StdStorage`] on the
//! device (the FAT file system of the SD card through the VFS of ESP-IDF) and in the simulator
//! (a folder of the PC), [`MemoryStorage`] in tests, which can fail an operation, fill the card or
//! cut the power between two operations.
//!
//! Small files that must survive a power loss go through [`Storage::write_durable`]: it puts the
//! new content in `<name>.tmp` and flushes it to the card, moves the old file to `<name>.bak`,
//! moves the new one in place and removes the backup. FAT cannot rename over an existing file,
//! so for a moment there is no file under the name: a power loss then leaves the complete backup,
//! and [`Storage::open_durable`] falls back to it. A file under the name is always complete,
//! since it only gets there by a rename. A failed write leaves the old file (or its backup) as it
//! was.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// A file open for reading. `BmpReader` and the image decoders seek in it.
pub trait ReadFile: Read + Seek {}

impl<T: Read + Seek + ?Sized> ReadFile for T {}

/// A file open for writing.
pub trait WriteFile: Write {
    /// Flushes what was written to the card (`fsync`), so that a power loss keeps it.
    fn sync(&mut self) -> io::Result<()>;
}

impl WriteFile for File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

/// What a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// Anything else the file system has (a link or a device on a PC); never on the card.
    Other,
}

/// What [`Storage::metadata`] tells of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metadata {
    pub kind: Kind,
    /// Bytes of a file.
    pub len: u64,
    /// The modification time as the file system gives it. On the device it is no real time, only
    /// a mark that changes with the file.
    pub modified: Option<SystemTime>,
}

impl Metadata {
    pub fn is_file(&self) -> bool {
        self.kind == Kind::File
    }

    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }
}

/// The files of the card. Paths are absolute, under the mount point of the card, as the
/// application builds them. Every method but the durable ones is one operation of the file
/// system.
pub trait Storage: std::fmt::Debug + Send + Sync {
    /// Opens a file for reading.
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadFile + '_>>;

    /// Creates a file for writing, or empties the one there. Its folder must exist.
    fn create(&self, path: &Path) -> io::Result<Box<dyn WriteFile + '_>>;

    /// What `path` names; it follows links, as `std::fs::metadata`.
    fn metadata(&self, path: &Path) -> io::Result<Metadata>;

    /// Gives `visit` the name and kind of every entry of the folder `dir`, in the order of the
    /// file system, until it breaks. Entries that do not read are skipped.
    fn list(&self, dir: &Path, visit: &mut dyn FnMut(&OsStr, Kind) -> ControlFlow<()>) -> io::Result<()>;

    /// Creates a folder and the folders above it that are missing.
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;

    /// Moves a file or a folder. Where a file or a folder is at `to` already, it may fail: FAT
    /// does, and [`Storage::write_durable`] counts on nothing more.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    fn remove_file(&self, path: &Path) -> io::Result<()>;

    /// Removes an empty folder.
    fn remove_dir(&self, path: &Path) -> io::Result<()>;

    /// The file at `path` opened as a `std::fs::File` where the storage is the platform's file
    /// system, `None` where it is not. It serves code that the image is built with for `File`
    /// already, so that it is not built a second time for a boxed file: the image converter of
    /// paperust-image, which paperust-formats instantiates for `BufReader<File>`.
    fn open_std(&self, _path: &Path) -> Option<io::Result<File>> {
        None
    }

    /// As [`Storage::open_std`], a file created for writing as [`Storage::create`] does.
    fn create_std(&self, _path: &Path) -> Option<io::Result<File>> {
        None
    }

    /// Whether `path` is a file (a failure to tell counts as no).
    fn is_file(&self, path: &Path) -> bool {
        self.metadata(path).is_ok_and(|meta| meta.is_file())
    }

    /// Whether `path` is a folder (a failure to tell counts as no).
    fn is_dir(&self, path: &Path) -> bool {
        self.metadata(path).is_ok_and(|meta| meta.is_dir())
    }

    /// Whether something is at `path`; an error when the card cannot tell, as
    /// `Path::try_exists`.
    fn try_exists(&self, path: &Path) -> io::Result<bool> {
        match self.metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Replaces the content of `path` with `content`, creating its folder when needed, so that
    /// a power loss at any moment leaves the old or the new content for
    /// [`Storage::open_durable`] (see the module).
    fn write_durable(&self, path: &Path, content: &[u8]) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            self.create_dir_all(parent)?;
        }
        let temporary = temporary_path(path);
        // The file is closed before it is renamed.
        let written = self.create(&temporary).and_then(|mut file| {
            file.write_all(content)?;
            file.sync()
        });
        if let Err(error) = written {
            let _ = self.remove_file(&temporary);
            return Err(error);
        }
        let backup = backup_path(path);
        let had_file = self.metadata(path).is_ok();
        if had_file {
            // A backup left by an earlier power loss is older than the file.
            let _ = self.remove_file(&backup);
            if let Err(error) = self.rename(path, &backup) {
                let _ = self.remove_file(&temporary);
                return Err(error);
            }
        }
        if let Err(error) = self.rename(&temporary, path) {
            if had_file {
                let _ = self.rename(&backup, path);
            }
            let _ = self.remove_file(&temporary);
            return Err(error);
        }
        let _ = self.remove_file(&backup);
        Ok(())
    }

    /// Opens `path` for reading or, when it is missing, the backup a power loss in
    /// [`Storage::write_durable`] left.
    fn open_durable(&self, path: &Path) -> io::Result<Box<dyn ReadFile + '_>> {
        match self.open(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => self.open(&backup_path(path)).map_err(|_| error),
            opened => opened,
        }
    }

    /// Reads `path` (or its backup, see [`Storage::open_durable`]) as text; an error when
    /// neither reads or the text is not UTF-8.
    fn read_durable_to_string(&self, path: &Path) -> io::Result<String> {
        let mut text = String::new();
        self.open_durable(path)?.read_to_string(&mut text)?;
        Ok(text)
    }

    /// Removes `path` with its backup and temporary file; the backup goes first, so that it
    /// cannot bring the content back. Nothing to remove is no error.
    fn remove_durable(&self, path: &Path) -> io::Result<()> {
        let remove_if_present = |path: &Path| match self.remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        remove_if_present(&backup_path(path))?;
        remove_if_present(&temporary_path(path))?;
        remove_if_present(path)
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Where [`Storage::write_durable`] puts the new content before it takes the place of `path`.
pub fn temporary_path(path: &Path) -> PathBuf {
    with_suffix(path, ".tmp")
}

/// Where the old content of `path` waits while [`Storage::write_durable`] puts the new one in
/// place.
pub fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

/// The file system of the platform through `std::fs`: the SD card under the VFS of ESP-IDF on the
/// device, a folder of the PC in the simulator.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdStorage;

impl Storage for StdStorage {
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadFile + '_>> {
        Ok(Box::new(File::open(path)?))
    }

    fn create(&self, path: &Path) -> io::Result<Box<dyn WriteFile + '_>> {
        Ok(Box::new(File::create(path)?))
    }

    fn open_std(&self, path: &Path) -> Option<io::Result<File>> {
        Some(File::open(path))
    }

    fn create_std(&self, path: &Path) -> Option<io::Result<File>> {
        Some(File::create(path))
    }

    fn metadata(&self, path: &Path) -> io::Result<Metadata> {
        let meta = std::fs::metadata(path)?;
        Ok(Metadata { kind: kind(meta.file_type()), len: meta.len(), modified: meta.modified().ok() })
    }

    fn list(&self, dir: &Path, visit: &mut dyn FnMut(&OsStr, Kind) -> ControlFlow<()>) -> io::Result<()> {
        for entry in std::fs::read_dir(dir)?.flatten() {
            // Not `DirEntry::file_type`: `std` for ESP-IDF reads it with the constants of another
            // system, and neither a file nor a folder is told. FAT answers this from the entry
            // just read, without another look-up.
            let Ok(meta) = entry.metadata() else { continue };
            if visit(&entry.file_name(), kind(meta.file_type())).is_break() {
                break;
            }
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)
    }
}

fn kind(file_type: std::fs::FileType) -> Kind {
    if file_type.is_file() {
        Kind::File
    } else if file_type.is_dir() {
        Kind::Dir
    } else {
        Kind::Other
    }
}

/// A card in memory for tests, with the rules of FAT that [`Storage::write_durable`] meets: a
/// rename does not replace a file, a file needs its folder.
///
/// Every operation that changes the card ([`Storage::create`], every write and sync of a file
/// written, [`Storage::create_dir_all`], [`Storage::rename`] and the removals) is counted, and
/// any of them can be made to fail ([`MemoryStorage::fail_after`]) or to meet a power cut
/// ([`MemoryStorage::cut_power_after`]): from then on nothing changes and every operation fails,
/// and what was written to a file since its last sync is lost, until
/// [`MemoryStorage::restore_power`]. [`MemoryStorage::set_free_space`] fills the card.
///
/// Not modelled: names are case-sensitive (FAT's are not); reads never fail on their own; a new
/// entry (a created file, a folder, a rename or a removal) is on the card at once, where FAT
/// may lose an entry not yet synced; closing a file does not sync it (FatFs does, on close).
///
/// A lock makes each operation whole for the threads that share it (the layout thread of a book
/// reads the pattern files of hyphenation).
#[derive(Debug, Default)]
pub struct MemoryStorage {
    card: Mutex<Card>,
}

#[derive(Debug, Default)]
struct Card {
    files: BTreeMap<PathBuf, MemoryFile>,
    dirs: BTreeSet<PathBuf>,
    /// Operations that changed or tried to change the card.
    operations: usize,
    /// The operation of this number fails, once.
    fail_at: Option<usize>,
    /// The power goes at the operation of this number.
    cut_at: Option<usize>,
    powered_off: bool,
    /// Bytes the card can still take; `None` for no limit.
    free: Option<u64>,
    /// Gives every change of a file a later modification time.
    clock: u64,
}

#[derive(Debug, Default)]
struct MemoryFile {
    data: Vec<u8>,
    /// What a power loss leaves of the file: its content at its last sync.
    synced: Vec<u8>,
    modified: u64,
}

fn power_cut() -> io::Error {
    io::Error::other("power cut")
}

fn not_found() -> io::Error {
    io::ErrorKind::NotFound.into()
}

impl Card {
    /// Counts an operation that changes the card; an error, changing nothing, when it is to fail
    /// or the power is off.
    fn operation(&mut self) -> io::Result<()> {
        let number = self.operations;
        self.operations += 1;
        if self.cut_at == Some(number) {
            self.cut_at = None;
            self.powered_off = true;
            for file in self.files.values_mut() {
                file.data.clone_from(&file.synced);
            }
        }
        if self.powered_off {
            return Err(power_cut());
        }
        if self.fail_at == Some(number) {
            self.fail_at = None;
            return Err(io::Error::other("injected failure"));
        }
        Ok(())
    }

    fn readable(&self) -> io::Result<()> {
        if self.powered_off { Err(power_cut()) } else { Ok(()) }
    }

    fn is_dir(&self, path: &Path) -> bool {
        is_root(path) || self.dirs.contains(path)
    }

    fn exists(&self, path: &Path) -> bool {
        self.is_dir(path) || self.files.contains_key(path)
    }

    fn parent_is_dir(&self, path: &Path) -> bool {
        path.parent().is_none_or(|parent| self.is_dir(parent))
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
}

/// The name of `path` when it is directly in `dir`.
fn child_name<'a>(path: &'a Path, dir: &Path) -> Option<&'a OsStr> {
    path.file_name().filter(|_| path.parent() == Some(dir))
}

/// The root of the card, which is always there.
fn is_root(path: &Path) -> bool {
    path.parent().is_none()
}

impl MemoryStorage {
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of operations that changed or tried to change the card so far.
    pub fn operations(&self) -> usize {
        self.card.lock().unwrap().operations
    }

    /// The operation after the next `count` fails, once, and changes nothing.
    pub fn fail_after(&self, count: usize) {
        let mut card = self.card.lock().unwrap();
        card.fail_at = Some(card.operations + count);
    }

    /// The power goes at the operation after the next `count`: it and all later ones fail, and
    /// the files lose what was written to them since their last sync.
    pub fn cut_power_after(&self, count: usize) {
        let mut card = self.card.lock().unwrap();
        card.cut_at = Some(card.operations + count);
    }

    /// The power comes back, as at a new start; a cut not yet reached is called off.
    pub fn restore_power(&self) {
        let mut card = self.card.lock().unwrap();
        card.powered_off = false;
        card.cut_at = None;
    }

    /// The bytes the card can still take; `None` for no limit. A write that does not fit fails
    /// with [`io::ErrorKind::StorageFull`] and writes nothing.
    pub fn set_free_space(&self, free: Option<u64>) {
        self.card.lock().unwrap().free = free;
    }

    /// The content of a file, as it is now.
    pub fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.card.lock().unwrap().files.get(path).map(|file| file.data.clone())
    }

    /// The paths of all files, in order.
    pub fn files(&self) -> Vec<PathBuf> {
        self.card.lock().unwrap().files.keys().cloned().collect()
    }
}

/// A file of a [`MemoryStorage`] open for writing: every write goes to the card at once, as one
/// operation.
struct MemoryWriter<'a> {
    card: &'a Mutex<Card>,
    path: PathBuf,
}

impl Write for MemoryWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        let length = buf.len() as u64;
        if card.free.is_some_and(|free| free < length) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let time = card.tick();
        let file = card.files.get_mut(&self.path).ok_or_else(not_found)?;
        file.data.extend_from_slice(buf);
        file.modified = time;
        if let Some(free) = &mut card.free {
            *free -= length;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl WriteFile for MemoryWriter<'_> {
    fn sync(&mut self) -> io::Result<()> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        let file = card.files.get_mut(&self.path).ok_or_else(not_found)?;
        file.synced.clone_from(&file.data);
        Ok(())
    }
}

impl Storage for MemoryStorage {
    fn open(&self, path: &Path) -> io::Result<Box<dyn ReadFile + '_>> {
        let card = self.card.lock().unwrap();
        card.readable()?;
        match card.files.get(path) {
            Some(file) => Ok(Box::new(Cursor::new(file.data.clone()))),
            None if card.is_dir(path) => Err(io::ErrorKind::IsADirectory.into()),
            None => Err(not_found()),
        }
    }

    fn create(&self, path: &Path) -> io::Result<Box<dyn WriteFile + '_>> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        if card.is_dir(path) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        if !card.parent_is_dir(path) {
            return Err(not_found());
        }
        let time = card.tick();
        let file = card.files.entry(path.to_path_buf()).or_default();
        let freed = file.data.len() as u64;
        file.data.clear();
        file.modified = time;
        if let Some(free) = &mut card.free {
            *free += freed;
        }
        Ok(Box::new(MemoryWriter { card: &self.card, path: path.to_path_buf() }))
    }

    fn metadata(&self, path: &Path) -> io::Result<Metadata> {
        let card = self.card.lock().unwrap();
        card.readable()?;
        if let Some(file) = card.files.get(path) {
            let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(file.modified);
            return Ok(Metadata { kind: Kind::File, len: file.data.len() as u64, modified: Some(modified) });
        }
        if card.is_dir(path) {
            return Ok(Metadata { kind: Kind::Dir, len: 0, modified: None });
        }
        Err(not_found())
    }

    fn list(&self, dir: &Path, visit: &mut dyn FnMut(&OsStr, Kind) -> ControlFlow<()>) -> io::Result<()> {
        let entries: Vec<(OsString, Kind)> = {
            let card = self.card.lock().unwrap();
            card.readable()?;
            if !card.is_dir(dir) {
                return Err(if card.files.contains_key(dir) {
                    io::ErrorKind::NotADirectory.into()
                } else {
                    not_found()
                });
            }
            let child = |path: &PathBuf| child_name(path, dir).map(OsStr::to_os_string);
            let files = card.files.keys().filter_map(|path| Some((child(path)?, Kind::File)));
            let dirs = card.dirs.iter().filter_map(|path| Some((child(path)?, Kind::Dir)));
            files.chain(dirs).collect()
        };
        // Not borrowed while the visitor runs: it may read the card.
        for (name, kind) in entries {
            if visit(&name, kind).is_break() {
                break;
            }
        }
        Ok(())
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        let missing: Vec<&Path> = path.ancestors().take_while(|folder| !card.is_dir(folder)).collect();
        if missing.iter().any(|folder| card.files.contains_key(*folder)) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        for folder in missing {
            card.dirs.insert(folder.to_path_buf());
        }
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        if !card.exists(from) || is_root(from) {
            return Err(not_found());
        }
        if card.exists(to) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        if !card.parent_is_dir(to) || to.starts_with(from) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if let Some(file) = card.files.remove(from) {
            card.files.insert(to.to_path_buf(), file);
            return Ok(());
        }
        // A folder moves with everything in it.
        let moved = |path: &Path| path.strip_prefix(from).ok().map(|rest| to.join(rest));
        let files: Vec<PathBuf> = card.files.keys().filter(|path| path.starts_with(from)).cloned().collect();
        for path in files {
            if let (Some(file), Some(target)) = (card.files.remove(&path), moved(&path)) {
                card.files.insert(target, file);
            }
        }
        let dirs: Vec<PathBuf> = card.dirs.iter().filter(|path| path.starts_with(from)).cloned().collect();
        for path in dirs {
            card.dirs.remove(&path);
            if let Some(target) = moved(&path) {
                card.dirs.insert(target);
            }
        }
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        if card.is_dir(path) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        let file = card.files.remove(path).ok_or_else(not_found)?;
        if let Some(free) = &mut card.free {
            *free += file.data.len() as u64;
        }
        Ok(())
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        let mut card = self.card.lock().unwrap();
        card.operation()?;
        if !card.dirs.contains(path) {
            return Err(if card.files.contains_key(path) { io::ErrorKind::NotADirectory.into() } else { not_found() });
        }
        let inside = |other: &Path| other.parent() == Some(path);
        if card.files.keys().any(|other| inside(other)) || card.dirs.iter().any(|other| inside(other)) {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        card.dirs.remove(path);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
