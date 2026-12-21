//! Shared by the fuzz targets: a book file opened as the reader opens it and laid out to its end.

use std::path::PathBuf;
use std::sync::OnceLock;

use paperust_app::book::{BookLimits, MAX_NOTE_PAGES, Place, RenderConfig};
use paperust_fonts::{EpdFont, FontFamily};
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, ContentParser as _, FontMeasure, LinkTarget, Page, PageElement, Typesetting};

/// Pages read from one input. A seed of a hundred kilobytes can unpack to a hundred megabytes of
/// text, a legitimate book of many thousand pages. The costliest page (words of 200 letters,
/// each wider than a line) takes about 3 ms in this instrumented build, so a thousand pages stay
/// well inside `-timeout`, which then catches work per page that grows without bound.
const MAX_PAGES: usize = 1_000;
/// Batches one input may take; a parser that never finishes is a bug.
const MAX_BATCHES: usize = 20_000;
/// Notes of one input laid out alone, as their popup does: the first ones found, half from
/// where the layout found their bodies, half from the start of their files.
const MAX_NOTES: usize = 8;
/// The targets of links of a book looked for, as following them does.
const MAX_LINKS: usize = 8;

/// The four sizes of the reader face of the firmware (extra small, small, medium, large), each
/// with bold and italic (bold stands in for bold-italic), as the reader measures with them: the
/// small one is the body text, the others the sizes of headings, of style sheets and of small
/// capitals.
fn sizes() -> &'static [FontFamily<'static>; 4] {
    static SIZES: OnceLock<[FontFamily<'static>; 4]> = OnceLock::new();
    fn family(regular: &'static [u8], bold: &'static [u8], italic: &'static [u8]) -> FontFamily<'static> {
        let face = |bytes: &'static [u8]| EpdFont::parse(bytes).expect("built-in font");
        let bold = face(bold);
        FontFamily {
            regular: face(regular),
            italic: Some(face(italic)),
            bold_italic: Some(bold.clone()),
            bold: Some(bold),
        }
    }
    macro_rules! face {
        ($name:literal) => {
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../paperust-builtin-fonts/assets/", $name))
        };
    }
    SIZES.get_or_init(|| {
        [
            family(
                face!("reader_xsmall.epdfont"),
                face!("reader_xsmall_bold.epdfont"),
                face!("reader_xsmall_italic.epdfont"),
            ),
            family(
                face!("reader_small.epdfont"),
                face!("reader_small_bold.epdfont"),
                face!("reader_small_italic.epdfont"),
            ),
            family(
                face!("reader_medium.epdfont"),
                face!("reader_medium_bold.epdfont"),
                face!("reader_medium_italic.epdfont"),
            ),
            family(
                face!("reader_large.epdfont"),
                face!("reader_large_bold.epdfont"),
                face!("reader_large_italic.epdfont"),
            ),
        ]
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

/// The links of a page are over words of its lines; the targets of the first links within the
/// book go to `targets`.
fn check_links(page: &Page, targets: &mut Vec<(u16, Option<u64>)>) {
    for link in &page.links {
        let Some(PageElement::Line { line, .. }) = page.elements.get(usize::from(link.line)) else {
            panic!("a link off a line: {link:?}");
        };
        assert!(link.first <= link.last && usize::from(link.last) < line.words.len(), "{link:?}");
        match &link.target {
            LinkTarget::Internal(note) if targets.len() < MAX_LINKS => targets.push((note.spine, Some(note.id))),
            LinkTarget::Start(spine) if targets.len() < MAX_LINKS => targets.push((*spine, None)),
            // Within `paperust_doc::MAX_RUN_BYTES`.
            LinkTarget::External(url) => assert!(url.len() <= 256, "a URL of {} bytes", url.len()),
            _ => {}
        }
    }
}

/// Writes the input as a book file named `name`, opens it with `book::open_at` and lays it out to
/// the end in batches of five pages, as the page cache does. A book laid out to its end has its
/// chapters on its pages, or at its end. The first notes found are laid out alone beside it, as
/// their popup does, within its pages. The links of the pages are over words of their lines, and
/// the first targets of links within the book are looked for, as following them does. The working folder starts empty, so converted pictures of
/// an earlier input are not found again.
pub fn read_book(name: &str, data: &[u8], show_images: bool) {
    let path = scratch(name);
    std::fs::write(&path, data).expect("scratch file");
    let work = scratch("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("work folder");
    let source = BookSource::file(&path);
    let config = config(show_images);
    let Ok(mut parser) = paperust_app::book::open_at(&source, config.clone(), &work, None, BookLimits::DEFAULT) else {
        return;
    };
    let mut notes = Vec::new();
    let families: Vec<&FontFamily> = sizes().iter().collect();
    let shaper = Typesetting::default().shaper();
    let measure = FontMeasure::with_sizes(&families, 1, shaper).expect("four sizes");
    let (mut pages, mut batches) = (0usize, 0usize);
    let mut targets = Vec::new();
    while parser.has_more_content() {
        let mut on_page = |page: Page| {
            pages += 1;
            check_links(&page, &mut targets);
        };
        if !parser.parse_pages(&measure, &mut on_page, 5, &mut || false) {
            return;
        }
        notes.extend(parser.take_notes().into_iter().take(MAX_NOTES.saturating_sub(notes.len())));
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
    for (spine, id) in targets {
        if let Ok(Place::At(pos)) =
            paperust_app::book::find_target(&source, &config, &work, BookLimits::DEFAULT, spine, id)
        {
            assert_eq!(pos.spine, spine, "a target in another file");
        }
    }
    for (n, (note, pos)) in notes.into_iter().enumerate() {
        let at = (n % 2 == 0).then_some(pos.byte);
        if let Ok((note_pages, cut)) =
            paperust_app::book::note_pages(&source, &config, &work, BookLimits::DEFAULT, note, at, &measure)
        {
            assert!(note_pages.len() <= MAX_NOTE_PAGES, "{} pages of a note", note_pages.len());
            assert!(!cut || note_pages.len() == MAX_NOTE_PAGES, "a note cut short of its pages");
        }
    }
}
