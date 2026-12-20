//! The style sheet support of parser version 2 (`CssRules` of paperust-formats), each part
//! against the pages of parser version 1, on every HTML and EPUB book of the corpus of
//! paperust-formats in two layouts, with every typesetting rule of layout version 4 on (the sizes
//! of parser version 3 are checked against version 2 by `tests/scale.rs`):
//!
//! - the words: the text of a book, its words concatenated without hyphens and no-break spaces,
//!   is that of version 1 for every part alone and for all of them together, except what
//!   [`TEXT_CHANGES`] lists. Nothing in the corpus hides more text by `display: none` than
//!   version 1 did (it read that property already, and the books that use it do so with
//!   selectors version 1 knew), and `white-space` only keeps spaces (as no-break spaces) and line
//!   breaks, or joins words by them;
//! - the places saved in version 1 (the starts of pages, D5) open on a page of version 2 that
//!   holds their word: the positions in the source are the same;
//! - which books each part changes, and only those ([`CHANGED`], with the reason for each);
//!   `cargo test --test css -- --nocapture` prints how many pages of each book change.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::{READER_SMALL, reader_family};
use paperust_app::book::RenderConfig;
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, FontMeasure, Page, PageElement, Typesetting};
use paperust_text::Codepoints;

/// Every part off: the styles of parser version 1.
const RULES_OFF: CssRules = CssRules::NONE;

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
        typesetting: Typesetting::VERSION_4,
        css: RULES_OFF,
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

/// Each part alone, by name.
fn parts() -> Vec<(&'static str, CssRules)> {
    let alone = |set: fn(&mut CssRules)| {
        let mut rules = RULES_OFF;
        set(&mut rules);
        rules
    };
    vec![
        ("cascade", alone(|rules| rules.cascade = true)),
        ("text_indent", alone(|rules| rules.text_indent = true)),
        ("page_breaks", alone(|rules| rules.page_breaks = true)),
        ("white_space", alone(|rules| rules.white_space = true)),
        ("display", alone(|rules| rules.display = true)),
    ]
}

/// The books each part changes the pages of, in either layout, and why. Every other book of
/// the corpus keeps its pages: the test books use plain classes and tags, which version 1 knew,
/// and none of the properties it did not read. `all` is every part together.
const CHANGED: &[(&str, &[&str])] = &[
    // Ids, `!important`, the case of tags and the selectors with an ancestor (`div.chapter p`):
    // only the generated book that uses them (an alignment; its indents count for `all`).
    ("cascade", &["css.epub"]),
    // `text-indent`: the `style` attribute of `insets`, `p { text-indent: 1em }` of the style
    // sheet of `many` and of the random books, and the rules that version 1 knew of `css.epub`
    // (`.poem`, `section.flat`: no indent, which counts in the layout with one).
    ("text_indent", TEXT_INDENT),
    // `page-break-before`, `break-after`, `white-space`, `display: block` and `inline`: only the
    // generated book that uses them.
    ("page_breaks", &["css.epub"]),
    ("white_space", &["css.epub"]),
    ("display", &["css.epub"]),
    ("all", TEXT_INDENT),
];

/// The text that a part takes out of a book on purpose, and why.
const TEXT_CHANGES: &[(&str, &str, &str)] = &[
    // `li { display: inline }`: an inline list item is no item of a list, so it has no marker.
    ("display", "css.epub", "•"),
    ("all", "css.epub", "•"),
];

/// The books whose style sheets give an indent.
const TEXT_INDENT: &[&str] = &[
    "insets.html",
    "insets.epub",
    "many.epub",
    "many without toc.epub",
    "random book 0.epub",
    "random book 1.epub",
    "random book 2.epub",
    "random book 3.epub",
    "random book 4.epub",
    "random book 5.epub",
    "css.epub",
];

/// A book of the corpus: its name and where it is.
struct Book {
    name: String,
    source: BookSource,
}

fn books(dir: &Path) -> Vec<Book> {
    corpus::html(&common::testdata(), dir)
        .into_iter()
        .map(|book| {
            let source = match book.entry {
                Some(entry) => BookSource::zip_entry(&book.path, entry),
                None => BookSource::file(&book.path),
            };
            Book { name: book.name, source }
        })
        .collect()
}

