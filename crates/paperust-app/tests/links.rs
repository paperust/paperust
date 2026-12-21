//! Links (G3, parser version 5): what they change in the pages of every book of the corpus, and
//! where the links of each format lead.
//!
//! The pages of parser version 4 ([`CssRules::VERSION_4`], no links) and of version 5 (links,
//! no tables) are laid out for every FB2, HTML, EPUB and Markdown book of the tests, with the links taken off the
//! pages. They must be the same but for the words two links cut ([`CHANGED`]): the text, the
//! lines and the page starts, the places the reader saved (D5), stay. The links each book holds
//! are counted in [`LINKED`]. The targets of the links of the book of links of each format are
//! found as the reader finds them ([`paperust_app::book::find_target`]), on the pages that show
//! them.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use corpus::Book;
use paperust_app::book::{BookLimits, Place, RenderConfig, find_target};
use paperust_doc::{NoteId, SourcePos};
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, LinkTarget, Page, Typesetting};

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

/// The pages of a book, laid out at once.
fn pages(book: &BookSource, css: CssRules, work: &Path) -> Vec<Page> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(Typesetting::CURRENT.shaper());
    let mut parser = paperust_app::book::open(book, config(css), work).unwrap();
    let mut pages = Vec::new();
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            break;
        }
    }
    pages
}

