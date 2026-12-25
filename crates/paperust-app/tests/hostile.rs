//! Damaged and malicious books (`testdata/books/hostile`, written by `tools/gen_books.py`).
//!
//! Every file is opened the way the reader opens it and read to the end in batches of five
//! pages. It must end in an error or a book: no panic, no endless loop, and within a time limit.
//! Each book is read on its own thread, so a parser stuck inside one call fails the test too.

mod common;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use paperust_app::book::RenderConfig;
use paperust_formats::{BookSource, FileKind, ZipArchive, single_book};
use paperust_layout::{BlockStyle, FontMeasure, Typesetting};

/// Time for one book in a debug build; the slowest takes a few seconds.
const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Pages one hostile book may produce; the largest makes about ten thousand.
const MAX_PAGES: usize = 50_000;

fn hostile_dir() -> PathBuf {
    common::testdata().join("books/hostile")
}

fn config() -> RenderConfig {
    RenderConfig {
        font_id: common::READER_SMALL,
        line_compression: 1.0,
        indent_level: 2,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images: false,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::default(),
        css: paperust_formats::CssRules::default(),
    }
}

/// What reading one file gave.
#[derive(Debug)]
enum Outcome {
    /// Not opened, or the parser stopped with an error.
    Refused,
    /// A book of this many pages.
    Pages(usize),
    /// An archive shown as a folder.
    Folder,
}

fn paginate(source: &BookSource, work: &Path) -> Outcome {
    let Ok(mut parser) = paperust_app::book::open(source, config(), work) else { return Outcome::Refused };
    let measure = FontMeasure::new(common::reader_family());
    let mut pages = 0;
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |_| pages += 1, 5, &mut || false) {
            return Outcome::Refused;
        }
        assert!(pages <= MAX_PAGES, "{}: more than {MAX_PAGES} pages", source.name());
    }
    Outcome::Pages(pages)
}

/// Opens a file as the browser does: a book by its name, an archive as a single book or a folder.
fn read(path: &Path, work: &Path) -> Outcome {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    match FileKind::of_name(&name) {
        Some(FileKind::Book(_)) => paginate(&BookSource::file(path), work),
        Some(FileKind::ZippedBook(format)) => {
            let Ok(archive) = ZipArchive::open(path) else { return Outcome::Refused };
            match single_book(&archive, format) {
                Ok(Some(entry)) => paginate(&BookSource::zip_entry(path, entry.name), work),
                Ok(None) => Outcome::Folder,
                Err(_) => Outcome::Refused,
            }
        }
        Some(FileKind::Archive) => match ZipArchive::open(path) {
            Ok(_) => Outcome::Folder,
            Err(_) => Outcome::Refused,
        },
        None => panic!("{name}: not a file the reader opens"),
    }
}

