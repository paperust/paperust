//! File browser: folders, books and zip archives of the SD card.
//!
//! A zip archive named after a book format (`novel.fb2.zip`, `notes.md.zip`, `story.txt.zip`,
//! `book.fbz`) opens as a book when it holds exactly one file of that format. Any other
//! archive opens like a folder.
//!
//! The top of the library (the books folder, or the card) starts with `Recent`, the books opened last, when there are any.

use std::fmt::Write;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_formats::{BookSource, FileKind, Format, ZipArchive, ZipLimits, single_book};
use paperust_gfx::Canvas;
use paperust_hal::storage::{Kind, Storage};
use paperust_ui::{ListState, Row, RowSource, Theme};

use crate::library::{RecentBook, RecentBooks};
use crate::strings::{Language, Text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    /// The list of recent books, first at the root.
    Recent,
    Parent,
    Folder,
    /// A zip archive in a folder of the card.
    Archive,
    Book,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub kind: EntryKind,
    pub name: String,
}

/// What opening the selected entry leads to.
pub enum Opened {
    /// The browser moved to another folder or into an archive.
    Folder,
    /// A book to read.
    Book(BookSource),
    /// The entry could not be opened.
    Failed(crate::error::AppError),
    Nothing,
}

/// Where the browser is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Location {
    /// A folder of the card.
    Folder(PathBuf),
    /// Inside a zip archive; `prefix` is the folder inside it, empty or ending with `/`.
    Archive { zip: PathBuf, prefix: String },
    /// The recent books.
    Recent,
}

pub struct Browser {
    storage: Arc<dyn Storage>,
    /// The card; the recent books are stored relative to it.
    sd_root: PathBuf,
    /// The top of the library: the books folder of the settings, or the card.
    root: PathBuf,
    location: Location,
    entries: Vec<Entry>,
    list: ListState,
    recent_books: RecentBooks,
    /// The books of the recent list while it is shown, in the order of its rows after `..`.
    recent: Vec<RecentBook>,
    /// Archives are opened within these.
    zip: ZipLimits,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name == "__MACOSX"
}

impl Browser {
    /// `data_root` holds the recent list.
    /// A browser of the whole card.
    #[cfg(test)]
    pub fn new(root: &Path, data_root: &Path) -> Self {
        Self::with_library(Arc::new(paperust_hal::storage::StdStorage), root, root, data_root)
    }

    /// A browser whose top is `library`, a folder of the card at `sd_root`.
    pub fn with_library(storage: Arc<dyn Storage>, sd_root: &Path, library: &Path, data_root: &Path) -> Self {
        let root = library;
        let mut browser = Self {
            sd_root: sd_root.to_path_buf(),
            root: root.to_path_buf(),
            location: Location::Folder(root.to_path_buf()),
            entries: Vec::new(),
            list: ListState::default(),
            recent_books: RecentBooks::new(Arc::clone(&storage), data_root, sd_root),
            storage,
            recent: Vec::new(),
            zip: ZipLimits::DEFAULT,
        };
        browser.reload();
        browser
    }

    /// Opens archives within `zip` ([`ZipLimits::DEFAULT`] unless set); one beyond them opens
    /// neither as a book nor as a folder.
    pub fn set_zip_limits(&mut self, zip: ZipLimits) {
        self.zip = zip;
        self.recent_books.set_zip_limits(zip);
    }

    #[cfg(test)]
    pub(crate) fn zip_limits(&self) -> ZipLimits {
        self.zip
    }

    fn folder_entries(storage: &dyn Storage, dir: &Path) -> Vec<Entry> {
        let mut entries = Vec::new();
        let _ = storage.list(dir, &mut |name, kind| {
            let name = name.to_string_lossy();
            if is_hidden(&name) {
                return ControlFlow::Continue(());
            }
            let kind = if kind == Kind::Dir {
                Some(EntryKind::Folder)
            } else {
                FileKind::of_name(&name).map(|kind| match kind {
                    FileKind::Book(_) | FileKind::ZippedBook(_) => EntryKind::Book,
                    FileKind::Archive => EntryKind::Archive,
                })
            };
            if let Some(kind) = kind {
                entries.push(Entry { kind, name: name.into_owned() });
            }
            ControlFlow::Continue(())
        });
        entries
    }

