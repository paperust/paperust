//! The typesetting rules of layout version 3 (`Typesetting` of paperust-layout), each against the
//! pages of version 2, on every book of the corpus of paperust-formats (plain text, Markdown,
//! FB2, HTML and EPUB, the test books and the generated ones) in two layouts:
//!
//! - the words: whatever the rules move, the text of a book is the same, so no word is lost or
//!   repeated. The words of all pages, concatenated without the hyphens and the indent, are those
//!   of version 2 for every rule alone and for all of them together; split into words where a
//!   space separates them, they are too, except where a rule joins or splits words on purpose;
//! - the places saved in version 2 (the starts of pages, D5) open on a page of version 3 that
//!   holds their word;
//! - what each rule changes, and only that (the checks below, one per rule); `cargo test --test
//!   typesetting -- --nocapture` prints how many pages of how many books each rule changes;
//! - the fractional advances and the kerning of the reader faces (`Typesetting::FINE`, not on
//!   yet; the kerning is that of the faces of `testdata/fonts/kerned`) against version 3: the
//!   same text, the places saved in version 3 open on a page that holds their word, and how
//!   many pages they change.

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
        // The pages of layout version 2 were those of parser version 1.
        css: paperust_formats::CssRules::VERSION_1,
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
    vec![
        ("hyphen_flag", alone(|rules| rules.hyphen_flag = true)),
        ("spread_leftover", alone(|rules| rules.spread_leftover = true)),
        ("indent_box", alone(|rules| rules.indent_box = true)),
        ("widows_orphans", alone(|rules| rules.widows_orphans = true)),
        ("keep_with_next", alone(|rules| rules.keep_with_next = true)),
    ]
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
    laid_out(book, config, work).0
}

/// The pages of a book laid out at once, and whether the layout reached the end: a broken book
/// stops at the page being filled, which is never emitted.
fn laid_out(book: &Book, config: &RenderConfig, work: &Path) -> (Vec<Page>, bool) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = FontMeasure::with_shaper(common::family_for(&config.typesetting), config.typesetting.shaper());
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

/// The text lines of the pages.
fn lines(pages: &[Page]) -> impl Iterator<Item = &TextLine> {
    pages.iter().flat_map(|page| page.lines().map(|(line, ..)| line))
}

/// The text of each line of the pages, with the indent of version 2 left out, and the page and
/// the place on it of each line.
fn line_texts(pages: &[Page]) -> Vec<(usize, i16, String)> {
    let mut out = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        for (line, _, y) in page.lines() {
            let words: Vec<String> = line
                .words
                .iter()
                .map(|word| {
                    String::from_utf8_lossy(&word.text).trim_start_matches(['\u{2002}', '\u{2003}']).to_string()
                })
                .collect();
            out.push((index, y, words.join(" ")));
        }
    }
    out
}

/// The lines of the pages in order, wherever they are.
fn lines_in_order(pages: &[Page]) -> Vec<TextLine> {
    lines(pages).cloned().collect()
}

/// The pages with every word at the start of its line.
fn without_x(pages: &[Page]) -> Vec<Page> {
    let mut pages = pages.to_vec();
    for element in pages.iter_mut().flat_map(|page| page.elements.iter_mut()) {
        if let PageElement::Line { line, .. } = element {
            line.words.iter_mut().for_each(|word| word.x = 0);
        }
    }
    pages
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
/// version 2 is laid out again, and the saved place finds its page by its start. Returns on
/// which line of that page each word is. `joined`: the book has words that version 2 joined to
/// the next across a trailing soft hyphen ([`Typesetting::hyphen_flag`]).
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
        laid_out(book, &RenderConfig { typesetting: Typesetting::VERSION_2, ..config.clone() }, work);
    Layouts {
        broken: !finished,
        none,
        all: with(Typesetting::CURRENT),
        alone: rules().into_iter().map(|(_, typesetting)| with(typesetting)).collect(),
    }
}

