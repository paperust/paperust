//! File browser: folders, books and zip archives of the SD card.
//!
//! A zip archive named after a book format (`novel.fb2.zip`, `notes.md.zip`, `story.txt.zip`,
//! `book.fbz`) opens as a book when it holds exactly one file of that format. Any other
//! archive opens like a folder.

use std::path::{Path, PathBuf};

use paperust_fonts::{Style, builtin};
use paperust_formats::{BookSource, FileKind, Format, ZipArchive, single_book};
use paperust_gfx::Renderer;
use paperust_platform::Color;

const MARGIN: i32 = 12;
const ROW_PADDING: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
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
    Failed(String),
    Nothing,
}

/// Where the browser is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Location {
    /// A folder of the card.
    Folder(PathBuf),
    /// Inside a zip archive; `prefix` is the folder inside it, empty or ending with `/`.
    Archive { zip: PathBuf, prefix: String },
}

pub struct Browser {
    root: PathBuf,
    location: Location,
    entries: Vec<Entry>,
    selected: usize,
    /// First visible row.
    top: usize,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name == "__MACOSX"
}

impl Browser {
    pub fn new(root: &Path) -> Self {
        let mut browser = Self {
            root: root.to_path_buf(),
            location: Location::Folder(root.to_path_buf()),
            entries: Vec::new(),
            selected: 0,
            top: 0,
        };
        browser.reload();
        browser
    }

