//! The HTML and EPUB pages of `HtmlSource` and the paginator, kept by digests: every HTML file
//! and EPUB book of the test books (HTML also inside archives, read from them as the reader does)
//! and a set of generated ones, in several layouts and batch sizes. A digest covers each batch:
//! the pages byte for byte in their debug form (every word, position, style, source index and
//! picture), the result, `has_more_content`, `progress` and the chapters.
//!
//! The digests are those the events gave when they replaced the page filler of HTML and EPUB
//! (`HtmlChapterParser` and the `EpubParser` around it), after a differential test of 3984 runs
//! (383891 pages, 8832 pictures) on these books: without a page limit the two agreed byte for byte
//! on every batch. With one they agreed too, except where the old pages depended on the batch size
//! (it broke the rest of a block anew after the limit, and a word its line breaking had split went
//! back together) and in the progress after some batches, as the source reads ahead in other steps.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use common::{READER_SMALL, reader_family};
use corpus::Book;
use paperust_app::book::RenderConfig;
use paperust_doc::SourcePos;
use paperust_formats::BookSource;
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Typesetting};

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
    }
}

/// The layouts compared: the snapshot's, and every setting that changes the page filling, three
/// of them with pictures.
fn configs() -> Vec<RenderConfig> {
    let base = base_config();
    vec![
        base.clone(),
        RenderConfig { show_images: true, ..base.clone() },
        RenderConfig { indent_level: 2, spacing_level: 3, show_images: true, ..base.clone() },
        RenderConfig { indent_level: 3, paragraph_alignment: BlockStyle::Left, hyphenation: false, ..base.clone() },
        RenderConfig { indent_level: 1, paragraph_alignment: BlockStyle::Center, spacing_level: 0, ..base.clone() },
        RenderConfig {
            paragraph_alignment: BlockStyle::Right,
            line_compression: 1.2,
            viewport_width: 300,
            viewport_height: 401,
            show_images: true,
            ..base
        },
    ]
}

/// Batch sizes: as the reader's page cache asks (5, then 50 from 30 pages on), and everything at
/// once. The pages must be the same in both; smaller batches only take longer (the differential
/// test compared one page and three pages per batch too).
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

const SCHEDULES: [Schedule; 2] = [Schedule::Reader, Schedule::Fixed(0)];

/// Everything a batch tells the reader, as text, with the picture folder `work` written `<work>`.
fn run(parser: &mut dyn ContentParser, schedule: Schedule, work: &Path) -> String {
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
    out.replace(&*work.to_string_lossy(), "<work>")
}

/// A run in a fresh working folder, so that every run converts its pictures itself.
fn fresh(work: &Path) {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
}

