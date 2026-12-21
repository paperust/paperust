//! Notes (G1, parser version 4): what they change in the pages of every book of the corpus, and
//! the pages of single notes.
//!
//! The pages of parser version 3 ([`CssRules::VERSION_3`], no notes) and of the reader's are laid
//! out for every FB2, HTML, EPUB and Markdown book of the tests, with the references to notes
//! taken off the lines. The pages of a book without note bodies must be the same; those of the
//! others are counted, page by page, in [`CHANGED`]. Every page start of version 3, a place the
//! reader saved (D5), still opens on its text: on a page with words of its page.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use corpus::Book;
use paperust_app::book::{BookLimits, CardPatterns, MAX_NOTE_PAGES, NoteSource, RenderConfig};
use paperust_doc::{NoteId, SourcePos};
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, Page, Typesetting};

fn config(css: CssRules) -> RenderConfig {
    RenderConfig {
        font_id: READER_SMALL,
        line_compression: 1.0,
        indent_level: 0,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images: false,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::CURRENT,
        css,
    }
}

fn source(book: &Book) -> BookSource {
    match &book.entry {
        Some(entry) => BookSource::zip_entry(&book.path, entry.clone()),
        None => BookSource::file(&book.path),
    }
}

/// The pages of a book, laid out at once, and the references to notes they hold.
fn pages(book: &Book, css: CssRules, work: &Path) -> (Vec<Page>, usize) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(Typesetting::CURRENT.shaper());
    let mut parser = paperust_app::book::open(&source(book), config(css), work).unwrap();
    let mut pages = Vec::new();
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            break;
        }
    }
    let mut references = 0;
    for page in &mut pages {
        references += page.notes.len();
        page.notes.clear();
        // The links of parser version 5 change no line (`tests/links.rs`).
        page.links.clear();
    }
    (pages, references)
}

fn words(page: &Page) -> Vec<&[u8]> {
    page.lines().flat_map(|(line, ..)| line.words.iter().map(|word| word.text.as_slice())).collect()
}

/// How often each word is in `pages`.
fn counts(pages: &[Page]) -> std::collections::HashMap<&[u8], usize> {
    let mut counts = std::collections::HashMap::new();
    pages.iter().flat_map(words).for_each(|word| *counts.entry(word).or_default() += 1);
    counts
}

