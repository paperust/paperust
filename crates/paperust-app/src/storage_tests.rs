//! Every file the reader keeps on the card, written on a card in memory that fails or loses
//! its power at each operation in turn: what reads back afterwards is always the old content or
//! the new one, and the next write works.

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_doc::SourcePos;
use paperust_formats::BookSource;
use paperust_hal::storage::{MemoryStorage, Storage};
use paperust_layout::{BlockStyle, Section, Typesetting};

use crate::book::RenderConfig;
use crate::library::{BookFiles, Bookmark, LastBook, RecentBook, RecentBooks, SavedBookmarks, SavedPosition};
use crate::settings::Settings;

const CARD: &str = "/card";

fn data_root() -> PathBuf {
    Path::new(CARD).join(crate::DATA_DIR)
}

/// A card in memory with its root folder, as mounted.
fn new_card() -> Arc<MemoryStorage> {
    let storage = Arc::new(MemoryStorage::new());
    storage.create_dir_all(Path::new(CARD)).unwrap();
    storage
}

fn as_storage(storage: &Arc<MemoryStorage>) -> Arc<dyn Storage> {
    Arc::clone(storage) as Arc<dyn Storage>
}

/// Writes `old` (unless `None`: no file yet), then `new` with every operation of that write
/// failing once, and with a power cut before every operation of it. A failed write leaves
/// `old`; after a power cut the card reads `old` or `new`; the next write of `new` always
/// works. `save` tells whether it saved.
fn check_durable<T: PartialEq + Debug>(
    old: Option<&T>,
    new: &T,
    save: impl Fn(&Arc<MemoryStorage>, &T) -> bool,
    load: impl Fn(&Arc<MemoryStorage>) -> Option<T>,
) {
    let prepared = || {
        let storage = new_card();
        if let Some(old) = old {
            assert!(save(&storage, old), "the old content is saved");
            assert_eq!(load(&storage).as_ref(), Some(old));
        }
        storage
    };
    let operations = {
        let storage = prepared();
        let before = storage.operations();
        assert!(save(&storage, new));
        assert_eq!(load(&storage).as_ref(), Some(new));
        storage.operations() - before
    };
    assert!(operations > 0);
    for failed in 0..operations {
        let storage = prepared();
        storage.fail_after(failed);
        let saved = save(&storage, new);
        let read = load(&storage);
        if saved {
            assert_eq!(read.as_ref(), Some(new), "operation {failed} of {operations} failed");
        } else {
            assert_eq!(read.as_ref(), old, "operation {failed} of {operations} failed");
        }
    }
    for cut in 0..=operations {
        let storage = prepared();
        storage.cut_power_after(cut);
        save(&storage, new);
        storage.restore_power();
        let read = load(&storage);
        assert!(read.as_ref() == old || read.as_ref() == Some(new), "cut at {cut} of {operations}: {read:?}");
        assert!(save(&storage, new), "cut at {cut} of {operations}: the next write");
        assert_eq!(load(&storage).as_ref(), Some(new), "cut at {cut} of {operations}");
    }
}

fn book(name: &str) -> BookSource {
    BookSource { path: Path::new(CARD).join(name), entry: None }
}

#[test]
fn settings() {
    let old = Settings::default();
    let new = Settings::parse("language=Russian\n");
    assert_ne!(old, new);
    check_durable(
        Some(&old),
        &new,
        |storage, settings| settings.save(&**storage, &data_root()).is_ok(),
        // Defaults when nothing reads: a lost file would read as the old (default) settings.
        |storage| Some(Settings::load(&**storage, &data_root())),
    );
}

#[test]
fn the_last_book() {
    check_durable(
        Some(&book("a.txt")),
        &book("b.txt"),
        |storage, source| LastBook::new(as_storage(storage), &data_root(), Path::new(CARD)).save(source).is_ok(),
        |storage| {
            let path = LastBook::new(as_storage(storage), &data_root(), Path::new(CARD)).stored()?;
            Some(BookSource { path, entry: None })
        },
    );
}

#[test]
fn the_recent_list() {
    let recent = |name: &str, page| RecentBook { source: book(name), title: name.to_string(), page, total: 100 };
    check_durable(
        Some(&vec![recent("a.txt", 3)]),
        &vec![recent("b.txt", 1), recent("a.txt", 4)],
        |storage, books| RecentBooks::new(as_storage(storage), &data_root(), Path::new(CARD)).save(books).is_ok(),
        |storage| Some(RecentBooks::new(as_storage(storage), &data_root(), Path::new(CARD)).load()),
    );
}