fn new_run(book: &Book, config: &RenderConfig, schedule: Schedule, work: &Path) -> String {
    fresh(work);
    let source = match &book.entry {
        Some(entry) => BookSource::zip_entry(&book.path, entry.clone()),
        None => BookSource::file(&book.path),
    };
    let mut parser = paperust_app::book::open(&source, config.clone(), work).unwrap();
    run(parser.as_mut(), schedule, work)
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-html-digests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 64-bit FNV-1a.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Lays out one book in every layout and batch size; returns the pages, the pictures and a
/// digest of all batches.
fn digest(book: &Book, work: &Path, typesetting: Typesetting) -> (usize, usize, u64) {
    let (mut pages, mut pictures) = (0, 0);
    let mut all = String::new();
    for config in configs() {
        let config = RenderConfig { typesetting, ..config };
        let mut first: Option<Vec<String>> = None;
        for schedule in SCHEDULES {
            let batches = new_run(book, &config, schedule, work);
            let book_pages: Vec<String> =
                batches.lines().filter(|line| line.starts_with("Page")).map(str::to_string).collect();
            match &first {
                Some(first) => assert!(*first == book_pages, "{}: the pages depend on the batches", book.name),
                None => first = Some(book_pages.clone()),
            }
            pages += book_pages.len();
            pictures += batches.matches("Image {").count();
            all.push_str(&batches);
        }
    }
    (pages, pictures, fnv(&all))
}

/// Lays out every book of the corpus by `typesetting` and compares the digests with `expected`.
fn check_digests(typesetting: Typesetting, expected: &[(&str, u64)]) {
    let dir = scratch().join(typesetting.bits().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let all = corpus::html(&common::testdata(), &dir);
    assert!(all.len() >= 10 + 67 * 2 + 9 + 4, "only {} books found", all.len());
    let (mut pages, mut pictures) = (0, 0);
    let mut digests = String::new();
    for book in &all {
        let (count, shown, digest) = digest(book, &work, typesetting);
        (pages, pictures) = (pages + count, pictures + shown);
        writeln!(digests, "    ({:?}, 0x{digest:016x}),", book.name).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    // The folder of the other test may still be there.
    let _ = dir.parent().map(std::fs::remove_dir);
    assert!(pages > 20_000, "{pages} pages laid out");
    assert!(pictures > 500, "{pictures} pictures placed");
    let expected: String =
        expected.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// With the typesetting rules of layout version 3 off, the pages are those of version 2.
#[test]
fn html_and_epub_pages_of_version_2_keep_their_digests() {
    check_digests(Typesetting::VERSION_2, VERSION_2_DIGESTS);
}

/// The pages of the reader, with every typesetting rule on.
#[test]
fn html_and_epub_pages_keep_their_digests() {
    check_digests(Typesetting::CURRENT, DIGESTS);
}

/// Digests of the batches of every book, in every layout and batch size, with every typesetting
/// rule on.
const DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xd116de546ca90ecd),
    ("reference.epub", 0x12005703f23de479),
    ("reference.html", 0xd3d494d34a01ac5f),
    ("hostile/bomb.epub", 0xf924ddbdc57bd751),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0xf768577109622f8f),
    ("hostile/huge-css.epub", 0x91a17e5c36984077),
    ("hostile/long-words.html.zip:long-words.html", 0x6feede26b084eab7),
    ("hostile/many-rules.epub", 0x9aad3d13ccfd98db),
    ("hostile/nested-toc.epub", 0x7313b5bf49a2a6f9),
    ("hostile/nested.epub", 0x5f9000b902a1cc61),
    ("hostile/nested.html.zip:nested.html", 0x1ee4835fa552b641),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0xcb3be1a9f287f55b),
    ("hostile/spine-self.epub", 0xaca2525b09d7ccdf),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x95e20354a99e1f49),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0xb980eba92e66e066),
    ("every element.html", 0xb1bbbcf4facd74a9),
    ("insets.html", 0x48ebd0daa35fc2fe),
    ("alignment.html", 0xe4b3f15526316b5e),
    ("paragraph 511.html", 0x731b950b3eb21304),
    ("paragraph 512.html", 0x3b6cefb6c6b1bf78),
    ("paragraph 513.html", 0x2c6d0c8ae1a90c4a),
    ("paragraph 5000.html", 0x3190095f7bad8b80),
    ("styled long paragraph.html", 0x4c4cfdd7cf02631d),
    ("words cut by markup.html", 0x4bdbee5cd08d028b),
    ("text without spaces.html", 0xe47e6b7103b40109),
    ("styles without spaces.html", 0x840ca4e95d381290),
    ("long words.html", 0xfdf9c9c1ed82f163),
    ("long pre.html", 0xba764909260358e8),
    ("long list.html", 0x0cebf76fa040baed),
    ("empty blocks.html", 0xd8300503d9d9e3b7),
    ("nested paragraphs.html", 0xf8bf1ba407cf421f),
    ("headings.html", 0xaa9098924b1c5e4e),
    ("many headings.html", 0x6dd8b640bf152213),
    ("references.html", 0x15f0633ca26daa8c),
    ("cdata.html", 0x9e8f38be6941f1d4),
    ("hidden.html", 0xaacefe251b4f0411),
    ("pictures.html", 0xdcbe47a8e637b6d9),
    ("pictures in a long paragraph.html", 0x194fbfa1646ff6ad),
    ("deep nesting.html", 0xd2cce5bb379b052d),
    ("unclosed.html", 0x655e986cb15041e7),
    ("rtl.html", 0xea2eff9994926e5e),
    ("rtl after 512.html", 0xd243d8af39e5feff),
    ("nfd.html", 0xe6186e27e5440ad4),
    ("crlf.html", 0x494b54f9fae64b6d),
    ("bom.html", 0x9136228f0c003639),
    ("truncated.html", 0x8b101aa34e4f3dc4),
    ("broken markup.html", 0xf773a2d28d183c99),
    ("bad attribute.html", 0x0d0d69263bcdad5a),
    ("html5.html", 0x78b251f474f6ba91),
    ("footnotes.html", 0x957f47ce9a5ab8b8),
    ("random 0.html", 0xce1f58647104a6b1),
    ("random 1.html", 0xf69add5ad74df46b),
    ("random 2.html", 0x9f129ae2f0015d12),
    ("random 3.html", 0x48fc715d6c3d869a),
    ("random 4.html", 0x4dd6f55c6bac670d),
    ("random 5.html", 0x207107287584fb68),
    ("random 6.html", 0x64005eaa6360aeac),
    ("random 7.html", 0x9900ce54ebcd9e2a),
    ("random 8.html", 0x6878d4d0796a1ee6),
    ("random 9.html", 0xe70ca956e77a3db1),
    ("random 10.html", 0xfadccd00a4e9a787),
    ("random 11.html", 0x59a9ca32089282d0),
    ("random 12.html", 0x172b024c19d90ff8),
    ("random 13.html", 0x40f7c0cc21c307b6),
    ("random 14.html", 0x88f96b82e312d3ad),
    ("random 15.html", 0x7033882421f2cbc5),
    ("random 16.html", 0xe1998ea5fca4221e),
    ("random 17.html", 0x570ecd426d2a6177),
    ("random 18.html", 0x5f642483ca83a2b3),
    ("random 19.html", 0x986a4feaa53fbd87),
    ("random 20.html", 0xde760a0ec8bcfa0d),
    ("random 21.html", 0x787e9ad6f6f9767d),
    ("random 22.html", 0x334377da9001d541),
    ("random 23.html", 0x8c223934eaa2277b),
    ("random 24.html", 0x53856f9405bab1ff),
    ("random 25.html", 0xeed29d22e2376edf),
    ("random 26.html", 0x7a8da93c37251d4f),
    ("random 27.html", 0xaf6c73ae364288c2),
    ("random 28.html", 0x767c03d53df12a05),
    ("random 29.html", 0x670c90a79af67320),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0xccc31dc4f2401abb),
    ("every element.epub", 0x03be180476ad497d),
    ("insets.epub", 0xa635e1c202881d18),
    ("alignment.epub", 0x24749fa9f601b3b5),
    ("paragraph 511.epub", 0x02c6acc2b80ad709),
    ("paragraph 512.epub", 0xf664f7ad4b63aec4),
    ("paragraph 513.epub", 0x48b3c24824b1cca7),
    ("paragraph 5000.epub", 0x8c8bf4dea24a8848),
    ("styled long paragraph.epub", 0x0fde71c6b659afe7),
    ("words cut by markup.epub", 0xcbb59550d5846669),
    ("text without spaces.epub", 0x1de1597e417456c7),
    ("styles without spaces.epub", 0x5dbd558025fa6889),
    ("long words.epub", 0xfd705d580cf677df),
    ("long pre.epub", 0xe54a4541db2c0681),
    ("long list.epub", 0x3ce49d60dfce9397),
    ("empty blocks.epub", 0x4d2499ca9e584f10),
    ("nested paragraphs.epub", 0x1b8eb171db165027),
    ("headings.epub", 0xe331fa39219762cb),
    ("many headings.epub", 0x3fb523529abe48c9),
    ("references.epub", 0x569a8247a15aa71a),
    ("cdata.epub", 0x3afb8bcb81afd8ca),
    ("hidden.epub", 0xc9358a113c98f295),
    ("pictures.epub", 0x81111c5481c1aa23),
    ("pictures in a long paragraph.epub", 0xbbc21e4ab8167b09),
    ("deep nesting.epub", 0xd91376d899ade0b5),
    ("unclosed.epub", 0x9f22051560abfd17),
    ("rtl.epub", 0x28b5d585d5cc2b33),
    ("rtl after 512.epub", 0x2d9d455ce4ec5adf),
    ("nfd.epub", 0x9d99e378a2fd28fc),
    ("crlf.epub", 0x357af2adbfe0a522),
    ("bom.epub", 0x2f4ee371dd32bc5b),
    ("truncated.epub", 0x98c6436f215a0760),
    ("broken markup.epub", 0x5deefad6bbefb71d),
    ("bad attribute.epub", 0x935958a2bc0585ed),
    ("html5.epub", 0xe4a644ac19120381),
    ("footnotes.epub", 0x7ca09d13e3b8bb75),
    ("random 0.epub", 0x353bf7c5ea6d5e97),
    ("random 1.epub", 0xf9a88485c6fb017c),
    ("random 2.epub", 0x7d0e39f31611fc55),
    ("random 3.epub", 0x210edd0154f1d856),
    ("random 4.epub", 0xa0d999863b27c70b),
    ("random 5.epub", 0x59674735f13f3a6f),
    ("random 6.epub", 0xbe53221a474e04ff),
    ("random 7.epub", 0x38a054ae111a122e),
    ("random 8.epub", 0xe70d3a689c7a6dea),
    ("random 9.epub", 0x877ae44c54dac56f),
    ("random 10.epub", 0xe48c331f8c4b087d),
    ("random 11.epub", 0x48e438230b685deb),
    ("random 12.epub", 0xafd835ac497f3f73),
    ("random 13.epub", 0xf063f55b0192250b),
    ("random 14.epub", 0x29a9387038a32af3),
    ("random 15.epub", 0x252ae200f39b7003),
    ("random 16.epub", 0xab48d2de8e19fc10),
    ("random 17.epub", 0xecec55bd38b52dc3),
    ("random 18.epub", 0xc31c879c81b6325d),
    ("random 19.epub", 0x79142e218556f3a3),
    ("random 20.epub", 0x85bd89255e8f6be0),
    ("random 21.epub", 0x6fa9e626d1c338df),
    ("random 22.epub", 0xea9a12e7f78904e5),
    ("random 23.epub", 0x158a206d880e3df2),
    ("random 24.epub", 0xf6589d2362485277),
    ("random 25.epub", 0xdabb50e10f7b538b),
    ("random 26.epub", 0x8e0bc78e38ccae97),
    ("random 27.epub", 0x77a4c7e5db434d57),
    ("random 28.epub", 0x19c8047236378913),
    ("random 29.epub", 0xf987fe2e7667f742),
    ("many.epub", 0xee4e413b855cbf51),
    ("many without toc.epub", 0xdd9d6f801fc5b7b6),
    ("too much css.epub", 0x04dd036ab1cdf409),
    ("random book 0.epub", 0x91da804ae81b31aa),
    ("random book 1.epub", 0xf101bfa9a7ddf5dc),
    ("random book 2.epub", 0x35ff1504f8b7abe8),
    ("random book 3.epub", 0xf1d0f494ebd75060),
    ("random book 4.epub", 0xc99a8d7d241bb87a),
    ("random book 5.epub", 0x0ee1afdd9ed25eaa),
    ("generated.html.zip:every-element.html", 0xb1bbbcf4facd74a9),
    ("generated.html.zip:pictures.html", 0xdcbe47a8e637b6d9),
    ("generated.html.zip:paragraph-5000.html", 0x3190095f7bad8b80),
    ("generated.html.zip:truncated.html", 0x8b101aa34e4f3dc4),
];

