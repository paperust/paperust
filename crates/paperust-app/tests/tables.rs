//! Tables (G5, parser and layout version 6): what they change in the pages of every book of the
//! corpus, that they keep the text of the book, and that the places, the search, the links and
//! the notes of their cells work.
//!
//! The pages of every FB2, HTML, EPUB and Markdown book of the tests are laid out with tables
//! (parser [`CssRules::VERSION_6`] and layout [`Typesetting::VERSION_6`]) and without them
//! (version 5 of both); the books whose pages change are listed in [`CHANGED`]. With the tables
//! of the parser but not those of the layout, each cell is a paragraph: the text of the pages
//! with tables, the lines that repeat words left out, has the words of that text (laid out
//! without hyphenation), row after row and cell after cell but in a row taller than a page. Words of the cells are searched for and found on the page the reader shows for them
//! (the page that holds their position, D5); the links and notes of cells are on their pages and
//! lead to their targets.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use corpus::Book;
use paperust_app::book::search::{BookSearch, Hits, SearchScan, Step};
use paperust_app::book::{BookLimits, Place, RenderConfig, find_target};
use paperust_doc::{NoteId, SourcePos};
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, LinkTarget, Page, PageElement, Typesetting};
use paperust_text::search::{Folded, Query, SPACE, fold};

/// The tables of the parser and of the layout, as a reader of version 6 has them.
const TABLES: (CssRules, Typesetting) = (CssRules::VERSION_6, Typesetting::VERSION_6);
/// No tables: the pages of version 5.
const NO_TABLES: (CssRules, Typesetting) = (CssRules::VERSION_5, Typesetting::VERSION_5);
/// The tables of the parser, each cell a paragraph.
const CELLS_AS_PARAGRAPHS: (CssRules, Typesetting) = (CssRules::VERSION_6, Typesetting::VERSION_5);

fn config((css, typesetting): (CssRules, Typesetting)) -> RenderConfig {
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
        typesetting,
        css,
    }
}

fn source(book: &Book) -> BookSource {
    match &book.entry {
        Some(entry) => BookSource::zip_entry(&book.path, entry.clone()),
        None => BookSource::file(&book.path),
    }
}

/// The pages of a book, laid out at once.
fn pages(book: &BookSource, rules: (CssRules, Typesetting), work: &Path) -> Vec<Page> {
    laid_out(book, config(rules), work)
}

fn laid_out(book: &BookSource, config: RenderConfig, work: &Path) -> Vec<Page> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(config.typesetting.shaper());
    let mut parser = paperust_app::book::open(book, config, work).unwrap();
    let mut pages = Vec::new();
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            break;
        }
    }
    pages
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-tables-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every book of the corpus but the plain texts.
fn books(dir: &Path) -> Vec<Book> {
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
    books
}

/// The folded letters of a text, without white space and hyphens: the text of pages whatever
/// their lines and hyphenation.
fn letters(text: &[u8]) -> Vec<u32> {
    paperust_text::Codepoints::new(text)
        .flat_map(|cp| match fold(cp) {
            Folded::Units(units, len) => units[..usize::from(len)].to_vec(),
            Folded::Ignored | Folded::Space => Vec::new(),
        })
        .filter(|unit| *unit != SPACE && *unit != u32::from(b'-'))
        .collect()
}

/// The words of the lines of a page that are text of the book: not the repeated ones.
fn text_words(page: &Page) -> impl Iterator<Item = &[u8]> {
    page.elements.iter().enumerate().filter(|(index, _)| !page.repeats.contains(&(*index as u16))).flat_map(
        |(_, element)| match element {
            PageElement::Line { line, .. } => line.words.iter().map(|word| word.text.as_slice()).collect(),
            PageElement::Image { .. } => Vec::new(),
        },
    )
}

fn page_letters(page: &Page) -> Vec<u32> {
    text_words(page).flat_map(letters).collect()
}