#[test]
fn the_reading_statistics() {
    let record = |seconds| crate::stats::Record { seconds, sessions: 1, progress: Some(5), pages: 2 };
    let store =
        |storage: &Arc<MemoryStorage>| crate::stats::Store::new(as_storage(storage), &data_root(), Path::new(CARD));
    check_durable(
        Some(&vec![(book("a.txt"), record(60))]),
        &vec![(book("a.txt"), record(120)), (book("b.txt"), record(5))],
        |storage, records| store(storage).save(records).is_ok(),
        |storage| Some(store(storage).load()),
    );
}

fn book_files(storage: &Arc<MemoryStorage>) -> BookFiles {
    let config = RenderConfig {
        font_id: 1,
        line_compression: 1.0,
        indent_level: 0,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images: false,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::default(),
        css: paperust_formats::CssRules::default(),
    };
    BookFiles::new(as_storage(storage), &data_root(), &book("a.txt"), &config, "")
}

#[test]
fn the_place_in_a_book() {
    check_durable(
        Some(&SourcePos::new(1, 250)),
        &SourcePos::new(0, 7000),
        |storage, pos| book_files(storage).write_position(*pos).is_ok(),
        |storage| match book_files(storage).position()? {
            SavedPosition::At(pos) => Some(pos),
            SavedPosition::Legacy(_) => None,
        },
    );
}

#[test]
fn bookmarks() {
    let mark = |byte, label: &str| Bookmark { pos: SourcePos::new(0, byte), label: label.to_string() };
    check_durable(
        Some(&vec![mark(2, "first")]),
        &vec![mark(2, "first"), mark(9, "second")],
        |storage, marks| book_files(storage).write_bookmarks(marks).is_ok(),
        |storage| match book_files(storage).bookmarks() {
            SavedBookmarks::Current(marks) => Some(marks),
            SavedBookmarks::Legacy(_) => None,
        },
    );
}

#[test]
fn the_chapters_and_the_cache_state() {
    let section = |page, title: &str| Section { page, title: title.to_string() };
    check_durable(
        Some(&vec![section(0, "One")]),
        &vec![section(0, "One"), section(12, "Two")],
        |storage, sections| book_files(storage).write_sections(sections).is_ok(),
        |storage| Some(book_files(storage).sections()),
    );
    check_durable(
        Some(&false),
        &true,
        |storage, complete| book_files(storage).write_cache_state(*complete).is_ok(),
        |storage| book_files(storage).cache_state(),
    );
}

#[test]
fn the_calibre_password() {
    check_durable(
        Some(&b"first".to_vec()),
        &b"second".to_vec(),
        |storage, password| crate::CalibrePassword::save(&**storage, &data_root(), password).is_ok(),
        |storage| Some(crate::CalibrePassword::load(&**storage, &data_root()).as_bytes().to_vec()),
    );
}

#[test]
fn the_wifi_networks() {
    let ssids = |store: &crate::wifi::WifiStore| -> Vec<Vec<u8>> {
        store.credentials().iter().map(|credential| credential.ssid.clone()).collect()
    };
    check_durable(
        Some(&vec![b"home".to_vec()]),
        &vec![b"home".to_vec(), b"work".to_vec()],
        |storage, names| {
            let mut store = crate::wifi::WifiStore::new(as_storage(storage), &data_root());
            store.load();
            let saved = ssids(&store);
            names.iter().filter(|name| !saved.contains(name)).all(|name| store.add(name, b"password"))
        },
        |storage| {
            let mut store = crate::wifi::WifiStore::new(as_storage(storage), &data_root());
            store.load().then(|| ssids(&store))
        },
    );
}

#[test]
fn the_hotspot_password() {
    let new =
        crate::secrets::hotspot_password(&*new_card(), &data_root(), &mut |bytes: &mut [u8]| bytes.fill(7)).unwrap();
    check_durable(
        None,
        &new,
        |storage, _| {
            crate::secrets::hotspot_password(&**storage, &data_root(), &mut |bytes: &mut [u8]| bytes.fill(7)).is_ok()
        },
        |storage| crate::secrets::load_hotspot_password(&**storage, &data_root()),
    );
}

