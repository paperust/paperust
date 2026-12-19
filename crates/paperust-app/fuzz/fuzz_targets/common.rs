//! Shared by the fuzz targets: a book file opened as the reader opens it and laid out to its end.

use std::path::PathBuf;
use std::sync::OnceLock;

use paperust_app::book::RenderConfig;
use paperust_fonts::{EpdFont, FontFamily};
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, FontMeasure, Typesetting};

/// Pages read from one input. A seed of a hundred kilobytes can unpack to a hundred megabytes of
/// text, a legitimate book of many thousand pages. The costliest page (words of 200 letters,
/// each wider than a line) takes about 3 ms in this instrumented build, so a thousand pages stay
/// well inside `-timeout`, which then catches work per page that grows without bound.
const MAX_PAGES: usize = 1_000;
/// Batches one input may take; a parser that never finishes is a bug.
const MAX_BATCHES: usize = 20_000;

/// The small reader face of the firmware, with bold and italic (bold stands in for bold-italic).
fn family() -> &'static FontFamily<'static> {
    static FAMILY: OnceLock<FontFamily<'static>> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let face = |bytes: &'static [u8]| EpdFont::parse(bytes).expect("built-in font");
        let bold = face(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../paperust-builtin-fonts/assets/reader_small_bold.epdfont"
        )));
        FontFamily {
            regular: face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../paperust-builtin-fonts/assets/reader_small.epdfont"
            ))),
            italic: Some(face(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../paperust-builtin-fonts/assets/reader_small_italic.epdfont"
            )))),
            bold_italic: Some(bold.clone()),
            bold: Some(bold),
        }
    })
}

/// The reader's layout with every setting that changes the pages turned on, with or without the
/// pictures of FB2 and EPUB books (converted by paperust-image into the working folder).
fn config(show_images: bool) -> RenderConfig {
    RenderConfig {
        font_id: 0,
        line_compression: 1.0,
        indent_level: 2,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::default(),
        css: paperust_formats::CssRules::default(),
    }
}

/// A file of this process under the temporary folder; the same path for every input.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-app-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir.join(name)
}

/// Writes the input as a book file named `name`, opens it with `book::open` and lays it out to
/// the end in batches of five pages, as the page cache does. A book laid out to its end has its
/// chapters on its pages, or at its end. The working folder starts empty, so converted pictures
/// of an earlier input are not found again.
pub fn read_book(name: &str, data: &[u8], show_images: bool) {
    let path = scratch(name);
    std::fs::write(&path, data).expect("scratch file");
    let work = scratch("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("work folder");
    let Ok(mut parser) = paperust_app::book::open(&BookSource::file(&path), config(show_images), &work) else {
        return;
    };
    let measure = FontMeasure::new(family());
    let (mut pages, mut batches) = (0usize, 0usize);
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |_| pages += 1, 5, &mut || false) {
            return;
        }
        batches += 1;
        if pages >= MAX_PAGES {
            break;
        }
        assert!(batches <= MAX_BATCHES, "the parser makes no progress");
    }
    // A finished book has its chapters on its pages. A chapter that starts where the book ends
    // (an FB2 section with no words at the end, a book with chapters but no page) points one past
    // the last page; the reader stays where it is for such a chapter.
    if !parser.has_more_content() {
        for section in parser.sections() {
            assert!((section.page as usize) <= pages, "chapter on page {} of {pages}", section.page);
        }
    }
    let _ = parser.progress();
}