/// Checks the words of a book under every rule, and what each rule changed. Returns the pages of
/// version 2, per rule the pages it changed and the pages it made, and the line of each saved
/// place on the page it opens on.
fn check_book(book: &Book, config: &RenderConfig, work: &Path) -> (usize, Vec<(usize, usize)>, Vec<usize>, usize) {
    let layouts = layouts(book, config, work);
    let none = words(&layouts.none);
    let name = &book.name;
    let place_lines = if layouts.broken {
        Vec::new()
    } else {
        assert_places_kept(&layouts.none, &layouts.all, has_trailing_soft_hyphen(&book.bytes), name)
    };
    let mut changed = Vec::new();
    for ((rule, _), pages) in rules().iter().zip(&layouts.alone) {
        let words = words(pages);
        assert_same_text(&words, &none, layouts.broken, &format!("{name}: {rule}"));
        let count = changed_pages(&layouts.none, pages);
        match *rule {
            // A word of the content that ends with a soft hyphen is no longer joined to the next.
            "hyphen_flag" => {
                if count > 0 {
                    assert!(has_trailing_soft_hyphen(&book.bytes), "{name}: {rule} changed {count} pages");
                }
            }
            // Only the words of justified lines move, each by less than a pixel per word: to the
            // right, or to the left in right-to-left lines.
            "spread_leftover" => {
                assert_eq!(words, none, "{name}: {rule} changed the words");
                assert_eq!(without_x(pages), without_x(&layouts.none), "{name}: {rule} changed more than places");
                for (after, before) in lines(pages).zip(lines(&layouts.none)) {
                    for (a, b) in after.words.iter().zip(&before.words) {
                        let moved = usize::from(a.x.abs_diff(b.x));
                        assert!(
                            moved == 0 || (after.style == BlockStyle::Justified && moved < after.words.len()),
                            "{name}: {rule} moved a word from {} to {}",
                            b.x,
                            a.x
                        );
                    }
                }
            }
            // The em and en spaces leave the first word of each paragraph and become space before
            // it: nothing changes without an indent, and the lines stay the lines.
            // The text is the same (above); the words split at a line end may be split
            // elsewhere, so the words are not compared one by one: a piece that now ends with a
            // hyphen of the word itself joins the next word in `words`.
            "indent_box" => {
                if config.indent_level == 0 {
                    assert_eq!(count, 0, "{name}: {rule} changed pages without an indent");
                }
                // A line breaks elsewhere where a word wider than the line starts a paragraph,
                // whose first piece is split to fit after the indent (version 2 split it against
                // the whole line and the indent pushed it past the edge), and where the indent is
                // wider than it was: it is the em of the regular face now, and was that of the
                // first word's face (the italic em of the test font is a pixel narrower).
                let (after, before) = (line_texts(pages), line_texts(&layouts.none));
                if after != before {
                    let first = after.iter().zip(&before).find(|(a, b)| a != b).map(|(a, _)| a.clone());
                    eprintln!("{name}: {rule} moved a line break, first at {first:?}");
                }
            }
            // Lines go to the next page, a line or two, or the headings before a block: the same
            // lines in the same order, each as it was, and at most a quarter more pages, or half
            // with headings ("many headings" of 1100 chapters of one line each, three lines to
            // a page in the small layout: every other page ended with a heading).
            "widows_orphans" | "keep_with_next" => {
                let (after, before) = (lines_in_order(pages), lines_in_order(&layouts.none));
                if layouts.broken {
                    let common = after.len().min(before.len());
                    assert_eq!(after[..common], before[..common], "{name}: {rule} changed the lines");
                } else {
                    assert_eq!(words, none, "{name}: {rule} changed the words");
                    assert_eq!(after, before, "{name}: {rule} changed the lines");
                    assert!(pages.len() >= layouts.none.len(), "{name}: {rule} took pages away");
                    let most = if *rule == "keep_with_next" { 2 } else { 4 };
                    assert!(
                        pages.len() - layouts.none.len() <= 1 + layouts.none.len() / most,
                        "{name}: {rule} made {} pages of {}",
                        pages.len(),
                        layouts.none.len()
                    );
                }
            }
            _ => assert_eq!(words, none, "{name}: {rule} changed the words"),
        }
        changed.push((count, pages.len()));
    }
    assert_same_text(&words(&layouts.all), &none, layouts.broken, &format!("{name}: the rules"));
    // The rules but the soft hyphens and the indent, which split words elsewhere, keep the
    // words as they are.
    let split = Typesetting { hyphen_flag: true, indent_box: true, ..Typesetting::VERSION_2 };
    let flagged = pages(book, &RenderConfig { typesetting: split, ..config.clone() }, work);
    if !layouts.broken {
        assert_eq!(words(&layouts.all), words(&flagged), "{name}: the rules changed the words");
    }
    // Fractional advances and kerning move words and line breaks, and nothing else: the text is
    // that of version 3, and its saved places open on their word.
    let fine = pages(book, &RenderConfig { typesetting: Typesetting::FINE, ..config.clone() }, work);
    assert_same_text(&words(&fine), &words(&layouts.all), layouts.broken, &format!("{name}: fine spacing"));
    if !layouts.broken {
        assert_places_kept(&layouts.all, &fine, false, &format!("{name}: fine spacing"));
    }
    (layouts.none.len(), changed, place_lines, changed_pages(&layouts.all, &fine))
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
    let mut made = vec![0; rules.len()];
    let mut place_lines = Vec::new();
    let (mut fine_changed, mut fine_books) = (0, 0);
    for config in configs() {
        for book in &books {
            let (pages, changes, lines, fine) = check_book(book, &config, &work);
            pages_total += pages;
            fine_changed += fine;
            fine_books += usize::from(fine > 0);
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
        "{kind}: fine spacing changes {fine_changed} pages of version 3, in {fine_books} of {} layouts of books",
        books.len() * 2
    );
    // Pages that move lines to the next one start a line or more earlier than in version 2, so
    // the word of a saved place can be lower on its page, more so after a run of such pages.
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
    renderer.insert_font(paperust_builtin_fonts::READER_SMALL, common::family_for(&config.typesetting).clone());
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

/// Not a check, a picture for the eye: for each rule, the first pages of some books that the rule
/// changes, before (version 2) and after (the rule alone), side by side with a third panel of the
/// pixels that differ, as PGM files in `out/b5/<rule>/` of the repository.
/// `cargo test --release -p paperust-app --test typesetting -- --ignored --nocapture`.
#[test]
#[ignore]
fn draw_pages_before_and_after() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/b5");
    let dir = std::env::temp_dir().join(format!("paperust-typesetting-draw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let books = common::testdata().join("books");
    let picked: Vec<(&str, &str, RenderConfig)> = vec![
        ("reference.txt", "txt", RenderConfig { indent_level: 2, ..configs()[0].clone() }),
        ("features.md", "md", configs()[1].clone()),
        ("reference.fb2", "fb2", configs()[0].clone()),
        ("reference.epub", "epub", configs()[1].clone()),
    ];
    for (rule, typesetting) in rules() {
        let rule_dir = out.join(rule);
        let _ = std::fs::remove_dir_all(&rule_dir);
        std::fs::create_dir_all(&rule_dir).unwrap();
        for (file, short, config) in &picked {
            let path = books.join(file);
            let book = Book { name: file.to_string(), source: BookSource::file(&path), bytes: Vec::new() };
            let before = pages(&book, &RenderConfig { typesetting: Typesetting::VERSION_2, ..config.clone() }, &work);
            let after = pages(&book, &RenderConfig { typesetting, ..config.clone() }, &work);
            let differing = (0..before.len().max(after.len()))
                .filter(|index| before.get(*index) != after.get(*index))
                .take(3)
                .collect::<Vec<_>>();
            for index in &differing {
                let empty = Page::default();
                let (before, after) = (before.get(*index).unwrap_or(&empty), after.get(*index).unwrap_or(&empty));
                let pgm = side_by_side((before, config), (after, config));
                std::fs::write(rule_dir.join(format!("{short}-page{index}.pgm")), pgm).unwrap();
            }
            eprintln!(
                "{rule}: {file}: {} of {} pages differ, drawn {:?}",
                (0..before.len().max(after.len())).filter(|index| before.get(*index) != after.get(*index)).count(),
                before.len(),
                differing
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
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

/// Not a check, a picture for the eye: the first pages of the test books in whole-pixel advances
/// (version 3) and with the fractional advances and the kerning of the reader faces
/// (`Typesetting::FINE`), side by side with the pixels that differ, as PGM files in `out/b8/`.
/// `cargo test --release -p paperust-app --test typesetting -- --ignored --nocapture fine`.
#[test]
#[ignore]
fn draw_pages_with_fine_spacing() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/b8");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = std::env::temp_dir().join(format!("paperust-typesetting-fine-{}", std::process::id()));
    let work = dir.join("work");
    let books = common::testdata().join("books");
    let with = |config: &RenderConfig, typesetting| RenderConfig { typesetting, ..config.clone() };
    for (file, short, config) in [
        ("reference.txt", "txt", configs()[0].clone()),
        ("features.md", "md", configs()[1].clone()),
        ("reference.fb2", "fb2", configs()[0].clone()),
        ("reference.epub", "epub", configs()[1].clone()),
    ] {
        let path = books.join(file);
        let book = Book { name: file.to_string(), source: BookSource::file(&path), bytes: Vec::new() };
        let (whole, fine) = (with(&config, Typesetting::VERSION_3), with(&config, Typesetting::FINE));
        let (before, after) = (pages(&book, &whole, &work), pages(&book, &fine, &work));
        for index in [0, 1, 2, before.len() / 2].into_iter().filter(|index| *index < before.len().min(after.len())) {
            let pgm = side_by_side((&before[index], &whole), (&after[index], &fine));
            std::fs::write(out.join(format!("{short}-page{index}.pgm")), pgm).unwrap();
        }
        eprintln!("{file}: {} pages whole, {} fine", before.len(), after.len());
    }
    let _ = std::fs::remove_dir_all(&dir);
}
