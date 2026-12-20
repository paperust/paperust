//! The typesetting rules of layout version 4 (`Typesetting` of paperust-layout), each alone
//! against the pages of version 3, on every book of the corpus of paperust-formats (plain text,
//! Markdown, FB2, HTML and EPUB, the test books and the generated ones) in two layouts:
//!
//! - the words: whatever the rules move, the text of a book is the same, so no word is lost or
//!   repeated. The words of all pages, concatenated without the hyphens, are those of version 3
//!   for every rule alone and for all of them together (a word that bidi draws in pieces, or a
//!   CJK word broken into glued pieces, is the same text in the same order);
//! - the places saved in version 3 (the starts of pages, D5) open on a page of version 4 that
//!   holds their word;
//! - what each rule changes, and only that (the checks below, one per rule): bidi only books
//!   with right-to-left text, the CJK breaks only books with ideographic text; `cargo test
//!   --test typesetting -- --nocapture` prints how many pages of how many books each rule
//!   changes.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};

use common::READER_SMALL;
use paperust_app::book::RenderConfig;
use paperust_fonts::{Dir, Run};
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, FontMeasure, Page, PageElement, TextLine, Typesetting};
use paperust_text::{Codepoints, bidi, linebreak};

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
        typesetting: Typesetting::VERSION_3,
        css: paperust_formats::CssRules::VERSION_2,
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

/// Each rule of version 4 alone, on the rules of version 3, by name.
fn rules() -> Vec<(&'static str, Typesetting)> {
    let alone = |set: fn(&mut Typesetting)| {
        let mut typesetting = Typesetting::VERSION_3;
        set(&mut typesetting);
        typesetting
    };
    vec![
        ("fractional_advances", alone(|rules| rules.fractional_advances = true)),
        ("kerning", alone(|rules| rules.kerning = true)),
        ("advance_widths", alone(|rules| rules.advance_widths = true)),
        ("bidi", alone(|rules| rules.bidi = true)),
        ("cjk_breaks", alone(|rules| rules.cjk_breaks = true)),
    ]
}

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

/// The pages of a book laid out at once to its end, its pictures converted in `work`.
fn pages(book: &Book, config: &RenderConfig, work: &Path) -> Vec<Page> {
    laid_out(book, config, work).0
}

/// The pages of a book laid out at once, and whether the layout reached the end: a broken book
/// stops at the page being filled, which is never emitted.
fn laid_out(book: &Book, config: &RenderConfig, work: &Path) -> (Vec<Page>, bool) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = FontMeasure::with_shaper(common::reader_family(), config.typesetting.shaper());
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

