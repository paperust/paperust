//! Helpers shared by the page tests: the reader font, the books of paperust-formats and the page
//! snapshots.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::OnceLock;

use paperust_fonts::{EpdFont, FontFamily, TextShaper};
use paperust_layout::FontMeasure;

/// The reader font of the tests: Roboto with 2 bits per pixel at the small reader size, with bold
/// and italic (bold stands in for bold-italic), the built-in faces of the firmware, with the
/// kerning of Roboto. The pages and their snapshots depend on their metrics.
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

/// The four sizes of the built-in reader font (extra small, small, medium and large: lines of 25,
/// 29, 33 and 38 pixels), each with bold and italic (bold stands in for bold-italic), as the
/// reader measures with them: the small size, that of [`reader_family`], is the body text.
pub fn reader_sizes() -> [&'static FontFamily<'static>; 4] {
    static SIZES: OnceLock<[FontFamily<'static>; 3]> = OnceLock::new();
    fn family(regular: &'static [u8], bold: &'static [u8], italic: &'static [u8]) -> FontFamily<'static> {
        let face = |bytes: &'static [u8]| EpdFont::parse(bytes).expect("test font");
        let bold = face(bold);
        FontFamily {
            regular: face(regular),
            italic: Some(face(italic)),
            bold_italic: Some(bold.clone()),
            bold: Some(bold),
        }
    }
    macro_rules! asset {
        ($name:literal) => {
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../paperust-builtin-fonts/assets/", $name))
        };
    }
    let [xsmall, medium, large] = SIZES.get_or_init(|| {
        [
            family(
                asset!("reader_xsmall.epdfont"),
                asset!("reader_xsmall_bold.epdfont"),
                asset!("reader_xsmall_italic.epdfont"),
            ),
            family(
                asset!("reader_medium.epdfont"),
                asset!("reader_medium_bold.epdfont"),
                asset!("reader_medium_italic.epdfont"),
            ),
            family(
                asset!("reader_large.epdfont"),
                asset!("reader_large_bold.epdfont"),
                asset!("reader_large_italic.epdfont"),
            ),
        ]
    });
    [xsmall, reader_family(), medium, large]
}

/// The measure of the reader with the built-in font: its four sizes, the small one the body text.
pub fn sized_measure(shaper: TextShaper) -> FontMeasure<'static> {
    FontMeasure::with_sizes(&reader_sizes(), 1, shaper).expect("four sizes")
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
