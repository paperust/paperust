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
use paperust_layout::{BlockStyle, ContentParser, FontMeasure};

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
fn digest(book: &Book, work: &Path) -> (usize, usize, u64) {
    let (mut pages, mut pictures) = (0, 0);
    let mut all = String::new();
    for config in configs() {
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

#[test]
fn html_and_epub_pages_keep_their_digests() {
    let dir = scratch();
    let work = dir.join("work");
    let all = corpus::html(&common::testdata(), &dir);
    assert!(all.len() >= 10 + 67 * 2 + 9 + 4, "only {} books found", all.len());
    let (mut pages, mut pictures) = (0, 0);
    let mut digests = String::new();
    for book in &all {
        let (count, shown, digest) = digest(book, &work);
        (pages, pictures) = (pages + count, pictures + shown);
        writeln!(digests, "    ({:?}, 0x{digest:016x}),", book.name).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(pages > 20_000, "{pages} pages laid out");
    assert!(pictures > 500, "{pictures} pictures placed");
    let expected: String = DIGESTS.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// Digests of the batches of every book, in every layout and batch size.
const DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xffc07e1630cfefb4),
    ("reference.epub", 0x7e0eb25238cf06b0),
    ("reference.html", 0xe0878b687d994cb2),
    ("hostile/bomb.epub", 0x55f4416b403d2df7),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0x6e9fb4ace643f865),
    ("hostile/huge-css.epub", 0xe25a538bbfc671ff),
    ("hostile/long-words.html.zip:long-words.html", 0xb807920b2e653b85),
    ("hostile/many-rules.epub", 0xf741fc504b8f43b1),
    ("hostile/nested-toc.epub", 0xc8dc7683a10ed1b3),
    ("hostile/nested.epub", 0x17f007ef0072499f),
    ("hostile/nested.html.zip:nested.html", 0xe5741ebd9f14ba91),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0x5447bc2e1e357263),
    ("hostile/spine-self.epub", 0xdfcc7d8dd4ad0b17),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x47f46494f60d9019),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0x886f356922f4248e),
    ("every element.html", 0x120c8f750df9b91b),
    ("insets.html", 0xca9a4a7de6fd9c68),
    ("alignment.html", 0x7b8fd3c1b536cf91),
    ("paragraph 511.html", 0xd5bd3bb3c57aa050),
    ("paragraph 512.html", 0xba225817a66aaf50),
    ("paragraph 513.html", 0x2781f010063ad2be),
    ("paragraph 5000.html", 0x00fb9e13198544cc),
    ("styled long paragraph.html", 0xc17371269da66383),
    ("words cut by markup.html", 0x7e5f518cdc8ef2d9),
    ("text without spaces.html", 0xd88650ffa683f25b),
    ("styles without spaces.html", 0x50503345b05926d6),
    ("long words.html", 0x61fe88a9da8dc343),
    ("long pre.html", 0x4d96fdb3f69c74d8),
    ("long list.html", 0x9888427aec26df17),
    ("empty blocks.html", 0x544378c66fed6cb7),
    ("nested paragraphs.html", 0xb6564fa2ce46060b),
    ("headings.html", 0xbb63b0f1cba686cc),
    ("many headings.html", 0x338e275db1a80df8),
    ("references.html", 0x6ae2a4e6763f26c4),
    ("cdata.html", 0x4188d09363c42acc),
    ("hidden.html", 0x26b849cfc27b5c31),
    ("pictures.html", 0xa42a9d1f33c8c673),
    ("pictures in a long paragraph.html", 0xe1f25109bd39ffbd),
    ("deep nesting.html", 0x6d93ae84aece2969),
    ("unclosed.html", 0x3c7f7f73de3b72d1),
    ("rtl.html", 0x9a58f6a1613fbf27),
    ("rtl after 512.html", 0x5f05f3ef1559bf93),
    ("nfd.html", 0x412469b0fc98f4e3),
    ("crlf.html", 0x028aecde6b032acf),
    ("bom.html", 0x1915a5d96d290013),
    ("truncated.html", 0x4d494e89133e0816),
    ("broken markup.html", 0xeff0361854ce19bb),
    ("bad attribute.html", 0xd2f56e64637c2b26),
    ("html5.html", 0x338759493368a78f),
    ("footnotes.html", 0xde966d94f9d9fcdc),
    ("random 0.html", 0xaa2fafa7d951ea17),
    ("random 1.html", 0xf9b946d65fd44904),
    ("random 2.html", 0xd398cc1b2361f456),
    ("random 3.html", 0x9bc9362ad1ea2ebc),
    ("random 4.html", 0xce32c58d6465d9af),
    ("random 5.html", 0x6688dd0a5a3a18e9),
    ("random 6.html", 0x5ef12b6bef802241),
    ("random 7.html", 0x6d7c52512276c056),
    ("random 8.html", 0x90f01818e03bdca5),
    ("random 9.html", 0xf9ff911c7bbefd15),
    ("random 10.html", 0x6032edfb6008b709),
    ("random 11.html", 0x61bde9b1c618928e),
    ("random 12.html", 0xb402866dcb2a76bd),
    ("random 13.html", 0x1611b7d33a53cd2a),
    ("random 14.html", 0x98e71d6a0df68a35),
    ("random 15.html", 0x57d6796dff655f6b),
    ("random 16.html", 0x97575759dbc570f6),
    ("random 17.html", 0x10123419087f1e4d),
    ("random 18.html", 0x30da7014bb01f00d),
    ("random 19.html", 0x74f6a59f43c50f09),
    ("random 20.html", 0x1f8d4bac4de2a283),
    ("random 21.html", 0xa73e639ab7a196f7),
    ("random 22.html", 0x0225b22e82a25007),
    ("random 23.html", 0x6059877e5437bffe),
    ("random 24.html", 0x8e5347ecb03d972e),
    ("random 25.html", 0x962d6c93cad335ef),
    ("random 26.html", 0x33bd47e5215cc0ef),
    ("random 27.html", 0x23bf208ae67b2898),
    ("random 28.html", 0x9bf61c14d7073671),
    ("random 29.html", 0x73cee65ebd10a064),
    ("empty.epub", 0xb628a430ef2384e1),
    ("text outside paragraphs.epub", 0x49de82818021812b),
    ("every element.epub", 0x7a9fc2c9af488f59),
    ("insets.epub", 0x881cfc1d63c8fb64),
    ("alignment.epub", 0xf66f6735c23da927),
    ("paragraph 511.epub", 0xfc213db4a9554deb),
    ("paragraph 512.epub", 0x8105964126cffe9a),
    ("paragraph 513.epub", 0xb4176a2dd4f50859),
    ("paragraph 5000.epub", 0xadedafc86efd7700),
    ("styled long paragraph.epub", 0x12eed893a74f6483),
    ("words cut by markup.epub", 0x066a694d4d2ce62d),
    ("text without spaces.epub", 0xb566b30b6d2c37a1),
    ("styles without spaces.epub", 0xd24693f2a9859ed9),
    ("long words.epub", 0x28520f819456259b),
    ("long pre.epub", 0x77dfb68bf6e01467),
    ("long list.epub", 0xb8d5ae1c76b59007),
    ("empty blocks.epub", 0x02c4a0d62ed56a96),
    ("nested paragraphs.epub", 0x427806c5d9bbe9a3),
    ("headings.epub", 0x0f3cb43b85d523a3),
    ("many headings.epub", 0x6d0646a5935fff4f),
    ("references.epub", 0xa986b61262f9aec4),
    ("cdata.epub", 0x616eea81c6572998),
    ("hidden.epub", 0x5c0d1ab2f41f5201),
    ("pictures.epub", 0x52f50d24f6a28a37),
    ("pictures in a long paragraph.epub", 0x89d9b18c3f726333),
    ("deep nesting.epub", 0xfb84246f4c57228d),
    ("unclosed.epub", 0x0c2849d10be0b2ff),
    ("rtl.epub", 0x47397b9adc3261a7),
    ("rtl after 512.epub", 0xd7ddf8df8fa31d2d),
    ("nfd.epub", 0x05592a384465113c),
    ("crlf.epub", 0xd7d8e6a833624312),
    ("bom.epub", 0xe3a82c1cca056ed3),
    ("truncated.epub", 0xecf02aa47e6d99ca),
    ("broken markup.epub", 0x5d422f4ffbe3217d),
    ("bad attribute.epub", 0x7689f9601877daf7),
    ("html5.epub", 0x44fa228e35b9ccf7),
    ("footnotes.epub", 0x2ea49b0beb403621),
    ("random 0.epub", 0x1e553754fda19b53),
    ("random 1.epub", 0x3b1b6431f6b77bf8),
    ("random 2.epub", 0xe111475891e8baf7),
    ("random 3.epub", 0xc0be92f0acb31456),
    ("random 4.epub", 0x6d79ae9286f5fe5f),
    ("random 5.epub", 0xf32bbe1fb5d64a83),
    ("random 6.epub", 0x5fec7340407a2c57),
    ("random 7.epub", 0x16fcf13178e798ec),
    ("random 8.epub", 0xbe28016b74c28080),
    ("random 9.epub", 0xbc4d22104069d3af),
    ("random 10.epub", 0x642c81ff2b2862dd),
    ("random 11.epub", 0x9a48bdaca496a37b),
    ("random 12.epub", 0xcc6b04b1fd22e691),
    ("random 13.epub", 0xb4b1180bf482f869),
    ("random 14.epub", 0xed4a5c29f2e7913d),
    ("random 15.epub", 0x07c6a4c0e075ae5d),
    ("random 16.epub", 0x64cfd621f642d494),
    ("random 17.epub", 0x39b822b2aa67c52b),
    ("random 18.epub", 0x07eee806abd40edd),
    ("random 19.epub", 0x0677534e8d9535a3),
    ("random 20.epub", 0x9fddda5748d0c65c),
    ("random 21.epub", 0xf78807890023c8c7),
    ("random 22.epub", 0x682743d3b8fee679),
    ("random 23.epub", 0x762c3911581061d0),
    ("random 24.epub", 0x5f76ae83a704b6c3),
    ("random 25.epub", 0x9c755ea56c994edb),
    ("random 26.epub", 0x567b1a0d864fb6a3),
    ("random 27.epub", 0xbf92a53485f12219),
    ("random 28.epub", 0x764bf15b591d8cfb),
    ("random 29.epub", 0x355df990e6b6f15e),
    ("many.epub", 0xbdd42ca75d89e2e2),
    ("many without toc.epub", 0x7757eebc2e49a3aa),
    ("too much css.epub", 0xef1db85ee08989d5),
    ("random book 0.epub", 0x9237ea5713bbd34a),
    ("random book 1.epub", 0xf5e53d0293bdb903),
    ("random book 2.epub", 0x7b8ced2673f34cf4),
    ("random book 3.epub", 0xe7fc8caf9e81d5e8),
    ("random book 4.epub", 0x857ecf9f40ef2b16),
    ("random book 5.epub", 0x05dc7a6e658252c6),
    ("generated.html.zip:every-element.html", 0x120c8f750df9b91b),
    ("generated.html.zip:pictures.html", 0xa42a9d1f33c8c673),
    ("generated.html.zip:paragraph-5000.html", 0x00fb9e13198544cc),
    ("generated.html.zip:truncated.html", 0x4d494e89133e0816),
];
