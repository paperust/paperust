//! The typographic scale of layout version 5 and parser version 3: each part alone against the
//! pages of layout version 4 and parser version 2, measured with the four sizes of the built-in
//! reader font, on every book of the corpus of paperust-formats (plain text, Markdown, FB2, HTML
//! and EPUB, the test books and the generated ones) in two layouts:
//!
//! - the words: the text of a book, its words concatenated without hyphens and no-break spaces,
//!   is that of version 4 for every part alone and for all of them together; small capitals
//!   draw lower-case letters as capitals of the smaller size, so with them the text is compared
//!   in capitals;
//! - the places saved in version 4 (the starts of pages, D5) open on a page of version 5 that
//!   holds their word;
//! - which books each part changes, and only those: the heading sizes every book with a heading
//!   of level 1 or 2 (a word of another size than the body text's on its pages) and no other,
//!   the sizes of style sheets the books of [`CHANGED`] (with the reason for each), joining a
//!   word cut by markup ([`GLUED`]: the glue of the HTML parser, and the layout's joined runs,
//!   which FB2 and Markdown glue since version 4) the books with such words, all of them
//!   together the books that any of them changes; `cargo test --test scale -- --nocapture`
//!   prints how many pages of each book change, and the totals.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use paperust_app::book::RenderConfig;
use paperust_fonts::{Dir, Run};
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, LineWord, Page, PageElement, Typesetting};
use paperust_text::Codepoints;

/// The layouts: the snapshots' (justified, no indent), and a small screen with an indent, wide
/// spacing and taller lines; both of version 4, read by parser version 2.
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
        css: CssRules::VERSION_2,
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

