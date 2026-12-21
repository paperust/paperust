//! Search in the book (G4): what a search finds in each format, and that what it finds is on the
//! page the reader shows for it.
//!
//! A book of each format holds a phrase over and over at every place of a line, so that some
//! of them break across lines and pages, a long word the layout hyphenates, words in other cases
//! and with other diacritics, soft hyphens, no-break spaces and a note body. The search finds
//! every phrase, across lines, pages and hyphens, and nothing of the note's body. Then words
//! taken from the pages of every book of the corpus are searched for: the page that holds each
//! match ([`Page::start`], as the reader finds it) shows it, alone or with the next page.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use corpus::Book;
use paperust_app::book::search::{BookSearch, Hits, SearchScan, Step, starts_in_first_piece};
use paperust_app::book::{BookLimits, RenderConfig};
use paperust_doc::SourcePos;
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, Page, Typesetting};
use paperust_text::search::{Folded, Query, SPACE, fold};

fn config() -> RenderConfig {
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
        css: CssRules::CURRENT,
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-search-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The pages of a book, laid out at once.
fn pages(book: &BookSource, work: &Path) -> Vec<Page> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(Typesetting::CURRENT.shaper());
    let mut parser = paperust_app::book::open(book, config(), work).unwrap();
    let mut pages = Vec::new();
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            break;
        }
    }
    pages
}

/// The matches of `needle` in the book: where each starts and its piece of text.
fn search(book: &BookSource, needle: &str, work: &Path) -> std::io::Result<Vec<(SourcePos, String)>> {
    let query = Query::new(needle.as_bytes()).unwrap();
    let mut search = BookSearch::new(&query);
    let mut hits = Hits::default();
    let mut scan = SearchScan::open(book, &config(), work, BookLimits::DEFAULT, None)?;
    while search.step(&mut scan, 4096, &mut hits, &mut || false)? == Step::Going {}
    assert!(search.is_done());
    Ok((0..hits.len())
        .map(|index| {
            let hit = hits.get(index).unwrap();
            (hit.pos, hits.snippet(hit).0.to_string())
        })
        .collect())
}

/// The page that shows the match of `query` at `pos`, as the reader finds it: the last that
/// starts at or before it, or the page before when the match starts in the first piece of the
/// word cut at its end (a page that starts with the end of a word starts at the word).
fn page_holding(pages: &[Page], pos: SourcePos, query: &Query) -> usize {
    let page = pages.partition_point(|page| page.start <= pos).saturating_sub(1);
    let last = |page: &Page| page.lines().last().and_then(|(line, ..)| line.words.last()).map(|word| word.text.clone());
    let first =
        |page: &Page| page.lines().next().and_then(|(line, ..)| line.words.first()).map(|word| word.text.clone());
    let start = pages[page].start;
    if page == 0 || start.spine != pos.spine {
        return page;
    }
    let (Some(last), Some(first)) = (last(&pages[page - 1]), first(&pages[page])) else { return page };
    let offset = (pos.byte - start.byte) as usize;
    if starts_in_first_piece(&last, &first, offset, query) { page - 1 } else { page }
}

/// The folded letters of a text, without white space and hyphens: what a page and a query are
/// compared by, whatever the lines and the hyphenation of the layout.
fn letters(text: &[u8]) -> Vec<u32> {
    paperust_text::Codepoints::new(text)
        .flat_map(|cp| match fold(cp) {
            Folded::Units(units, len) => units[..usize::from(len)].to_vec(),
            Folded::Ignored | Folded::Space => Vec::new(),
        })
        .filter(|unit| *unit != SPACE && *unit != u32::from(b'-'))
        .collect()
}

fn page_letters(page: &Page) -> Vec<u32> {
    page.lines().flat_map(|(line, ..)| line.words.iter().flat_map(|word| letters(&word.text))).collect()
}

fn contains(haystack: &[u32], needle: &[u32]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|window| window == needle)
}

