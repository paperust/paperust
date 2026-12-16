use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-storage-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(storage: &dyn Storage, dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    storage
        .list(dir, &mut |name, _| {
            names.push(name.to_string_lossy().into_owned());
            ControlFlow::Continue(())
        })
        .unwrap();
    names.sort();
    names
}

fn text(storage: &dyn Storage, path: &Path) -> Option<String> {
    storage.read_durable_to_string(path).ok()
}

#[test]
fn a_write_replaces_the_file_and_leaves_nothing_else() {
    let dir = folder("replace");
    let path = dir.join("sub").join("a.txt");
    StdStorage.write_durable(&path, b"old").unwrap();
    StdStorage.write_durable(&path, b"new").unwrap();
    assert_eq!(text(&StdStorage, &path).as_deref(), Some("new"));
    assert_eq!(names(&StdStorage, &dir.join("sub")), ["a.txt"]);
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
        assert_eq!(text(&StdStorage, &path).unwrap_or_default(), expected, "{files:?}");
        // The next write starts from any of these states.
        StdStorage.write_durable(&path, b"next").unwrap();
        assert_eq!(text(&StdStorage, &path).as_deref(), Some("next"));
        assert!(!bak.exists() && !tmp.exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_write_keeps_the_old_file() {
    let dir = folder("failed");
    let path = dir.join("a.txt");
    StdStorage.write_durable(&path, b"old").unwrap();
    // A folder in the way of the temporary file.
    std::fs::create_dir(temporary_path(&path)).unwrap();
    assert!(StdStorage.write_durable(&path, b"new").is_err());
    assert_eq!(text(&StdStorage, &path).as_deref(), Some("old"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remove_takes_the_backup_and_the_temporary_file_too() {
    let dir = folder("remove");
    let path = dir.join("a.txt");
    for file in [path.clone(), temporary_path(&path), backup_path(&path)] {
        std::fs::write(file, "x").unwrap();
    }
    StdStorage.remove_durable(&path).unwrap();
    assert!(names(&StdStorage, &dir).is_empty());
    // Nothing to remove is not an error.
    StdStorage.remove_durable(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_std_storage_tells_files_from_folders() {
    let dir = folder("kinds");
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.txt"), "abc").unwrap();
    let mut seen = Vec::new();
    StdStorage
        .list(&dir, &mut |name, kind| {
            seen.push((name.to_string_lossy().into_owned(), kind));
            ControlFlow::Continue(())
        })
        .unwrap();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(seen, [("a.txt".to_string(), Kind::File), ("sub".to_string(), Kind::Dir)]);
    let meta = StdStorage.metadata(&dir.join("a.txt")).unwrap();
    assert_eq!((meta.kind, meta.len), (Kind::File, 3));
    assert!(meta.modified.is_some());
    assert!(StdStorage.is_dir(&dir.join("sub")) && !StdStorage.is_file(&dir.join("sub")));
    assert!(!StdStorage.try_exists(&dir.join("none")).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A card with `/card/a.txt` holding `old`, when `old` is given.
fn card(old: Option<&str>) -> (MemoryStorage, PathBuf) {
    let storage = MemoryStorage::new();
    let path = PathBuf::from("/card/data/a.txt");
    storage.create_dir_all(Path::new("/card")).unwrap();
    if let Some(old) = old {
        storage.write_durable(&path, old.as_bytes()).unwrap();
    }
    (storage, path)
}

/// The operations of one durable write onto `old`.
fn operations_of_a_write(old: Option<&str>) -> usize {
    let (storage, path) = card(old);
    let before = storage.operations();
    storage.write_durable(&path, b"new").unwrap();
    storage.operations() - before
}

/// A power cut before every operation of a write, the first one or a replacement, leaves the
/// old or the new content, and the next write starts cleanly from what it left.
#[test]
fn a_power_cut_anywhere_in_a_write_leaves_the_old_or_the_new_content() {
    for old in [None, Some("old")] {
        let count = operations_of_a_write(old);
        assert!(count >= 6, "{count}");
        let mut seen_new = false;
        for cut in 0..=count {
            let (storage, path) = card(old);
            storage.cut_power_after(cut);
            let result = storage.write_durable(&path, b"new");
            // A cut at the last operation, the removal of the backup, is not seen.
            assert!(result.is_ok() || cut < count, "cut {cut} of {count}");
            storage.restore_power();
            let read = text(&storage, &path);
            match read.as_deref() {
                Some("new") => seen_new = true,
                other => assert_eq!(other, old, "cut {cut} of {count}"),
            }
            storage.write_durable(&path, b"next").unwrap();
            assert_eq!(text(&storage, &path).as_deref(), Some("next"));
            assert_eq!(storage.files(), std::slice::from_ref(&path), "cut {cut} of {count}");
        }
        assert!(seen_new);
    }
}

/// Between the write of the temporary file and its rename: the old file waits as the backup,
/// the temporary file is complete, and the reader takes the backup.
#[test]
fn a_power_cut_between_the_temporary_file_and_the_rename_reads_the_backup() {
    let (storage, path) = card(Some("old"));
    let count = operations_of_a_write(Some("old"));
    // The last two operations are the rename into place and the removal of the backup.
    storage.cut_power_after(count - 2);
    assert!(storage.write_durable(&path, b"new").is_err());
    storage.restore_power();
    assert_eq!(storage.read(&path), None);
    assert_eq!(storage.read(&backup_path(&path)).as_deref(), Some(&b"old"[..]));
    assert_eq!(storage.read(&temporary_path(&path)).as_deref(), Some(&b"new"[..]));
    assert_eq!(text(&storage, &path).as_deref(), Some("old"));
}

/// A write not yet synced is lost in a power cut: the temporary file is empty then, and the
/// old content stays.
#[test]
fn a_power_cut_before_the_sync_loses_the_temporary_content() {
    let (storage, path) = card(Some("old"));
    // Creating, writing, then the sync.
    storage.cut_power_after(3);
    assert!(storage.write_durable(&path, b"new").is_err());
    storage.restore_power();
    assert_eq!(storage.read(&temporary_path(&path)).as_deref(), Some(&b""[..]));
    assert_eq!(text(&storage, &path).as_deref(), Some("old"));
}

/// Any one operation that fails leaves the old content with an error, or the new one.
#[test]
fn a_failed_operation_leaves_the_old_content_or_the_new_one() {
    let count = operations_of_a_write(Some("old"));
    for failed in 0..count {
        let (storage, path) = card(Some("old"));
        storage.fail_after(failed);
        let result = storage.write_durable(&path, b"new");
        let expected = if result.is_ok() { "new" } else { "old" };
        assert_eq!(text(&storage, &path).as_deref(), Some(expected), "failed {failed}: {result:?}");
        assert!(storage.read(&temporary_path(&path)).is_none(), "failed {failed}");
    }
}

#[test]
fn a_full_card_refuses_the_write_and_keeps_the_old_file() {
    let (storage, path) = card(Some("old"));
    storage.set_free_space(Some(2));
    let error = storage.write_durable(&path, b"new").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert_eq!(text(&storage, &path).as_deref(), Some("old"));
    assert_eq!(storage.files(), std::slice::from_ref(&path));
    storage.set_free_space(Some(3));
    storage.write_durable(&path, b"new").unwrap();
    assert_eq!(text(&storage, &path).as_deref(), Some("new"));
}

#[test]
fn a_durable_read_falls_back_to_the_backup_only_when_the_file_is_missing() {
    let (storage, path) = card(None);
    storage.create_dir_all(path.parent().unwrap()).unwrap();
    let write = |path: &Path, content: &str| storage.create(path).unwrap().write_all(content.as_bytes()).unwrap();
    write(&backup_path(&path), "backup");
    assert_eq!(text(&storage, &path).as_deref(), Some("backup"));
    write(&path, "file");
    assert_eq!(text(&storage, &path).as_deref(), Some("file"));
    storage.remove_durable(&path).unwrap();
    assert!(storage.files().is_empty());
    assert_eq!(storage.read_durable_to_string(&path).unwrap_err().kind(), io::ErrorKind::NotFound);
    storage.remove_durable(&path).unwrap();
}

#[test]
fn the_memory_card_keeps_the_rules_of_fat() {
    let storage = MemoryStorage::new();
    let (a, b) = (Path::new("/card/a"), Path::new("/card/b"));
    assert_eq!(storage.create(a).err().map(|error| error.kind()), Some(io::ErrorKind::NotFound));
    storage.create_dir_all(Path::new("/card/old/sub")).unwrap();
    storage.create(a).unwrap().write_all(b"a").unwrap();
    storage.create(b).unwrap().write_all(b"bb").unwrap();
    assert_eq!(storage.rename(a, b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(storage.metadata(b).unwrap().len, 2);
    storage.create(Path::new("/card/old/sub/c")).unwrap().write_all(b"c").unwrap();
    assert_eq!(storage.remove_dir(Path::new("/card/old")).unwrap_err().kind(), io::ErrorKind::DirectoryNotEmpty);
    storage.rename(Path::new("/card/old"), Path::new("/card/new")).unwrap();
    assert_eq!(storage.read(Path::new("/card/new/sub/c")).as_deref(), Some(&b"c"[..]));
    assert!(storage.is_dir(Path::new("/card/new/sub")) && !storage.is_dir(Path::new("/card/old")));
    assert_eq!(names(&storage, Path::new("/card")), ["a", "b", "new"]);
    let mut first = None;
    storage
        .list(Path::new("/card"), &mut |name, kind| {
            first = Some((name.to_os_string(), kind));
            ControlFlow::Break(())
        })
        .unwrap();
    assert_eq!(first, Some(("a".into(), Kind::File)));
    let mut content = String::new();
    storage.open(b).unwrap().read_to_string(&mut content).unwrap();
    assert_eq!(content, "bb");
    let later = storage.metadata(b).unwrap().modified;
    assert!(later > storage.metadata(a).unwrap().modified);
    storage.remove_file(Path::new("/card/new/sub/c")).unwrap();
    storage.remove_dir(Path::new("/card/new/sub")).unwrap();
    assert_eq!(names(&storage, Path::new("/card/new")), Vec::<String>::new());
}