/// A part of the scale: its name, and the configuration of version 4 with it on.
type Part = (&'static str, fn(&RenderConfig) -> RenderConfig);

/// Each part alone, and all of them: the configuration of the reader.
const PARTS: &[Part] = &[
    ("heading_sizes", |config| RenderConfig {
        typesetting: Typesetting { heading_sizes: true, ..config.typesetting },
        ..config.clone()
    }),
    ("font_size", |config| RenderConfig { css: CssRules { font_size: true, ..config.css }, ..config.clone() }),
    ("line_height", |config| RenderConfig { css: CssRules { line_height: true, ..config.css }, ..config.clone() }),
    ("small_caps", |config| RenderConfig { css: CssRules { small_caps: true, ..config.css }, ..config.clone() }),
    // A word cut by markup kept whole: the glue of the HTML parser, and the layout joining a
    // glued run to the word before it (FB2 and Markdown have emitted glue since version 4).
    ("glue", |config| RenderConfig {
        typesetting: Typesetting { joined_runs: true, ..config.typesetting },
        css: CssRules { glue: true, ..config.css },
        ..config.clone()
    }),
    // Parser version 3: the notes of version 4 change the text, `tests/notes.rs` shows how.
    ("all", |config| RenderConfig { typesetting: Typesetting::CURRENT, css: CssRules::VERSION_3, ..config.clone() }),
];

/// The books each part of the style sheets changes the pages of, in either layout, and why.
/// Every other book keeps its pages.
const CHANGED: &[(&str, &[&str])] = &[
    // `sup`, smaller by default: the generated footnotes, alone and in the books made of them,
    // and the generated book of notes; and the generated book of every property, whose style
    // sheet gives sizes.
    (
        "font_size",
        &[
            "footnotes.html",
            "footnotes.epub",
            "many.epub",
            "many without toc.epub",
            "too much css.epub",
            "random book 0.epub",
            "css.epub",
            "notes.epub",
        ],
    ),
    // Only the generated book of every property: no test book gives a line height or small
    // capitals.
    ("line_height", &["css.epub"]),
    ("small_caps", &["css.epub"]),
];

/// The books whose pages joining glued runs changes, by kind (the names of generated books
/// repeat across kinds): those with a word cut by markup (`note<sup>12</sup>`, `**bold**er`).
const GLUED: &[(&str, &[&str])] = &[
    ("txt", &[]),
    (
        "md",
        &[
            "cjk",
            "features.md",
            "features.md.zip:docs/features.md",
            "glued styles",
            "library.zip:Лорем/Ипсум/features.md",
            "random 1",
            "random 10",
            "random 11",
            "random 12",
            "random 13",
            "random 14",
            "random 16",
            "random 17",
            "random 18",
            "random 19",
            "random 20",
            "random 21",
            "random 24",
            "random 27",
            "random 28",
            "random 29",
            "random 3",
            "random 5",
            "random 6",
            "random 7",
            "random 9",
        ],
    ),
    (
        "fb2",
        &[
            "every element",
            "generated.fb2.zip:every-element.fb2",
            "random 12",
            "random 15",
            "random 31",
            "random 9",
            "styled long paragraph",
            "words cut by markup",
        ],
    ),
    (
        "html",
        &[
            "every element.epub",
            "every element.html",
            "generated.html.zip:every-element.html",
            "many without toc.epub",
            "many.epub",
            "random book 0.epub",
            "random book 1.epub",
            "reference.epub",
            "styled long paragraph.epub",
            "styled long paragraph.html",
            "styles without spaces.epub",
            "styles without spaces.html",
            "too much css.epub",
        ],
    ),
];

/// A book of the corpus: its name and where it is.
struct Book {
    name: String,
    source: BookSource,
}

fn books(kind: &str, dir: &Path) -> Vec<Book> {
    let testdata = common::testdata();
    let file = |name: String, path: PathBuf| Book { name, source: BookSource::file(&path) };
    match kind {
        "txt" => corpus::txt(&testdata, dir).into_iter().map(|(name, path)| file(name, path)).collect(),
        "md" => corpus::markdown(&testdata, dir).into_iter().map(|(name, path)| file(name, path)).collect(),
        _ => {
            let all = if kind == "fb2" { corpus::fb2(&testdata, dir) } else { corpus::html(&testdata, dir) };
            all.into_iter()
                .map(|book| match book.entry {
                    Some(entry) => Book { name: book.name, source: BookSource::zip_entry(&book.path, entry) },
                    None => file(book.name, book.path),
                })
                .collect()
        }
    }
}

/// The pages of a book laid out at once with the four sizes, and whether the layout reached the
/// end: a broken book stops at the page being filled, which is never emitted.
fn laid_out(book: &Book, config: &RenderConfig, work: &Path) -> (Vec<Page>, bool) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(config.typesetting.shaper());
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
/// and the no-break space.
fn is_dropped(cp: u32) -> bool {
    matches!(cp, 0x2D | 0xA0 | 0xAD | 0x058A | 0x2010..=0x2015 | 0x2212)
}

fn word_text(text: &[u8]) -> String {
    Codepoints::new(text).filter(|cp| !is_dropped(*cp)).filter_map(char::from_u32).collect()
}

/// The text of pages: their words concatenated, without the characters of [`is_dropped`].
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

/// Asserts that a place saved in `before` (D5: the start of the page shown) opens in `after` on
/// the page that holds its first word, the last that starts at or before it, as
/// `PageStore::page_holding` finds it, or one of the pages that start at the same position (in
/// one long word). A word split at a line end may be split elsewhere now, and a word of small
/// capitals is in pieces of two sizes: the text of those pages (and of the next, for a piece
/// split across them) holds the word, or one of them starts with another piece of it; in
/// capitals with `caps`.
fn assert_places_kept(before: &[Page], after: &[Page], caps: bool, what: &str) {
    let fold = |text: String| if caps { text.to_uppercase() } else { text };
    for (index, page) in before.iter().enumerate() {
        let Some(PageElement::Line { line, .. }) = page.elements.first() else { continue };
        let Some(first) = line.words.first() else { continue };
        let word = fold(word_text(&first.text));
        let found = after.partition_point(|other| other.start <= page.start).saturating_sub(1);
        assert!(found < after.len(), "{what}: no page for the place of page {index}");
        // The pages that start in one long word share its position: any of them.
        let first = after.partition_point(|other| other.start < page.start).min(found);
        let holds = fold(text(&after[first..(found + 2).min(after.len())])).contains(&word)
            || after[first..=found].iter().any(|other| {
                // A word cut into pieces at line ends, which now start the page elsewhere in it.
                let Some(PageElement::Line { line, .. }) = other.elements.first() else { return false };
                let other = line.words.first().map(|word| fold(word_text(&word.text))).unwrap_or_default();
                !other.is_empty() && (word.contains(&other) || other.contains(&word))
            })
            // Or the long word that the piece is of starts on the page before now, and the page goes
            // on in it.
            || first.checked_sub(1).is_some_and(|previous| fold(text(&after[previous..first])).contains(&word));
        assert!(holds, "{what}: the place of page {index} ({:?}) opens on page {found}, without `{word}`", page.start);
    }
}

/// How many of `after` differ from the page of `before` at the same place, with the pages one has
/// more.
fn changed_pages(before: &[Page], after: &[Page]) -> usize {
    let common = before.iter().zip(after).filter(|(a, b)| a != b).count();
    common + before.len().abs_diff(after.len())
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-scale-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Checks every book of `kind` by every part; returns the books each part changed.
fn check_kind(kind: &str) -> Vec<(&'static str, Vec<String>)> {
    let dir = scratch(kind);
    let work = dir.join("work");
    let all = books(kind, &dir);
    assert!(!all.is_empty(), "no {kind} books");
    let mut changed: Vec<(&str, Vec<String>)> = PARTS.iter().map(|(name, _)| (*name, Vec::new())).collect();
    // Pages changed and laid out, by part.
    let mut totals = vec![(0, 0); PARTS.len()];
    for book in &all {
        for config in configs() {
            let (before, finished) = laid_out(book, &config, &work);
            let before_text = text(&before);
            for (((name, part), (_, books)), total) in PARTS.iter().zip(changed.iter_mut()).zip(totals.iter_mut()) {
                let (after, _) = laid_out(book, &part(&config), &work);
                let what = format!("{name} on {} at {}x{}", book.name, config.viewport_width, config.viewport_height);
                let caps = matches!(*name, "small_caps" | "all");
                let (now, was) = if caps {
                    (text(&after).to_uppercase(), before_text.to_uppercase())
                } else {
                    (text(&after), before_text.clone())
                };
                assert_same_text(&now, &was, !finished, &what);
                assert_places_kept(&before, &after, caps, &what);
                let count = changed_pages(&before, &after);
                let sized = after.iter().flat_map(Page::lines).flat_map(|(line, ..)| &line.words);
                let sized = sized.filter(|word| word.size != 0).count();
                if *name == "heading_sizes" {
                    assert_eq!(count > 0, sized > 0, "{what}: {count} pages changed, {sized} words of heading sizes");
                }
                *total = (total.0 + count, total.1 + before.len());
                if count > 0 {
                    println!("{what}: {count} of {} pages, {sized} words not of the body size", before.len());
                    if books.last() != Some(&book.name) {
                        books.push(book.name.clone());
                    }
                }
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    for ((name, books), (pages, of)) in changed.iter().zip(&totals) {
        println!("{kind} total: {name} changes {} of {} books, {pages} of {of} pages", books.len(), all.len());
    }
    changed
}

/// The books of `kind` each part changes: the heading sizes those it changed (checked by book),
/// the parts of the style sheets those [`CHANGED`] lists, the glue those [`GLUED`] lists, all of
/// them those any part changed.
fn expected(kind: &str, names: &[String], changed: &[(&str, Vec<String>)]) -> Vec<(&'static str, Vec<String>)> {
    let headings = &changed[0].1;
    let find = |table: &[(&str, &'static [&'static str])], key: &str| {
        table.iter().find(|(name, _)| *name == key).map_or(&[][..], |(_, books)| *books)
    };
    let glued = find(GLUED, kind);
    let listed = |part: &str| if part == "glue" { glued } else { find(CHANGED, part) };
    let of_part = |part: &str| -> Vec<String> {
        let books = names.iter().filter(|name| match part {
            "heading_sizes" => headings.contains(name),
            "all" => {
                headings.contains(name)
                    || glued.contains(&name.as_str())
                    || CHANGED.iter().any(|(_, books)| books.contains(&name.as_str()))
            }
            part => listed(part).contains(&name.as_str()),
        });
        books.cloned().collect()
    };
    PARTS.iter().map(|(name, _)| (*name, of_part(name))).collect()
}

fn check(kind: &str) {
    let dir = scratch(&format!("{kind}-names"));
    let names: Vec<String> = books(kind, &dir).into_iter().map(|book| book.name).collect();
    std::fs::remove_dir_all(&dir).unwrap();
    let changed = check_kind(kind);
    assert!(changed == expected(kind, &names, &changed), "the books changed differ; now:\n{changed:#?}");
}

#[test]
fn plain_text() {
    check("txt");
}

#[test]
fn markdown() {
    check("md");
}

#[test]
fn fb2() {
    check("fb2");
}

#[test]
fn html_and_epub() {
    check("html");
}

/// Draws a page as the reader draws it (each word in the face of its size, the words of a line
/// on the baseline of the largest, raised or lowered from it, a frame for each picture), with a margin of 8 pixels, black
/// on white.
fn draw(page: &Page, config: &RenderConfig) -> Vec<bool> {
    use paperust_gfx::{Orientation, Renderer};
    use paperust_platform::{Color, Framebuffer};
    let (width, height) = (i32::from(config.viewport_width) + 16, i32::from(config.viewport_height) + 16);
    let mut renderer = Renderer::new(Framebuffer::new(width as u16, height as u16));
    let ids = paperust_builtin_fonts::READER_SIZES;
    for (id, family) in ids.iter().zip(common::reader_sizes()) {
        renderer.insert_font(*id, family.clone());
    }
    let ascender = |size: i8| i32::from(common::reader_sizes()[(1 + size).clamp(0, 3) as usize].regular.ascender());
    let mut canvas = renderer.canvas(Orientation::LandscapeCounterClockwise);
    canvas.clear_screen(Color::White);
    let shaper = config.typesetting.shaper();
    for element in &page.elements {
        match element {
            PageElement::Line { line, x, y } => {
                let baseline = line.words.iter().map(|word| ascender(word.size)).max().unwrap_or(0);
                for word in &line.words {
                    let word_x = 8 + i32::from(*x) + i32::from(word.x);
                    let font = ids[(1 + word.size).clamp(0, 3) as usize];
                    let raise = LineWord::raise(word.baseline, ascender(word.size));
                    let top = 8 + i32::from(*y) + baseline - ascender(word.size) - raise;
                    let run = Run::new(&word.text, if word.rtl { Dir::Rtl } else { Dir::Ltr });
                    canvas.draw_run(font, word_x, top, run, true, word.style, &shaper);
                }
            }
            PageElement::Image { x, y, width, height, .. } => {
                let (x, y, w, h) = (8 + i32::from(*x), 8 + i32::from(*y), i32::from(*width), i32::from(*height));
                for (left, top, w, h) in [(x, y, w, 1), (x, y + h - 1, w, 1), (x, y, 1, h), (x + w - 1, y, 1, h)] {
                    canvas.fill_rect(left, top, w, h, Color::Black);
                }
            }
        }
    }
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixel(x, y) == Some(Color::Black))
        .collect()
}

/// A PGM of two pages drawn side by side, and a third panel of the pixels that differ.
fn side_by_side(before: &Page, after: &Page, config: &RenderConfig) -> Vec<u8> {
    let (a, b) = (draw(before, config), draw(after, config));
    let (width, height) = (usize::from(config.viewport_width) + 16, usize::from(config.viewport_height) + 16);
    let mut pgm = format!("P5\n{} {height}\n255\n", width * 3 + 8).into_bytes();
    for y in 0..height {
        let row = |image: &[bool]| {
            image[y * width..(y + 1) * width].iter().map(|black| if *black { 0u8 } else { 255 }).collect::<Vec<_>>()
        };
        pgm.extend(row(&a));
        pgm.extend([128; 4]);
        pgm.extend(row(&b));
        pgm.extend([128; 4]);
        pgm.extend((0..width).map(|x| if a[y * width + x] != b[y * width + x] { 0u8 } else { 255 }));
    }
    pgm
}

/// Not a check, a picture for the eye: pages of version 4 and of version 5 side by side, with a
/// third panel of the pixels that differ, as PGM files in `out/g6/` of the repository: HTML
/// headings, a Markdown header, an FB2 title, the sizes, line heights and small capitals of the
/// style sheet of the generated `css.epub`, and the raised note numbers of the footnotes.
/// `cargo test --release -p paperust-app --test scale -- --ignored --nocapture draw`.
#[test]
#[ignore]
fn draw_pages_of_version_4_and_5() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/g6");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = scratch("draw");
    let work = dir.join("work");
    let all: Vec<Book> = ["md", "fb2", "html"].iter().flat_map(|kind| books(kind, &dir)).collect();
    let config = configs()[0].clone();
    let after_config = (PARTS.last().unwrap().1)(&config);
    // A book, a short name, and the words of the pages to draw (capitals of small capitals).
    let picked: [(&str, &str, &[&str]); 6] = [
        ("headings.html", "html-headings", &[]),
        ("features.md", "markdown", &[]),
        ("reference.fb2", "fb2-title", &[]),
        ("css.epub", "css-sizes", &["thirteen"]),
        ("css.epub", "small-caps", &["APITALS"]),
        ("footnotes.html", "superscripts", &[]),
    ];
    for (name, short, words) in picked {
        let Some(book) = all.iter().find(|book| book.name == name) else { panic!("no book {name}") };
        let (before, _) = laid_out(book, &config, &work);
        let (after, _) = laid_out(book, &after_config, &work);
        let holds = |page: &Page| {
            page.lines().flat_map(|(line, ..)| &line.words).any(|word| words.iter().any(|w| word.text == w.as_bytes()))
        };
        let drawn: Vec<(usize, usize)> = if words.is_empty() {
            let differing = (0..before.len().min(after.len())).filter(|index| before[*index] != after[*index]);
            differing.take(2).map(|index| (index, index)).collect()
        } else {
            let found = after.iter().position(holds).unwrap_or_else(|| panic!("{name}: no page with {words:?}"));
            let start = after[found].start;
            let previous = before.partition_point(|page| page.start <= start).saturating_sub(1);
            vec![(previous, found)]
        };
        for (old, new) in &drawn {
            let pgm = side_by_side(&before[*old], &after[*new], &config);
            std::fs::write(out.join(format!("{short}-page{new}.pgm")), pgm).unwrap();
        }
        eprintln!("{name}: {} pages in version 4, {} in version 5, drawn {drawn:?}", before.len(), after.len());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