/// Whether the page `index` shows `needle`, alone or with the start of the next page (a match
/// the end of the page cuts).
fn shows(pages: &[Page], index: usize, needle: &str) -> bool {
    let mut text = page_letters(&pages[index]);
    if let Some(next) = pages.get(index + 1) {
        text.extend(page_letters(next));
    }
    contains(&text, &letters(needle.as_bytes()))
}

/// The paragraphs of the books of each format: the phrase at every place of a line, the long
/// word, the cases and diacritics, soft hyphens and no-break spaces, as text with `{shy}` and
/// `{nbsp}` where each format writes its own.
fn paragraphs() -> Vec<String> {
    let filler = ["one", "two words", "three more words", "a few words more here", "and then some more words here"];
    (0..120)
        .map(|index| {
            format!(
                "{} the Secret Garden of the incomprehensibilities, CAFÉ café Cafe ЁЛКА ёлка Елка \
                 hy{{shy}}phen{{shy}}ated nine{{nbsp}}lives {}.",
                filler[index % filler.len()],
                filler[(index * 3) % filler.len()]
            )
        })
        .collect()
}

/// The books of each format with the paragraphs, and a note body with the word "phantom" that
/// the flow leaves out, where the format has notes.
fn format_books(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let paragraphs = paragraphs();
    let with = |shy: &str, nbsp: &str| -> Vec<String> {
        paragraphs.iter().map(|paragraph| paragraph.replace("{shy}", shy).replace("{nbsp}", nbsp)).collect()
    };
    let mut books = Vec::new();
    let txt = with("\u{AD}", "\u{A0}").join("\n\n");
    books.push(("txt", dir.join("book.txt"), txt.into_bytes()));
    let md = format!("{}\n\nA note.[^1]\n\n[^1]: The phantom note.\n", with("\u{AD}", "\u{A0}").join("\n\n"));
    books.push(("md", dir.join("book.md"), md.into_bytes()));
    let body: String = with("&#173;", "&#160;").iter().map(|paragraph| format!("<p>{paragraph}</p>")).collect();
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook xmlns:l=\"http://www.w3.org/1999/xlink\"><description><title-info>\
         <lang>en</lang></title-info></description><body><section>{body}<p>A note<a l:href=\"#n1\" type=\"note\">1</a>.</p>\
         </section></body><body name=\"notes\"><section id=\"n1\"><p>The phantom note.</p></section></body></FictionBook>"
    );
    books.push(("fb2", dir.join("book.fb2"), fb2.into_bytes()));
    let html = |body: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns:epub=\"http://www.idpf.org/2007/ops\"><head>\
             <title>t</title></head><body>{body}<p>A note<a epub:type=\"noteref\" href=\"#n1\">1</a>.</p>\
             <aside epub:type=\"footnote\" id=\"n1\"><p>The phantom note.</p></aside></body></html>"
        )
    };
    books.push(("html", dir.join("book.html"), html(&body).into_bytes()));
    let (first, second) = body.split_at(body.len() / 2);
    let cut = first.rfind("<p>").unwrap_or(0);
    let (first, second) = (&body[..cut], format!("{}{second}", &first[cut..]));
    let opf = "<package><metadata><dc:title>T</dc:title><dc:language>en</dc:language></metadata><manifest>\
               <item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/>\
               <item id=\"b\" href=\"b.xhtml\" media-type=\"application/xhtml+xml\"/></manifest>\
               <spine><itemref idref=\"a\"/><itemref idref=\"b\"/></spine></package>";
    let container = r#"<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>"#;
    let (a, b) = (html(first), html(&second));
    let epub = corpus::zip_stored(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("OPS/content.opf", opf.as_bytes()),
        ("OPS/a.xhtml", a.as_bytes()),
        ("OPS/b.xhtml", b.as_bytes()),
    ]);
    books.push(("epub", dir.join("book.epub"), epub));
    books
        .into_iter()
        .map(|(format, path, bytes)| {
            std::fs::write(&path, bytes).unwrap();
            (format, path)
        })
        .collect()
}