fn words(page: &Page) -> Vec<String> {
    page.lines()
        .flat_map(|(line, ..)| line.words.iter().map(|word| String::from_utf8_lossy(&word.text).into_owned()))
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-links-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every book of the corpus but the plain texts, which have no links.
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

/// The books of every format laid out with and without links.
#[test]
fn links_change_no_text_line_or_page_start() {
    let dir = scratch("pages");
    let work = dir.join("work");
    let (mut changed, mut linked) = (Vec::new(), Vec::new());
    for book in &books(&dir) {
        let old = pages(&source(book), CssRules::VERSION_4, &work);
        assert!(old.iter().all(|page| page.links.is_empty()), "{}: links without links", book.name);
        let mut new = pages(&source(book), CssRules::VERSION_5, &work);
        let (mut runs, mut external) = (0, 0);
        for page in &mut new {
            runs += page.links.len();
            external += page.links.iter().filter(|link| matches!(link.target, LinkTarget::External(_))).count();
            page.links.clear();
        }
        if runs > 0 {
            linked.push((book.name.clone(), runs, external));
        }
        // The starts of the pages, the places the reader keeps, are those of version 4.
        let starts = |pages: &[Page]| pages.iter().map(|page| page.start).collect::<Vec<_>>();
        assert_eq!(starts(&old), starts(&new), "{}: the page starts moved", book.name);
        let all = |pages: &[Page]| pages.iter().flat_map(words).collect::<Vec<_>>().concat();
        assert_eq!(all(&old), all(&new), "{}: the text changed", book.name);
        let differ = old.iter().zip(&new).filter(|(old, new)| old != new).count();
        if differ > 0 {
            changed.push((book.name.clone(), old.len(), differ));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let shown: String =
        changed.iter().map(|(name, pages, differ)| format!("    ({name:?}, {pages}, {differ}),\n")).collect();
    let expected: String =
        CHANGED.iter().map(|(name, pages, differ)| format!("    ({name:?}, {pages}, {differ}),\n")).collect();
    assert!(shown == expected, "the pages changed; now:\n{shown}");
    let shown: String =
        linked.iter().map(|(name, runs, external)| format!("    ({name:?}, {runs}, {external}),\n")).collect();
    let expected: String =
        LINKED.iter().map(|(name, runs, external)| format!("    ({name:?}, {runs}, {external}),\n")).collect();
    assert!(shown == expected, "the links changed; now:\n{shown}");
}

/// The books whose pages links change (the links taken off): their pages, and how many differ
/// from those of version 4. Two links next to each other cut the word they share into two glued
/// pieces, drawn as two words without a space between them (a random Markdown text has
/// `[link](url)[link](url)`), and the words after them on the line move by a pixel or so.
const CHANGED: &[(&str, usize, usize)] = &[("random 27", 15, 1)];

/// The books with links: the runs of their words on lines (a link over two lines is two), and
/// how many lead out of the book. The FB2 book of notes links to its notes by plain links too,
/// and the EPUB one back from its notes; the links of the random Markdown texts are URLs.
const LINKED: &[(&str, usize, usize)] = &[
    ("notes", 150, 0),
    ("links", 340, 1),
    ("tables", 1, 1),
    ("notes.epub", 80, 0),
    ("links.epub", 159, 2),
    ("features.md", 1, 1),
    ("features.md.zip:docs/features.md", 1, 1),
    ("library.zip:Лорем/Ипсум/features.md", 1, 1),
    ("glued styles", 120, 120),
    ("random 0", 4, 4),
    ("random 1", 16, 16),
    ("random 2", 2, 2),
    ("random 3", 10, 10),
    ("random 4", 12, 12),
    ("random 5", 21, 21),
    ("random 6", 12, 12),
    ("random 7", 11, 11),
    ("random 8", 2, 2),
    ("random 9", 1, 1),
    ("random 10", 7, 7),
    ("random 11", 20, 20),
    ("random 12", 5, 5),
    ("random 13", 13, 13),
    ("random 14", 12, 12),
    ("random 15", 1, 1),
    ("random 16", 19, 19),
    ("random 17", 7, 7),
    ("random 18", 6, 6),
    ("random 19", 9, 9),
    ("random 20", 10, 10),
    ("random 21", 7, 7),
    ("random 22", 1, 1),
    ("random 23", 5, 5),
    ("random 26", 8, 8),
    ("random 27", 20, 20),
    ("random 28", 10, 10),
    ("random 29", 5, 5),
    ("links", 270, 1),
];

/// The place of a link of `book` and the words of the page that shows it.
fn target(book: &BookSource, pages: &[Page], work: &Path, spine: u16, id: Option<&str>) -> (Place, Vec<String>) {
    let id = id.map(|id| NoteId::hash(id.as_bytes()));
    let place = find_target(book, &config(CssRules::CURRENT), work, BookLimits::DEFAULT, spine, id).unwrap();
    let words = match place {
        Place::At(pos) => {
            // The last page that starts at or before it, as the page store finds it.
            let page = pages.partition_point(|page| page.start <= pos).checked_sub(1).expect("a page before");
            words(&pages[page])
        }
        _ => Vec::new(),
    };
    (place, words)
}

/// Whether `words` has the words of `text` one after the other.
fn shows(words: &[String], text: &str) -> bool {
    let wanted: Vec<&str> = text.split(' ').collect();
    words.windows(wanted.len()).any(|window| window.iter().zip(&wanted).all(|(word, wanted)| word == wanted))
}

/// The links of the FB2 book of links: to sections, to a paragraph deep in the book, back to
/// the contents, to an id the book does not have, to a note, out of the book.
#[test]
fn the_links_of_an_fb2_book_lead_to_their_targets() {
    let dir = scratch("fb2");
    let work = dir.join("work");
    let books = corpus::fb2(&common::testdata(), &dir);
    let book = source(books.iter().find(|book| book.name == "links").unwrap());
    let pages = pages(&book, CssRules::CURRENT, &work);
    let links: Vec<&LinkTarget> = pages.iter().flat_map(|page| &page.links).map(|link| &link.target).collect();
    assert!(links.contains(&&LinkTarget::Internal(NoteId::new(0, "deep"))));
    assert!(links.contains(&&LinkTarget::External("https://example.org".into())));
    let (place, words) = target(&book, &pages, &work, 0, Some("s3"));
    assert!(matches!(place, Place::At(_)) && shows(&words, "Section 3"), "{place:?} {words:?}");
    let (Place::At(s11), _) = target(&book, &pages, &work, 0, Some("s11")) else { panic!("section 11") };
    let (Place::At(deep), _) = target(&book, &pages, &work, 0, Some("deep")) else { panic!("the deep paragraph") };
    let (Place::At(s12), _) = target(&book, &pages, &work, 0, Some("s12")) else { panic!("section 12") };
    assert!(s11 < deep && deep < s12, "{s11:?} {deep:?} {s12:?}");
    let (place, words) = target(&book, &pages, &work, 0, Some("top"));
    assert!(matches!(place, Place::At(_)) && shows(&words, "Contents"), "{place:?}");
    assert_eq!(target(&book, &pages, &work, 0, Some("nowhere")).0, Place::Missing);
    assert_eq!(target(&book, &pages, &work, 0, Some("n1")).0, Place::Note(NoteId::new(0, "n1")), "a note");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The links of the EPUB book of links: to the start of a document, to an escaped id of
/// another, to an id of its own, to a document missing from the archive, to an id nowhere, out
/// of the book.
#[test]
fn the_links_of_an_epub_book_lead_to_their_targets() {
    let dir = scratch("epub");
    let work = dir.join("work");
    let books = corpus::html(&common::testdata(), &dir);
    let book = source(books.iter().find(|book| book.name == "links.epub").unwrap());
    let pages = pages(&book, CssRules::CURRENT, &work);
    let links: Vec<&LinkTarget> = pages.iter().flat_map(|page| &page.links).map(|link| &link.target).collect();
    for expected in [
        LinkTarget::Start(1),
        LinkTarget::Internal(NoteId::new(3, "s\u{e9}5")),
        LinkTarget::Internal(NoteId::new(0, "here")),
        LinkTarget::Start(2),
        LinkTarget::External("https://example.org/book".into()),
        LinkTarget::External("../other.xhtml".into()),
    ] {
        assert!(links.contains(&&expected), "{expected:?} in {links:?}");
    }
    let (place, words) = target(&book, &pages, &work, 3, Some("s\u{e9}5"));
    assert!(matches!(place, Place::At(SourcePos { spine: 3, .. })) && shows(&words, "Section 5"), "{place:?}");
    let (place, words) = target(&book, &pages, &work, 3, Some("p7-3"));
    assert!(matches!(place, Place::At(_)) && words.contains(&"mark.".to_string()), "a span: {place:?}");
    let (place, words) = target(&book, &pages, &work, 1, None);
    assert!(matches!(place, Place::At(SourcePos { spine: 1, .. })) && words[0] == "One", "{place:?} {words:?}");
    let (place, words) = target(&book, &pages, &work, 0, Some("here"));
    assert!(matches!(place, Place::At(SourcePos { spine: 0, .. })) && words[0] == "Contents", "{place:?}");
    assert_eq!(target(&book, &pages, &work, 2, None).0, Place::Missing, "a document missing from the archive");
    assert_eq!(target(&book, &pages, &work, 3, Some("nowhere")).0, Place::Missing);
    assert_eq!(target(&book, &pages, &work, 9, None).0, Place::Missing, "a document past the spine");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The links of the Markdown book of links: to the anchors of headings, to an anchor no heading
/// has, out of the file.
#[test]
fn the_links_of_a_markdown_text_lead_to_their_headings() {
    let dir = scratch("md");
    let work = dir.join("work");
    let path = corpus::markdown(&common::testdata(), &dir).into_iter().find(|(name, _)| name == "links").unwrap().1;
    let book = BookSource::file(path);
    let pages = pages(&book, CssRules::CURRENT, &work);
    let links: Vec<&LinkTarget> = pages.iter().flat_map(|page| &page.links).map(|link| &link.target).collect();
    assert!(links.contains(&&LinkTarget::Internal(NoteId::new(0, "the-last-part"))));
    assert!(links.contains(&&LinkTarget::External("https://example.org/book".into())));
    let (place, words) = target(&book, &pages, &work, 0, Some("the-last-part"));
    assert!(matches!(place, Place::At(_)) && shows(&words, "The last, part!"), "{place:?} {words:?}");
    assert!(pages.len() > 3 && words != self::words(&pages[0]), "past the first page");
    let (place, words) = target(&book, &pages, &work, 0, Some("chapter-one"));
    assert!(matches!(place, Place::At(_)) && shows(&words, "Chapter one"), "{place:?}");
    assert_eq!(target(&book, &pages, &work, 0, Some("nowhere")).0, Place::Missing);
    assert_eq!(target(&book, &pages, &work, 0, Some("chapter one")).0, Place::Missing, "not an anchor");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An HTML file links within itself: to the id of an element.
#[test]
fn the_links_of_an_html_file_lead_within_it() {
    let dir = scratch("html");
    let work = dir.join("work");
    let path = dir.join("links.html");
    let filler = "<p>lorem ipsum dolor sit amet</p>".repeat(200);
    let html = format!(
        "<html><body><p><a href=\"#end\">To the end</a> and <a href=\"mailto:a@b.c\">mail</a>.</p>{filler}\
         <h2 id=\"end\">The end</h2><p>Last words.</p></body></html>"
    );
    std::fs::write(&path, html).unwrap();
    let book = BookSource::file(&path);
    let pages = pages(&book, CssRules::CURRENT, &work);
    let links: Vec<&LinkTarget> = pages[0].links.iter().map(|link| &link.target).collect();
    assert_eq!(links, [&LinkTarget::Internal(NoteId::new(0, "end")), &LinkTarget::External("mailto:a@b.c".into())]);
    let (place, words) = target(&book, &pages, &work, 0, Some("end"));
    assert!(matches!(place, Place::At(_)) && shows(&words, "The end"), "{place:?}");
    assert!(pages.len() > 3 && words != self::words(&pages[0]));
    std::fs::remove_dir_all(&dir).unwrap();
}