#[test]
fn hostile_books_end_in_an_error_or_a_book() {
    let work = std::env::temp_dir().join(format!("paperust-hostile-{}", std::process::id()));
    let mut paths: Vec<PathBuf> =
        std::fs::read_dir(hostile_dir()).unwrap().map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    assert!(paths.len() >= 15, "the hostile corpus is missing; run tools/gen_books.py");

    let mut outcomes = Vec::new();
    for path in &paths {
        std::fs::create_dir_all(&work).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let started = Instant::now();
        let (sender, receiver) = mpsc::channel();
        let (path, work_dir) = (path.clone(), work.clone());
        let reader = std::thread::spawn(move || sender.send(read(&path, &work_dir)).unwrap());
        let outcome = match receiver.recv_timeout(TIME_LIMIT) {
            Ok(outcome) => outcome,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("{name}: still reading after {TIME_LIMIT:?}"),
            Err(mpsc::RecvTimeoutError::Disconnected) => match reader.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(()) => unreachable!("the reader sends before it ends"),
            },
        };
        eprintln!("{name}: {outcome:?} in {:?}", started.elapsed());
        outcomes.push((name, outcome));
        std::fs::remove_dir_all(&work).unwrap();
    }

    let outcome = |name: &str| &outcomes.iter().find(|(file, _)| file == name).unwrap().1;
    // Damage the reader can detect must not pass as a book.
    for refused in ["bomb.txt.zip", "bomb-lying-size.txt.zip", "empty.epub", "garbage.epub", "no-package.epub"] {
        assert!(matches!(outcome(refused), Outcome::Refused), "{refused}: {:?}", outcome(refused));
    }
    assert!(matches!(outcome("many-entries.zip"), Outcome::Refused), "the directory lies about its size");
    // Its only document is past the limit: a book without pages.
    assert!(matches!(outcome("bomb.epub"), Outcome::Pages(0)), "{:?}", outcome("bomb.epub"));
    // Text that survives the damage, or that limits cut short, is still shown. Elements deeper
    // than 100 levels are skipped in FB2, as in C++, so nested.fb2.zip may be empty.
    for readable in [
        "bom.txt",
        "bom.md",
        "huge-css.epub",
        "many-rules.epub",
        "nested.epub",
        "nested.html.zip",
        "nested.md.zip",
        "nested-toc.epub",
        "spine-loop.epub",
        "spine-self.epub",
    ] {
        assert!(
            matches!(outcome(readable), Outcome::Pages(pages) if *pages > 0),
            "{readable}: {:?}",
            outcome(readable)
        );
    }
}

/// A font from the card at the limits the reader takes (a line height of 1 or 1024 pixels, taller
/// than the page; advances of 0 or 255 pixels, wider than half the line) still lays a book out
/// to its end.
#[test]
fn fonts_at_their_limits_lay_books_out() {
    use paperust_fonts::{EpdFont, FontBuilder, FontFamily, GlyphData};
    let work = std::env::temp_dir().join(format!("paperust-hostile-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    for (line_height, advance) in [(1024, 255), (1, 0), (1, 255), (1024, 0)] {
        let glyphs: Vec<u32> = (0x20..0x7f).chain([0x410, 0xfffd]).collect();
        let builder = FontBuilder {
            two_bit: false,
            line_height,
            ascender: (line_height * 3 / 4) as i16,
            descender: -((line_height / 4) as i16),
            glyphs: glyphs
                .iter()
                .map(|_| GlyphData {
                    width: 4,
                    height: 4,
                    advance_x: advance,
                    advance: u16::from(advance) * 16,
                    left: 0,
                    top: 4,
                    kern_left: 0,
                    kern_right: 0,
                    bitmap: vec![0xff; 2],
                })
                .collect(),
            char_map: glyphs.iter().enumerate().map(|(id, cp)| (*cp, id as u32)).collect(),
            kerning: None,
            names: Vec::new(),
        };
        let bytes = std::sync::Arc::new(builder.to_bytes().unwrap());
        let family = FontFamily::new(EpdFont::from_shared(bytes).unwrap());
        let measure = FontMeasure::new(&family);
        for book in ["reference.txt", "reference.md", "reference.fb2", "reference.epub"] {
            let source = BookSource::file(common::testdata().join("books").join(book));
            let mut parser = paperust_app::book::open(&source, config(), &work).unwrap();
            let (mut pages, mut empty, mut batches) = (0, 0, 0);
            while parser.has_more_content() {
                let mut add = |page: paperust_layout::Page| {
                    pages += 1;
                    empty += usize::from(page.elements.is_empty());
                };
                assert!(parser.parse_pages(&measure, &mut add, 5, &mut || false), "{book}");
                batches += 1;
                assert!(batches < 100_000, "{book} at {line_height} px, advance {advance}: no progress");
            }
            // A line taller than the page still goes on a page of its own; a page may stay empty
            // where a gap between blocks does not fit, but text goes on.
            assert!(
                pages > 0 && pages <= MAX_PAGES && empty * 10 < pages,
                "{book} at {line_height} px, advance {advance}: {pages} pages, {empty} empty"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}