/// The pages of a book laid out at once, and whether the layout reached the end: a broken book
/// stops at the page being filled, which is never emitted.
fn laid_out(book: &Book, config: &RenderConfig, work: &Path) -> (Vec<Page>, bool) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = FontMeasure::new(reader_family());
    let Ok(mut parser) = paperust_app::book::open(&book.source, config.clone(), work) else {
        return (Vec::new(), false);
    };
    let mut pages = Vec::new();
    let mut batches = 0;
    while parser.has_more_content() {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 0, &mut || false) {
            return (pages, false);
        }
        batches += 1;
        assert!(batches < 1000, "{}: no progress", book.name);
    }
    (pages, true)
}

/// Characters that a line end may add to a word or take from it (hyphens and the soft hyphen),
/// and the no-break space, which `white-space` puts between words or keeps for a space.
fn is_dropped(cp: u32) -> bool {
    matches!(cp, 0x2D | 0xA0 | 0xAD | 0x058A | 0x2010..=0x2015 | 0x2212)
}

fn word_text(text: &[u8]) -> String {
    Codepoints::new(text).filter(|cp| !is_dropped(*cp)).filter_map(char::from_u32).collect()
}

/// The text of every page: its words concatenated, without the characters of [`is_dropped`].
fn text(pages: &[Page]) -> String {
    pages.iter().flat_map(Page::lines).flat_map(|(line, ..)| &line.words).map(|word| word_text(&word.text)).collect()
}

/// Asserts that the texts are the same, showing where they differ first; of a broken book, one
/// is the start of the other.
fn assert_same_text(after: &str, before: &str, broken: bool, what: &str) {
    if broken && (after.starts_with(before) || before.starts_with(after)) {
        return;
    }
    if after != before {
        let at = after.chars().zip(before.chars()).take_while(|(a, b)| a == b).count();
        let around = |text: &str| text.chars().skip(at.saturating_sub(40)).take(80).collect::<String>();
        panic!("{what} changed the text at character {at}:\n  now:    {}\n  before: {}", around(after), around(before));
    }
}

/// Whether a word ends with a hyphen: a piece of a word split at a line end, or a word with a
/// hyphen of its own, which a line end may split there.
fn ends_with_hyphen(word: &[u8]) -> bool {
    Codepoints::new(word).last().is_some_and(|cp| matches!(cp, 0x2D | 0xAD | 0x058A | 0x2010..=0x2015 | 0x2212))
}

/// Asserts that a place saved in `before` (D5: the start of the page shown) opens in `after` on
/// a page that holds its first word as a word of its own: the last page that starts at or
/// before it, as `PageStore::page_holding` finds it. A page that starts at the same position
/// starts with the same word (of the pages that start in one long word, one does). Only a piece
/// of a word split at a line end (the page before ends with a hyphen, or a piece does) may be
/// split elsewhere now, so then the page holds the word in its text, or starts with another
/// piece of it. A word that `removed` is (a marker an inline list item has no more) is not looked
/// for, but the next one.
fn assert_places_kept(before: &[Page], after: &[Page], removed: Option<&str>, what: &str) {
    let first_word = |page: &Page| {
        let Some(PageElement::Line { line, .. }) = page.elements.first() else { return None };
        line.words.iter().find(|word| Some(word_text(&word.text).as_str()) != removed).cloned()
    };
    for (index, page) in before.iter().enumerate() {
        // A page that starts with a picture starts at it.
        let Some(first) = first_word(page) else { continue };
        let word = word_text(&first.text);
        let found = after.partition_point(|other| other.start <= page.start).saturating_sub(1);
        let Some(other) = after.get(found) else { panic!("{what}: no page for the place of page {index}") };
        let piece = ends_with_hyphen(&first.text)
            || index
                .checked_sub(1)
                .and_then(|previous| before[previous].lines().last())
                .is_some_and(|(last, ..)| last.words.last().is_some_and(|last| ends_with_hyphen(&last.text)));
        let place = format!("{what}: the place of page {index} ({:?}) opens on page {found}", page.start);
        if other.start == page.start {
            // Pages that start in the same long word share its position: one of them starts with
            // the same piece.
            let same = after.iter().filter(|other| other.start == page.start).any(|other| {
                let Some(other) = first_word(other) else { return false };
                let (split, other_word) = (piece || ends_with_hyphen(&other.text), word_text(&other.text));
                other_word == word || (split && (other_word.starts_with(&word) || word.starts_with(&other_word)))
            });
            assert!(same, "{place}, which starts at it with another word than `{word}`");
            continue;
        }
        // `white-space` may join words with no-break spaces: each of them counts, and a word
        // they made wider than the line is cut anywhere.
        let mut joined = false;
        let holds = other.lines().any(|(line, ..)| {
            line.words.iter().any(|other| {
                let other = String::from_utf8_lossy(&other.text);
                joined |= other.contains('\u{a0}');
                other.split('\u{a0}').any(|part| word_text(part.as_bytes()) == word)
            })
        });
        // Inline list items, which lose their markers, join their words when no space is
        // between them (`<li>one</li><li>two</li>`), as CSS has it.
        let contained = (piece || joined || removed.is_some()) && text(std::slice::from_ref(other)).contains(&word);
        assert!(holds || contained, "{place}, without the word `{word}`");
    }
}

