//! Plain text: the pages of `reference.txt` against their snapshot, and the pages of every text
//! file of the test books (also inside archives) and of a set of generated texts, in several
//! layouts and batch sizes, against the digests that `PlainTextParser` of paperust-layout gave
//! before the paginator replaced it. A digest covers every batch: its pages byte for byte in
//! their debug form (every word, position, style and source index), its result,
//! `has_more_content` and `progress`.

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
use paperust_fonts::{FontFamily, Style};
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, Typesetting};
use paperust_text::Codepoints;

fn base_config() -> RenderConfig {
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
        typesetting: Typesetting::default(),
        css: paperust_formats::CssRules::default(),
    }
}

/// The layouts compared: the snapshot's, and every setting that changes the page filling.
fn configs() -> Vec<RenderConfig> {
    let base = base_config();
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
        writeln!(out, "batch {ok} {:?} {}", parser.progress(), parser.has_more_content()).unwrap();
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

fn digest(path: &Path, typesetting: Typesetting) -> (usize, u64) {
    let mut pages = 0;
    let mut all = String::new();
    for config in configs() {
        let config = RenderConfig { typesetting, ..config };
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

fn books() -> PathBuf {
    common::testdata().join("books")
}

/// Lays out every text of the corpus by `typesetting` and compares the digests with `expected`.
fn check_digests(typesetting: Typesetting, expected: &[(&str, u64)]) {
    let dir = std::env::temp_dir().join(format!("paperust-txt-{}-{}", typesetting.bits(), std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = corpus::txt(&common::testdata(), &dir);
    assert!(files.len() >= 9 + 45, "only {} texts found", files.len());
    let mut pages = 0;
    let mut digests = String::new();
    for (name, path) in files {
        let (count, digest) = digest(&path, typesetting);
        pages += count;
        writeln!(digests, "    ({name:?}, 0x{digest:016x}),").unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(pages > 10_000, "{pages} pages compared");
    let expected: String =
        expected.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// With the typesetting rules of layout version 3 off, the pages are those of version 2: the
/// digests were taken from `PlainTextParser` while it and the paginator were compared batch by
/// batch (paperust-formats e307af0, `tests/txt_differential.rs`); they show that plain text kept
/// its pages when it moved onto the document events, and they moved here from paperust-formats
/// unchanged when the formats stopped laying out their pages.
#[test]
fn text_pages_of_version_2_are_those_of_the_old_parser() {
    check_digests(Typesetting::VERSION_2, VERSION_2_DIGESTS);
}

/// The pages of the reader, with every typesetting rule on.
#[test]
fn text_pages_keep_their_digests() {
    check_digests(Typesetting::CURRENT, DIGESTS);
}

/// Digests of the batches of every file, in every layout and batch size, with every typesetting
/// rule on.
const DIGESTS: &[(&str, u64)] = &[
    ("library.zip:Лорем/reference.txt", 0xa80c5080e4eb43ad),
    ("reference.fb2.zip:readme.txt", 0x1c842025d2a9b98d),
    ("reference.txt", 0xa80c5080e4eb43ad),
    ("reference.txt.zip:reference.txt", 0xa80c5080e4eb43ad),
    ("two.txt.zip:first.txt", 0xed4ca1c902211cc5),
    ("two.txt.zip:second.txt", 0x9dc5e21819cee20d),
    ("hostile/bom.txt", 0x012a62f48d24343a),
    ("hostile/utf16be.txt", 0x142dc3b8e490bbe7),
    ("hostile/utf16le-no-bom.txt", 0x8d2c9a8289e7587a),
    ("hostile/utf16le.txt", 0xfaba371dfd73be50),
    ("empty", 0x822dce8ddea734b5),
    ("blank", 0x5cef9d8ca81425e5),
    ("one word", 0x2aef0c5825413701),
    ("window 1500", 0x9b2b33ce7a9837e0),
    ("window 511", 0x97074fc8fe8f5cb2),
    ("window 512", 0x266c8207f70c27f6),
    ("window 513", 0x0565b13f7ae6af8d),
    ("window 1024 end", 0x77c10084a31b018d),
    ("window 512 line", 0x8ad4a77c98c53225),
    ("arabic after window", 0xc047a62f9d8e7329),
    ("arabic first", 0x66ff01c81b965b51),
    ("cjk", 0x65c69e992b4c54f2),
    ("cjk window", 0xde886ffe40381e2a),
    ("crlf", 0x27d2ef31f7043484),
    ("long runs", 0xd3e9f6780c7f02d5),
    ("long run at the end", 0x228c8bc705fe7771),
    ("bom only", 0x412c328bd1e26bad),
    ("broken utf-8", 0x5159b17531f08ebe),
    ("cp1251", 0x36979ab402a2d85b),
    ("koi8-r", 0x36979ab402a2d85b),
    ("windows-1252", 0xbf61441c6681057c),
    ("random 0", 0x7a4681d4cf43c7b4),
    ("random 1", 0x45a7a9cf10772be3),
    ("random 2", 0x6f222614109a43ad),
    ("random 3", 0x71bb0798b2d4b7be),
    ("random 4", 0x65288c1b679946fc),
    ("random 5", 0xeae630b7b25b083c),
    ("random 6", 0x954b2e54bd00f61c),
    ("random 7", 0xee2978c47c9013a9),
    ("random 8", 0xe5dbd57f993e4e38),
    ("random 9", 0x02e67b321cc8cc36),
    ("random 10", 0xb2f54d025074ee7b),
    ("random 11", 0x5acd68f178aa1d48),
    ("random 12", 0xe97002018167c587),
    ("random 13", 0xd9d92758a0a07325),
    ("random 14", 0xe9b878d2ed0ce341),
    ("random 15", 0x3c21e8a151334a79),
    ("random 16", 0xd38c07cb3e4823df),
    ("random 17", 0xa8cfefb25cc019fb),
    ("random 18", 0xd8ce28066d0157a7),
    ("random 19", 0xf8de36fe7b89d95c),
    ("random 20", 0x3570983306494c6e),
    ("random 21", 0x40c0145162174494),
    ("random 22", 0x2989833f3ac86570),
    ("random 23", 0xac9a4840a086a742),
];

/// Digests of the batches of every file, in every layout and batch size, as `PlainTextParser`
/// gave them: layout version 2.
const VERSION_2_DIGESTS: &[(&str, u64)] = &[
    ("library.zip:Лорем/reference.txt", 0x5cc23f11b7236680),
    ("reference.fb2.zip:readme.txt", 0xdcc73caf2236cee5),
    ("reference.txt", 0x5cc23f11b7236680),
    ("reference.txt.zip:reference.txt", 0x5cc23f11b7236680),
    ("two.txt.zip:first.txt", 0x5e688930779593b5),
    ("two.txt.zip:second.txt", 0xa8b0783d9449ad25),
    ("hostile/bom.txt", 0xaf6a168183b740a2),
    ("hostile/utf16be.txt", 0x15892b327b0ec54b),
    ("hostile/utf16le-no-bom.txt", 0x17524dffa0ad8c01),
    ("hostile/utf16le.txt", 0x5b462e5556c8d080),
    ("empty", 0x822dce8ddea734b5),
    ("blank", 0x5cef9d8ca81425e5),
    ("one word", 0x6370b1ec0d7dbffd),
    ("window 1500", 0x80ad0cd2dbd160b6),
    ("window 511", 0x879ab4db0da054e6),
    ("window 512", 0x6dfe2971f8f0cae6),
    ("window 513", 0xf6f58966005ea0a3),
    ("window 1024 end", 0x44a16ef86a2095c1),
    ("window 512 line", 0xe8a90a0cc75017db),
    ("arabic after window", 0xe3a803b31830f289),
    ("arabic first", 0xa13a8c70a6e7e1b9),
    ("cjk", 0x453fe0258e14be30),
    ("cjk window", 0x8a7bee2c8f4aa22c),
    ("crlf", 0x1608dd3afb715e9c),
    ("long runs", 0x62b5d80a303b9a03),
    ("long run at the end", 0xde6d820e8e71f7c5),
    ("bom only", 0x412c328bd1e26bad),
    ("broken utf-8", 0x3b4c2cf4b30d4853),
    ("cp1251", 0xca03467297d7b6d9),
    ("koi8-r", 0xca03467297d7b6d9),
    ("windows-1252", 0x7eca43cf005176be),
    ("random 0", 0xe5ee5eba8e086110),
    ("random 1", 0xa37fb517cb612445),
    ("random 2", 0x929a8c0b6b2f0e7c),
    ("random 3", 0x4b93b08de6cedd3c),
    ("random 4", 0x50a6f260223698d7),
    ("random 5", 0x5804f5d2111bbb48),
    ("random 6", 0xfd4c16d6d235cbef),
    ("random 7", 0x16d99440feef8641),
    ("random 8", 0xef337ce829295f7e),
    ("random 9", 0x270d943ffc804f1e),
    ("random 10", 0x8237b6220c612c3b),
    ("random 11", 0xf7b79f23c7d10c3a),
    ("random 12", 0x64133fc61a0a0ee6),
    ("random 13", 0xec6dc01bc51b7502),
    ("random 14", 0x257ca21f90eaff9e),
    ("random 15", 0x4caa4f96d593d980),
    ("random 16", 0x2b42d323562e0642),
    ("random 17", 0x79f1b4a53585a215),
    ("random 18", 0x13caedc3d89b6d69),
    ("random 19", 0x7efbf093d3da2526),
    ("random 20", 0x24f07a8fd1fa559e),
    ("random 21", 0x4e753c225944cbc6),
    ("random 22", 0xe8fed99b79949cfc),
    ("random 23", 0x58f513a42f6f5e3a),
];

/// One line per text line, every word followed by a space, characters without a glyph as `?`,
/// pages separated by a numbered marker.
fn dump(pages: &[Page], family: &FontFamily) -> String {
    let mut out = String::new();
    for (index, page) in pages.iter().enumerate() {
        writeln!(out, "    --- Page {index} ---").unwrap();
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

/// Opens a text file and lays it out in batches as the page cache does: `first_batch` pages,
/// then five at a time, fifty once the cache holds thirty pages (0: all at once).
fn paginate_txt(path: &Path, first_batch: u32, config: RenderConfig) -> Vec<Page> {
    let measure = FontMeasure::new(reader_family());
    // A text file that is no archive entry needs no working folder.
    let mut parser = paperust_app::book::open(&BookSource::file(path), config, &std::env::temp_dir()).unwrap();
    let mut pages = Vec::new();
    let mut batch = first_batch;
    while parser.has_more_content() {
        let before = pages.len();
        let ok = parser.parse_pages(&measure, &mut |page| pages.push(page), batch, &mut || false);
        assert!(ok, "parse failed after {} pages", pages.len());
        assert!(pages.len() > before || !parser.has_more_content(), "no progress after {} pages", pages.len());
        if batch != 0 {
            batch = if pages.len() >= 30 { 50 } else { 5 };
        }
    }
    pages
}

fn reference() -> PathBuf {
    books().join("reference.txt")
}

#[test]
fn txt_pages_match_the_snapshot() {
    let pages = paginate_txt(&reference(), 5, base_config());
    common::assert_snapshot("reference.txt.txt", &dump(&pages, reader_family()));
}

#[test]
fn batch_size_does_not_change_pages() {
    let batched = paginate_txt(&reference(), 5, base_config());
    let unlimited = paginate_txt(&reference(), 0, base_config());
    let single = paginate_txt(&reference(), 1, base_config());
    assert_eq!(batched, unlimited);
    assert_eq!(single, unlimited);
}

#[test]
fn detected_language_hyphenates_without_adding_pages() {
    let plain = paginate_txt(&reference(), 0, RenderConfig { hyphenation: false, ..base_config() });
    let with_patterns = paginate_txt(&reference(), 0, base_config());
    assert!(with_patterns.len() <= plain.len(), "{} pages with patterns, {} without", with_patterns.len(), plain.len());
    assert_ne!(
        dump(&plain, reader_family()),
        dump(&with_patterns, reader_family()),
        "English patterns must change some line breaks"
    );
}
