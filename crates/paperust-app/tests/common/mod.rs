//! Helpers shared by the page tests: the reader font, the books of paperust-formats and the page
//! snapshots.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use paperust_fonts::{EpdFont, FontFamily};

/// The reader font of the tests: Roboto with 2 bits per pixel at the small reader size, with bold
/// and italic (bold stands in for bold-italic), the built-in faces of the firmware. The pages and
/// their snapshots depend on their metrics.
pub fn reader_family() -> &'static FontFamily<'static> {
    static FAMILY: OnceLock<FontFamily<'static>> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let face = |bytes: &'static [u8]| EpdFont::parse(bytes).expect("test font");
        let bold = face(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../paperust-builtin-fonts/assets/reader_small_bold.epdfont"
        )));
        FontFamily {
            regular: face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../paperust-builtin-fonts/assets/reader_small.epdfont"
            ))),
            italic: Some(face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../paperust-builtin-fonts/assets/reader_small_italic.epdfont"
            )))),
            bold_italic: Some(bold.clone()),
            bold: Some(bold),
        }
    })
}

/// The reader font with the kerning of Roboto (`testdata/fonts/kerned`, made by `just fonts`):
/// the same faces with kerning classes, for the tests of `Typesetting::FINE`. The firmware's
/// faces have none until the layout uses it.
pub fn kerned_family() -> &'static FontFamily<'static> {
    static FAMILY: OnceLock<FontFamily<'static>> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let face = |bytes: &'static [u8]| EpdFont::parse(bytes).expect("test font");
        let bold = face(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/fonts/kerned/reader_small_bold.epdfont"
        )));
        FontFamily {
            regular: face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/testdata/fonts/kerned/reader_small.epdfont"
            ))),
            italic: Some(face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/testdata/fonts/kerned/reader_small_italic.epdfont"
            )))),
            bold_italic: Some(bold.clone()),
            bold: Some(bold),
        }
    })
}

/// The reader font for a typesetting: the kerned faces when it kerns.
pub fn family_for(typesetting: &paperust_layout::Typesetting) -> &'static FontFamily<'static> {
    if typesetting.kerning { kerned_family() } else { reader_family() }
}

/// The identifier of that font in the firmware; the layout records it in the cache key only.
pub const READER_SMALL: i32 = -1_039_698_260;

/// The test data of paperust-formats: `books`, the test books, and `images`.
pub fn testdata() -> PathBuf {
    PathBuf::from(concat!(env!("PAPERUST_FORMATS_DIR"), "/testdata"))
}

/// Compares a page dump with its snapshot `testdata/pages/<name>`. With the environment variable
/// `PAPERUST_BLESS` set to `1` (`just bless`), writes the dump over the snapshot instead.
pub fn assert_snapshot(name: &str, actual: &str) {
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/pages")).join(name);
    if std::env::var_os("PAPERUST_BLESS").is_some_and(|bless| bless == "1") {
        std::fs::write(&path, actual).unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
        return;
    }
    let expected =
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let mismatch = actual.lines().zip(expected.lines()).enumerate().find(|(_, (a, e))| a != e);
    if let Some((line, (ours, snapshot))) = mismatch {
        panic!(
            "{name}: line {} differs (`just bless` rewrites the snapshot)\n  actual:   {ours:?}\n  snapshot: {snapshot:?}",
            line + 1
        );
    }
    assert_eq!(actual.lines().count(), expected.lines().count(), "{name}: number of lines");
    assert!(actual == expected, "{name}: line endings differ (`just bless` rewrites the snapshot)");
}