#[test]
fn the_saved_game() {
    use crate::apps::game2048::{Game, Load, load, save};
    let game = |score| {
        let mut cells = [0; 16];
        cells[0] = 1;
        cells[5] = 2;
        Game { cells, score, won_acknowledged: false }
    };
    check_durable(
        Some(&game(4)),
        &game(8),
        |storage, game| save(&**storage, &data_root(), game),
        |storage| match load(&**storage, &data_root()) {
            Load::Loaded(game) => Some(game),
            _ => None,
        },
    );
}

/// The list of imported PapyriX files: the answer removes it, and a power cut leaves the list
/// whole or gone.
#[test]
fn the_list_of_imported_files() {
    let list = "# PapyriX files imported by Paperust\nfile=.papyrix/settings.bin\n";
    let pending = |storage: &Arc<MemoryStorage>| crate::import::pending(&**storage, &data_root());
    let operations = {
        let storage = new_card();
        storage.write_durable(&data_root().join("papyrix-import.txt"), list.as_bytes()).unwrap();
        assert_eq!(pending(&storage), [".papyrix/settings.bin"]);
        let before = storage.operations();
        crate::import::answer(&*storage, Path::new(CARD), &data_root(), false);
        assert!(pending(&storage).is_empty());
        storage.operations() - before
    };
    for cut in 0..=operations {
        let storage = new_card();
        storage.write_durable(&data_root().join("papyrix-import.txt"), list.as_bytes()).unwrap();
        storage.cut_power_after(cut);
        crate::import::answer(&*storage, Path::new(CARD), &data_root(), false);
        storage.restore_power();
        let left = pending(&storage);
        assert!(left.is_empty() || left == [".papyrix/settings.bin"], "cut at {cut}: {left:?}");
        crate::import::answer(&*storage, Path::new(CARD), &data_root(), false);
        assert!(pending(&storage).is_empty());
    }
}

