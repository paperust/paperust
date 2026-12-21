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

use common::READER_SMALL;
use corpus::Book;
use paperust_app::book::RenderConfig;
use paperust_doc::SourcePos;
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, ContentParser, Typesetting};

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
fn run(parser: &mut dyn ContentParser, schedule: Schedule, work: &Path, typesetting: Typesetting) -> String {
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
    run(parser.as_mut(), schedule, work, config.typesetting)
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
fn digest(book: &Book, work: &Path, typesetting: Typesetting, css: CssRules) -> (usize, usize, u64) {
    let (mut pages, mut pictures) = (0, 0);
    let mut all = String::new();
    for config in configs() {
        let config = RenderConfig { typesetting, css, ..config };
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

/// Lays out every book of the corpus by `typesetting`, read by `css`, and compares the digests
/// with `expected`.
fn check_digests(typesetting: Typesetting, css: CssRules, expected: &[(&str, u64)]) {
    let dir = scratch().join(format!("{}-{}", typesetting.bits(), css.bits()));
    std::fs::create_dir_all(&dir).unwrap();
    let work = dir.join("work");
    let all = corpus::html(&common::testdata(), &dir);
    assert!(all.len() >= 10 + 67 * 2 + 10 + 4, "only {} books found", all.len());
    let (mut pages, mut pictures) = (0, 0);
    let mut digests = String::new();
    for book in &all {
        let (count, shown, digest) = digest(book, &work, typesetting, css);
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

/// With the typesetting rules of layout version 4 off, the pages are those of version 3, with the
/// reader faces that kern now: the baseline the tests of version 4 (`tests/typesetting.rs`)
/// compare with.
#[test]
fn html_and_epub_pages_of_version_3_keep_their_digests() {
    check_digests(Typesetting::VERSION_3, CssRules::VERSION_2, VERSION_3_DIGESTS);
}

/// Without the heading sizes of layout version 5 and the sizes of the style sheets of parser
/// version 3, the pages are those of version 4: the baseline that `tests/scale.rs` compares
/// with.
#[test]
fn html_and_epub_pages_of_version_4_keep_their_digests() {
    check_digests(Typesetting::VERSION_4, CssRules::VERSION_2, VERSION_4_DIGESTS);
}

/// Without the tables of layout and parser version 6, the pages are those of version 5: the
/// baseline that `tests/tables.rs` compares with.
#[test]
fn html_and_epub_pages_of_version_5_keep_their_digests() {
    check_digests(Typesetting::VERSION_5, CssRules::VERSION_5, VERSION_5_DIGESTS);
}

/// The pages of the reader, with every typesetting rule and all of CSS on.
#[test]
fn html_and_epub_pages_keep_their_digests() {
    check_digests(Typesetting::CURRENT, CssRules::CURRENT, DIGESTS);
}

/// Digests of the batches of every book, in every layout and batch size, as the reader lays
/// them out with the four sizes of the reader font (layout version 6, parser version 6;
/// `tests/scale.rs` shows what changed from layout version 4, `tests/notes.rs` what the notes of
/// parser version 4 changed, `tests/links.rs` what the links of parser version 5 changed,
/// `tests/tables.rs` what the tables of version 6 changed).
const DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xd1ad7273cd3f5633),
    ("reference.epub", 0x34a349d74aea82ce),
    ("reference.html", 0x08037a1cfba5f620),
    ("hostile/bomb.epub", 0xd2f62ede6bfca5cb),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0x8a4dd299543b667d),
    ("hostile/huge-css.epub", 0xd57ea82b89f37921),
    ("hostile/long-words.html.zip:long-words.html", 0x95e7acd54647f15f),
    ("hostile/many-rules.epub", 0x820a9e9e4a98a751),
    ("hostile/nested-toc.epub", 0xbcf393792475be65),
    ("hostile/nested.epub", 0x7fca066e7ea5075d),
    ("hostile/nested.html.zip:nested.html", 0x9654e6079f1b9421),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0x15a10b707702b71f),
    ("hostile/spine-self.epub", 0x72e9a4d51c5788bd),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x3630c3be78d8112d),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0xfcd887f7ba3f163a),
    ("every element.html", 0x631d41fc130298f2),
    ("insets.html", 0x96dd054cf02687fa),
    ("alignment.html", 0xde92274595356695),
    ("paragraph 511.html", 0x806a22cfa876f9ae),
    ("paragraph 512.html", 0xcce03776664c594c),
    ("paragraph 513.html", 0x508cc9ccccc49228),
    ("paragraph 5000.html", 0xe6dd0d16f19ab0d4),
    ("styled long paragraph.html", 0xd9a86ee0d58023ef),
    ("words cut by markup.html", 0xf475fdc377ea28b3),
    ("text without spaces.html", 0xa147e5b9d2de08a9),
    ("styles without spaces.html", 0x952f357a7d27bf94),
    ("long words.html", 0x54dd5cfa122ec407),
    ("long pre.html", 0x30cf467188b8524c),
    ("long list.html", 0x710c08ff015b9347),
    ("empty blocks.html", 0xd8300503d9d9e3b7),
    ("nested paragraphs.html", 0x0713f8f5dd0c9ab7),
    ("headings.html", 0x1641006567fdd92d),
    ("many headings.html", 0x51b53d29764ff152),
    ("references.html", 0x68c0be3bcb1ec23c),
    ("cdata.html", 0x57fe53f6b934002f),
    ("hidden.html", 0xaacefe251b4f0411),
    ("pictures.html", 0x27b000aa21b01de5),
    ("pictures in a long paragraph.html", 0x61c744d967fcb257),
    ("deep nesting.html", 0x88c81aafd8c8eef9),
    ("unclosed.html", 0x110e5b8992d0cac7),
    ("rtl.html", 0xfabf787015a42a12),
    ("rtl after 512.html", 0x1c258e13a095aa75),
    ("nfd.html", 0xe79ac4b1984e9f70),
    ("crlf.html", 0x0cc4d28a6938a597),
    ("bom.html", 0xdf72635e1c40c047),
    ("truncated.html", 0x2d85605d3f9d9873),
    ("broken markup.html", 0x69f998741f59f0ea),
    ("bad attribute.html", 0xee8f519c674c3264),
    ("html5.html", 0x527cef2f175680ab),
    ("footnotes.html", 0xee29acae3bd76918),
    ("random 0.html", 0xe3713ae94b8e34f4),
    ("random 1.html", 0x2095efb7885cb267),
    ("random 2.html", 0x56b0092f6367449a),
    ("random 3.html", 0xbd9b285ed607700c),
    ("random 4.html", 0x72984896219d4da6),
    ("random 5.html", 0xb1c4f62ff7a58101),
    ("random 6.html", 0xce07291d7d2fce57),
    ("random 7.html", 0x1649660fc77bdf74),
    ("random 8.html", 0x763d83bba18dbc5b),
    ("random 9.html", 0x236fc70e0f20eeae),
    ("random 10.html", 0xc57835a08b9ac478),
    ("random 11.html", 0x3308e46d6985b38a),
    ("random 12.html", 0x0771f89224e1582e),
    ("random 13.html", 0x365badf1e2f44aea),
    ("random 14.html", 0xac20a4a8e6a73e02),
    ("random 15.html", 0x90744f2ddf4cbf5d),
    ("random 16.html", 0x5711461cb9a5a15e),
    ("random 17.html", 0x546ae0d197362923),
    ("random 18.html", 0xddd6983a322c61d3),
    ("random 19.html", 0x720b8a7260030c03),
    ("random 20.html", 0xab4fcd72079ae097),
    ("random 21.html", 0xdbaab43572acede8),
    ("random 22.html", 0x595c1547c21ebba3),
    ("random 23.html", 0xa3d5e7d4717af051),
    ("random 24.html", 0x5dd13372ad31c8fd),
    ("random 25.html", 0xabe2f012fc3e2fff),
    ("random 26.html", 0x667ae7ac178d8991),
    ("random 27.html", 0xf63d442c80504dbb),
    ("random 28.html", 0x04bad651b53c9cfe),
    ("random 29.html", 0x7ed96a4f3e93e438),
    ("tables.html", 0xb0e1644fae1a50bf),
    ("huge table.html", 0xfb9e5ddbae6af017),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0x4db573a5cda5c4d9),
    ("every element.epub", 0x25fd3adf3c784f5e),
    ("insets.epub", 0x9ec5d46018a7a778),
    ("alignment.epub", 0x3ceb737920b1483f),
    ("paragraph 511.epub", 0x98e0e47ae14fa359),
    ("paragraph 512.epub", 0x12d1a05a411e670c),
    ("paragraph 513.epub", 0x15de064fa6c9d37f),
    ("paragraph 5000.epub", 0xe691837ef38b803e),
    ("styled long paragraph.epub", 0x8c22989592530da7),
    ("words cut by markup.epub", 0x486e1fc54344148b),
    ("text without spaces.epub", 0xcf11dbca4364e5f5),
    ("styles without spaces.epub", 0xbf562de67242c774),
    ("long words.epub", 0xc0b70720cd73ed95),
    ("long pre.epub", 0xffc3f08fc3b266e5),
    ("long list.epub", 0x489583f8aad7e2bd),
    ("empty blocks.epub", 0x4d2499ca9e584f10),
    ("nested paragraphs.epub", 0xec8bc0defa3a2043),
    ("headings.epub", 0xdba6d077bb484dd2),
    ("many headings.epub", 0xb2c13f8c83b5be0d),
    ("references.epub", 0xcae02fd6d8e7e38a),
    ("cdata.epub", 0xa6a9908229cb66fd),
    ("hidden.epub", 0xc9358a113c98f295),
    ("pictures.epub", 0x54012ae64d69b2cd),
    ("pictures in a long paragraph.epub", 0x0dcf8825e44f337f),
    ("deep nesting.epub", 0x580f2764ee04f91d),
    ("unclosed.epub", 0xe4fd3a87628af59f),
    ("rtl.epub", 0x9b7ef6fc8a838c43),
    ("rtl after 512.epub", 0x842b4b4bd795fe77),
    ("nfd.epub", 0x30f76d496f9260b3),
    ("crlf.epub", 0x072b534961c8f364),
    ("bom.epub", 0x01c574c21ef4324f),
    ("truncated.epub", 0x0089d86e394caac7),
    ("broken markup.epub", 0x7d27ab50a294fc27),
    ("bad attribute.epub", 0x76950cb78d1e970f),
    ("html5.epub", 0x26efce6119232b3b),
    ("footnotes.epub", 0xb1dc5f3623daf17b),
    ("random 0.epub", 0x3d7a6695f654bea3),
    ("random 1.epub", 0x06024b32e666fa12),
    ("random 2.epub", 0x3e817e02ca920bf8),
    ("random 3.epub", 0xca98e0b0e0b75926),
    ("random 4.epub", 0x9d9cf797b9a51c94),
    ("random 5.epub", 0x37dc57c299b5227b),
    ("random 6.epub", 0xf54a24d635e9d2dd),
    ("random 7.epub", 0x0dacc435167b782e),
    ("random 8.epub", 0x82625b26d41dd171),
    ("random 9.epub", 0xfa8dfa51e6d1f955),
    ("random 10.epub", 0xb5ceb4b78fa0e956),
    ("random 11.epub", 0xd65f5bc4eadcc8ab),
    ("random 12.epub", 0xf5f84ad32de1939b),
    ("random 13.epub", 0xed817a29c85869b3),
    ("random 14.epub", 0x9eb18feeb79b6e64),
    ("random 15.epub", 0xaefd96afadfc9e7b),
    ("random 16.epub", 0x6d953c3fbd003a11),
    ("random 17.epub", 0xc101240303c86683),
    ("random 18.epub", 0x83c4381dbe75aeed),
    ("random 19.epub", 0x41d9cb3b927ee489),
    ("random 20.epub", 0x5a853e25b94e0fe5),
    ("random 21.epub", 0xd9446186b3d8c8f9),
    ("random 22.epub", 0x26e933607cc55905),
    ("random 23.epub", 0x3158928ebcef2316),
    ("random 24.epub", 0x883179498e95f93d),
    ("random 25.epub", 0xa46688f913592ebe),
    ("random 26.epub", 0x076af3d3c05f7893),
    ("random 27.epub", 0xfad6dff37ede55ce),
    ("random 28.epub", 0x4f12c7012f26f887),
    ("random 29.epub", 0x3f6573d4f1097022),
    ("tables.epub", 0x54dc17c0b7b1f395),
    ("huge table.epub", 0x342a5d65daaaecfc),
    ("many.epub", 0xfb4efc14b1908587),
    ("many without toc.epub", 0x8270d76c16786b51),
    ("too much css.epub", 0x1f4c6c22fb803b49),
    ("random book 0.epub", 0x363c94cbc7ae4014),
    ("random book 1.epub", 0x7f391425cfa83bfa),
    ("random book 2.epub", 0x411c695e91ddf054),
    ("random book 3.epub", 0x1c6d64d5e698751b),
    ("random book 4.epub", 0x80f761eee433f067),
    ("random book 5.epub", 0x81d528644972c2fd),
    ("css.epub", 0xc87d6c1eaa048dcb),
    ("notes.epub", 0x34aea2a92476f2ed),
    ("links.epub", 0xe14c4209453ef124),
    ("table notes.epub", 0xe5517b0821325fca),
    ("generated.html.zip:every-element.html", 0x631d41fc130298f2),
    ("generated.html.zip:pictures.html", 0x27b000aa21b01de5),
    ("generated.html.zip:paragraph-5000.html", 0xe6dd0d16f19ab0d4),
    ("generated.html.zip:truncated.html", 0x2d85605d3f9d9873),
];