/// The pages around the place `pos`: the page that holds it as the reader finds it, the pages
/// that start there (pages can share a start), and the next.
fn around(pages: &[Page], pos: SourcePos) -> &[Page] {
    let first = pages.partition_point(|page| page.start < pos).saturating_sub(1);
    let last = pages.partition_point(|page| page.start <= pos) + 1;
    &pages[first..last.min(pages.len())]
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-notes-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The books of every format with notes, laid out with and without them.
#[test]
fn notes_change_only_the_pages_of_books_with_note_bodies() {
    let dir = scratch("pages");
    let work = dir.join("work");
    let testdata = common::testdata();
    for folder in ["fb2", "html", "md"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let mut books = corpus::fb2(&testdata, &dir.join("fb2"));
    books.extend(corpus::html(&testdata, &dir.join("html")));
    books.extend(corpus::markdown(&testdata, &dir.join("md")).into_iter().map(|(name, path)| Book {
        name,
        path,
        entry: None,
        epub: false,
    }));
    let mut changed = Vec::new();
    let mut referred = Vec::new();
    for book in &books {
        let (old, none) = pages(book, CssRules::VERSION_3, &work);
        assert_eq!(none, 0, "{}: references without notes", book.name);
        let (new, references) = pages(book, CssRules::VERSION_4, &work);
        if references > 0 {
            referred.push((book.name.clone(), references));
        }
        // The pages of version 3 that version 4 does not have as they were.
        let kept: std::collections::HashSet<String> = new.iter().map(|page| format!("{page:?}")).collect();
        let differ = old.iter().filter(|page| !kept.contains(&format!("{page:?}"))).count();
        if differ > 0 {
            changed.push((book.name.clone(), old.len(), new.len(), differ));
        }
        // Every place of version 3 opens on its text: the page that holds its start, or the next,
        // has words of its page that the book kept (not those of a note body left out).
        let (before, after) = (counts(&old), counts(&new));
        let kept = |word: &&[u8]| after.get(word).copied().unwrap_or(0) >= before.get(word).copied().unwrap_or(0);
        for page in &old {
            let old_words: Vec<&[u8]> = words(page).into_iter().filter(kept).collect();
            if old_words.is_empty() {
                continue;
            }
            let found =
                around(&new, page.start).iter().any(|page| words(page).iter().any(|word| old_words.contains(word)));
            assert!(found, "{}: the place {:?} lost its text", book.name, page.start);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let shown = |rows: &[(String, usize, usize, usize)]| -> String {
        rows.iter().map(|(name, old, new, differ)| format!("    ({name:?}, {old}, {new}, {differ}),\n")).collect()
    };
    let expected: Vec<(String, usize, usize, usize)> =
        CHANGED.iter().map(|&(name, old, new, differ)| (name.to_string(), old, new, differ)).collect();
    assert!(changed == expected, "the pages changed; now:\n{}", shown(&changed));
    let referred: String = referred.iter().map(|(name, count)| format!("    ({name:?}, {count}),\n")).collect();
    let expected: String = REFERRED.iter().map(|(name, count)| format!("    ({name:?}, {count}),\n")).collect();
    assert!(referred == expected, "the references changed; now:\n{referred}");
}

/// The books whose pages notes change: the pages of version 3, of version 4, and how many pages
/// of version 3 version 4 does not have as they were (the references taken off). Books with
/// note bodies, which version 4 leaves out of the flow, and books whose references ran into a
/// word (FB2, Markdown), which version 4 cuts into glued words.
const CHANGED: &[(&str, usize, usize, usize)] = &[
    ("notes", 42, 42, 42),
    ("footnotes.html", 46, 46, 4),
    ("footnotes.epub", 46, 46, 4),
    ("many.epub", 321, 320, 8),
    ("many without toc.epub", 321, 320, 8),
    ("too much css.epub", 104, 104, 4),
    ("random book 0.epub", 151, 150, 8),
    ("notes.epub", 32, 27, 22),
    ("table notes.epub", 3, 2, 2),
    ("footnotes", 30, 21, 30),
];

/// The books whose pages refer to notes, and how many references they hold.
const REFERRED: &[(&str, usize)] = &[
    ("notes", 150),
    ("footnotes.html", 3),
    ("footnotes.epub", 3),
    ("many.epub", 3),
    ("many without toc.epub", 3),
    ("too much css.epub", 3),
    ("random book 0.epub", 3),
    ("notes.epub", 240),
    ("footnotes", 121),
];

/// The text of the pages of a note.
fn note_text(book: &BookSource, work: &Path, note: NoteId, at: Option<u32>) -> String {
    let measure = common::sized_measure(Typesetting::CURRENT.shaper());
    let config = RenderConfig { viewport_height: 300, ..config(CssRules::CURRENT) };
    let patterns = CardPatterns::none();
    let source = NoteSource { source: book, work_dir: work, limits: BookLimits::DEFAULT, patterns: &patterns };
    let (pages, cut) = paperust_app::book::note_pages(&source, &config, note, at, &measure)
        .unwrap_or_else(|error| panic!("{note:?} at {at:?}: {error}"));
    assert!(pages.len() <= MAX_NOTE_PAGES && (!cut || pages.len() == MAX_NOTE_PAGES));
    let words: Vec<String> =
        pages.iter().flat_map(words).map(|word| String::from_utf8_lossy(word).into_owned()).collect();
    words.join(" ")
}

/// A note of each format is laid out alone, from the start of its file or from where its body
/// is; a place that is wrong reads it from the start of its file; a note that is not there has
/// no pages.
#[test]
fn a_note_of_each_format_is_laid_out_alone() {
    let dir = scratch("alone");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let testdata = common::testdata();
    let find = |books: Vec<Book>, name: &str| source(books.iter().find(|book| book.name == name).unwrap());
    let fb2 = find(corpus::fb2(&testdata, &dir), "notes");
    let epub = find(corpus::html(&testdata, &dir), "notes.epub");
    let md = corpus::markdown(&testdata, &dir).into_iter().find(|(name, _)| name == "footnotes").unwrap().1;
    let md = BookSource::file(md);

    assert_eq!(note_text(&fb2, &work, NoteId::new(0, "n3"), None), "3 dolor dolor dolor dolor");
    let long = note_text(&fb2, &work, NoteId::new(0, "n50"), None);
    assert!(long.starts_with("50 dolor") && long.ends_with("inner"), "{long}");
    // A wrong place, past the note: read again from the start.
    assert_eq!(note_text(&fb2, &work, NoteId::new(0, "n3"), Some(u32::MAX - 1)), "3 dolor dolor dolor dolor");
    assert_eq!(note_text(&fb2, &work, NoteId::new(0, "nowhere"), None), "");

    assert_eq!(note_text(&epub, &work, NoteId::new(1, "r5"), None), "5. Rear note 5.");
    assert_eq!(note_text(&epub, &work, NoteId::new(2, "p7"), None), "7. Plain note.");
    assert_eq!(note_text(&epub, &work, NoteId::new(0, "f2"), None), "Footnote 2.");
    assert_eq!(note_text(&epub, &work, NoteId::new(0, "r5"), None), "", "the id of another file");

    assert_eq!(
        note_text(&md, &work, NoteId::new(0, "3"), None),
        "The note 3, dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor dolor"
    );
    assert_eq!(note_text(&md, &work, NoteId::new(0, "h"), None), "In the heading.");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The note of a book unpacked from an archive is read from the file the reader's source reads,
/// which is not unpacked again under it.
#[test]
fn a_note_beside_an_open_unpacked_book_leaves_its_file_alone() {
    let dir = scratch("unpacked");
    let source = BookSource::zip_entry(common::testdata().join("books/features.md.zip"), "docs/features.md");
    let parser = paperust_app::book::open(&source, config(CssRules::CURRENT), &dir).unwrap();
    let unpacked = dir.join("content.md");
    std::fs::write(&unpacked, "Words[^1].\n\n[^1]: The note of the file kept.\n").unwrap();
    assert_eq!(note_text(&source, &dir, NoteId::new(0, "1"), None), "The note of the file kept.");
    drop(parser);
    std::fs::remove_dir_all(&dir).unwrap();
}
