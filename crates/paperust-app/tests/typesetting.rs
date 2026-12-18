//! The typesetting rules of layout version 3 (`Typesetting` of paperust-layout), each against the
//! pages of version 2, on every book of the corpus of paperust-formats (plain text, Markdown,
//! FB2, HTML and EPUB, the test books and the generated ones) in two layouts:
//!
//! - the words: whatever the rules move, the text of a book is the same, so no word is lost or
//!   repeated. The words of all pages, concatenated without the hyphens and the indent, are those
//!   of version 2 for every rule alone and for all of them together; split into words where a
//!   space separates them, they are too, except where a rule joins or splits words on purpose;
//! - what each rule changes, and only that (the checks below, one per rule); `cargo test --test
//!   typesetting -- --nocapture` prints how many pages of how many books each rule changes.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::{READER_SMALL, reader_family};
use paperust_app::book::RenderConfig;
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, FontMeasure, Page, Typesetting};
use paperust_text::Codepoints;

/// The layouts: the snapshots' (justified, no indent), and a small screen with an indent, wide
/// spacing and taller lines.
fn configs() -> [RenderConfig; 2] {
    let base = RenderConfig {
        font_id: READER_SMALL,
        line_compression: 1.0,
        indent_level: 0,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images: true,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::VERSION_2,
    };
    let small = RenderConfig {
        indent_level: 2,
        spacing_level: 3,
        line_compression: 1.2,
        viewport_width: 300,
        viewport_height: 401,
        ..base.clone()
    };
    [base, small]
}

/// Each rule alone, by name.
fn rules() -> Vec<(&'static str, Typesetting)> {
    let alone = |set: fn(&mut Typesetting)| {
        let mut typesetting = Typesetting::VERSION_2;
        set(&mut typesetting);
        typesetting
    };
    vec![("hyphen_flag", alone(|rules| rules.hyphen_flag = true))]
}

/// A book of the corpus: its name and where it is.
struct Book {
    name: String,
    source: BookSource,
    /// The bytes of the book file (not of an archive entry), for the checks that look into it.
    bytes: Vec<u8>,
}

fn books(kind: &str, dir: &Path) -> Vec<Book> {
    let testdata = common::testdata();
    let file = |name: String, path: PathBuf| {
        let bytes = std::fs::read(&path).unwrap_or_default();
        Book { name, source: BookSource::file(&path), bytes }
    };
    match kind {
        "txt" => corpus::txt(&testdata, dir).into_iter().map(|(name, path)| file(name, path)).collect(),
        "md" => corpus::markdown(&testdata, dir).into_iter().map(|(name, path)| file(name, path)).collect(),
        _ => {
            let all = if kind == "fb2" { corpus::fb2(&testdata, dir) } else { corpus::html(&testdata, dir) };
            all.into_iter()
                .map(|book| match book.entry {
                    Some(entry) => {
                        Book { name: book.name, source: BookSource::zip_entry(&book.path, entry), bytes: Vec::new() }
                    }
                    None => file(book.name, book.path),
                })
                .collect()
        }
    }
}

/// The pages of a book laid out at once to its end, its pictures converted in `work`.
fn pages(book: &Book, config: &RenderConfig, work: &Path) -> Vec<Page> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = FontMeasure::new(reader_family());
    let Ok(mut parser) = paperust_app::book::open(&book.source, config.clone(), work) else { return Vec::new() };
    let mut pages = Vec::new();
    let mut batches = 0;
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            break;
        }
        batches += 1;
        assert!(batches < 1000, "{}: no progress", book.name);
    }
    pages
}

/// Characters that a line end may add to a word or take from it: hyphens (a hyphen shown at a
/// split, or a word split after its own), the soft hyphen, and the em and en spaces of the
/// indent of version 2.
fn is_dropped(cp: u32) -> bool {
    matches!(cp, 0x2D | 0xAD | 0x2002 | 0x2003 | 0x058A | 0x2010..=0x2015 | 0x2212)
}

/// Whether a word ends with a hyphen, after which the next word may be the rest of it.
fn ends_with_hyphen(word: &[u8]) -> bool {
    Codepoints::new(word).last().is_some_and(|cp| matches!(cp, 0x2D | 0x058A | 0x2010..=0x2015 | 0x2212))
}