/// The custom sleep image on a card in memory: whatever operation the power is lost at, the
/// next sleep shows a frame that fits, never a part of one.
#[test]
fn the_sleep_frame_and_its_record() {
    let picture = std::fs::read(Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images/jpeg444.jpg")).unwrap();
    let folder = data_root().join(crate::SLEEP_DIR);
    let prepared = || {
        let storage = new_card();
        storage.create_dir_all(&folder).unwrap();
        let mut file = storage.create(&folder.join(crate::SLEEP_IMAGE_FILE)).unwrap();
        std::io::Write::write_all(&mut file, &picture).unwrap();
        // As the web server leaves it: on the card for good.
        file.sync().unwrap();
        drop(file);
        storage
    };
    let frame = |storage: &Arc<MemoryStorage>, may_convert| {
        crate::sleep_image::frame(
            &**storage,
            &data_root(),
            480,
            800,
            paperust_image::MemoryBudget::DEFAULT,
            may_convert,
        )
    };
    let operations = {
        let storage = prepared();
        let before = storage.operations();
        assert!(frame(&storage, true).is_some());
        storage.operations() - before
    };
    let made = |storage: &Arc<MemoryStorage>| storage.read(&folder.join(crate::SLEEP_FRAME_FILE)).unwrap();
    let complete = made(&{
        let storage = prepared();
        frame(&storage, true);
        storage
    });
    for cut in 0..=operations {
        let storage = prepared();
        storage.cut_power_after(cut);
        frame(&storage, true);
        storage.restore_power();
        // A frame shown without converting is a whole one.
        if frame(&storage, false).is_some() {
            assert_eq!(made(&storage), complete, "cut at {cut} of {operations}");
        }
        assert!(frame(&storage, true).is_some(), "cut at {cut} of {operations}");
        assert_eq!(made(&storage), complete, "cut at {cut} of {operations}");
        let record = storage.read_durable_to_string(&folder.join(crate::SLEEP_STAMP_FILE)).unwrap();
        assert!(record.ends_with(" 480x800 122880 2048x3072\nok\n"), "cut at {cut}: {record}");
    }
    // Another screen (the card in another board) makes the frame again, in place of the old one.
    let storage = prepared();
    assert!(frame(&storage, true).is_some());
    assert!(
        crate::sleep_image::frame(&*storage, &data_root(), 100, 100, paperust_image::MemoryBudget::DEFAULT, true)
            .is_some()
    );
    let record = storage.read_durable_to_string(&folder.join(crate::SLEEP_STAMP_FILE)).unwrap();
    assert!(record.ends_with(" 100x100 122880 2048x3072\nok\n"), "{record}");
}

/// The shell reaches the card only through the storage it is given: on a card in memory it
/// moves the data folder of earlier versions there.
#[test]
fn the_shell_starts_on_a_card_in_memory() {
    let storage = new_card();
    let old = Path::new(CARD).join(crate::OLD_DATA_DIR);
    storage.write_durable(&old.join("settings.txt"), b"language=Russian\n").unwrap();
    let _shell = crate::Shell::new(as_storage(&storage), CARD, "test");
    assert_eq!(storage.read(&data_root().join("settings.txt")).as_deref(), Some(&b"language=Russian\n"[..]));
    assert!(!storage.is_dir(&old));
}

/// A card with the PapyriX settings and one Wi-Fi network, on the card for good.
fn papyrix_card() -> Arc<MemoryStorage> {
    let storage = new_card();
    let settings = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/papyrix/settings.bin")).unwrap();
    let wifi = [&[1u8, 1, 4][..], b"home", &[0]].concat();
    storage.create_dir_all(&Path::new(CARD).join(".papyrix")).unwrap();
    for (name, data) in [("settings.bin", settings), ("wifi.bin", wifi)] {
        let mut file = storage.create(&Path::new(CARD).join(".papyrix").join(name)).unwrap();
        std::io::Write::write_all(&mut file, &data).unwrap();
        file.sync().unwrap();
    }
    storage
}

/// What an import leaves: the data folder's settings, networks and list, and every file under
/// the card's `.config`.
#[derive(Debug, PartialEq)]
struct Imported {
    settings: Option<Vec<u8>>,
    wifi: Option<Vec<u8>>,
    pending: Vec<&'static str>,
    files: Vec<PathBuf>,
}

fn imported(storage: &Arc<MemoryStorage>) -> Imported {
    Imported {
        settings: storage.read(&data_root().join("settings.txt")),
        wifi: storage.read(&data_root().join("wifi.txt")),
        pending: crate::import::pending(&**storage, &data_root()),
        files: storage.files().into_iter().filter(|path| path.starts_with("/card/.config")).collect(),
    }
}

/// The one-time import of PapyriX: the data folder, its mark, comes last, so a power loss or a
/// failed operation at any point leaves no data folder (and the next start imports) or the
/// whole import; never a data folder without the settings or the list.
#[test]
fn the_import_of_papyrix() {
    let (operations, complete) = {
        let storage = papyrix_card();
        let before = storage.operations();
        assert!(crate::import::import(&as_storage(&storage), Path::new(CARD)));
        (storage.operations() - before, imported(&storage))
    };
    assert!(complete.settings.is_some() && complete.wifi.is_some());
    assert_eq!(complete.pending, [".papyrix/settings.bin", ".papyrix/wifi.bin"]);
    assert!(complete.files.iter().all(|path| path.starts_with(data_root())), "{:?}", complete.files);
    let interrupted = |storage: &Arc<MemoryStorage>, label: &str| {
        if storage.is_dir(&data_root()) {
            assert_eq!(imported(storage), complete, "{label}: a data folder holds the whole import");
            assert!(!crate::import::import(&as_storage(storage), Path::new(CARD)), "{label}: imported once");
        } else {
            // The next start imports.
            assert!(crate::import::import(&as_storage(storage), Path::new(CARD)), "{label}");
        }
        assert_eq!(imported(storage), complete, "{label}");
    };
    for cut in 0..=operations {
        let storage = papyrix_card();
        storage.cut_power_after(cut);
        crate::import::import(&as_storage(&storage), Path::new(CARD));
        storage.restore_power();
        interrupted(&storage, &format!("cut at {cut} of {operations}"));
    }
    for failed in 0..operations {
        let storage = papyrix_card();
        storage.fail_after(failed);
        crate::import::import(&as_storage(&storage), Path::new(CARD));
        interrupted(&storage, &format!("operation {failed} of {operations} failed"));
    }
    // A card whose data folder is there imports nothing, whatever PapyriX left.
    let storage = papyrix_card();
    storage.create_dir_all(&data_root()).unwrap();
    assert!(!crate::import::import(&as_storage(&storage), Path::new(CARD)));
    assert!(storage.read(&data_root().join("settings.txt")).is_none());
}