    /// The folders and books directly under `prefix` in an archive.
    fn archive_entries(zip: &Path, limits: ZipLimits, prefix: &str) -> Vec<Entry> {
        let Ok(archive) = ZipArchive::open_with(zip, limits) else { return Vec::new() };
        let mut entries: Vec<Entry> = Vec::new();
        for entry in archive.entries().map_while(Result::ok) {
            let Some(rest) = entry.name.strip_prefix(prefix) else { continue };
            let (name, kind) = match rest.split_once('/') {
                Some((folder, _)) => (folder, EntryKind::Folder),
                None if Format::of_name(rest).is_some() => (rest, EntryKind::Book),
                None => continue,
            };
            if name.is_empty() || is_hidden(name) {
                continue;
            }
            let entry = Entry { kind, name: name.to_string() };
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
        entries
    }

    /// Lists the current location: folders first, then archives, then books, each by name; the
    /// recent books newest first.
    fn reload(&mut self) {
        self.recent.clear();
        let (mut entries, at_root) = match &self.location {
            Location::Folder(dir) => (Self::folder_entries(&*self.storage, dir), *dir == self.root),
            Location::Archive { zip, prefix } => (Self::archive_entries(zip, self.zip, prefix), false),
            Location::Recent => {
                self.recent = self.recent_books.present();
                let books = self.recent.iter().map(|book| Entry { kind: EntryKind::Book, name: book.title.clone() });
                (books.collect(), false)
            }
        };
        if self.location != Location::Recent {
            entries.sort();
        }
        if at_root && !self.recent_books.load().is_empty() {
            entries.insert(0, Entry { kind: EntryKind::Recent, name: String::new() });
        }
        if !at_root {
            entries.insert(0, Entry { kind: EntryKind::Parent, name: "..".to_string() });
        }
        self.entries = entries;
        self.list = ListState::default();
    }

    /// The top of the library.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Lists the root or the recent books again after a book was left, as the recent list has
    /// changed, keeping the selected row and the scroll. Other locations stay as they were.
    pub fn refresh(&mut self) {
        let at_root = self.location == Location::Folder(self.root.clone());
        if !at_root && self.location != Location::Recent {
            return;
        }
        let selected = self.entries.get(self.list.selected).cloned();
        let list = std::mem::take(&mut self.list);
        self.reload();
        if let Some(index) = selected.and_then(|selected| self.entries.iter().position(|entry| *entry == selected)) {
            self.list = list;
            self.list.selected = index;
        }
    }

    fn select(&mut self, name: Option<&str>) {
        if let Some(index) = self.entries.iter().position(|entry| Some(entry.name.as_str()) == name) {
            self.list.selected = index;
        }
    }

    /// Moves the selection by one row, wrapping around. Returns false if nothing changed.
    /// The selected row.
    #[cfg(test)]
    pub fn selected(&self) -> usize {
        self.list.selected
    }

    /// The names of the rows; the recent list's row is empty.
    #[cfg(test)]
    pub fn row_names(&self) -> Vec<String> {
        self.entries.iter().map(|entry| entry.name.clone()).collect()
    }

    pub fn step(&mut self, down: bool) -> bool {
        self.list.step(down, self.entries.len())
    }

    /// Selects the row drawn at a height of the screen. Returns false if there is none.
    pub fn select_at(&mut self, y: i32) -> bool {
        let row = self.list.row_at(y);
        if let Some(row) = row {
            self.list.selected = row;
        }
        row.is_some()
    }

    /// Scrolls by one screenful. Returns false at the end of the list.
    pub fn page(&mut self, down: bool) -> bool {
        self.list.page(down)
    }

    /// Goes one level up, if there is one. Returns false at the top of the library.
    pub fn go_up(&mut self) -> bool {
        let below_top = self.entries.iter().any(|entry| entry.kind == EntryKind::Parent);
        if below_top {
            self.open_parent();
        }
        below_top
    }

    /// Goes one level up and selects the place the browser came from.
    fn open_parent(&mut self) {
        let came_from = match &mut self.location {
            Location::Folder(dir) => {
                let name = dir.file_name().map(|name| name.to_string_lossy().into_owned());
                dir.pop();
                name
            }
            Location::Archive { zip, prefix } if prefix.is_empty() => {
                let name = zip.file_name().map(|name| name.to_string_lossy().into_owned());
                let parent = zip.parent().map(Path::to_path_buf).unwrap_or_else(|| self.root.clone());
                self.location = Location::Folder(parent);
                name
            }
            Location::Recent => {
                self.location = Location::Folder(self.root.clone());
                self.reload();
                self.list.selected = 0;
                return;
            }
            Location::Archive { prefix, .. } => {
                // Drop the last folder of the prefix: "a/b/" becomes "a/".
                let trimmed = prefix.trim_end_matches('/');
                let (parent, name) = match trimmed.rsplit_once('/') {
                    Some((parent, name)) => (format!("{parent}/"), name.to_string()),
                    None => (String::new(), trimmed.to_string()),
                };
                *prefix = parent;
                Some(name)
            }
        };
        self.reload();
        self.select(came_from.as_deref());
    }

    /// Opens a zip file of the card: as a book if it is named after a format and holds exactly
    /// one file of it, otherwise as a folder.
    fn open_zip(&mut self, zip: PathBuf, expected: Option<Format>) -> Opened {
        let archive = match ZipArchive::open_with(&zip, self.zip) {
            Ok(archive) => archive,
            Err(error) => return Opened::Failed(crate::error::AppError::Archive(error)),
        };
        let single = expected.map(|format| single_book(&archive, format)).transpose();
        match single {
            Ok(Some(Some(entry))) => return Opened::Book(BookSource::zip_entry(zip, entry.name)),
            Ok(_) => {}
            Err(error) => return Opened::Failed(crate::error::AppError::Archive(error)),
        }
        self.location = Location::Archive { zip, prefix: String::new() };
        self.reload();
        Opened::Folder
    }

    /// Shows the top of the library.
    pub fn show_root(&mut self) {
        self.location = Location::Folder(self.root.clone());
        self.reload();
    }

    pub fn open_selected(&mut self) -> Opened {
        let Some(entry) = self.entries.get(self.list.selected).cloned() else { return Opened::Nothing };
        if entry.kind == EntryKind::Parent {
            self.open_parent();
            return Opened::Folder;
        }
        if entry.kind == EntryKind::Recent {
            self.location = Location::Recent;
            self.reload();
            // The newest book, after `..`.
            self.list.selected = usize::from(self.entries.len() > 1);
            return Opened::Folder;
        }
        match self.location.clone() {
            Location::Recent => {
                let book = self.list.selected.checked_sub(1).and_then(|index| self.recent.get(index));
                book.map_or(Opened::Nothing, |book| Opened::Book(book.source.clone()))
            }
            Location::Folder(dir) => {
                let path = dir.join(&entry.name);
                match (entry.kind, FileKind::of_name(&entry.name)) {
                    (EntryKind::Folder, _) => {
                        self.location = Location::Folder(path);
                        self.reload();
                        Opened::Folder
                    }
                    (_, Some(FileKind::Book(_))) => Opened::Book(BookSource::file(path)),
                    (_, Some(FileKind::ZippedBook(format))) => self.open_zip(path, Some(format)),
                    (_, Some(FileKind::Archive)) => self.open_zip(path, None),
                    _ => Opened::Nothing,
                }
            }
            Location::Archive { zip, prefix } => match entry.kind {
                EntryKind::Folder => {
                    self.location = Location::Archive { zip, prefix: format!("{prefix}{}/", entry.name) };
                    self.reload();
                    Opened::Folder
                }
                _ => Opened::Book(BookSource::zip_entry(zip, format!("{prefix}{}", entry.name))),
            },
        }
    }

    /// The current location relative to the card, for the title.
    fn title(&self, language: Language) -> String {
        let relative = |path: &Path| path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().into_owned();
        let title = match &self.location {
            Location::Folder(dir) => relative(dir),
            Location::Archive { zip, prefix } => format!("{}/{}", relative(zip), prefix.trim_end_matches('/')),
            Location::Recent => return Text::Recent.get(language).to_string(),
        };
        let title = title.trim_end_matches('/');
        // The top of a books folder is named after it.
        let top =
            self.root.strip_prefix(&self.sd_root).map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
        match (top.is_empty(), title.is_empty()) {
            (true, true) => Text::SdCard.get(language).to_string(),
            (false, true) => top,
            (true, false) => title.to_string(),
            (false, false) => format!("{top}/{title}"),
        }
    }

    pub fn draw(&mut self, canvas: &mut Canvas, theme: &Theme, footer: &str, language: Language) {
        let hint = format!("{footer}    {}", Text::HintOpen.get(language));
        let title = self.title(language);
        let rows =
            EntryRows { entries: &self.entries, recent: self.shows_recent().then_some(&self.recent[..]), language };
        self.list.draw(canvas, theme, &title, &rows, Text::EmptyFolder.get(language), &hint);
    }

    fn shows_recent(&self) -> bool {
        self.location == Location::Recent
    }
}

/// The rows of the browser: the entries of its location, a folder with `/` after its name, a
/// recent book with the page it was left on.
struct EntryRows<'a> {
    entries: &'a [Entry],
    /// The recent books when they are listed, in the order of the rows after `..`.
    recent: Option<&'a [RecentBook]>,
    language: Language,
}