/// The search of each format finds every phrase, across lines, pages and the hyphens of the
/// layout, regardless of case and diacritics, through soft hyphens and no-break spaces, and
/// nothing of a note body; each match is on the page the reader shows for it.
#[test]
fn every_format_finds_across_lines_pages_and_hyphens() {
    let dir = scratch("formats");
    let work = dir.join("work");
    let count = paragraphs().len();
    for (format, path) in format_books(&dir) {
        let book = BookSource::file(&path);
        let pages = pages(&book, &work);
        for (needle, expected) in [
            ("secret garden", count),
            ("the  SECRET garden of", count),
            ("incomprehensibilities", count),
            ("cafe", 3 * count),
            ("ёлка", 3 * count),
            ("елка", 3 * count),
            ("hyphenated", count),
            ("nine lives", count),
            ("phantom", 0),
        ] {
            let found = search(&book, needle, &work).unwrap();
            assert_eq!(found.len(), expected, "{format}: {needle:?}");
            let query = Query::new(needle.as_bytes()).unwrap();
            for (pos, snippet) in &found {
                let page = page_holding(&pages, *pos, &query);
                assert!(shows(&pages, page, needle), "{format}: {needle:?} at {pos:?} is not on page {page}");
                assert!(contains(&letters(snippet.as_bytes()), &letters(needle.as_bytes())), "{snippet}");
            }
        }
        // The phrase cut by the end of a line, of a page, and the long word hyphenated: the
        // search found them all above.
        let phrase = letters(b"the secret garden of the incomprehensibilities");
        // The letters of the book, with where each line and each page ends in them.
        let (mut stream, mut line_ends, mut page_ends) = (Vec::new(), Vec::new(), Vec::new());
        for page in &pages {
            for (line, ..) in page.lines() {
                stream.extend(line.words.iter().flat_map(|word| letters(&word.text)));
                line_ends.push(stream.len());
            }
            page_ends.push(stream.len());
        }
        let (mut across_lines, mut across_pages) = (0, 0);
        for start in (0..stream.len().saturating_sub(phrase.len())).filter(|&at| stream[at..].starts_with(&phrase)) {
            let inside = |end: &usize| (start + 1..start + phrase.len()).contains(end);
            across_pages += usize::from(page_ends.iter().any(inside));
            across_lines += usize::from(line_ends.iter().any(inside));
        }
        let hyphenated = pages
            .iter()
            .flat_map(|page| page.lines())
            .filter(|(line, ..)| line.words.last().is_some_and(|word| word.text.ends_with(b"-") && word.text.len() > 3))
            .count();
        assert!(across_lines > 0, "{format}: no phrase across two lines");
        assert!(across_pages > 0, "{format}: no phrase across two pages");
        // A single HTML file names no language, and the layout hyphenates none of it.
        assert!(hyphenated > 0 || format == "html", "{format}: no word hyphenated by the layout");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every book of the corpus, every format.
fn books(dir: &Path) -> Vec<Book> {
    let testdata = common::testdata();
    for folder in ["txt", "fb2", "html", "md"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    let plain = |(name, path): (String, PathBuf)| Book { name, path, entry: None, epub: false };
    let mut books: Vec<Book> = corpus::txt(&testdata, &dir.join("txt")).into_iter().map(plain).collect();
    books.extend(corpus::fb2(&testdata, &dir.join("fb2")));
    books.extend(corpus::html(&testdata, &dir.join("html")));
    books.extend(corpus::markdown(&testdata, &dir.join("md")).into_iter().map(plain));
    books
}

/// A word of a page to search for: of Latin, Greek or Cyrillic letters only, at least five, and
/// whole (neither the first nor the last of its line, which may be pieces of a hyphenated word).
fn words_to_find(page: &Page) -> Vec<String> {
    page.lines()
        .flat_map(|(line, ..)| {
            let inner = line.words.len().saturating_sub(1);
            line.words.iter().take(inner).skip(1)
        })
        .filter_map(|word| std::str::from_utf8(&word.text).ok())
        .filter(|word| {
            word.chars().count() >= 5
                && word
                    .chars()
                    .all(|c| c.is_alphabetic() && (u32::from(c) < 0x250 || (0x370..0x500).contains(&u32::from(c))))
        })
        .map(str::to_string)
        .collect()
}

/// The letters of the words a source makes for markup (the placeholders of pictures), which a
/// search leaves out: a page without pictures shows them.
fn marker_letters(book: &BookSource, work: &Path) -> Vec<Vec<u32>> {
    use paperust_doc::{Event, EventSource};
    let Ok(opened) = paperust_formats::open_again(book, work, None, paperust_formats::ZipLimits::DEFAULT) else {
        return Vec::new();
    };
    let mut events = opened.events;
    let mut markers = Vec::new();
    while let Ok(Some(located)) = events.next_event() {
        if let Event::Marker { text, .. } = located.event {
            markers.push(letters(text));
        }
    }
    markers
}

/// Words of pages of every book of the corpus are found on their pages, and every match of them
/// is on the page that holds it.
#[test]
fn words_of_the_pages_of_every_book_are_found_on_them() {
    let dir = scratch("corpus");
    let work = dir.join("work");
    let (mut searched, mut matches, mut broken) = (0, 0, 0);
    for book in &books(&dir) {
        let source = book.source();
        let pages = pages(&source, &work);
        if pages.is_empty() {
            continue;
        }
        let markers = marker_letters(&source, &work);
        // A word of the first page, of the middle one and of the last, not of a placeholder.
        let mut needles: Vec<(usize, String)> = Vec::new();
        for index in [0, pages.len() / 2, pages.len() - 1] {
            let words = words_to_find(&pages[index]).into_iter();
            let words = words.filter(|word| !markers.iter().any(|marker| contains(marker, &letters(word.as_bytes()))));
            if let Some(word) = words.max_by_key(|word| word.len())
                && !needles.iter().any(|(_, known)| *known == word)
            {
                needles.push((index, word));
            }
        }
        for (index, needle) in needles {
            let found = match search(&source, &needle, &work) {
                Ok(found) => found,
                Err(error) => {
                    // A broken book stops the search where it stops the layout.
                    eprintln!("{}: {error}", book.name);
                    broken += 1;
                    break;
                }
            };
            let query = Query::new(needle.as_bytes()).unwrap();
            let holding: Vec<usize> = found.iter().map(|(pos, _)| page_holding(&pages, *pos, &query)).collect();
            assert!(
                holding.iter().any(|page| page.abs_diff(index) <= 1),
                "{}: {needle:?} of page {index} found on {holding:?}",
                book.name
            );
            for page in holding {
                assert!(shows(&pages, page, &needle), "{}: {needle:?} is not on page {page}", book.name);
            }
            searched += 1;
            matches += found.len();
        }
    }
    assert!(searched > 250, "{searched} words searched");
    assert!(broken <= 3, "{broken} books failed");
    assert!(matches >= searched);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Not a check, a measure: the time of a search of the whole of the books named in
/// `PAPERUST_SEARCH_BOOKS` (separated by `:`) against that of their layout, on this machine.
/// `PAPERUST_SEARCH_BOOKS=… cargo test --release -p paperust-app --test search -- --ignored
/// --nocapture speed`.
#[test]
#[ignore]
fn speed_of_a_search_against_the_layout() {
    let Ok(books) = std::env::var("PAPERUST_SEARCH_BOOKS") else { return };
    let dir = scratch("speed");
    let work = dir.join("work");
    for path in books.split(':') {
        let book = BookSource::file(Path::new(path));
        let started = std::time::Instant::now();
        let count = pages(&book, &work).len();
        let layout = started.elapsed();
        std::fs::create_dir_all(&work).unwrap();
        for needle in ["chapter 4", "lorem ipsum", "zzzz"] {
            let started = std::time::Instant::now();
            let found = search(&book, needle, &work).unwrap();
            let search = started.elapsed();
            eprintln!(
                "{path}: {count} pages laid out in {:.1} ms; {needle:?}: {} matches in {:.1} ms ({:.1} % of the layout)",
                layout.as_secs_f64() * 1e3,
                found.len(),
                search.as_secs_f64() * 1e3,
                100.0 * search.as_secs_f64() / layout.as_secs_f64()
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
