//! Reader fonts from the card, as `FontManager` of the C++ firmware loads them: a family is a
//! folder of `fonts` in [`crate::DATA_DIR`] with `regular.epdfont` and an optional
//! `bold.epdfont`. A font is read into memory whole; a file that is not a font is an error, and
//! the built-in font is used instead.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_fonts::{EpdFont, FontFamily};
use paperust_gfx::FontId;
use paperust_hal::storage::Storage;

use crate::error::{AppError, FontFault};

/// Folder of the families, in the reader's folder on the card.
pub const FONTS_DIR: &str = "fonts";
/// Families listed; the rest are not offered.
pub const MAX_FAMILIES: usize = 64;
/// Longest family name, as the theme fields of the C++ firmware hold.
pub const MAX_NAME_BYTES: usize = 31;
/// Largest font file read.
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

/// The reader font a book is laid out and drawn with.
#[derive(Clone)]
pub struct ReaderFont {
    /// Identifier in the renderer.
    pub id: FontId,
    /// Identifies the files of a font from the card, for the page cache; empty for a
    /// built-in font.
    pub key: String,
    pub family: FontFamily<'static>,
}

/// A family loaded from the card, with what identifies its files for the page cache.
pub struct Loaded {
    pub family: FontFamily<'static>,
    pub key: String,
}

/// Loads a family. Without a usable `regular.epdfont` it is an error; a bold face that does
/// not load is left out, and bold text falls back to the regular face.
pub fn load(storage: &dyn Storage, data_root: &Path, name: &str) -> Result<Loaded, AppError> {
    let dir = family_dir(data_root, name).ok_or_else(|| AppError::Font(name.into(), FontFault::Name))?;
    let regular = read_font(storage, &dir.join(REGULAR))?;
    let mut family = FontFamily::new(regular);
    family.bold = read_font(storage, &dir.join(BOLD)).ok();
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
    Ok(Loaded { family, key })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::StdStorage;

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

        let serif = load(&StdStorage, &root, "Serif").unwrap();
        assert!(serif.family.bold.is_some());
        assert!(serif.family.regular.glyph(u32::from('Ж')).is_some());
        assert!(serif.key.starts_with("Serif:"));
        assert!(load(&StdStorage, &root, "Broken bold").unwrap().family.bold.is_none());
        assert!(load(&StdStorage, &root, "Bad").is_err(), "a broken regular face is an error, not a panic");
        assert!(load(&StdStorage, &root, "NoRegular").is_err());
        assert!(load(&StdStorage, &root, "../Serif").is_err());
        assert!(load(&StdStorage, &root, "Missing").is_err());
        // A file that changed changes the key, and with it the cached pages.
        std::fs::write(fonts.join("Serif/bold.epdfont"), &builtin_bytes()[..100]).unwrap();
        assert_ne!(load(&StdStorage, &root, "Serif").unwrap().key, serif.key);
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