/// The words of every page, in order, without the characters a line end changes, each joined
/// to the next where it ends with a hyphen.
fn words(pages: &[Page]) -> Vec<String> {
    let mut words = Vec::new();
    let mut joined = false;
    for (line, ..) in pages.iter().flat_map(Page::lines) {
        for word in &line.words {
            let text: String =
                Codepoints::new(&word.text).filter(|cp| !is_dropped(*cp)).filter_map(char::from_u32).collect();
            if joined && let Some(last) = words.last_mut() {
                let last: &mut String = last;
                last.push_str(&text);
            } else if !text.is_empty() {
                words.push(text);
            }
            joined = ends_with_hyphen(&word.text);
        }
    }
    words
}

/// How many of `after` differ from the page of `before` at the same place, with the pages one has
/// more.
fn changed_pages(before: &[Page], after: &[Page]) -> usize {
    let common = before.iter().zip(after).filter(|(a, b)| a != b).count();
    common + before.len().abs_diff(after.len())
}

/// What the layouts of one book give, by rule.
struct Layouts {
    none: Vec<Page>,
    all: Vec<Page>,
    alone: Vec<Vec<Page>>,
}

fn layouts(book: &Book, config: &RenderConfig, work: &Path) -> Layouts {
    let with = |typesetting| pages(book, &RenderConfig { typesetting, ..config.clone() }, work);
    Layouts {
        none: with(Typesetting::VERSION_2),
        all: with(Typesetting::CURRENT),
        alone: rules().into_iter().map(|(_, typesetting)| with(typesetting)).collect(),
    }
}

/// Checks the words of a book under every rule, and what each rule changed. Returns the pages of
/// version 2 and per rule the pages it changed.
fn check_book(book: &Book, config: &RenderConfig, work: &Path) -> (usize, Vec<usize>) {
    let layouts = layouts(book, config, work);
    let none = words(&layouts.none);
    let concatenated = |words: &[String]| words.concat();
    let name = &book.name;
    assert_eq!(concatenated(&words(&layouts.all)), concatenated(&none), "{name}: the text of the book changed");
    let mut changed = Vec::new();
    for ((rule, _), pages) in rules().iter().zip(&layouts.alone) {
        let words = words(pages);
        assert_eq!(concatenated(&words), concatenated(&none), "{name}: {rule} changed the text of the book");
        let count = changed_pages(&layouts.none, pages);
        match *rule {
            // A word of the content that ends with a soft hyphen is no longer joined to the next.
            "hyphen_flag" => {
                if count > 0 {
                    assert!(has_trailing_soft_hyphen(&book.bytes), "{name}: {rule} changed {count} pages");
                }
            }
            _ => assert_eq!(words, none, "{name}: {rule} changed the words"),
        }
        changed.push(count);
    }
    // Every rule but the soft hyphens keeps the words as they are.
    let flagged = pages(book, &RenderConfig { typesetting: rules()[0].1, ..config.clone() }, work);
    assert_eq!(words(&layouts.all), words(&flagged), "{name}: the rules changed the words");
    (layouts.none.len(), changed)
}

/// Whether the text has a soft hyphen at the end of a word (before white space or at its end), in
/// UTF-8. Books of other encodings or in archives are not looked into; none of the corpus has one.
fn has_trailing_soft_hyphen(bytes: &[u8]) -> bool {
    bytes.windows(3).any(|w| w[..2] == [0xC2, 0xAD] && w[2].is_ascii_whitespace()) || bytes.ends_with(&[0xC2, 0xAD])
}

fn check_kind(kind: &str) {
    let dir = std::env::temp_dir().join(format!("paperust-typesetting-{kind}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let books = books(kind, &dir);
    assert!(books.len() > 50, "only {} books", books.len());
    let rules = rules();
    let (mut pages_total, mut changed, mut books_changed) = (0, vec![0; rules.len()], vec![0; rules.len()]);
    for config in configs() {
        for book in &books {
            let (pages, changes) = check_book(book, &config, &work);
            pages_total += pages;
            for (index, count) in changes.into_iter().enumerate() {
                changed[index] += count;
                books_changed[index] += usize::from(count > 0);
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    for (index, (rule, _)) in rules.iter().enumerate() {
        eprintln!(
            "{kind}: {rule} changes {} of {pages_total} pages, in {} of {} layouts of books",
            changed[index],
            books_changed[index],
            books.len() * 2
        );
    }
}

#[test]
fn plain_text() {
    check_kind("txt");
}

#[test]
fn markdown() {
    check_kind("md");
}

#[test]
fn fb2() {
    check_kind("fb2");
}

#[test]
fn html_and_epub() {
    check_kind("html");
}