    fn folder_entries(dir: &Path) -> Vec<Entry> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                if is_hidden(&name) {
                    return None;
                }
                let kind = if entry.metadata().ok()?.is_dir() {
                    EntryKind::Folder
                } else {
                    match FileKind::of_name(&name)? {
                        FileKind::Book(_) | FileKind::ZippedBook(_) => EntryKind::Book,
                        FileKind::Archive => EntryKind::Archive,
                    }
                };
                Some(Entry { kind, name })
            })
            .collect()
    }

    /// The folders and books directly under `prefix` in an archive.
    fn archive_entries(zip: &Path, prefix: &str) -> Vec<Entry> {
        let Ok(archive) = ZipArchive::open(zip) else { return Vec::new() };
        let mut entries: Vec<Entry> = Vec::new();
        for entry in archive.entries() {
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

    /// Lists the current location: folders first, then archives, then books, each by name.
    fn reload(&mut self) {
        let (mut entries, at_root) = match &self.location {
            Location::Folder(dir) => (Self::folder_entries(dir), *dir == self.root),
            Location::Archive { zip, prefix } => (Self::archive_entries(zip, prefix), false),
        };
        entries.sort();
        if !at_root {
            entries.insert(0, Entry { kind: EntryKind::Parent, name: "..".to_string() });
        }
        self.entries = entries;
        self.selected = 0;
        self.top = 0;
    }

    fn select(&mut self, name: Option<&str>) {
        if let Some(index) = self.entries.iter().position(|entry| Some(entry.name.as_str()) == name) {
            self.selected = index;
        }
    }

    /// Moves the selection by one row, wrapping around. Returns false if nothing changed.
    pub fn step(&mut self, down: bool) -> bool {
        if self.entries.len() < 2 {
            return false;
        }
        let count = self.entries.len();
        self.selected = if down { (self.selected + 1) % count } else { (self.selected + count - 1) % count };
        true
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
        let archive = match ZipArchive::open(&zip) {
            Ok(archive) => archive,
            Err(error) => return Opened::Failed(format!("cannot open the archive: {error}")),
        };
        if let Some(entry) = expected.and_then(|format| single_book(&archive, format)) {
            return Opened::Book(BookSource::zip_entry(zip, entry.name.clone()));
        }
        self.location = Location::Archive { zip, prefix: String::new() };
        self.reload();
        Opened::Folder
    }

    pub fn open_selected(&mut self) -> Opened {
        let Some(entry) = self.entries.get(self.selected).cloned() else { return Opened::Nothing };
        if entry.kind == EntryKind::Parent {
            self.open_parent();
            return Opened::Folder;
        }
        match self.location.clone() {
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
    fn title(&self) -> String {
        let relative = |path: &Path| path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().into_owned();
        let title = match &self.location {
            Location::Folder(dir) => relative(dir),
            Location::Archive { zip, prefix } => format!("{}/{}", relative(zip), prefix.trim_end_matches('/')),
        };
        let title = title.trim_end_matches('/');
        if title.is_empty() { "SD card".to_string() } else { title.to_string() }
    }

    pub fn draw(&mut self, renderer: &mut Renderer, footer: &str) {
        renderer.clear_screen(Color::White);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());

        let mut y = MARGIN;
        renderer.draw_text(builtin::UI, MARGIN, y, self.title(), true, Style::Bold);
        y += renderer.line_height(builtin::UI) + 4;
        renderer.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, Color::Black);
        y += 8;

        let footer_height = renderer.line_height(builtin::SMALL) + MARGIN;
        let row_height = renderer.line_height(builtin::UI) + ROW_PADDING;
        let visible = (((height - footer_height - y) / row_height).max(1)) as usize;
        // Scroll just enough to keep the selection visible.
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }

        if self.entries.is_empty() {
            renderer.draw_text(builtin::UI, MARGIN, y, "No folders or books here", true, Style::Regular);
        }
        for (index, entry) in self.entries.iter().enumerate().skip(self.top).take(visible) {
            let selected = index == self.selected;
            if selected {
                renderer.fill_rect(MARGIN / 2, y, width - MARGIN, row_height, Color::Black);
            }
            let label = match entry.kind {
                EntryKind::Folder | EntryKind::Archive => format!("{}/", entry.name),
                EntryKind::Parent | EntryKind::Book => entry.name.clone(),
            };
            renderer.draw_text(builtin::UI, MARGIN, y + ROW_PADDING / 2, &label, !selected, Style::Regular);
            y += row_height;
        }

        let hint = format!("{footer}    Up/Down: move, Power: open, hold: sleep");
        renderer.draw_text(builtin::SMALL, MARGIN, height - footer_height, &hint, true, Style::Regular);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(name: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/books")).join(name)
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
        assert_eq!(browser.entries[browser.selected].name, name, "{name} is listed");
        browser.open_selected()
    }

    #[test]
    fn lists_folders_then_books() {
        let root = card("list");
        let browser = Browser::new(&root);
        assert_eq!(names(&browser), ["Книги", "a.txt", "b.TXT", "c.fb2"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn enters_folders_and_comes_back_to_the_same_row() {
        let root = card("navigate");
        let mut browser = Browser::new(&root);
        assert!(matches!(browser.open_selected(), Opened::Folder));
        assert_eq!(names(&browser), ["..", "Сборник", "роман.txt"]);
        assert!(browser.step(false));
        assert_eq!(browser.selected, 2, "moving up from the first row wraps to the last");
        match browser.open_selected() {
            Opened::Book(source) => assert_eq!(source, BookSource::file(root.join("Книги/роман.txt"))),
            _ => panic!("a book opens for reading"),
        }
        browser.step(true);
        assert!(matches!(browser.open_selected(), Opened::Folder));
        assert_eq!(names(&browser), ["Книги", "a.txt", "b.TXT", "c.fb2"]);
        assert_eq!(browser.selected, 0, "the folder we left is selected");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn archives_named_after_a_format_open_as_books() {
        let root = card("zipped");
        let mut browser = Browser::new(&root);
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
        let mut browser = Browser::new(&root);
        open(&mut browser, "Книги");
        open(&mut browser, "Сборник");

        // Two text files: not a single book, so the archive is a folder.
        assert!(matches!(open(&mut browser, "two.txt.zip"), Opened::Folder));
        assert_eq!(names(&browser), ["..", "first.txt", "second.txt"]);
        assert_eq!(browser.title(), "Книги/Сборник/two.txt.zip");
        assert!(matches!(open(&mut browser, ".."), Opened::Folder));
        assert_eq!(browser.entries[browser.selected].name, "two.txt.zip");

        assert!(matches!(open(&mut browser, "library.zip"), Opened::Folder));
        // Files that are not books and service folders are not listed.
        assert_eq!(names(&browser), ["..", "Проза", "reference.fb2"]);
        assert!(matches!(open(&mut browser, "Проза"), Opened::Folder));
        assert_eq!(names(&browser), ["..", "Сборник", "reference.txt"]);
        assert!(matches!(open(&mut browser, "Сборник"), Opened::Folder));
        assert_eq!(browser.title(), "Книги/Сборник/library.zip/Проза/Сборник");
        let zip = root.join("Книги/Сборник/library.zip");
        match open(&mut browser, "features.md") {
            Opened::Book(source) => assert_eq!(source, BookSource::zip_entry(&zip, "Проза/Сборник/features.md")),
            _ => panic!("a book inside the archive opens"),
        }
        // Back out, level by level, landing on the row we came from each time.
        for expected in ["Сборник", "Проза", "library.zip"] {
            assert!(matches!(open(&mut browser, ".."), Opened::Folder));
            assert_eq!(browser.entries[browser.selected].name, expected);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_damaged_archive_reports_an_error() {
        let root = card("damaged");
        std::fs::write(root.join("broken.zip"), "not a zip").unwrap();
        let mut browser = Browser::new(&root);
        assert!(matches!(open(&mut browser, "broken.zip"), Opened::Failed(_)));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
