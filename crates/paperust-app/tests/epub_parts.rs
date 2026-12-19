//! Page cache v2: the layout of an EPUB book goes on at the document after the last part laid out
//! to its end, with what the parts before it left (their first pages and the anchors the table of
//! contents points at), and gives the pages and chapters of the whole layout from there on. Every
//! EPUB book of the test books and of the generated corpus (missing documents, fragments into
//! every document, right-to-left documents, pictures) is laid out whole, then again from each of
//! its documents and from past its end, in three layouts, as the reader asks for pages.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::Path;

use common::{READER_SMALL, reader_family};
use paperust_app::book::{Book, DoneParts, RenderConfig, Resume, open_at};
use paperust_formats::ZipLimits;
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, Section, Typesetting};

fn configs() -> Vec<RenderConfig> {
    let base = RenderConfig {
        font_id: READER_SMALL,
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
    vec![
        base.clone(),
        RenderConfig { indent_level: 2, spacing_level: 3, show_images: true, ..base.clone() },
        RenderConfig { line_compression: 1.2, viewport_width: 300, viewport_height: 401, show_images: true, ..base },
    ]
}

/// Lays the book out to its end in the reader's batches (5 pages, 50 from page 30 on), or as far
/// as it can be read: a broken book stops with `false`.
fn lay_out(book: &mut Book) -> (Vec<Page>, Vec<Section>, bool) {
    let measure = FontMeasure::new(reader_family());
    let mut pages = Vec::new();
    let mut batches = 0;
    while book.has_more_content() {
        let size = if pages.len() >= 30 { 50 } else { 5 };
        if !book.parse_pages(&measure, &mut |page| pages.push(page), size, &mut || false) {
            return (pages, book.sections().to_vec(), false);
        }
        batches += 1;
        assert!(batches < 100_000, "no progress");
    }
    (pages, book.sections().to_vec(), true)
}

#[test]
fn an_epub_book_resumes_at_any_of_its_documents() {
    let dir = std::env::temp_dir().join(format!("paperust-epub-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let books: Vec<_> = corpus::html(&common::testdata(), &dir).into_iter().filter(|book| book.epub).collect();
    assert!(books.len() >= 70, "only {} EPUB books", books.len());
    let (mut runs, mut parts_with_pages) = (0, 0);
    for book in &books {
        for config in configs() {
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir_all(&work).unwrap();
            let Ok(mut whole) = open_at(&book.source(), config.clone(), &work, None, ZipLimits::DEFAULT) else {
                continue;
            };
            let (pages, sections, read) = lay_out(&mut whole);
            if !read {
                continue;
            }
            // Every page is of one file, and the files follow each other: the store keeps a part
            // per file by the starts of its pages.
            assert!(pages.windows(2).all(|pair| pair[0].start <= pair[1].start), "{}", book.name);
            let last = pages.last().map_or(0, |page| page.start.spine);
            // Every document of a short book; of a long one the first few, some between and
            // the last, as each resumed layout goes to the end.
            let every = (usize::from(last) / 8).max(1);
            let resumed_at = (1..=last.saturating_add(1))
                .filter(|part| *part <= 4 || usize::from(*part) % every == 0 || *part >= last);
            for part in resumed_at {
                let first = pages.iter().position(|page| page.start.spine >= part).unwrap_or(pages.len());
                let mut done = DoneParts::default();
                for (index, page) in pages[..first].iter().enumerate() {
                    if index == 0 || pages[index - 1].start.spine != page.start.spine {
                        done.starts.push((page.start.spine, index as u32));
                        parts_with_pages += 1;
                        let anchors = whole.part_anchors(page.start.spine);
                        done.anchors.extend(anchors.into_iter().map(|(id, page_of)| (page.start.spine, id, page_of)));
                    }
                }
                let resume = Resume { part, first_page: first as u32, done };
                let mut resumed =
                    open_at(&book.source(), config.clone(), &work, Some(resume), ZipLimits::DEFAULT).unwrap();
                let (rest, resumed_sections, read) = lay_out(&mut resumed);
                assert!(read, "{} from document {part}", book.name);
                let context = format!("{} from document {part} (page {first})", book.name);
                assert!(rest == pages[first..], "{context}: the pages differ");
                assert_eq!(resumed_sections, sections, "{context}: the chapters differ");
                runs += 1;
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(runs > 300, "{runs} layouts resumed");
    assert!(parts_with_pages > 1000, "{parts_with_pages} parts before them");
    eprintln!("{runs} layouts resumed after {parts_with_pages} parts");
}

#[test]
fn a_book_of_one_file_does_not_resume_past_it() {
    let path = Path::new(env!("PAPERUST_FORMATS_DIR")).join("testdata/books/reference.fb2");
    let resume = Resume { part: 1, first_page: 3, done: DoneParts::default() };
    let source = paperust_formats::BookSource::file(&path);
    let error =
        open_at(&source, configs().remove(0), &std::env::temp_dir(), Some(resume), ZipLimits::DEFAULT).err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
}