/// The digests of layout and parser version 5, without tables.
const VERSION_5_DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xd1ad7273cd3f5633),
    ("reference.epub", 0x34a349d74aea82ce),
    ("reference.html", 0x08037a1cfba5f620),
    ("hostile/bomb.epub", 0xd2f62ede6bfca5cb),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0x8a4dd299543b667d),
    ("hostile/huge-css.epub", 0xd57ea82b89f37921),
    ("hostile/long-words.html.zip:long-words.html", 0x95e7acd54647f15f),
    ("hostile/many-rules.epub", 0x820a9e9e4a98a751),
    ("hostile/nested-toc.epub", 0xbcf393792475be65),
    ("hostile/nested.epub", 0x7fca066e7ea5075d),
    ("hostile/nested.html.zip:nested.html", 0x9654e6079f1b9421),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0x15a10b707702b71f),
    ("hostile/spine-self.epub", 0x72e9a4d51c5788bd),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x3630c3be78d8112d),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0xfcd887f7ba3f163a),
    ("every element.html", 0x15b3934fc98fda31),
    ("insets.html", 0x96dd054cf02687fa),
    ("alignment.html", 0xde92274595356695),
    ("paragraph 511.html", 0x806a22cfa876f9ae),
    ("paragraph 512.html", 0xcce03776664c594c),
    ("paragraph 513.html", 0x508cc9ccccc49228),
    ("paragraph 5000.html", 0xe6dd0d16f19ab0d4),
    ("styled long paragraph.html", 0xd9a86ee0d58023ef),
    ("words cut by markup.html", 0xf475fdc377ea28b3),
    ("text without spaces.html", 0xa147e5b9d2de08a9),
    ("styles without spaces.html", 0x952f357a7d27bf94),
    ("long words.html", 0x54dd5cfa122ec407),
    ("long pre.html", 0x30cf467188b8524c),
    ("long list.html", 0x710c08ff015b9347),
    ("empty blocks.html", 0xd8300503d9d9e3b7),
    ("nested paragraphs.html", 0x0713f8f5dd0c9ab7),
    ("headings.html", 0x80dd7d2691f6f61c),
    ("many headings.html", 0x51b53d29764ff152),
    ("references.html", 0x68c0be3bcb1ec23c),
    ("cdata.html", 0x57fe53f6b934002f),
    ("hidden.html", 0xaacefe251b4f0411),
    ("pictures.html", 0x27b000aa21b01de5),
    ("pictures in a long paragraph.html", 0x61c744d967fcb257),
    ("deep nesting.html", 0x88c81aafd8c8eef9),
    ("unclosed.html", 0x110e5b8992d0cac7),
    ("rtl.html", 0xfabf787015a42a12),
    ("rtl after 512.html", 0x1c258e13a095aa75),
    ("nfd.html", 0xe79ac4b1984e9f70),
    ("crlf.html", 0x0cc4d28a6938a597),
    ("bom.html", 0xdf72635e1c40c047),
    ("truncated.html", 0x2d85605d3f9d9873),
    ("broken markup.html", 0x69f998741f59f0ea),
    ("bad attribute.html", 0xee8f519c674c3264),
    ("html5.html", 0x527cef2f175680ab),
    ("footnotes.html", 0xee29acae3bd76918),
    ("random 0.html", 0x838d3fc130f5f4db),
    ("random 1.html", 0xbddae42b2b6c493f),
    ("random 2.html", 0x3394f924f388d0aa),
    ("random 3.html", 0xbd9b285ed607700c),
    ("random 4.html", 0x8bf28c72713aeb1b),
    ("random 5.html", 0x0c141bdb390875af),
    ("random 6.html", 0x19e0932d2ba0268f),
    ("random 7.html", 0xaced6149ffd78d84),
    ("random 8.html", 0x3fbc0a931512d619),
    ("random 9.html", 0x79cb1f6bb598366c),
    ("random 10.html", 0x868eb01aadfbc597),
    ("random 11.html", 0xb8d4099dc956d7b3),
    ("random 12.html", 0x6e18d40accd9b0d0),
    ("random 13.html", 0xefa8c8af5649ba82),
    ("random 14.html", 0x5fbb556570cb86a6),
    ("random 15.html", 0xa701f28da38d143f),
    ("random 16.html", 0xdb18258dd3d4e0f8),
    ("random 17.html", 0x799208dd4b52d8f5),
    ("random 18.html", 0x8d36447feda6df2a),
    ("random 19.html", 0x9a90ab9df3d29b5f),
    ("random 20.html", 0x01aa663fbab799b9),
    ("random 21.html", 0x4f26c8b0537c70c0),
    ("random 22.html", 0x788b090e2844d763),
    ("random 23.html", 0x27aca6935ee028db),
    ("random 24.html", 0x5dd13372ad31c8fd),
    ("random 25.html", 0x182a104609bf4147),
    ("random 26.html", 0x667ae7ac178d8991),
    ("random 27.html", 0xacdcb05e1da33da5),
    ("random 28.html", 0xaffebbfa415b7d78),
    ("random 29.html", 0x7ed96a4f3e93e438),
    ("tables.html", 0x5d9d02443088834f),
    ("huge table.html", 0x95785bf20fd8f93d),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0x4db573a5cda5c4d9),
    ("every element.epub", 0x9f34a62987be23a2),
    ("insets.epub", 0x9ec5d46018a7a778),
    ("alignment.epub", 0x3ceb737920b1483f),
    ("paragraph 511.epub", 0x98e0e47ae14fa359),
    ("paragraph 512.epub", 0x12d1a05a411e670c),
    ("paragraph 513.epub", 0x15de064fa6c9d37f),
    ("paragraph 5000.epub", 0xe691837ef38b803e),
    ("styled long paragraph.epub", 0x8c22989592530da7),
    ("words cut by markup.epub", 0x486e1fc54344148b),
    ("text without spaces.epub", 0xcf11dbca4364e5f5),
    ("styles without spaces.epub", 0xbf562de67242c774),
    ("long words.epub", 0xc0b70720cd73ed95),
    ("long pre.epub", 0xffc3f08fc3b266e5),
    ("long list.epub", 0x489583f8aad7e2bd),
    ("empty blocks.epub", 0x4d2499ca9e584f10),
    ("nested paragraphs.epub", 0xec8bc0defa3a2043),
    ("headings.epub", 0x5efb7f2efd677b1b),
    ("many headings.epub", 0xb2c13f8c83b5be0d),
    ("references.epub", 0xcae02fd6d8e7e38a),
    ("cdata.epub", 0xa6a9908229cb66fd),
    ("hidden.epub", 0xc9358a113c98f295),
    ("pictures.epub", 0x54012ae64d69b2cd),
    ("pictures in a long paragraph.epub", 0x0dcf8825e44f337f),
    ("deep nesting.epub", 0x580f2764ee04f91d),
    ("unclosed.epub", 0xe4fd3a87628af59f),
    ("rtl.epub", 0x9b7ef6fc8a838c43),
    ("rtl after 512.epub", 0x842b4b4bd795fe77),
    ("nfd.epub", 0x30f76d496f9260b3),
    ("crlf.epub", 0x072b534961c8f364),
    ("bom.epub", 0x01c574c21ef4324f),
    ("truncated.epub", 0x0089d86e394caac7),
    ("broken markup.epub", 0x7d27ab50a294fc27),
    ("bad attribute.epub", 0x76950cb78d1e970f),
    ("html5.epub", 0x26efce6119232b3b),
    ("footnotes.epub", 0xb1dc5f3623daf17b),
    ("random 0.epub", 0x292fdaec8b394a53),
    ("random 1.epub", 0xb63b05e98f5c92d0),
    ("random 2.epub", 0xcd5ef4afddcc79fc),
    ("random 3.epub", 0xca98e0b0e0b75926),
    ("random 4.epub", 0x9eb0ed941cb4904c),
    ("random 5.epub", 0x3394670c7dcc5108),
    ("random 6.epub", 0x19a3becbc6b3ff9b),
    ("random 7.epub", 0xb2bde3c3c34dca54),
    ("random 8.epub", 0xc38f5e7df006a22d),
    ("random 9.epub", 0x5f03657e8758dfbb),
    ("random 10.epub", 0xbdef69c9f111ac21),
    ("random 11.epub", 0x4cc114bcf2e93741),
    ("random 12.epub", 0x6526b333eece597d),
    ("random 13.epub", 0x150e4305aa7244d1),
    ("random 14.epub", 0x21552d8870ab3c9b),
    ("random 15.epub", 0x7af2a201b52acc61),
    ("random 16.epub", 0x76de5e8e05d673b8),
    ("random 17.epub", 0x1dc7fc19cf0a4a79),
    ("random 18.epub", 0xa4825a1ca62b406a),
    ("random 19.epub", 0xff5424b67bbe1667),
    ("random 20.epub", 0x5436a50272057562),
    ("random 21.epub", 0x6aafbfaf28f08298),
    ("random 22.epub", 0xf03187c12cc9dc0d),
    ("random 23.epub", 0x529d7d1ac493e892),
    ("random 24.epub", 0x883179498e95f93d),
    ("random 25.epub", 0x9fe7ac12d7eb7b6a),
    ("random 26.epub", 0x076af3d3c05f7893),
    ("random 27.epub", 0xd50195b529303452),
    ("random 28.epub", 0x2b687bee6f5e4426),
    ("random 29.epub", 0x3f6573d4f1097022),
    ("tables.epub", 0x91d73a3b7c1d468f),
    ("huge table.epub", 0xd601da80c12ba4fb),
    ("many.epub", 0xad580569c793baa7),
    ("many without toc.epub", 0x70553782978badbf),
    ("too much css.epub", 0xa5e5dcd36b36d87e),
    ("random book 0.epub", 0x4e225e413c539794),
    ("random book 1.epub", 0x1a46f24df65659b2),
    ("random book 2.epub", 0x4e0f9ddff3511cca),
    ("random book 3.epub", 0x48b314580979a2b0),
    ("random book 4.epub", 0x4ad89eb31a3faf8f),
    ("random book 5.epub", 0xbbf42dc03086b575),
    ("css.epub", 0xc87d6c1eaa048dcb),
    ("notes.epub", 0x34aea2a92476f2ed),
    ("links.epub", 0xe14c4209453ef124),
    ("table notes.epub", 0xe8a6fa23cd9d5745),
    ("generated.html.zip:every-element.html", 0x15b3934fc98fda31),
    ("generated.html.zip:pictures.html", 0x27b000aa21b01de5),
    ("generated.html.zip:paragraph-5000.html", 0xe6dd0d16f19ab0d4),
    ("generated.html.zip:truncated.html", 0x2d85605d3f9d9873),
];

