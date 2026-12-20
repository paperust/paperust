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
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, Section, Typesetting};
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
        typesetting: Typesetting::default(),
        css: paperust_formats::CssRules::default(),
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
fn run(parser: &mut dyn ContentParser, schedule: Schedule, typesetting: Typesetting) -> String {
    let measure = common::sized_measure(typesetting.shaper());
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

fn digest(path: &Path, typesetting: Typesetting) -> (usize, u64) {
    let mut pages = 0;
    let mut all = String::new();
    for config in configs() {
        let config = RenderConfig { typesetting, ..config };
        for schedule in SCHEDULES {
            let work = path.with_extension("work");
            let mut parser = paperust_app::book::open(&BookSource::file(path), config.clone(), &work).unwrap();
            let batches = run(parser.as_mut(), schedule, typesetting);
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

/// Lays out every Markdown text of the corpus by `typesetting` and compares the digests with
/// `expected`.
fn check_digests(typesetting: Typesetting, expected: &[(&str, u64)]) {
    let dir = scratch(&format!("digests-{}", typesetting.bits()));
    let files = corpus::markdown(&testdata(""), &dir);
    assert!(files.len() >= 5 + 64, "only {} Markdown texts found", files.len());
    let mut pages = 0;
    let mut digests = String::new();
    for (name, path) in files {
        let (count, digest) = digest(&path, typesetting);
        pages += count;
        writeln!(digests, "    ({name:?}, 0x{digest:016x}),").unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(pages > 50_000, "{pages} pages laid out");
    let expected: String =
        expected.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// With the typesetting rules of layout version 4 off, the pages are those of version 3, with the
/// reader faces that kern now: the baseline the tests of version 4 (`tests/typesetting.rs`)
/// compare with.
#[test]
fn markdown_pages_of_version_3_keep_their_digests() {
    check_digests(Typesetting::VERSION_3, VERSION_3_DIGESTS);
}

/// Without the heading sizes of layout version 5, the pages are those of version 4: the
/// baseline that `tests/scale.rs` compares with.
#[test]
fn markdown_pages_of_version_4_keep_their_digests() {
    check_digests(Typesetting::VERSION_4, VERSION_4_DIGESTS);
}

/// The pages of the reader, with every typesetting rule on.
#[test]
fn markdown_pages_keep_their_digests() {
    check_digests(Typesetting::CURRENT, DIGESTS);
}

/// Digests of the batches of every file, in every layout and batch size, with every typesetting
/// rule on, measured with the four sizes of the reader font (layout version 5, parser version 4;
/// `tests/scale.rs` shows what changed from layout version 4, `tests/notes.rs` what the notes of
/// parser version 4 changed).
const DIGESTS: &[(&str, u64)] = &[
    ("features.md", 0xa2a428cda7674697),
    ("features.md.zip:docs/features.md", 0xa2a428cda7674697),
    ("library.zip:Лорем/Ипсум/features.md", 0xa2a428cda7674697),
    ("reference.md", 0x8b451be8cb7776cb),
    ("hostile/bom.md", 0xe7416b1559267575),
    ("hostile/nested.md.zip:nested.md", 0x6cb4965ba2caef5e),
    ("empty", 0xfe66925e800eea61),
    ("blank", 0xe5e50ac2d031afa1),
    ("one word", 0xed76c25e2063921d),
    ("bom only", 0xc873890489fd6311),
    ("headings", 0x141d13cbe1b4a585),
    ("text after blocks", 0x5f449b545fe45b4b),
    ("lists", 0x35ecfb18a3166501),
    ("code", 0x5ef4fa16c62159cc),
    ("glued styles", 0x11c946a26f21c7bb),
    ("paragraph 511", 0x26498872918cef63),
    ("paragraph 512", 0xc76841e1ebd17a08),
    ("paragraph 513", 0x35b4ef040058afd8),
    ("lines of 10", 0xfe36701234dffe70),
    ("lines of 37", 0x17b2d891b0db3600),
    ("lines of 600", 0xdeb7bd4c18e19630),
    ("one line of 6000", 0x7fbab77c4d714ccd),
    ("list item of 1500", 0x4e458c9f3518df30),
    ("quote of 800", 0xd5fde5407e2b6578),
    ("heading of 700", 0xd50477f8033bc534),
    ("line over the buffer", 0xb747d6360efaaadd),
    ("line over the buffer without spaces", 0x74b64d6084d7ee7d),
    ("long words", 0x616d5a4b1ba138c5),
    ("arabic", 0xd1cd9f2cdeee2292),
    ("arabic after 512", 0x301e7ac520e69d73),
    ("cjk", 0x071981d32993275a),
    ("crlf", 0xb02a7558374d5f64),
    ("lone cr", 0xbb8d36a7f3763e78),
    ("broken utf-8", 0xadc6ce0fea9fde8d),
    ("nfd", 0xdf9804b58cafa841),
    ("many headings", 0x4114fb76d4a654d1),
    ("oversized words", 0xf735a2ce47d0c844),
    ("cp1251", 0xf6087303001089af),
    ("koi8-r", 0xa5071a8f1f7a9a9a),
    ("windows-1252", 0xc89c8ce77953e25e),
    ("random 0", 0xe5065b3990247f06),
    ("random 1", 0x8ab152a48816a4c7),
    ("random 2", 0x031b161f43feff2a),
    ("random 3", 0x5b9991b1901ea244),
    ("random 4", 0x3abe4614b20f5d1f),
    ("random 5", 0xdfb2661f03ae752f),
    ("random 6", 0x3455c4ecbf346f7a),
    ("random 7", 0x9e2dffe9bc2fb967),
    ("random 8", 0xa8bcbdaee2fd7896),
    ("random 9", 0xa37a8f169193feec),
    ("random 10", 0xcfc9c8a7bb612a6f),
    ("random 11", 0xfe29fb8d9a9f76e4),
    ("random 12", 0x81d13b7095f3b1e0),
    ("random 13", 0x6e0216beb67b5a9b),
    ("random 14", 0x86f7ebb295b9e9fd),
    ("random 15", 0xcc381798674f42ab),
    ("random 16", 0xf5f2a91f8934afd9),
    ("random 17", 0xcb164fa18150fe46),
    ("random 18", 0x24216648fef5c05e),
    ("random 19", 0xe33eb649da54091e),
    ("random 20", 0x4212c1341426f87d),
    ("random 21", 0x4bebb3738f576032),
    ("random 22", 0xdd8ad932706dc600),
    ("random 23", 0xea61b6e7f15ddbff),
    ("random 24", 0xca9cd553db7867d5),
    ("random 25", 0xfcc0a2587f0330f2),
    ("random 26", 0x3e54b758a03a2918),
    ("random 27", 0x792326ec85631935),
    ("random 28", 0xd8432619f7d659cd),
    ("random 29", 0xafed4730013c4465),
    ("footnotes", 0x610a2eafd2675b13),
];

/// The digests of layout version 4 (`Typesetting::VERSION_4`): those of the reader before the
/// heading sizes (`tests/typesetting.rs` shows what changed from version 3).
const VERSION_4_DIGESTS: &[(&str, u64)] = &[
    ("features.md", 0x7a9f83c065981ac7),
    ("features.md.zip:docs/features.md", 0x7a9f83c065981ac7),
    ("library.zip:Лорем/Ипсум/features.md", 0x7a9f83c065981ac7),
    ("reference.md", 0xd7fb920a62e36739),
    ("hostile/bom.md", 0x761a9c54ce69c95d),
    ("hostile/nested.md.zip:nested.md", 0x6cb4965ba2caef5e),
    ("empty", 0xfe66925e800eea61),
    ("blank", 0xe5e50ac2d031afa1),
    ("one word", 0xed76c25e2063921d),
    ("bom only", 0xc873890489fd6311),
    ("headings", 0xfec7f7747dc4b36a),
    ("text after blocks", 0x03266ba293e55eeb),
    ("lists", 0x35ecfb18a3166501),
    ("code", 0x5ef4fa16c62159cc),
    ("glued styles", 0x90d00f6c95639654),
    ("paragraph 511", 0x26498872918cef63),
    ("paragraph 512", 0xc76841e1ebd17a08),
    ("paragraph 513", 0x35b4ef040058afd8),
    ("lines of 10", 0xfe36701234dffe70),
    ("lines of 37", 0x17b2d891b0db3600),
    ("lines of 600", 0xdeb7bd4c18e19630),
    ("one line of 6000", 0x7fbab77c4d714ccd),
    ("list item of 1500", 0x4e458c9f3518df30),
    ("quote of 800", 0xd5fde5407e2b6578),
    ("heading of 700", 0x6e5369a5cc1dd489),
    ("line over the buffer", 0xb747d6360efaaadd),
    ("line over the buffer without spaces", 0x74b64d6084d7ee7d),
    ("long words", 0x616d5a4b1ba138c5),
    ("arabic", 0x7db73e780737ecd7),
    ("arabic after 512", 0x301e7ac520e69d73),
    ("cjk", 0x067d96fdd2922b78),
    ("crlf", 0x11bc3b797c10afc7),
    ("lone cr", 0xbb8d36a7f3763e78),
    ("broken utf-8", 0x08608f637dbababd),
    ("nfd", 0xf33d919216533930),
    ("many headings", 0xda904ee4eb4888c4),
    ("oversized words", 0xf735a2ce47d0c844),
    ("cp1251", 0x7f84117f2983dd86),
    ("koi8-r", 0xf6a4d87c5ac74984),
    ("windows-1252", 0xc89c8ce77953e25e),
    ("random 0", 0x28ade4cadcee6300),
    ("random 1", 0x31dee9ffd486fe78),
    ("random 2", 0x031b161f43feff2a),
    ("random 3", 0xa4934f9ca4a21322),
    ("random 4", 0xb51f9f2132fcccd2),
    ("random 5", 0x122c7d597aafff7f),
    ("random 6", 0x70623b894f076e79),
    ("random 7", 0x92af912c2dc58be5),
    ("random 8", 0xa8bcbdaee2fd7896),
    ("random 9", 0x8625458052bc591c),
    ("random 10", 0x615b06ae42dff459),
    ("random 11", 0x4f31bfd9fca4511a),
    ("random 12", 0x7cc4d4a06670dc65),
    ("random 13", 0x292c93ad28c804f2),
    ("random 14", 0xe3be88d93cac2e64),
    ("random 15", 0x77adf38fa8f95887),
    ("random 16", 0x47ace37131459a85),
    ("random 17", 0xb09a2717b56a848c),
    ("random 18", 0x04202ea5bfbdfdc4),
    ("random 19", 0xce659d44c55c7c5a),
    ("random 20", 0xad67db42bf6c99a6),
    ("random 21", 0x207831ef8caf61cb),
    ("random 22", 0xdd8ad932706dc600),
    ("random 23", 0x9579c4f62ad49fd3),
    ("random 24", 0x607ca709e695efc9),
    ("random 25", 0xfcc0a2587f0330f2),
    ("random 26", 0x3e54b758a03a2918),
    ("random 27", 0x167ede357fe6fafd),
    ("random 28", 0x1895768db5c679b7),
    ("random 29", 0x91cbbf5c04f37357),
    ("footnotes", 0x95203a857b3a079f),
];
/// The digests of layout version 3 (`Typesetting::VERSION_3`), unchanged since then: the
/// kerned reader faces leave the pages of version 3 alone.
const VERSION_3_DIGESTS: &[(&str, u64)] = &[
    ("features.md", 0x9ce2110cec10cb80),
    ("features.md.zip:docs/features.md", 0x9ce2110cec10cb80),
    ("library.zip:Лорем/Ипсум/features.md", 0x9ce2110cec10cb80),
    ("reference.md", 0x38baebbd37622681),
    ("hostile/bom.md", 0x32ac74b93e07b991),
    ("hostile/nested.md.zip:nested.md", 0xa4c844c527e85d65),
    ("empty", 0xfe66925e800eea61),
    ("blank", 0xe5e50ac2d031afa1),
    ("one word", 0xed76c25e2063921d),
    ("bom only", 0xc873890489fd6311),
    ("headings", 0xce9658b3b4df2884),
    ("text after blocks", 0xaaa55dbc8cd84399),
    ("lists", 0x7c374bfb6b6dec49),
    ("code", 0xc2dcaadf2d7bfd76),
    ("glued styles", 0xdb1001ba3349a2f6),
    ("paragraph 511", 0x6f45262b94285beb),
    ("paragraph 512", 0x283c8935d62bd8a0),
    ("paragraph 513", 0x5e2992cc5208d3e2),
    ("lines of 10", 0x1922b3509da2e388),
    ("lines of 37", 0x7d20c8f6b8a28e74),
    ("lines of 600", 0x1ca728c6164869f5),
    ("one line of 6000", 0x7fbab77c4d714ccd),
    ("list item of 1500", 0x787bc5b83caf8b9e),
    ("quote of 800", 0xe6f611a3a820df42),
    ("heading of 700", 0x874d90d422859771),
    ("line over the buffer", 0xefbca0cd1091562d),
    ("line over the buffer without spaces", 0x0344256ee1127def),
    ("long words", 0x7d162352f923f753),
    ("arabic", 0x5264d9ffbfc2f2b5),
    ("arabic after 512", 0x84bd15982159a0f9),
    ("cjk", 0xc22a21d0dd96a185),
    ("crlf", 0xe39ad7e7ddd1c847),
    ("lone cr", 0xd25d2e7270a4da1c),
    ("broken utf-8", 0x0a05704f5650b47b),
    ("nfd", 0x34b1f0cba7f6757c),
    ("many headings", 0xda904ee4eb4888c4),
    ("oversized words", 0x634c3f99ebc00032),
    ("cp1251", 0x548a79163164506a),
    ("koi8-r", 0x4cafafc0e1f4c8b4),
    ("windows-1252", 0xe2457ac39fe4c516),
    ("random 0", 0x7cec4fda538ef804),
    ("random 1", 0xada621fc7105fe34),
    ("random 2", 0x3e3d6ca8017ae4e8),
    ("random 3", 0x0cf97c94683c9908),
    ("random 4", 0x5d27d09648263030),
    ("random 5", 0xce77cc2930cb8ba0),
    ("random 6", 0x358d942651ddf0b4),
    ("random 7", 0xf6c7d88373ba49dd),
    ("random 8", 0xd9ed04b198b219de),
    ("random 9", 0x9ed6881c34cdca30),
    ("random 10", 0x2d5b3a6ed5b52025),
    ("random 11", 0x373b66123758f8c9),
    ("random 12", 0x525198cca1c95bab),
    ("random 13", 0x52b6120ad0066119),
    ("random 14", 0x20dfb88397c0a277),
    ("random 15", 0x712a228a49d4577f),
    ("random 16", 0x8fc5b45571c3b8dd),
    ("random 17", 0xec35b880eeb99220),
    ("random 18", 0x149925bcbc04dbc5),
    ("random 19", 0xc1059429e44ce44b),
    ("random 20", 0xf7389cb7a36fac8b),
    ("random 21", 0xe075032f80b5a46c),
    ("random 22", 0x86319cedda1747a8),
    ("random 23", 0xf888581b0d22bc7d),
    ("random 24", 0xf0cb5404deef05ef),
    ("random 25", 0xfcc0a2587f0330f2),
    ("random 26", 0x14c97567a7055c90),
    ("random 27", 0xadc3de4165c95a32),
    ("random 28", 0x508a0350a055701d),
    ("random 29", 0xb0570a6148a76b8f),
    ("footnotes", 0x8dae95d41c538a75),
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
    let expected: Vec<Section> = ["Lorem Ipsum", "Лорем ипсум долор", "Dolor Sit Amet"]
        .into_iter()
        .map(|title| Section { page: page_of(&pages, title), title: title.to_string() })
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