impl RowSource for EntryRows<'_> {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(entry) = self.entries.get(index) else { return };
        let (label, note) = (&mut row.label, &mut row.note);
        match entry.kind {
            EntryKind::Recent => {
                label.push_str(Text::Recent.get(self.language));
                label.push('/');
            }
            EntryKind::Folder | EntryKind::Archive => {
                label.push_str(&entry.name);
                label.push('/');
            }
            EntryKind::Parent | EntryKind::Book => {
                label.push_str(&entry.name);
                // The page the book was left on, of how many once that is known.
                let book = self.recent.and_then(|recent| recent.get(index.checked_sub(1)?));
                if let (EntryKind::Book, Some(book)) = (entry.kind, book) {
                    let _ = if book.total > 0 {
                        write!(note, "{} / {}", book.page, book.total)
                    } else {
                        write!(note, "{}", book.page)
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(name: &str) -> PathBuf {
        PathBuf::from(concat!(env!("PAPERUST_FORMATS_DIR"), "/testdata/books")).join(name)
    }

    fn card(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-browser-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Книги/Сборник")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::write(root.join("b.TXT"), "b").unwrap();
        std::fs::write(root.join("a.txt"), "a").unwrap();
        std::fs::write(root.join("cover.jpg"), "x").unwrap();
        std::fs::write(root.join("c.fb2"), "<FictionBook/>").unwrap();
        std::fs::write(root.join("Книги/роман.txt"), "текст").unwrap();
        for archive in ["library.zip", "reference.fb2.zip", "features.md.zip", "reference.txt.zip", "two.txt.zip"] {
            std::fs::copy(reference(archive), root.join("Книги/Сборник").join(archive)).unwrap();
        }
        root
    }

    fn names(browser: &Browser) -> Vec<&str> {
        browser.entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    fn open(browser: &mut Browser, name: &str) -> Opened {
        browser.select(Some(name));
        assert_eq!(browser.entries[browser.list.selected].name, name, "{name} is listed");
        browser.open_selected()
    }

    #[test]
    fn lists_folders_then_books() {
        let root = card("list");
        let browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        assert_eq!(names(&browser), ["Книги", "a.txt", "b.TXT", "c.fb2"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn enters_folders_and_comes_back_to_the_same_row() {
        let root = card("navigate");
        let mut browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        assert!(matches!(browser.open_selected(), Opened::Folder));
        assert_eq!(names(&browser), ["..", "Сборник", "роман.txt"]);
        assert!(browser.step(false));
        assert_eq!(browser.list.selected, 2, "moving up from the first row wraps to the last");
        match browser.open_selected() {
            Opened::Book(source) => assert_eq!(source, BookSource::file(root.join("Книги/роман.txt"))),
            _ => panic!("a book opens for reading"),
        }
        browser.step(true);
        assert!(matches!(browser.open_selected(), Opened::Folder));
        assert_eq!(names(&browser), ["Книги", "a.txt", "b.TXT", "c.fb2"]);
        assert_eq!(browser.list.selected, 0, "the folder we left is selected");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn archives_named_after_a_format_open_as_books() {
        let root = card("zipped");
        let mut browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        open(&mut browser, "Книги");
        open(&mut browser, "Сборник");
        // Archives without a format in the name come first, like folders.
        assert_eq!(
            names(&browser),
            ["..", "library.zip", "features.md.zip", "reference.fb2.zip", "reference.txt.zip", "two.txt.zip"]
        );
        let dir = root.join("Книги/Сборник");
        for (archive, entry) in [
            ("reference.fb2.zip", "reference.fb2"),
            ("features.md.zip", "docs/features.md"),
            ("reference.txt.zip", "reference.txt"),
        ] {
            match open(&mut browser, archive) {
                Opened::Book(source) => assert_eq!(source, BookSource::zip_entry(dir.join(archive), entry)),
                _ => panic!("{archive} opens as a book"),
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn other_archives_open_as_folders() {
        let root = card("archive");
        let mut browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        open(&mut browser, "Книги");
        open(&mut browser, "Сборник");

        // Two text files: not a single book, so the archive is a folder.
        assert!(matches!(open(&mut browser, "two.txt.zip"), Opened::Folder));
        assert_eq!(names(&browser), ["..", "first.txt", "second.txt"]);
        assert_eq!(browser.title(Language::English), "Книги/Сборник/two.txt.zip");
        assert!(matches!(open(&mut browser, ".."), Opened::Folder));
        assert_eq!(browser.entries[browser.list.selected].name, "two.txt.zip");

        assert!(matches!(open(&mut browser, "library.zip"), Opened::Folder));
        // Files that are not books and service folders are not listed.
        assert_eq!(names(&browser), ["..", "Лорем", "reference.fb2"]);
        assert!(matches!(open(&mut browser, "Лорем"), Opened::Folder));
        assert_eq!(names(&browser), ["..", "Ипсум", "reference.txt"]);
        assert!(matches!(open(&mut browser, "Ипсум"), Opened::Folder));
        assert_eq!(browser.title(Language::English), "Книги/Сборник/library.zip/Лорем/Ипсум");
        let zip = root.join("Книги/Сборник/library.zip");
        match open(&mut browser, "features.md") {
            Opened::Book(source) => assert_eq!(source, BookSource::zip_entry(&zip, "Лорем/Ипсум/features.md")),
            _ => panic!("a book inside the archive opens"),
        }
        // Back out, level by level, landing on the row we came from each time.
        for expected in ["Ипсум", "Лорем", "library.zip"] {
            assert!(matches!(open(&mut browser, ".."), Opened::Folder));
            assert_eq!(browser.entries[browser.list.selected].name, expected);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_archive_beyond_the_limits_of_the_board_does_not_open() {
        let root = card("limits");
        let mut browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        open(&mut browser, "Книги");
        open(&mut browser, "Сборник");
        // Two entries: within the default limits, beyond those of a board that takes one.
        assert!(matches!(open(&mut browser, "two.txt.zip"), Opened::Folder));
        assert!(matches!(open(&mut browser, ".."), Opened::Folder));
        browser.set_zip_limits(ZipLimits { max_entries: 1, ..ZipLimits::DEFAULT });
        assert!(matches!(open(&mut browser, "two.txt.zip"), Opened::Failed(_)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_damaged_archive_reports_an_error() {
        let root = card("damaged");
        std::fs::write(root.join("broken.zip"), "not a zip").unwrap();
        let mut browser = Browser::new(&root, &root.join(crate::DATA_DIR));
        assert!(matches!(open(&mut browser, "broken.zip"), Opened::Failed(_)));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
