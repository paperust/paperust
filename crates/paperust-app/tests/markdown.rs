//! Markdown: the pages of `reference.md` and `features.md` against their snapshots
//! (`testdata/golden/pages/*.md.txt`), the chapters, and the pages of every Markdown file of the
//! test books (also inside archives) and of a set of generated texts, in several layouts and batch
//! sizes, against their digests. A digest covers every batch: its pages byte for byte in their
//! debug form (every word, position, style and source index), its result, `has_more_content`,
//! `progress` and the chapters. The digests are those of `MarkdownSource` and the paginator when
//! they replaced `MarkdownParser`, the Markdown page filler before them; the two were compared
//! batch by batch, and agreed wherever the old parser's pages did not depend on the batch size.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use common::{READER_SMALL, reader_family};
use paperust_app::book::RenderConfig;
use paperust_doc::SourcePos;
use paperust_fonts::Style;
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, Section};
use paperust_text::Codepoints;

fn testdata(path: &str) -> PathBuf {
    common::testdata().join(path)
}

/// The configuration of the snapshots: the X4 portrait viewport with a status bar.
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
    }
}

/// The layouts compared: the snapshot's, and every setting that changes the page filling.
fn configs() -> Vec<RenderConfig> {
    let base = config();
    vec![
        base.clone(),
        RenderConfig { indent_level: 2, spacing_level: 3, ..base.clone() },
        RenderConfig { indent_level: 3, paragraph_alignment: BlockStyle::Left, hyphenation: false, ..base.clone() },
        RenderConfig { indent_level: 1, paragraph_alignment: BlockStyle::Center, spacing_level: 0, ..base.clone() },
        RenderConfig {
            paragraph_alignment: BlockStyle::Right,
            line_compression: 1.2,
            viewport_width: 300,
            viewport_height: 401,
            ..base
        },
    ]
}

/// Batch sizes: as the reader's page cache asks (5, then 50 from 30 pages on), one page, a few,
/// and everything at once.
#[derive(Clone, Copy, Debug)]
enum Schedule {
    Reader,
    Fixed(u32),
}

impl Schedule {
    fn next(self, pages: usize) -> u32 {
        match self {
            Schedule::Reader if pages >= 30 => 50,
            Schedule::Reader => 5,
            Schedule::Fixed(size) => size,
        }
    }
}

const SCHEDULES: [Schedule; 4] = [Schedule::Reader, Schedule::Fixed(1), Schedule::Fixed(3), Schedule::Fixed(0)];

/// Everything a batch tells the reader, as text.
fn run(parser: &mut dyn ContentParser, schedule: Schedule) -> String {
    let measure = FontMeasure::new(reader_family());
    let mut out = String::new();
    let mut pages = 0usize;
    let mut batches = 0;
    // The pages start at positions in the source that never go back.
    let mut start = SourcePos::START;
    writeln!(out, "start {:?} {}", parser.progress(), parser.has_more_content()).unwrap();
    while parser.has_more_content() {
        let mut batch = Vec::new();
        let ok = parser.parse_pages(&measure, &mut |page| batch.push(page), schedule.next(pages), &mut || false);
        pages += batch.len();
        writeln!(out, "batch {ok} {:?} {} {:?}", parser.progress(), parser.has_more_content(), parser.sections())
            .unwrap();
        for page in batch {
            assert!(page.start >= start, "page {} starts at {:?}, before {start:?}", pages, page.start);
            start = page.start;
            writeln!(out, "{page:?}").unwrap();
        }
        batches += 1;
        assert!(batches < 100_000, "no progress");
        if !ok {
            break;
        }
    }
    out
}