/// The digests of layout version 4 and parser version 2 (`Typesetting::VERSION_4`,
/// `CssRules::VERSION_2`): those of the reader before the typographic scale
/// (`tests/typesetting.rs` shows what changed from version 3).
const VERSION_4_DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xcacec459ea870659),
    ("reference.epub", 0xdc42d2c27fcadba6),
    ("reference.html", 0x90f961775369737a),
    ("hostile/bomb.epub", 0xd2f62ede6bfca5cb),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0x8a4dd299543b667d),
    ("hostile/huge-css.epub", 0xd57ea82b89f37921),
    ("hostile/long-words.html.zip:long-words.html", 0x95e7acd54647f15f),
    ("hostile/many-rules.epub", 0x820a9e9e4a98a751),
    ("hostile/nested-toc.epub", 0xbcf393792475be65),
    ("hostile/nested.epub", 0x7fca066e7ea5075d),
    ("hostile/nested.html.zip:nested.html", 0x9654e6079f1b9421),
    ("hostile/no-package.epub", 0xe0aa18034179ba8d),
    ("hostile/spine-loop.epub", 0x15a10b707702b71f),
    ("hostile/spine-self.epub", 0x72e9a4d51c5788bd),
    ("hostile/truncated-directory.epub", 0xe0aa18034179ba8d),
    ("hostile/truncated.epub", 0xe0aa18034179ba8d),
    ("hostile/utf16.html", 0x3630c3be78d8112d),
    ("empty.html", 0x7e411090c4a30fc5),
    ("text outside paragraphs.html", 0xfcd887f7ba3f163a),
    ("every element.html", 0x740789dae9c10530),
    ("insets.html", 0x96dd054cf02687fa),
    ("alignment.html", 0x962ce92c18ee3315),
    ("paragraph 511.html", 0x806a22cfa876f9ae),
    ("paragraph 512.html", 0xcce03776664c594c),
    ("paragraph 513.html", 0x508cc9ccccc49228),
    ("paragraph 5000.html", 0x23e0a044c4398f4a),
    ("styled long paragraph.html", 0x02108a51941f3095),
    ("words cut by markup.html", 0xf475fdc377ea28b3),
    ("text without spaces.html", 0xa147e5b9d2de08a9),
    ("styles without spaces.html", 0xbd2e264076806f3e),
    ("long words.html", 0x54dd5cfa122ec407),
    ("long pre.html", 0x30cf467188b8524c),
    ("long list.html", 0x710c08ff015b9347),
    ("empty blocks.html", 0xd8300503d9d9e3b7),
    ("nested paragraphs.html", 0x0713f8f5dd0c9ab7),
    ("headings.html", 0x708d0ebc6255b7c6),
    ("many headings.html", 0x8cac0a0a616e5328),
    ("references.html", 0x68c0be3bcb1ec23c),
    ("cdata.html", 0x57fe53f6b934002f),
    ("hidden.html", 0xaacefe251b4f0411),
    ("pictures.html", 0x0b8ec1a612b23ae5),
    ("pictures in a long paragraph.html", 0x61c744d967fcb257),
    ("deep nesting.html", 0x88c81aafd8c8eef9),
    ("unclosed.html", 0x110e5b8992d0cac7),
    ("rtl.html", 0x539f9e0def6df9a8),
    ("rtl after 512.html", 0x1c258e13a095aa75),
    ("nfd.html", 0xda2af79f7d9d21ce),
    ("crlf.html", 0x0cc4d28a6938a597),
    ("bom.html", 0xdf72635e1c40c047),
    ("truncated.html", 0x2d85605d3f9d9873),
    ("broken markup.html", 0x69f998741f59f0ea),
    ("bad attribute.html", 0xee8f519c674c3264),
    ("html5.html", 0x527cef2f175680ab),
    ("footnotes.html", 0x882e40385b9b060a),
    ("random 0.html", 0x47416432966222bb),
    ("random 1.html", 0x940b4cc001de4dff),
    ("random 2.html", 0x4a322dde604e6fc2),
    ("random 3.html", 0x402ad743e2dee940),
    ("random 4.html", 0x9ea5242f0d7488ae),
    ("random 5.html", 0xa3f1984f0aa04f27),
    ("random 6.html", 0xb860ba5302c8684a),
    ("random 7.html", 0x7283251fc3df064e),
    ("random 8.html", 0xbc5a8d85a86a392c),
    ("random 9.html", 0x387af5790742db88),
    ("random 10.html", 0x1b70b38a77f7d651),
    ("random 11.html", 0x54d6270f24d63514),
    ("random 12.html", 0xf0dd69960e40a5f0),
    ("random 13.html", 0x54f8e06f72378396),
    ("random 14.html", 0x0d93699dd6a2c282),
    ("random 15.html", 0x6d6db8604ff75373),
    ("random 16.html", 0x6c1f7b5d31a2f104),
    ("random 17.html", 0xfe68c02a9040cd65),
    ("random 18.html", 0xf76359c897e0387a),
    ("random 19.html", 0x77d1505c8aec12d7),
    ("random 20.html", 0x942888f2b8bc1987),
    ("random 21.html", 0x3b381b4791427811),
    ("random 22.html", 0x788b090e2844d763),
    ("random 23.html", 0x424eb982c407cc41),
    ("random 24.html", 0xfa05e3f8bb1f3c83),
    ("random 25.html", 0x47012af6b57229da),
    ("random 26.html", 0xe3fa0e21339446cb),
    ("random 27.html", 0x849365fa537260df),
    ("random 28.html", 0xdb1b567050cfee94),
    ("random 29.html", 0x7ed96a4f3e93e438),
    ("tables.html", 0xcd1256106ddf9be1),
    ("huge table.html", 0x95785bf20fd8f93d),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0x4db573a5cda5c4d9),
    ("every element.epub", 0x83ce3389c2e5a8cc),
    ("insets.epub", 0x9ec5d46018a7a778),
    ("alignment.epub", 0xf54009329b0d5095),
    ("paragraph 511.epub", 0x98e0e47ae14fa359),
    ("paragraph 512.epub", 0x12d1a05a411e670c),
    ("paragraph 513.epub", 0x15de064fa6c9d37f),
    ("paragraph 5000.epub", 0xf0782734e916829a),
    ("styled long paragraph.epub", 0x31c82dfaece6cf21),
    ("words cut by markup.epub", 0x486e1fc54344148b),
    ("text without spaces.epub", 0xcf11dbca4364e5f5),
    ("styles without spaces.epub", 0x0e214691acd90cdb),
    ("long words.epub", 0xc0b70720cd73ed95),
    ("long pre.epub", 0xffc3f08fc3b266e5),
    ("long list.epub", 0x489583f8aad7e2bd),
    ("empty blocks.epub", 0x4d2499ca9e584f10),
    ("nested paragraphs.epub", 0xec8bc0defa3a2043),
    ("headings.epub", 0x81292bdef84458d0),
    ("many headings.epub", 0xe15995a0c6d9b112),
    ("references.epub", 0xcae02fd6d8e7e38a),
    ("cdata.epub", 0xa6a9908229cb66fd),
    ("hidden.epub", 0xc9358a113c98f295),
    ("pictures.epub", 0xe6b5851ec05ce0ed),
    ("pictures in a long paragraph.epub", 0x0dcf8825e44f337f),
    ("deep nesting.epub", 0x580f2764ee04f91d),
    ("unclosed.epub", 0xe4fd3a87628af59f),
    ("rtl.epub", 0x6c5d5d2df83e8017),
    ("rtl after 512.epub", 0x842b4b4bd795fe77),
    ("nfd.epub", 0x48d4c851203304c9),
    ("crlf.epub", 0x072b534961c8f364),
    ("bom.epub", 0x01c574c21ef4324f),
    ("truncated.epub", 0x0089d86e394caac7),
    ("broken markup.epub", 0x7d27ab50a294fc27),
    ("bad attribute.epub", 0x76950cb78d1e970f),
    ("html5.epub", 0x26efce6119232b3b),
    ("footnotes.epub", 0x50dfdae4c83d312b),
    ("random 0.epub", 0x08083ec392d50113),
    ("random 1.epub", 0x2b438474bf9cbdd6),
    ("random 2.epub", 0x55398e7f140e9d15),
    ("random 3.epub", 0xaf79ece63746a82a),
    ("random 4.epub", 0x4a6e08f7eced98b6),
    ("random 5.epub", 0x68647a88e0769dba),
    ("random 6.epub", 0xcbe8c3dba3438d13),
    ("random 7.epub", 0xecb583158245370c),
    ("random 8.epub", 0xa3f9675c18ff2703),
    ("random 9.epub", 0x2a80bfdc4213f137),
    ("random 10.epub", 0x93f90f869be69a2b),
    ("random 11.epub", 0x10986b7447b501ab),
    ("random 12.epub", 0x0feabe20def49d5f),
    ("random 13.epub", 0x1cf604ce771f8ce7),
    ("random 14.epub", 0x6be8e0194199cd49),
    ("random 15.epub", 0x899fa004e7fa1475),
    ("random 16.epub", 0x84579d36072a0532),
    ("random 17.epub", 0x0c5cd797da88c7ef),
    ("random 18.epub", 0xade8e7a86f518c98),
    ("random 19.epub", 0x806d55e61a33d355),
    ("random 20.epub", 0x65fcf35458adf7d6),
    ("random 21.epub", 0x1bdfa1561d521d9d),
    ("random 22.epub", 0xf03187c12cc9dc0d),
    ("random 23.epub", 0x5c6d7b818c76e9ea),
    ("random 24.epub", 0x8f3213dd203e5de3),
    ("random 25.epub", 0x9c2f27c40dfb03ef),
    ("random 26.epub", 0xf54f82fe2ab58b43),
    ("random 27.epub", 0x71096d21acf0c6ad),
    ("random 28.epub", 0xef70351882b151f8),
    ("random 29.epub", 0x3f6573d4f1097022),
    ("tables.epub", 0xd54076c7c95185e1),
    ("huge table.epub", 0xd601da80c12ba4fb),
    ("many.epub", 0x76f20d27786b3124),
    ("many without toc.epub", 0x56b7c5beee0d4099),
    ("too much css.epub", 0xb59daa8882f2544a),
    ("random book 0.epub", 0x1709fc9a6b0162bd),
    ("random book 1.epub", 0x717007bd267d1620),
    ("random book 2.epub", 0xe60feafd13ad509e),
    ("random book 3.epub", 0x3f00d039e59a4cde),
    ("random book 4.epub", 0x04816467851c6319),
    ("random book 5.epub", 0xc0870e6047e2720a),
    ("css.epub", 0xe03a00253c0b9c39),
    ("notes.epub", 0x12017f24b408ad67),
    ("links.epub", 0xfefbbffce5b5b576),
    ("table notes.epub", 0x4ea9abbb893ba231),
    ("generated.html.zip:every-element.html", 0x740789dae9c10530),
    ("generated.html.zip:pictures.html", 0x0b8ec1a612b23ae5),
    ("generated.html.zip:paragraph-5000.html", 0x23e0a044c4398f4a),
    ("generated.html.zip:truncated.html", 0x2d85605d3f9d9873),
];
/// The digests of layout version 3 (`Typesetting::VERSION_3`), unchanged since then: the
/// kerned reader faces leave the pages of version 3 alone.
const VERSION_3_DIGESTS: &[(&str, u64)] = &[
    ("images.epub", 0xf7dff924e015a2d1),
    ("reference.epub", 0xda9ef4d527db8d88),
    ("reference.html", 0x01779fd9cf4f26d0),
    ("hostile/bomb.epub", 0xf924ddbdc57bd751),
    ("hostile/empty.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.epub", 0xe0aa18034179ba8d),
    ("hostile/garbage.html", 0xf768577109622f8f),
    ("hostile/huge-css.epub", 0x91a17e5c36984077),
    ("hostile/long-words.html.zip:long-words.html", 0x974b8ed157a3de77),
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
    ("text outside paragraphs.html", 0xdf1ca0c93a2c089e),
    ("every element.html", 0xb5e559172366b924),
    ("insets.html", 0x8d003715063abd74),
    ("alignment.html", 0x161a4ea97740188d),
    ("paragraph 511.html", 0x8f4ef34f6bdcdadc),
    ("paragraph 512.html", 0xee0207d54662c1b2),
    ("paragraph 513.html", 0x13524904af1e3670),
    ("paragraph 5000.html", 0x3190095f7bad8b80),
    ("styled long paragraph.html", 0x4c4cfdd7cf02631d),
    ("words cut by markup.html", 0xacb0f9ab776b2801),
    ("text without spaces.html", 0xec95aa3d87e394e1),
    ("styles without spaces.html", 0x840ca4e95d381290),
    ("long words.html", 0x39cfec980b0c6685),
    ("long pre.html", 0xba764909260358e8),
    ("long list.html", 0xd40e7e176dffa554),
    ("empty blocks.html", 0xd8300503d9d9e3b7),
    ("nested paragraphs.html", 0xf8bf1ba407cf421f),
    ("headings.html", 0x59aa0b7a62c3aaf0),
    ("many headings.html", 0x2da9ba0d4fe16170),
    ("references.html", 0x15f0633ca26daa8c),
    ("cdata.html", 0xca47de51585b5d43),
    ("hidden.html", 0xaacefe251b4f0411),
    ("pictures.html", 0x72b5bdc347644bc9),
    ("pictures in a long paragraph.html", 0xaaf488014bc5960d),
    ("deep nesting.html", 0xd2cce5bb379b052d),
    ("unclosed.html", 0x655e986cb15041e7),
    ("rtl.html", 0xc0dede50b079b026),
    ("rtl after 512.html", 0xd243d8af39e5feff),
    ("nfd.html", 0x717ffe042558353a),
    ("crlf.html", 0x494b54f9fae64b6d),
    ("bom.html", 0x9136228f0c003639),
    ("truncated.html", 0x980df6ab3ecce98d),
    ("broken markup.html", 0xf094b4107963b5c0),
    ("bad attribute.html", 0xdb6ca40ff125ebb8),
    ("html5.html", 0x8999d622ebe78e5d),
    ("footnotes.html", 0xef2fb72ff97dc520),
    ("random 0.html", 0x3ab0f5fa8f41515b),
    ("random 1.html", 0x5109f705d587d2a3),
    ("random 2.html", 0x9f129ae2f0015d12),
    ("random 3.html", 0x48fc715d6c3d869a),
    ("random 4.html", 0x92753dad0e9bbedc),
    ("random 5.html", 0xb461ad2c964d5bf7),
    ("random 6.html", 0x91d230f51a2789c8),
    ("random 7.html", 0x9e888ca43713a504),
    ("random 8.html", 0xbf85da4a4926643c),
    ("random 9.html", 0x0f70bd5aa10dbdac),
    ("random 10.html", 0xfa566fefccdbe5eb),
    ("random 11.html", 0xe6e07bb47314495e),
    ("random 12.html", 0x95d2c564d1f4a16e),
    ("random 13.html", 0x6b49644b17e8503c),
    ("random 14.html", 0xe38bc27b579f0440),
    ("random 15.html", 0x7033882421f2cbc5),
    ("random 16.html", 0x9eef6ff2edcab77c),
    ("random 17.html", 0xbfe4300456eddd25),
    ("random 18.html", 0x9e3a6e16e1c625fc),
    ("random 19.html", 0xb63ff2d82b4722eb),
    ("random 20.html", 0xf54fe150f91840e5),
    ("random 21.html", 0x360f94cad7483de1),
    ("random 22.html", 0x6bb7bd753cf5595b),
    ("random 23.html", 0x86fc6377a8e860c7),
    ("random 24.html", 0x53856f9405bab1ff),
    ("random 25.html", 0xb0811acaeb10f219),
    ("random 26.html", 0x7a8da93c37251d4f),
    ("random 27.html", 0x9269cf0f40f4ead3),
    ("random 28.html", 0x97381b4c1abafe3f),
    ("random 29.html", 0xb88dee8f03de0138),
    ("tables.html", 0xd7f7f36d89af0d0f),
    ("huge table.html", 0x4745de45b7a65907),
    ("empty.epub", 0x750bc0ebbfc0ec71),
    ("text outside paragraphs.epub", 0xdf9c3267b6a7dff1),
    ("every element.epub", 0x26563c7d0c9e13c2),
    ("insets.epub", 0x8c3e615381158386),
    ("alignment.epub", 0x68d42498442e4c8f),
    ("paragraph 511.epub", 0x54de708663cf2b31),
    ("paragraph 512.epub", 0xa829f25d8914ecc8),
    ("paragraph 513.epub", 0xf17d536df168b155),
    ("paragraph 5000.epub", 0x8c8bf4dea24a8848),
    ("styled long paragraph.epub", 0x0fde71c6b659afe7),
    ("words cut by markup.epub", 0x9a722f618783b9a1),
    ("text without spaces.epub", 0x1d4a16f41e2104e7),
    ("styles without spaces.epub", 0x5dbd558025fa6889),
    ("long words.epub", 0xea325e19e9665203),
    ("long pre.epub", 0xe54a4541db2c0681),
    ("long list.epub", 0xbd66d638c1e9cd96),
    ("empty blocks.epub", 0x4d2499ca9e584f10),
    ("nested paragraphs.epub", 0x1b8eb171db165027),
    ("headings.epub", 0xfd4b8c4f4327654a),
    ("many headings.epub", 0xb2cc17d0b8a145e6),
    ("references.epub", 0x569a8247a15aa71a),
    ("cdata.epub", 0x4ad96e21f6923a9b),
    ("hidden.epub", 0xc9358a113c98f295),
    ("pictures.epub", 0xc442026dbc80db57),
    ("pictures in a long paragraph.epub", 0x40c74237fbac0af1),
    ("deep nesting.epub", 0xd91376d899ade0b5),
    ("unclosed.epub", 0x9f22051560abfd17),
    ("rtl.epub", 0xb94a7e0d777783ed),
    ("rtl after 512.epub", 0x2d9d455ce4ec5adf),
    ("nfd.epub", 0x3bd0acc232a41235),
    ("crlf.epub", 0x357af2adbfe0a522),
    ("bom.epub", 0x2f4ee371dd32bc5b),
    ("truncated.epub", 0xf386b62c007cbd6d),
    ("broken markup.epub", 0xfd33d75765495189),
    ("bad attribute.epub", 0x2db1ab8529025ac3),
    ("html5.epub", 0xffb643a9ec8c2547),
    ("footnotes.epub", 0x3b960852737e5ddf),
    ("random 0.epub", 0x2ceb0689a99747df),
    ("random 1.epub", 0x9f51ad55ebb5fc64),
    ("random 2.epub", 0x966804559494fddb),
    ("random 3.epub", 0x210edd0154f1d856),
    ("random 4.epub", 0x132af2aaf5ba7840),
    ("random 5.epub", 0xe3f427c045568519),
    ("random 6.epub", 0x3a63ac2440ce6395),
    ("random 7.epub", 0x80a112e3ed2fe038),
    ("random 8.epub", 0x393a0a279db7ea1d),
    ("random 9.epub", 0x137118bf5c3e4b75),
    ("random 10.epub", 0x57e75eee665ef307),
    ("random 11.epub", 0x16135283b37b705b),
    ("random 12.epub", 0x7ea59b86ac70fe3b),
    ("random 13.epub", 0xb5d80275d61a29df),
    ("random 14.epub", 0x866934303253c1cf),
    ("random 15.epub", 0x130f4e9bcbb1e569),
    ("random 16.epub", 0x07969c9e213f4fae),
    ("random 17.epub", 0x2f9955dff28792d9),
    ("random 18.epub", 0xb82621fdf378ec98),
    ("random 19.epub", 0xf851dccc8e350823),
    ("random 20.epub", 0xf91043c08de70b26),
    ("random 21.epub", 0x7710a7acfc246f15),
    ("random 22.epub", 0x77d8c7d9cda3720f),
    ("random 23.epub", 0xadc1a8c9f77fd7f4),
    ("random 24.epub", 0xf6589d2362485277),
    ("random 25.epub", 0x189355a4587431eb),
    ("random 26.epub", 0x8e0bc78e38ccae97),
    ("random 27.epub", 0x91fcd1cb9762f509),
    ("random 28.epub", 0x2cbcf4570022f58e),
    ("random 29.epub", 0x49f80799da10c692),
    ("tables.epub", 0xcfa5965662230ccf),
    ("huge table.epub", 0xfbc9ad9d5856638d),
    ("many.epub", 0x68e4fb8ed674ad33),
    ("many without toc.epub", 0xc9ab0fe84bc66a04),
    ("too much css.epub", 0xca0868c0ef854b6c),
    ("random book 0.epub", 0x3f949660eec84a09),
    ("random book 1.epub", 0xaefdfa5fe95e4db0),
    ("random book 2.epub", 0x9c0b4eea38517b20),
    ("random book 3.epub", 0xacbfda31e625031a),
    ("random book 4.epub", 0xd1bc38285e68684f),
    ("random book 5.epub", 0xf7f9cded99b0cb92),
    ("css.epub", 0xa415125e7298c93f),
    ("notes.epub", 0x1546613ab6b6366d),
    ("links.epub", 0x3a3e5f88445fe22d),
    ("table notes.epub", 0xd2934ee59568122f),
    ("generated.html.zip:every-element.html", 0xb5e559172366b924),
    ("generated.html.zip:pictures.html", 0x72b5bdc347644bc9),
    ("generated.html.zip:paragraph-5000.html", 0x3190095f7bad8b80),
    ("generated.html.zip:truncated.html", 0x980df6ab3ecce98d),
];