/// How many of `after` differ from the page of `before` at the same place, with the pages one has
/// more.
fn changed_pages(before: &[Page], after: &[Page]) -> usize {
    let common = before.iter().zip(after).filter(|(a, b)| a != b).count();
    common + before.len().abs_diff(after.len())
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-css-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn each_part_keeps_the_text_and_the_places_and_changes_only_its_books() {
    let dir = scratch("parts");
    let work = dir.join("work");
    let all = books(&dir);
    assert!(all.len() >= 10 + 67 * 2 + 10 + 4, "only {} books found", all.len());
    let mut named: Vec<(&str, CssRules)> = parts();
    named.push(("all", CssRules::VERSION_2));
    let mut changed: Vec<(&str, Vec<String>)> = named.iter().map(|(name, _)| (*name, Vec::new())).collect();
    for book in &all {
        for config in configs() {
            let (before, finished) = laid_out(book, &config, &work);
            let before_text = text(&before);
            for ((name, rules), (_, books)) in named.iter().zip(changed.iter_mut()) {
                let (after, _) = laid_out(book, &RenderConfig { css: *rules, ..config.clone() }, &work);
                let what = format!("{name} on {} at {}x{}", book.name, config.viewport_width, config.viewport_height);
                let removed = TEXT_CHANGES.iter().find(|(part, changed, _)| part == name && *changed == book.name);
                let before_text = removed.map_or(before_text.clone(), |(.., text)| before_text.replace(text, ""));
                assert_same_text(&text(&after), &before_text, !finished, &what);
                assert_places_kept(&before, &after, removed.map(|(.., text)| *text), &what);
                let count = changed_pages(&before, &after);
                if count > 0 {
                    println!("{what}: {count} of {} pages", before.len());
                    if books.last() != Some(&book.name) {
                        books.push(book.name.clone());
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let expected: Vec<(&str, Vec<String>)> =
        CHANGED.iter().map(|(name, books)| (*name, books.iter().map(|book| book.to_string()).collect())).collect();
    assert!(changed == expected, "the books changed differ; now:\n{changed:#?}");
}

/// The first word of each page of the generated book that uses every part, read by `rules`.
fn page_starts(rules: CssRules) -> Vec<String> {
    let dir = scratch(&format!("starts-{}", rules.bits()));
    let book = books(&dir).into_iter().find(|book| book.name == "css.epub").unwrap();
    let (pages, finished) = laid_out(&book, &RenderConfig { css: rules, ..configs()[0].clone() }, &dir.join("work"));
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(finished);
    pages.iter().filter_map(|page| page.lines().next().map(|(line, ..)| word_text(&line.words[0].text))).collect()
}

/// The page breaks of the style sheet start pages: before each `h2` (none is empty, at the start
/// of a document), after the `div.end` and before the paragraph that asks for it in its `style`.
#[test]
fn page_breaks_start_pages() {
    let before = page_starts(RULES_OFF);
    let after = page_starts(CssRules { page_breaks: true, ..RULES_OFF });
    let parts = |starts: &[String]| starts.iter().filter(|start| *start == "Part").count();
    assert!(parts(&before) < 3, "{before:?}");
    assert_eq!(parts(&after), 3, "{after:?}");
    let at = |word: &str| after.iter().position(|start| start == word);
    assert!(at("Part") < at("after") && at("after") < at("inline"), "{after:?}");
}