/// 64-bit FNV-1a.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn digest(path: &Path) -> (usize, u64) {
    let mut pages = 0;
    let mut all = String::new();
    for config in configs() {
        for schedule in SCHEDULES {
            let work = path.with_extension("work");
            let mut parser = paperust_app::book::open(&BookSource::file(path), config.clone(), &work).unwrap();
            let batches = run(parser.as_mut(), schedule);
            pages += batches.lines().filter(|line| line.starts_with("Page")).count();
            all.push_str(&batches);
        }
    }
    (pages, fnv(&all))
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-md-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn markdown_pages_keep_their_digests() {
    let dir = scratch("digests");
    let files = corpus::markdown(&testdata(""), &dir);
    assert!(files.len() >= 5 + 64, "only {} Markdown texts found", files.len());
    let mut pages = 0;
    let mut digests = String::new();
    for (name, path) in files {
        let (count, digest) = digest(&path);
        pages += count;
        writeln!(digests, "    ({name:?}, 0x{digest:016x}),").unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(pages > 50_000, "{pages} pages laid out");
    let expected: String = DIGESTS.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// Digests of the batches of every file, in every layout and batch size.
const DIGESTS: &[(&str, u64)] = &[
    ("features.md", 0xd3039490072ac8d5),
    ("features.md.zip:docs/features.md", 0xd3039490072ac8d5),
    ("library.zip:Лорем/Ипсум/features.md", 0xd3039490072ac8d5),
    ("reference.md", 0x442185849582de6f),
    ("hostile/bom.md", 0x8152e710f92a0b31),
    ("hostile/nested.md.zip:nested.md", 0x2e48d424ab54883d),
    ("empty", 0xfe66925e800eea61),
    ("blank", 0xe5e50ac2d031afa1),
    ("one word", 0x4e577038b1b5fe75),
    ("bom only", 0xc873890489fd6311),
    ("headings", 0xf5816cb4205f9b3d),
    ("text after blocks", 0xaecae0da4a2f3540),
    ("lists", 0xe92882945231d17d),
    ("code", 0x88748ac1198aa764),
    ("glued styles", 0x336940cf66c4837c),
    ("paragraph 511", 0x82ed2483ce5ca3ed),
    ("paragraph 512", 0xd89fa4a286943f70),
    ("paragraph 513", 0xc65b4b11a2e6536c),
    ("lines of 10", 0xee4398e9d2644e8e),
    ("lines of 37", 0x9b7c0d38db42697a),
    ("lines of 600", 0xf85d743d7440e6c1),
    ("one line of 6000", 0x935b5bea092962fb),
    ("list item of 1500", 0xd7e8765986ff2d1c),
    ("quote of 800", 0x9a4e50a9b262aa22),
    ("heading of 700", 0xb59adaccb658ae89),
    ("line over the buffer", 0x8708812c03319357),
    ("line over the buffer without spaces", 0xda92eff69d7a5b19),
    ("long words", 0xbc2dfba64f1e4635),
    ("arabic", 0x125979cddd35411b),
    ("arabic after 512", 0x868ee94bdcf4ff07),
    ("cjk", 0x6e9ed8c548f9601d),
    ("crlf", 0x1839a48897c2a773),
    ("lone cr", 0x6a06497e5612d8b2),
    ("broken utf-8", 0x2bd573a45681b500),
    ("nfd", 0x86706bf14db491bb),
    ("many headings", 0x943fc8685503e1cd),
    ("oversized words", 0xe827169b25302ab8),
    ("cp1251", 0xfd9038dd2dc92505),
    ("koi8-r", 0xc8c1195ebc543d63),
    ("windows-1252", 0x04bdaa6ce5208514),
    ("random 0", 0x7160d570767fbe80),
    ("random 1", 0x5d703ee23e991fb2),
    ("random 2", 0xbd332635bc8ba4e4),
    ("random 3", 0xb0af7df590b80577),
    ("random 4", 0x7eceed5b645b1e86),
    ("random 5", 0x45935c139bcfb5c7),
    ("random 6", 0x145c1469a22e868e),
    ("random 7", 0x1b6826d3d5cfcbcd),
    ("random 8", 0x1e00dfb06e208632),
    ("random 9", 0x47683313edcd955e),
    ("random 10", 0xc50d834da46376fc),
    ("random 11", 0xf54fb1952c8a65aa),
    ("random 12", 0x4f029f5b65fc44da),
    ("random 13", 0xf5c2a63d26ed2445),
    ("random 14", 0x2154cfb708a0150f),
    ("random 15", 0xebf92a2d76717cf7),
    ("random 16", 0xe1d5846422cd5eb4),
    ("random 17", 0xb64856ee742af7e3),
    ("random 18", 0x017b4baff095d46c),
    ("random 19", 0xb2de4e908fc6df3c),
    ("random 20", 0x9b59f0b9a740ec83),
    ("random 21", 0x0ac5cbaefee84a65),
    ("random 22", 0x1a1355a61be8b7e2),
    ("random 23", 0x264f0eb55efd2c45),
    ("random 24", 0x426c365e032acf85),
    ("random 25", 0xe1de275e890999dc),
    ("random 26", 0x83d2177f99e1d354),
    ("random 27", 0x0eb79c7e265172e1),
    ("random 28", 0xee82d3fd13a78574),
    ("random 29", 0xd65532fffa42da59),
];

fn paginate(path: &Path, first_batch: u32) -> Vec<Page> {
    paginate_with_sections(path, first_batch).0
}

fn paginate_with_sections(path: &Path, first_batch: u32) -> (Vec<Page>, Vec<Section>) {
    paginate_with_config(path, first_batch, config())
}

fn paginate_with_config(path: &Path, first_batch: u32, config: RenderConfig) -> (Vec<Page>, Vec<Section>) {
    let measure = FontMeasure::new(common::reader_family());
    let mut parser = paperust_app::book::open(&BookSource::file(path), config, &path.with_extension("work")).unwrap();
    let mut pages = Vec::new();
    let mut batch = first_batch;
    let mut rounds = 0;
    while parser.has_more_content() {
        assert!(parser.parse_pages(&measure, &mut |page| pages.push(page), batch, &mut || false), "parse failed");
        rounds += 1;
        assert!(rounds < 10_000, "the parser makes no progress");
        if batch != 0 {
            batch = if pages.len() >= 30 { 50 } else { 5 };
        }
    }
    let sections = parser.sections().to_vec();
    (pages, sections)
}

fn dump(pages: &[Page]) -> String {
    let family = common::reader_family();
    let mut out = String::new();
    for page in pages {
        out.push_str("--- page ---\n");
        for (line, ..) in page.lines() {
            for word in &line.words {
                for cp in Codepoints::new(&word.text) {
                    let shown = if family.glyph(cp, Style::Regular).is_some() { char::from_u32(cp) } else { None };
                    out.push(shown.unwrap_or('?'));
                }
                out.push(' ');
            }
            out.push('\n');
        }
    }
    out
}

#[test]
fn reference_book_matches_the_snapshot() {
    common::assert_snapshot("reference.md.txt", &dump(&paginate(&testdata("books/reference.md"), 5)));
}

#[test]
fn every_markdown_construct_matches_the_snapshot() {
    common::assert_snapshot("features.md.txt", &dump(&paginate(&testdata("books/features.md"), 5)));
}

#[test]
fn batch_size_does_not_change_pages() {
    for book in ["books/reference.md", "books/features.md"] {
        let unlimited = paginate(&testdata(book), 0);
        for batch in [1, 2, 5] {
            assert!(paginate(&testdata(book), batch) == unlimited, "{book}: batch size {batch} gives different pages");
        }
    }
}

/// The page that holds a line starting with `text`.
fn page_of(pages: &[Page], text: &str) -> u32 {
    pages
        .iter()
        .position(|page| {
            page.lines().any(|(line, ..)| {
                let words: Vec<_> = line.words.iter().map(|word| String::from_utf8_lossy(&word.text)).collect();
                words.join(" ").starts_with(text)
            })
        })
        .unwrap_or_else(|| panic!("no line starts with {text:?}")) as u32
}

#[test]
fn headers_are_chapter_starts_whatever_the_batch_size() {
    let path = testdata("books/reference.md");
    let (pages, sections) = paginate_with_sections(&path, 0);
    // At the position of the first word of the header: its byte in the file.
    let text = std::fs::read_to_string(&path).unwrap();
    let header_word = |title: &str| {
        let line = text.lines().find(|line| line.starts_with('#') && line.trim_start_matches('#').trim() == title);
        let line = line.unwrap_or_else(|| panic!("no header {title:?}"));
        let at = line.as_ptr() as usize - text.as_ptr() as usize + line.find(title).unwrap();
        SourcePos::at_offset(0, at as u64)
    };
    let expected: Vec<Section> = ["Lorem Ipsum", "Лорем ипсум долор", "Dolor Sit Amet"]
        .into_iter()
        .map(|title| Section { page: page_of(&pages, title), pos: header_word(title), title: title.to_string() })
        .collect();
    assert_eq!(sections, expected);
    assert!(expected[0].page == 0 && expected[1].page > 5 && expected[2].page > expected[1].page);
    for batch in [1, 2, 5] {
        assert_eq!(paginate_with_sections(&path, batch).1, expected, "batch size {batch}");
    }
}

#[test]
fn the_number_of_chapters_is_capped() {
    let text = "# заголовок\n\n".repeat(paperust_layout::MAX_SECTIONS + 500);
    let path = write_book("headers", text.as_bytes());
    let (pages, sections) = paginate_with_sections(&path, 5);
    assert_eq!(sections.len(), paperust_layout::MAX_SECTIONS);
    // The text itself is all there.
    assert_eq!(words(&pages).len(), paperust_layout::MAX_SECTIONS + 500);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

fn write_book(name: &str, text: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-md-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("book.md");
    std::fs::write(&path, text).unwrap();
    path
}

fn words(pages: &[Page]) -> Vec<String> {
    pages
        .iter()
        .flat_map(|page| page.lines())
        .flat_map(|(line, ..)| &line.words)
        .map(|word| String::from_utf8_lossy(&word.text).into_owned())
        .collect()
}

#[test]
fn a_line_break_separates_words() {
    let path = write_book("lines", "первая строка\nвторая строка\n\nновый абзац".as_bytes());
    let pages = paginate(&path, 5);
    assert_eq!(words(&pages), ["первая", "строка", "вторая", "строка", "новый", "абзац"]);
    // The two lines are one paragraph: both on the first text line.
    let (line, ..) = pages[0].lines().next().unwrap();
    assert_eq!(line.words.len(), 4);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn long_lines_and_paragraphs_keep_every_word() {
    // One line of 6000 words: far beyond the C++ line buffer and the block size limit.
    let text = "слово ".repeat(6000);
    let path = write_book("long", text.as_bytes());
    let pages = paginate(&path, 5);
    assert_eq!(words(&pages).len(), 6000);
    assert!(words(&pages).iter().all(|word| word == "слово"), "no word is cut");
    assert!(pages == paginate(&path, 0));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn windows_1251_and_empty_files() {
    // "Лорем ипсум" in Windows-1251 with a header.
    let path = write_book("cp1251", b"# \xCB\xEE\xF0\xE5\xEC\n\n\xE8\xEF\xF1\xF3\xEC\n");
    assert_eq!(words(&paginate(&path, 5)), ["Лорем", "ипсум"]);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();

    let path = write_book("empty", b"");
    assert!(paginate(&path, 5).is_empty());
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn detected_language_hyphenates_without_adding_pages() {
    let hyphenated = config();
    let book = testdata("books/reference.md");
    let (plain, _) = paginate_with_config(&book, 0, RenderConfig { hyphenation: false, ..config() });
    let (with_patterns, _) = paginate_with_config(&book, 0, hyphenated.clone());
    assert!(with_patterns.len() <= plain.len(), "{} pages with patterns, {} without", with_patterns.len(), plain.len());
    assert_ne!(dump(&with_patterns), dump(&plain), "English patterns must change some line breaks");
    for batch in [1, 5] {
        assert!(paginate_with_config(&book, batch, hyphenated.clone()).0 == with_patterns, "batch size {batch}");
    }
}

#[test]
fn an_abort_is_seen_while_the_words_of_many_lines_are_dropped() {
    // After a header the words of the lines are dropped until a blank line: 4 MB of them.
    let dir = scratch("dropped");
    let path = dir.join("dropped.md");
    let lines = 400_000;
    std::fs::write(&path, format!("# Title\n{}", "dropped words\n".repeat(lines))).unwrap();
    let measure = FontMeasure::new(reader_family());
    let work = path.with_extension("work");

    let mut parser = paperust_app::book::open(&BookSource::file(&path), config(), &work).unwrap();
    assert!(!parser.parse_pages(&measure, &mut |_| {}, 0, &mut || true));
    let (done, total) = parser.progress();
    assert!(done < 1024, "stopped after {done} of {total} bytes");

    let mut parser = paperust_app::book::open(&BookSource::file(&path), config(), &work).unwrap();
    let mut polls = 0;
    assert!(parser.parse_pages(&measure, &mut |_| {}, 0, &mut || {
        polls += 1;
        false
    }));
    assert!(polls >= lines / 20, "{polls} polls for {lines} lines");
    std::fs::remove_dir_all(&dir).unwrap();
}
