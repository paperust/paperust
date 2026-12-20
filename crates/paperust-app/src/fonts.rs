//! Reader fonts from the card, as `FontManager` of the C++ firmware loads them: a family is a
//! folder of `fonts` in [`crate::DATA_DIR`] with `regular.epdfont` and an optional
//! `bold.epdfont`, of `.epdfont` version 1 or 2. A font is read in place, its glyphs as they are
//! needed, through one glyph cache per family of the board's budget (`Limits::glyph_cache`), its
//! files kept open; a file that is not a font is an error, and the built-in font is used
//! instead. A storage that is not the platform's file system (the tests') has its fonts read
//! whole, as all were before.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_fonts::{EpdFont, FontFamily, GlyphCache};
use paperust_gfx::FontId;
use paperust_hal::storage::Storage;

use crate::error::{AppError, FontFault};

/// Folder of the families, in the reader's folder on the card.
pub const FONTS_DIR: &str = "fonts";
/// Families listed; the rest are not offered.
pub const MAX_FAMILIES: usize = 64;
/// Longest family name, as the theme fields of the C++ firmware hold.
pub const MAX_NAME_BYTES: usize = 31;
/// Largest font file read whole (by a storage that is not the platform's file system); a font
/// read in place may be of any size.
pub const MAX_FONT_BYTES: u64 = 4 * 1024 * 1024;
/// The regular face of a family, which it needs, and the optional bold one.
pub const REGULAR: &str = "regular.epdfont";
pub const BOLD: &str = "bold.epdfont";

/// True for a name that can be a family: a plain, visible folder name of bounded length.
pub fn valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES && valid_name_part(name)
}

/// True for a plain, visible name of a file or a folder, of any length.
pub fn valid_name_part(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.starts_with('.')
        && !name.chars().any(|c| c == '/' || c == '\\' || c.is_control())
}

fn family_dir(data_root: &Path, name: &str) -> Option<PathBuf> {
    valid_name(name).then(|| data_root.join(FONTS_DIR).join(name))
}

/// The families on the card, by name.
pub fn list(storage: &dyn Storage, data_root: &Path) -> Vec<String> {
    let folder = data_root.join(FONTS_DIR);
    let mut names: Vec<String> = Vec::new();
    let listed = storage.list(&folder, &mut |name, _| {
        if let Some(name) = name.to_str().filter(|name| valid_name(name)) {
            names.push(name.to_string());
        }
        std::ops::ControlFlow::Continue(())
    });
    if listed.is_err() {
        return Vec::new();
    }
    names.retain(|name| storage.is_file(&folder.join(name).join(REGULAR)));
    names.sort_by_key(|name| name.to_lowercase());
    names.truncate(MAX_FAMILIES);
    names
}

/// Reads a font file into one buffer of its size, allocated once and checked, so that a file
/// too large for the memory left is an error rather than an abort.
fn read_font(storage: &dyn Storage, path: &Path) -> Result<EpdFont<'static>, AppError> {
    let failed = |fault| AppError::Font(path.to_path_buf(), fault);
    let file = storage.open(path).map_err(|error| failed(FontFault::Io(error)))?;
    let size = storage.metadata(path).map_err(|error| failed(FontFault::Io(error)))?.len;
    if size > MAX_FONT_BYTES {
        return Err(failed(FontFault::TooLarge));
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size as usize).map_err(|error| failed(FontFault::NoMemory(error)))?;
    // A file that grew since: read no more than was reserved.
    file.take(size).read_to_end(&mut bytes).map_err(|error| failed(FontFault::Io(error)))?;
    EpdFont::from_shared(Arc::new(bytes)).map_err(|error| failed(FontFault::Format(error)))
}

/// Opens a font file to be read in place through `cache`, or reads it whole where the storage
/// has no files of the platform.
fn open_font(storage: &dyn Storage, path: &Path, cache: &GlyphCache) -> Result<EpdFont<'static>, AppError> {
    let failed = |fault| AppError::Font(path.to_path_buf(), fault);
    match storage.open_std(path) {
        Some(file) => {
            let file = file.map_err(|error| failed(FontFault::Io(error)))?;
            EpdFont::open(file, cache).map_err(|error| failed(FontFault::Format(error)))
        }
        None => read_font(storage, path),
    }
}

/// The reader font a book is laid out and drawn with.
#[derive(Clone)]
pub struct ReaderFont {
    /// Identifier in the renderer.
    pub id: FontId,
    /// Identifies the files of a font from the card, for the page cache; empty for a
    /// built-in font.
    pub key: String,
    pub family: FontFamily<'static>,
    /// The glyph cache of a family from the card.
    pub cache: Option<GlyphCache>,
    /// The identifiers of the sizes of the font in the renderer, from the smallest, `id` among
    /// them: the four of the built-in font, the one of a family from the card. A font whose
    /// `id` is not among them has one size.
    pub sizes: &'static [FontId],
}

/// A family loaded from the card, with what identifies its files for the page cache.
pub struct Loaded {
    pub family: FontFamily<'static>,
    pub key: String,
    /// The glyph cache of its faces read in place (unused by faces read whole).
    pub cache: GlyphCache,
}