/// Characters that a line end may add to a word or take from it: hyphens (a hyphen shown at a
/// split, or a word split after its own) and the soft hyphen.
fn is_dropped(cp: u32) -> bool {
    matches!(cp, 0x2D | 0xAD | 0x058A | 0x2010..=0x2015 | 0x2212)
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

/// The text lines of the pages.
fn lines(pages: &[Page]) -> impl Iterator<Item = &TextLine> {
    pages.iter().flat_map(|page| page.lines().map(|(line, ..)| line))
}

/// Asserts that the words, concatenated, are the same text, showing where they differ first; of
/// a broken book, one is the start of the other.
fn assert_same_text(after: &[String], before: &[String], broken: bool, what: &str) {
    let (after, before) = (after.concat(), before.concat());
    if broken && (after.starts_with(&before) || before.starts_with(&after)) {
        return;
    }
    if after != before {
        let at = after.chars().zip(before.chars()).take_while(|(a, b)| a == b).count();
        let around = |text: &str| text.chars().skip(at.saturating_sub(40)).take(80).collect::<String>();
        panic!(
            "{what} changed the text at character {at}:\n  now:    {}\n  before: {}",
            around(&after),
            around(&before)
        );
    }
}

fn word_text(text: &[u8]) -> String {
    Codepoints::new(text).filter(|cp| !is_dropped(*cp)).filter_map(char::from_u32).collect()
}

/// The line of a page that has `word`, as a word of its own.
fn line_of(page: &Page, word: &str) -> Option<usize> {
    page.lines().position(|(line, ..)| line.words.iter().any(|other| word_text(&other.text) == word))
}

/// Asserts that a place saved in `before` (D5: the start of the page shown) opens in `after` on
/// a page that holds its word: the last page that starts at or before it, as
/// `PageStore::page_holding` finds it. This is what a reader sees after the update: the cache of
/// version 3 is laid out again, and the saved place finds its page by its start. Returns on
/// which line of that page each word is. `joined`: the book has words that version 4 draws in
/// pieces (bidi) or glues to others (CJK), so the word may be on the page inside another.
fn assert_places_kept(before: &[Page], after: &[Page], joined: bool, what: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    for (index, page) in before.iter().enumerate() {
        // The first word as it is on the page. A page that starts with a picture starts at it.
        let Some(PageElement::Line { line, .. }) = page.elements.first() else { continue };
        let word = word_text(&line.words[0].text);
        let found = after.partition_point(|other| other.start <= page.start).saturating_sub(1);
        let Some(other) = after.get(found) else { panic!("{what}: no page for the place of page {index}") };
        // A page that starts at the same position starts with the same word, maybe another
        // piece of it: positions are of words, not of their pieces.
        if other.start == page.start {
            lines.push(0);
            continue;
        }
        if let Some(at) = line_of(other, &word) {
            lines.push(at);
            continue;
        }
        // A piece of a split word (the page before ends with a hyphen, or it does), or a word
        // with a hyphen of its own, may be split elsewhere now: the word is on the page, in
        // other pieces.
        let ends_split = |text: &[u8]| ends_with_hyphen(text);
        let raw = &line.words[0].text;
        let piece = (0..raw.len()).any(|end| ends_split(&raw[..=end]))
            || index
                .checked_sub(1)
                .and_then(|before_index| before[before_index].lines().last())
                .is_some_and(|(last, ..)| last.words.last().is_some_and(|word| ends_split(&word.text)));
        let text = words(std::slice::from_ref(other)).concat();
        assert!(
            (piece || joined) && text.contains(&word),
            "{what}: the place of page {index} opens on page {found}, without the word `{word}`"
        );
    }
    lines
}

/// How many of `after` differ from the page of `before` at the same place, with the pages one has
/// more.
fn changed_pages(before: &[Page], after: &[Page]) -> usize {
    let common = before.iter().zip(after).filter(|(a, b)| a != b).count();
    common + before.len().abs_diff(after.len())
}

/// What the layouts of one book give, by rule.
struct Layouts {
    /// The layout stopped before the end of the book: the text of the page being filled is
    /// missing, more or less of it as lines went there.
    broken: bool,
    none: Vec<Page>,
    all: Vec<Page>,
    alone: Vec<Vec<Page>>,
}

fn layouts(book: &Book, config: &RenderConfig, work: &Path) -> Layouts {
    let with = |typesetting| pages(book, &RenderConfig { typesetting, ..config.clone() }, work);
    let (none, finished) =
        laid_out(book, &RenderConfig { typesetting: Typesetting::VERSION_3, ..config.clone() }, work);
    Layouts {
        broken: !finished,
        none,
        all: with(Typesetting::VERSION_4),
        alone: rules().into_iter().map(|(_, typesetting)| with(typesetting)).collect(),
    }
}

/// Whether a word of the pages has a character of `class`.
fn has_text(pages: &[Page], class: fn(u32) -> bool) -> bool {
    lines(pages).flat_map(|line| &line.words).any(|word| Codepoints::new(&word.text).any(class))
}

/// Whether the pages have a line set from the right (the paragraph is right to left).
fn has_right_to_left_line(pages: &[Page]) -> bool {
    lines(pages).any(|line| line.style == BlockStyle::Right)
}

/// Checks the words of a book under every rule, and what each rule changed. Returns the pages of
/// version 3, per rule the pages it changed and the pages it made, and the line of each saved
/// place on the page it opens on.
fn check_book(book: &Book, config: &RenderConfig, work: &Path) -> (usize, Vec<(usize, usize)>, Vec<usize>, usize) {
    let layouts = layouts(book, config, work);
    let none = words(&layouts.none);
    let name = &book.name;
    let right_to_left = has_text(&layouts.none, bidi::is_rtl) || has_right_to_left_line(&layouts.none);
    let ideographic = has_text(&layouts.none, linebreak::is_ideographic);
    let place_lines = if layouts.broken {
        Vec::new()
    } else {
        assert_places_kept(&layouts.none, &layouts.all, right_to_left || ideographic, name)
    };
    let mut changed = Vec::new();
    for ((rule, _), pages) in rules().iter().zip(&layouts.alone) {
        let words = words(pages);
        assert_same_text(&words, &none, layouts.broken, &format!("{name}: {rule}"));
        let count = changed_pages(&layouts.none, pages);
        // Only right-to-left text is resolved and reordered: a book without a character of
        // classes R, AL or AN, nor a right-to-left paragraph, keeps its pages. Only words with
        // ideographic characters break otherwise. The other rules move words and break lines
        // elsewhere; a word split at a line end may be split elsewhere, which the concatenated
        // text (above) allows.
        let only = match *rule {
            "bidi" => right_to_left,
            "cjk_breaks" => ideographic,
            _ => true,
        };
        assert!(count == 0 || only, "{name}: {rule} changed {count} pages without the text it is for");
        if !layouts.broken {
            assert_places_kept(&layouts.none, pages, right_to_left || ideographic, &format!("{name}: {rule}"));
        }
        changed.push((count, pages.len()));
    }
    assert_same_text(&words(&layouts.all), &none, layouts.broken, &format!("{name}: the rules"));
    (layouts.none.len(), changed, place_lines, changed_pages(&layouts.none, &layouts.all))
}

fn check_kind(kind: &str) {
    let dir = std::env::temp_dir().join(format!("paperust-typesetting-{kind}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let books = books(kind, &dir);
    assert!(books.len() > 50, "only {} books", books.len());
    let rules = rules();
    let (mut pages_total, mut changed, mut books_changed) = (0, vec![0; rules.len()], vec![0; rules.len()]);
    let mut made = vec![0; rules.len()];
    let mut place_lines = Vec::new();
    let (mut all_changed, mut all_books) = (0, 0);
    for config in configs() {
        for book in &books {
            let (pages, changes, lines, all) = check_book(book, &config, &work);
            pages_total += pages;
            all_changed += all;
            all_books += usize::from(all > 0);
            place_lines.extend(lines);
            for (index, (count, pages)) in changes.into_iter().enumerate() {
                changed[index] += count;
                made[index] += pages;
                books_changed[index] += usize::from(count > 0);
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    for (index, (rule, _)) in rules.iter().enumerate() {
        eprintln!(
            "{kind}: {rule} changes {} of {pages_total} pages ({} pages after), in {} of {} layouts of books",
            changed[index],
            made[index],
            books_changed[index],
            books.len() * 2
        );
    }
    eprintln!(
        "{kind}: the rules together change {all_changed} of {pages_total} pages, in {all_books} of {} layouts of books",
        books.len() * 2
    );
    // Lines that break elsewhere move the words of a page up or down, more so after a run of
    // such pages, so the word of a saved place can be lower on its page.
    let top = place_lines.iter().filter(|line| **line < 7).count();
    eprintln!(
        "{kind}: {} saved places open on their word, {top} of them in the first 7 lines, the lowest on line {}",
        place_lines.len(),
        place_lines.iter().max().map_or(0, |line| line + 1)
    );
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

/// Draws a page as the reader draws it (the words at their places, a frame for each picture),
/// with a margin of 8 pixels, black on white.
fn draw(page: &Page, config: &RenderConfig) -> Vec<bool> {
    use paperust_gfx::{Orientation, Renderer};
    use paperust_platform::{Color, Framebuffer};
    let (width, height) = (i32::from(config.viewport_width) + 16, i32::from(config.viewport_height) + 16);
    let mut renderer = Renderer::new(Framebuffer::new(width as u16, height as u16));
    renderer.insert_font(paperust_builtin_fonts::READER_SMALL, common::reader_family().clone());
    let mut canvas = renderer.canvas(Orientation::LandscapeCounterClockwise);
    canvas.clear_screen(Color::White);
    for element in &page.elements {
        match element {
            PageElement::Line { line, x, y } => {
                for word in &line.words {
                    let word_x = 8 + i32::from(*x) + i32::from(word.x);
                    let font = paperust_builtin_fonts::READER_SMALL;
                    let shaper = config.typesetting.shaper();
                    let run = Run::new(&word.text, if word.rtl { Dir::Rtl } else { Dir::Ltr });
                    canvas.draw_run(font, word_x, 8 + i32::from(*y), run, true, word.style, &shaper);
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

/// A PGM of two pages drawn side by side, each with the spacing of its configuration, and a third
/// panel of the pixels that differ.
fn side_by_side(before: (&Page, &RenderConfig), after: (&Page, &RenderConfig)) -> Vec<u8> {
    let config = before.1;
    let (a, b) = (draw(before.0, before.1), draw(after.0, after.1));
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

/// Not a check, a picture for the eye: pages of version 3 and of version 4 side by side, with
/// a third panel of the pixels that differ, as PGM files in `out/b7/` of the repository: Latin
/// with kerning and fractional advances, Arabic mixed with Latin and digits, the generated
/// right-to-left HTML and the CJK book (the built-in faces have no CJK or Hebrew glyphs, which
/// show as `?`; the breaks are what to look at).
/// `cargo test --release -p paperust-app --test typesetting -- --ignored --nocapture draw`.
#[test]
#[ignore]
fn draw_pages_of_version_3_and_4() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/b7");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = std::env::temp_dir().join(format!("paperust-typesetting-draw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let all: Vec<Book> = ["txt", "fb2", "html"].iter().flat_map(|kind| books(kind, &dir)).collect();
    let with = |config: &RenderConfig, typesetting| RenderConfig { typesetting, ..config.clone() };
    let picked = [
        ("reference.txt", "latin", configs()[0].clone()),
        ("scripts.fb2", "arabic", configs()[0].clone()),
        ("rtl", "rtl-html", configs()[1].clone()),
        ("cjk", "cjk", configs()[1].clone()),
    ];
    for (name, short, config) in picked {
        let named = |book: &&Book| {
            let file = book.name.rsplit(':').next().unwrap_or_default();
            file == name || file.split('.').next() == Some(name)
        };
        let Some(book) = all.iter().find(named) else { panic!("no book {name}") };
        let (v3, v4) = (with(&config, Typesetting::VERSION_3), with(&config, Typesetting::VERSION_4));
        let (before, after) = (pages(book, &v3, &work), pages(book, &v4, &work));
        let differing: Vec<usize> =
            (0..before.len().min(after.len())).filter(|index| before[*index] != after[*index]).take(2).collect();
        for index in &differing {
            let pgm = side_by_side((&before[*index], &v3), (&after[*index], &v4));
            std::fs::write(out.join(format!("{short}-page{index}.pgm")), pgm).unwrap();
        }
        eprintln!(
            "{}: {} pages in version 3, {} in version 4, drawn {differing:?}",
            book.name,
            before.len(),
            after.len()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