/// Digests of the batches of every book, in every layout and batch size: layout version 2.
const VERSION_2_DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xa570474b550ce247),
    ("reference.epub", 0x38cc919f5e605c91),
    ("reference.html", 0x871a62ff791820c7),
    ("hostile/bomb.epub", 0x4a801dc904dc61c7),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0x6e9fb4ace643f865),
    ("hostile/huge-css.epub", 0x6d0d5364925354bb),
    ("hostile/long-words.html.zip:long-words.html", 0xb807920b2e653b85),
    ("hostile/many-rules.epub", 0xbd64bbad512b447d),
    ("hostile/nested-toc.epub", 0x916a620e11c1ea9b),
    ("hostile/nested.epub", 0x72f0eb8a8c09ea37),
    ("hostile/nested.html.zip:nested.html", 0xe5741ebd9f14ba91),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0x1cd7c86bc14abc25),
    ("hostile/spine-self.epub", 0x365b9e5b2910e52f),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x47f46494f60d9019),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0x886f356922f4248e),
    ("every element.html", 0xcacdf5b257c9fa69),
    ("insets.html", 0xca9a4a7de6fd9c68),
    ("alignment.html", 0x9e650cc1f06675ea),
    ("paragraph 511.html", 0xd5bd3bb3c57aa050),
    ("paragraph 512.html", 0xba225817a66aaf50),
    ("paragraph 513.html", 0x2781f010063ad2be),
    ("paragraph 5000.html", 0x64efa931273dcb2c),
    ("styled long paragraph.html", 0xc17371269da66383),
    ("words cut by markup.html", 0x7e5f518cdc8ef2d9),
    ("text without spaces.html", 0xd88650ffa683f25b),
    ("styles without spaces.html", 0x50503345b05926d6),
    ("long words.html", 0x61fe88a9da8dc343),
    ("long pre.html", 0x4d96fdb3f69c74d8),
    ("long list.html", 0x9888427aec26df17),
    ("empty blocks.html", 0x544378c66fed6cb7),
    ("nested paragraphs.html", 0xb6564fa2ce46060b),
    ("headings.html", 0x0fafe29d33140206),
    ("many headings.html", 0x52af45d77f023d6b),
    ("references.html", 0x6ae2a4e6763f26c4),
    ("cdata.html", 0x4188d09363c42acc),
    ("hidden.html", 0x26b849cfc27b5c31),
    ("pictures.html", 0xfd55bd640ba2ab3d),
    ("pictures in a long paragraph.html", 0xe1f25109bd39ffbd),
    ("deep nesting.html", 0x6d93ae84aece2969),
    ("unclosed.html", 0x3c7f7f73de3b72d1),
    ("rtl.html", 0x4433702f812848e6),
    ("rtl after 512.html", 0x5f05f3ef1559bf93),
    ("nfd.html", 0x349b9415a9735a8e),
    ("crlf.html", 0x028aecde6b032acf),
    ("bom.html", 0x1915a5d96d290013),
    ("truncated.html", 0x4d494e89133e0816),
    ("broken markup.html", 0xeff0361854ce19bb),
    ("bad attribute.html", 0xd2f56e64637c2b26),
    ("html5.html", 0x338759493368a78f),
    ("footnotes.html", 0xde966d94f9d9fcdc),
    ("random 0.html", 0xb09078534fdac96b),
    ("random 1.html", 0x7a04b89faacbd227),
    ("random 2.html", 0xb7e12134b18f9206),
    ("random 3.html", 0x9bc9362ad1ea2ebc),
    ("random 4.html", 0x5263cbd8e4333053),
    ("random 5.html", 0x3125839fe14bf64a),
    ("random 6.html", 0x94d98d934d606b1c),
    ("random 7.html", 0x6d7c52512276c056),
    ("random 8.html", 0xf83dcf66cc837f0c),
    ("random 9.html", 0x47d7543954251235),
    ("random 10.html", 0x869c4c395d889b3f),
    ("random 11.html", 0x61bde9b1c618928e),
    ("random 12.html", 0x3f1cc1a5d979df1e),
    ("random 13.html", 0x87fba207d298a578),
    ("random 14.html", 0xdef49000187ce3f1),
    ("random 15.html", 0xd6da5ec40c6e7b59),
    ("random 16.html", 0x97575759dbc570f6),
    ("random 17.html", 0x7cefb955f33d8c6d),
    ("random 18.html", 0x7a90ec33471f757d),
    ("random 19.html", 0xe1b167953e07ca81),
    ("random 20.html", 0x1f8d4bac4de2a283),
    ("random 21.html", 0xd1b5cbb6395ae2c9),
    ("random 22.html", 0x0225b22e82a25007),
    ("random 23.html", 0xcb5046aa689fc5c1),
    ("random 24.html", 0xd98d01a4d037b493),
    ("random 25.html", 0x962d6c93cad335ef),
    ("random 26.html", 0xb8bc7ae52734efc1),
    ("random 27.html", 0x9a27b4300ef4757a),
    ("random 28.html", 0x9bf61c14d7073671),
    ("random 29.html", 0x73cee65ebd10a064),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0xfe32f3b658279d11),
    ("every element.epub", 0xd139bca96e8d15eb),
    ("insets.epub", 0x4ab8895781919f2a),
    ("alignment.epub", 0xef2e3a1bcf9468bb),
    ("paragraph 511.epub", 0x1ec231ab1a1d71fd),
    ("paragraph 512.epub", 0x1613859a53634370),
    ("paragraph 513.epub", 0xf743ffd5c671979f),
    ("paragraph 5000.epub", 0xfa260342b43d2b44),
    ("styled long paragraph.epub", 0x02d8e5ff4ab8e417),
    ("words cut by markup.epub", 0xc0885797c958e3bd),
    ("text without spaces.epub", 0xf517ca7209d5c671),
    ("styles without spaces.epub", 0xaa63fd402920f787),
    ("long words.epub", 0x893be23845b9c187),
    ("long pre.epub", 0xc89809e734241671),
    ("long list.epub", 0x24ccd4ab5b32835f),
    ("empty blocks.epub", 0x8fed1f883d4fcf44),
    ("nested paragraphs.epub", 0x6c46a8dbde799b71),
    ("headings.epub", 0xe6d56ab0398e97f7),
    ("many headings.epub", 0x29d67238e0d5ab6d),
    ("references.epub", 0x747e593ba4a1592e),
    ("cdata.epub", 0xe6e6207f6eb7e89c),
    ("hidden.epub", 0x59d3f39f042d3fa5),
    ("pictures.epub", 0xf7ef0b44aa2289af),
    ("pictures in a long paragraph.epub", 0xa52c7ef48a2e87fb),
    ("deep nesting.epub", 0x666dfb5a55544271),
    ("unclosed.epub", 0xff5d6fc5bd264717),
    ("rtl.epub", 0xa2ae1e3ad053a847),
    ("rtl after 512.epub", 0x1d4d7708665bd541),
    ("nfd.epub", 0x81dd435cabe692ba),
    ("crlf.epub", 0x75521da752d7ab04),
    ("bom.epub", 0x690135ae6e7a03df),
    ("truncated.epub", 0xe96f813b847f6140),
    ("broken markup.epub", 0x48471b54b6804199),
    ("bad attribute.epub", 0x834d6373914945c1),
    ("html5.epub", 0xf49f74e23ea7b8e3),
    ("footnotes.epub", 0x9907def730f0a4a3),
    ("random 0.epub", 0xfda1e849133febdf),
    ("random 1.epub", 0xb4ab1c1a71f4ccb0),
    ("random 2.epub", 0xfb5b78dfa6ab1b55),
    ("random 3.epub", 0x96318a45335a4bc4),
    ("random 4.epub", 0xa7b03d83ea54a563),
    ("random 5.epub", 0xe1fc0575cce939a7),
    ("random 6.epub", 0x2265a90d55c8def3),
    ("random 7.epub", 0x296c8c20499ff18e),
    ("random 8.epub", 0x3c2408894b4ee90e),
    ("random 9.epub", 0x573e6c6c14de371b),
    ("random 10.epub", 0xc8598a9497958d3b),
    ("random 11.epub", 0x2183e80fcca0d45d),
    ("random 12.epub", 0x24312eea47b43289),
    ("random 13.epub", 0x02045bfa8a003f0f),
    ("random 14.epub", 0x85a1aca3c1726fd3),
    ("random 15.epub", 0x5777c54c8ea6f981),
    ("random 16.epub", 0x49220c5a54db741e),
    ("random 17.epub", 0x99d0f8b28ea1d7f7),
    ("random 18.epub", 0x83f265b571dcb7f9),
    ("random 19.epub", 0xc49f31f169a8adad),
    ("random 20.epub", 0x47f0c46925105d4e),
    ("random 21.epub", 0x8dd60b44cb72bc81),
    ("random 22.epub", 0xfe17b535d3d49e0d),
    ("random 23.epub", 0xeadd6962a6bee162),
    ("random 24.epub", 0xfef45fbc4826414d),
    ("random 25.epub", 0x594d73248eb235e9),
    ("random 26.epub", 0x6a64c62ec939dac7),
    ("random 27.epub", 0x97b845ae249be4ad),
    ("random 28.epub", 0x5a5963e570383343),
    ("random 29.epub", 0x0199dfc2d5c60708),
    ("many.epub", 0xe80adcc5f9622925),
    ("many without toc.epub", 0x5504f1edd231febe),
    ("too much css.epub", 0x1e37f921b15021bb),
    ("random book 0.epub", 0xc0a1765e2e463a66),
    ("random book 1.epub", 0x9e25710b9fee35aa),
    ("random book 2.epub", 0x18a33b44c328881e),
    ("random book 3.epub", 0x3baf05d2229717c2),
    ("random book 4.epub", 0xc25ec36b8fccff7a),
    ("random book 5.epub", 0x75bc07faed1b3b2e),
    ("generated.html.zip:every-element.html", 0xcacdf5b257c9fa69),
    ("generated.html.zip:pictures.html", 0xfd55bd640ba2ab3d),
    ("generated.html.zip:paragraph-5000.html", 0x64efa931273dcb2c),
    ("generated.html.zip:truncated.html", 0x4d494e89133e0816),
];