/// The books of every format laid out with tables and without; with the tables of the parser
/// alone, the text of each book is that of its pages with tables.
#[test]
fn tables_change_only_the_pages_of_books_with_tables_and_keep_their_text() {
    let dir = scratch("pages");
    let work = dir.join("work");
    let mut changed = Vec::new();
    for book in &books(&dir) {
        let old = pages(&source(book), NO_TABLES, &work);
        assert!(old.iter().all(|page| page.cells.is_empty() && page.repeats.is_empty()), "{}", book.name);
        let new = pages(&source(book), TABLES, &work);
        if old == new {
            continue;
        }
        let (cells, repeats) =
            new.iter().fold((0, 0), |(cells, repeats), page| (cells + page.cells.len(), repeats + page.repeats.len()));
        // Without hyphenation, so that the words are whole however wide their column.
        let whole = |rules| laid_out(&source(book), RenderConfig { hyphenation: false, ..config(rules) }, &work);
        let (paragraphs, unhyphenated) = (whole(CELLS_AS_PARAGRAPHS), whole(TABLES));
        let text = |pages: &[Page]| pages.iter().flat_map(page_letters).collect::<Vec<_>>();
        // The same words, and, but where a row taller than a page is cut between lines (the
        // lines of its cells on each page come cell after cell), in the same order.
        let words = |pages: &[Page]| {
            let mut words: Vec<Vec<u32>> = pages.iter().flat_map(text_words).map(letters).collect();
            words.sort();
            words
        };
        assert!(words(&paragraphs) == words(&unhyphenated), "{}: the words of the tables changed", book.name);
        let in_order = text(&paragraphs) == text(&unhyphenated);
        // The pages start in order, each with its first line that is not repeated (the pieces
        // of a word longer than a page start where it starts).
        let back = new.windows(2).position(|pair| pair[0].start > pair[1].start);
        assert!(
            back.is_none(),
            "{}: the starts go back at page {back:?}: {:?}",
            book.name,
            back.map(|at| &new[at..at + 2])
        );
        changed.push((book.name.clone(), old.len(), new.len(), cells, repeats, in_order));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let line = |(name, old, new, cells, repeats, in_order): &(String, usize, usize, usize, usize, bool)| {
        format!("    ({name:?}, {old}, {new}, {cells}, {repeats}, {in_order}),\n")
    };
    let shown: String = changed.iter().map(line).collect();
    let expected: String = CHANGED
        .iter()
        .map(|&(name, old, new, cells, repeats, in_order)| {
            line(&(name.to_string(), old, new, cells, repeats, in_order))
        })
        .collect();
    assert!(shown == expected, "the pages changed; now:\n{shown}");
}

/// The books whose pages tables change: their pages without tables and with them, the boxes of
/// the cells and the repeated lines on them, and whether their text is in the order of the
/// paragraphs of their cells (not where a row taller than a page is cut). The generated books
/// with tables, and the random HTML documents, which have one-cell tables (`[Table omitted]`
/// before).
const CHANGED: &[(&str, usize, usize, usize, usize, bool)] = &[
    ("every element", 80, 80, 40, 0, true),
    ("tables", 1, 32, 357, 44, false),
    ("huge table", 1, 218, 3737, 41, false),
    ("generated.fb2.zip:every-element.fb2", 80, 80, 40, 0, true),
    ("every element.html", 46, 46, 30, 0, true),
    ("headings.html", 54, 56, 12, 0, true),
    ("random 0.html", 34, 34, 5, 0, true),
    ("random 1.html", 22, 22, 4, 0, true),
    ("random 2.html", 17, 18, 2, 0, true),
    ("random 4.html", 22, 22, 13, 0, true),
    ("random 5.html", 15, 15, 5, 0, true),
    ("random 6.html", 27, 27, 1, 0, true),
    ("random 7.html", 6, 6, 4, 0, true),
    ("random 8.html", 64, 63, 4, 0, true),
    ("random 9.html", 10, 11, 6, 0, true),
    ("random 10.html", 12, 12, 8, 0, true),
    ("random 11.html", 7, 7, 3, 0, true),
    ("random 12.html", 8, 8, 4, 0, true),
    ("random 13.html", 16, 16, 14, 0, true),
    ("random 14.html", 10, 10, 2, 0, true),
    ("random 15.html", 1, 1, 1, 0, true),
    ("random 16.html", 11, 11, 3, 0, true),
    ("random 17.html", 17, 17, 3, 0, true),
    ("random 18.html", 23, 23, 10, 0, true),
    ("random 19.html", 11, 11, 3, 0, true),
    ("random 20.html", 21, 21, 7, 0, true),
    ("random 21.html", 17, 18, 8, 0, true),
    ("random 22.html", 15, 15, 3, 0, true),
    ("random 23.html", 7, 7, 1, 0, true),
    ("random 25.html", 8, 9, 5, 0, true),
    ("random 27.html", 24, 24, 8, 0, true),
    ("random 28.html", 22, 22, 4, 0, true),
    ("tables.html", 1, 25, 339, 38, false),
    ("huge table.html", 1, 218, 3737, 41, false),
    ("every element.epub", 46, 46, 30, 0, true),
    ("headings.epub", 54, 56, 12, 0, true),
    ("random 0.epub", 31, 31, 5, 0, true),
    ("random 1.epub", 22, 22, 4, 0, true),
    ("random 2.epub", 17, 18, 2, 0, true),
    ("random 4.epub", 22, 22, 13, 0, true),
    ("random 5.epub", 15, 15, 5, 0, true),
    ("random 6.epub", 27, 27, 1, 0, true),
    ("random 7.epub", 6, 6, 4, 0, true),
    ("random 8.epub", 62, 62, 4, 0, true),
    ("random 9.epub", 10, 11, 6, 0, true),
    ("random 10.epub", 12, 12, 8, 0, true),
    ("random 11.epub", 7, 7, 3, 0, true),
    ("random 12.epub", 8, 8, 4, 0, true),
    ("random 13.epub", 16, 16, 14, 0, true),
    ("random 14.epub", 10, 10, 2, 0, true),
    ("random 15.epub", 1, 1, 1, 0, true),
    ("random 16.epub", 11, 11, 3, 0, true),
    ("random 17.epub", 17, 17, 3, 0, true),
    ("random 18.epub", 23, 24, 10, 0, true),
    ("random 19.epub", 11, 11, 3, 0, true),
    ("random 20.epub", 21, 21, 7, 0, true),
    ("random 21.epub", 17, 18, 8, 0, true),
    ("random 22.epub", 15, 15, 3, 0, true),
    ("random 23.epub", 7, 7, 1, 0, true),
    ("random 25.epub", 8, 9, 5, 0, true),
    ("random 27.epub", 24, 24, 8, 0, true),
    ("random 28.epub", 22, 22, 4, 0, true),
    ("tables.epub", 1, 32, 353, 44, false),
    ("huge table.epub", 1, 224, 3747, 48, false),
    ("many.epub", 320, 320, 42, 0, true),
    ("many without toc.epub", 320, 320, 42, 0, true),
    ("too much css.epub", 104, 104, 30, 0, true),
    ("random book 0.epub", 150, 151, 38, 0, true),
    ("random book 1.epub", 108, 108, 43, 0, true),
    ("random book 2.epub", 303, 303, 2, 0, true),
    ("random book 3.epub", 97, 97, 7, 0, true),
    ("random book 4.epub", 61, 61, 4, 0, true),
    ("random book 5.epub", 28, 28, 8, 0, true),
    ("table notes.epub", 2, 35, 454, 57, false),
    ("generated.html.zip:every-element.html", 46, 46, 30, 0, true),
];

/// The matches of `needle` in the book: where each starts.
fn search(book: &BookSource, needle: &str, work: &Path) -> Vec<SourcePos> {
    let query = Query::new(needle.as_bytes()).unwrap();
    let mut search = BookSearch::new(&query);
    let mut hits = Hits::default();
    let mut scan = SearchScan::open(book, &config(TABLES), work, BookLimits::DEFAULT, None).unwrap();
    while search.step(&mut scan, 4096, &mut hits, &mut || false).unwrap() == Step::Going {}
    (0..hits.len()).map(|index| hits.get(index).unwrap().pos).collect()
}

/// The page that holds a position, as the reader finds a place: the last that starts at or
/// before it.
fn page_holding(pages: &[Page], pos: SourcePos) -> usize {
    pages.partition_point(|page| page.start <= pos).saturating_sub(1)
}

/// Whether the page `index` shows `needle`, alone or with the start of the next page.
fn shows(pages: &[Page], index: usize, needle: &str) -> bool {
    let mut text = page_letters(&pages[index]);
    if let Some(next) = pages.get(index + 1) {
        text.extend(page_letters(next));
    }
    let needle = letters(needle.as_bytes());
    text.windows(needle.len()).any(|window| window == needle)
}

/// Words of the cells of the table books are found by the search, each on the page that holds
/// its position; a phrase over two cells is found too (cells are apart as words are), and the
/// words of a repeated header row are found once per row they are in.
#[test]
fn the_words_of_cells_are_found_on_the_pages_that_hold_them() {
    let dir = scratch("search");
    let work = dir.join("work");
    let books = books(&dir);
    let cells = ["alpha", "two wide", "row 37", "Column13", "ner rows", "first paragraph second"];
    for (name, needles) in [
        ("tables", &cells[..]),
        ("tables.html", &cells[..]),
        ("tables.epub", &cells[..]),
        ("table notes.epub", &cells[..]),
        ("huge table", &["r0c0", "r399c7", "c99"][..]),
        ("huge table.epub", &["r0c0", "r399c7", "c99"][..]),
    ] {
        let book = source(books.iter().find(|book| book.name == name).unwrap());
        let pages = pages(&book, TABLES, &work);
        for needle in needles {
            let found = search(&book, needle, &work);
            assert!(!found.is_empty(), "{name}: {needle:?} not found");
            for pos in found {
                let page = page_holding(&pages, pos);
                assert!(shows(&pages, page, needle), "{name}: {needle:?} at {pos:?} is not on page {page}");
            }
        }
        // The header of the long table goes on to its next pages, but is found once.
        if name == "tables" || name == "tables.html" {
            assert_eq!(search(&book, "Number", &work).len(), 1, "{name}");
            assert!(pages.iter().filter(|page| !page.repeats.is_empty()).count() > 1, "{name}: no repeated header");
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whether `words` has the words of `text` one after the other.
fn has_words(page: &Page, text: &str) -> bool {
    let words: Vec<&[u8]> = text_words(page).collect();
    let wanted: Vec<&[u8]> = text.split(' ').map(str::as_bytes).collect();
    words.windows(wanted.len()).any(|window| window == wanted.as_slice())
}

/// The notes and links of the cells of an FB2 and an EPUB book are on the pages, and their
/// targets in cells are found as the reader finds them, on the pages that show them.
#[test]
fn notes_and_links_in_cells_go_to_their_pages_and_targets() {
    let dir = scratch("links");
    let work = dir.join("work");
    let books = books(&dir);
    let book = |name: &str| source(books.iter().find(|book| book.name == name).unwrap());
    let target = |book: &BookSource, pages: &[Page], spine: u16, id: &str| {
        let place =
            find_target(book, &config(TABLES), &work, BookLimits::DEFAULT, spine, Some(NoteId::hash(id.as_bytes())))
                .unwrap();
        let Place::At(pos) = place else { panic!("{id}: {place:?}") };
        page_holding(pages, pos)
    };

    let fb2 = book("tables");
    let fb2_pages = pages(&fb2, TABLES, &work);
    let notes: Vec<NoteId> = fb2_pages.iter().flat_map(|page| &page.notes).map(|note| note.note).collect();
    assert_eq!(notes, [NoteId::new(0, "n1")]);
    let links: Vec<&LinkTarget> = fb2_pages.iter().flat_map(|page| &page.links).map(|link| &link.target).collect();
    assert_eq!(
        links,
        [&LinkTarget::Internal(NoteId::new(0, "cell")), &LinkTarget::External("https://example.org".into())]
    );
    let page = target(&fb2, &fb2_pages, 0, "cell");
    assert!(has_words(&fb2_pages[page], "Note"), "{page}");

    let epub = book("table notes.epub");
    let epub_pages = pages(&epub, TABLES, &work);
    let notes = epub_pages.iter().map(|page| page.notes.len()).sum::<usize>();
    assert_eq!(notes, 30, "a reference in every row");
    let links = epub_pages.iter().map(|page| page.links.len()).sum::<usize>();
    assert!(links >= 60, "two links in every row: {links}");
    for row in [1, 17, 30] {
        let page = target(&epub, &epub_pages, 0, &format!("t{row}"));
        assert!(shows(&epub_pages, page, &format!("{}text{row}", "lorem ".repeat(row % 9 + 1))), "row {row}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
