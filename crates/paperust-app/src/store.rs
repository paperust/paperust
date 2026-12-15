//! Small files of the data folder that must survive a power loss.
//!
//! [`write`] puts the new content in `<name>.tmp` and flushes it to the card, moves the old file to
//! `<name>.bak`, moves the new one in place and removes the backup. FAT cannot rename over an
//! existing file, so for a moment there is no file under the name: a power loss then leaves the
//! complete backup, and [`open`] falls back to it. A file under the name is always complete, since
//! it only gets there by a rename. A failed write leaves the old file (or its backup) as it was.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Where [`write`] puts the new content before it takes the place of `path`.
pub(crate) fn temporary_path(path: &Path) -> PathBuf {
    with_suffix(path, ".tmp")
}

/// Where the old content of `path` waits while [`write`] puts the new one in place.
pub(crate) fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

/// Replaces the content of `path` with `content`, creating its folder when needed.
pub(crate) fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = temporary_path(path);
    let written = File::create(&temporary).and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    let backup = backup_path(path);
    let had_file = path.exists();
    if had_file {
        // A backup left by an earlier power loss is older than the file.
        let _ = std::fs::remove_file(&backup);
        if let Err(error) = std::fs::rename(path, &backup) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if had_file {
            let _ = std::fs::rename(&backup, path);
        }
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

/// Opens `path` for reading or, when it is missing, the backup a power loss in [`write`] left.
pub(crate) fn open(path: &Path) -> io::Result<File> {
    match File::open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => File::open(backup_path(path)).map_err(|_| error),
        opened => opened,
    }
}

/// Reads `path` (or its backup, see [`open`]) as text; `None` when neither reads or the text is
/// not UTF-8.
pub(crate) fn read_to_string(path: &Path) -> Option<String> {
    let mut text = String::new();
    io::Read::read_to_string(&mut open(path).ok()?, &mut text).ok()?;
    Some(text)
}

/// Removes `path` with its backup and temporary file; the backup goes first, so that it cannot
/// bring the content back.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    remove_if_present(&backup_path(path))?;
    remove_if_present(&temporary_path(path))?;
    remove_if_present(path)
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_write_replaces_the_file_and_leaves_nothing_else() {
        let dir = folder("replace");
        let path = dir.join("sub").join("a.txt");
        write(&path, b"old").unwrap();
        write(&path, b"new").unwrap();
        assert_eq!(read_to_string(&path).as_deref(), Some("new"));
        assert_eq!(files(&dir.join("sub")), ["a.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every state a power loss can leave during a write reads as the old or the new content.
    #[test]
    fn every_state_of_an_interrupted_write_reads_as_old_or_new() {
        let dir = folder("interrupted");
        let path = dir.join("a.txt");
        let (tmp, bak) = (temporary_path(&path), backup_path(&path));
        let states: [(&[(&Path, &str)], &str); 4] = [
            // The temporary file is being written: the old file is untouched.
            (&[(&path, "old"), (&tmp, "ne")], "old"),
            // The old file moved to the backup.
            (&[(&bak, "old"), (&tmp, "new")], "old"),
            // The new file is in place, the backup not yet removed.
            (&[(&path, "new"), (&bak, "old")], "new"),
            // A first write, the temporary file not yet renamed.
            (&[(&tmp, "new")], ""),
        ];
        for (files, expected) in states {
            for file in [&path, &tmp, &bak] {
                let _ = std::fs::remove_file(file);
            }
            for (file, content) in files {
                std::fs::write(file, content).unwrap();
            }
            assert_eq!(read_to_string(&path).unwrap_or_default(), expected, "{files:?}");
            // The next write starts from any of these states.
            write(&path, b"next").unwrap();
            assert_eq!(read_to_string(&path).as_deref(), Some("next"));
            assert!(!bak.exists() && !tmp.exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let dir = folder("failed");
        let path = dir.join("a.txt");
        write(&path, b"old").unwrap();
        // A folder in the way of the temporary file.
        std::fs::create_dir(temporary_path(&path)).unwrap();
        assert!(write(&path, b"new").is_err());
        assert_eq!(read_to_string(&path).as_deref(), Some("old"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_takes_the_backup_and_the_temporary_file_too() {
        let dir = folder("remove");
        let path = dir.join("a.txt");
        for file in [path.clone(), temporary_path(&path), backup_path(&path)] {
            std::fs::write(file, "x").unwrap();
        }
        remove(&path).unwrap();
        assert!(files(&dir).is_empty());
        // Nothing to remove is not an error.
        remove(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