/// Loads a family, its faces sharing a glyph cache of `cache_budget` bytes. Without a usable
/// `regular.epdfont` it is an error; a bold face that does not load is left out, and bold text
/// falls back to the regular face.
pub fn load(storage: &dyn Storage, data_root: &Path, name: &str, cache_budget: usize) -> Result<Loaded, AppError> {
    let dir = family_dir(data_root, name).ok_or_else(|| AppError::Font(name.into(), FontFault::Name))?;
    let cache = GlyphCache::new(cache_budget);
    let regular = open_font(storage, &dir.join(REGULAR), &cache)?;
    let mut family = FontFamily::new(regular);
    family.bold = open_font(storage, &dir.join(BOLD), &cache).ok();
    let stamp = |file: &str| {
        storage.metadata(&dir.join(file)).map_or_else(
            |_| "-".to_string(),
            |meta| {
                let modified = meta.modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
                format!("{}.{}", meta.len, modified.map_or(0, |since| since.as_secs()))
            },
        )
    };
    let key = format!("{name}:{}:{}:{}", stamp(REGULAR), stamp(BOLD), u8::from(family.bold.is_some()));
    Ok(Loaded { family, key, cache })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::{MemoryStorage, StdStorage};

    /// The glyph cache of the C3.
    const BUDGET: usize = 16 * 1024;

    fn builtin_bytes() -> &'static [u8] {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../paperust-builtin-fonts/assets/reader_small.epdfont"))
    }

    #[test]
    fn families_are_listed_and_loaded() {
        let root = std::env::temp_dir().join(format!("paperust-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fonts = root.join(FONTS_DIR);
        for name in ["Serif", "Bad", "NoRegular", ".hidden", "Broken bold"] {
            std::fs::create_dir_all(fonts.join(name)).unwrap();
        }
        std::fs::write(fonts.join("Serif/regular.epdfont"), builtin_bytes()).unwrap();
        std::fs::write(fonts.join("Serif/bold.epdfont"), builtin_bytes()).unwrap();
        std::fs::write(fonts.join("Bad/regular.epdfont"), b"EPDF not a font").unwrap();
        std::fs::write(fonts.join(".hidden/regular.epdfont"), builtin_bytes()).unwrap();
        std::fs::write(fonts.join("Broken bold/regular.epdfont"), builtin_bytes()).unwrap();
        std::fs::write(fonts.join("Broken bold/bold.epdfont"), &builtin_bytes()[..100]).unwrap();
        std::fs::write(fonts.join("loose.epdfont"), builtin_bytes()).unwrap();
        std::fs::create_dir_all(fonts.join("alpha")).unwrap();
        std::fs::write(fonts.join("alpha/regular.epdfont"), builtin_bytes()).unwrap();
        assert_eq!(list(&StdStorage, &root), ["alpha", "Bad", "Broken bold", "Serif"], "in the order of the alphabet");

        let serif = load(&StdStorage, &root, "Serif", BUDGET).unwrap();
        assert!(serif.family.bold.is_some());
        assert!(serif.family.regular.glyph(u32::from('Ж')).is_some());
        assert!(serif.key.starts_with("Serif:"));
        assert!(load(&StdStorage, &root, "Broken bold", BUDGET).unwrap().family.bold.is_none());
        assert!(load(&StdStorage, &root, "Bad", BUDGET).is_err(), "a broken regular face is an error, not a panic");
        assert!(load(&StdStorage, &root, "NoRegular", BUDGET).is_err());
        assert!(load(&StdStorage, &root, "../Serif", BUDGET).is_err());
        assert!(load(&StdStorage, &root, "Missing", BUDGET).is_err());
        // Read in place: only the glyphs used, through the family's cache.
        assert_eq!(serif.family.regular.version(), 2);
        let width = serif.family.regular.text_width("Жук".as_bytes());
        assert!(width > 0 && serif.cache.stats().reads > 0);
        assert!(serif.cache.memory() < 20 * 1024, "{}", serif.cache.memory());
        // A storage of no files of the platform reads the font whole.
        let memory = MemoryStorage::new();
        let dir = Path::new("/sd").join(FONTS_DIR).join("Serif");
        memory.create_dir_all(&dir).unwrap();
        memory.write_durable(&dir.join(REGULAR), builtin_bytes()).unwrap();
        let whole = load(&memory, Path::new("/sd"), "Serif", BUDGET).unwrap();
        assert_eq!(whole.family.regular.text_width("Жук".as_bytes()), width);
        assert_eq!(whole.cache.stats().reads, 0);
        // A file that changed changes the key, and with it the cached pages. The family read in
        // place keeps its files open, and FAT refuses to write a file that is open.
        let key = serif.key.clone();
        drop(serif);
        std::fs::write(fonts.join("Serif/bold.epdfont"), &builtin_bytes()[..100]).unwrap();
        assert_ne!(load(&StdStorage, &root, "Serif", BUDGET).unwrap().key, key);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A family of `.epdfont` version 1, as users have on their cards: read in place, with the
    /// same glyphs and widths as the version 2 the built-in face became.
    #[test]
    fn version_1_families_are_read_in_place() {
        let root = std::env::temp_dir().join(format!("paperust-fonts-v1-{}", std::process::id()));
        let dir = root.join(FONTS_DIR).join("Old");
        std::fs::create_dir_all(&dir).unwrap();
        let v1 = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/fonts/reader_small_v1.epdfont"));
        std::fs::write(dir.join(REGULAR), v1).unwrap();
        let old = load(&StdStorage, &root, "Old", BUDGET).unwrap();
        let new = EpdFont::parse(builtin_bytes()).unwrap();
        assert_eq!(old.family.regular.version(), 1);
        for text in ["Lorem ipsum", "Съешь же ещё", "x\u{301}"] {
            assert_eq!(old.family.regular.render_width(text.as_bytes()), new.render_width(text.as_bytes()), "{text}");
        }
        assert!(old.cache.stats().read_bytes < 8 * 1024, "{:?}", old.cache.stats());
        drop(old);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn names_are_checked() {
        assert!(valid_name("Noto Serif"));
        for bad in ["", ".x", "a/b", "a\\b", "a\nb", " a", "a ", &"x".repeat(32)] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }
}
