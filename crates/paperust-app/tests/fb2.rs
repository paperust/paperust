//! FB2: the pages of `reference.fb2`, `scripts.fb2` and `images.fb2` against their snapshots
//! (`testdata/golden/pages/*.fb2.txt`), the chapters, the pictures, and the pages of every FB2
//! book of the test books (also inside archives) and of a set of generated books, in several
//! layouts (with and without pictures) and batch sizes, against their digests. A digest covers
//! every batch: its pages byte for byte in their debug form (every word, position, style, source
//! index and picture), its result, `has_more_content`, `progress` and the chapters. The digests
//! are those of `Fb2Source` and the paginator when they replaced `Fb2Parser`, the FB2 page filler
//! before them; the two were compared batch by batch, and agreed wherever the old parser's pages
//! did not depend on the batch size.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use corpus::Book;

use paperust_app::book::RenderConfig;
use paperust_doc::SourcePos;
use paperust_fonts::Style;
use paperust_formats::{BookSource, CssRules};
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, PageElement, Typesetting};
use paperust_text::Codepoints;

fn testdata(path: &str) -> PathBuf {
    common::testdata().join(path)
}

/// The configuration of the snapshots: the X4 portrait viewport with a status bar.
fn config() -> RenderConfig {
    RenderConfig {
        font_id: common::READER_SMALL,
        line_compression: 1.0,
        indent_level: 0,
        spacing_level: 1,
        paragraph_alignment: BlockStyle::Justified,
        hyphenation: true,
        show_images: false,
        viewport_width: 464,
        viewport_height: 765,
        typesetting: Typesetting::default(),
        css: CssRules::default(),
    }
}

/// The layouts compared: the snapshot's, and every setting that changes the page filling, three
/// of them with pictures.
fn configs() -> Vec<RenderConfig> {
    let base = config();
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

/// The parser of the reader for the book `entry` of the archive at `path`, or the file at `path`,
/// with its pictures converted into the `images` folder of `work` if it is given.
fn parser(path: &Path, entry: Option<&str>, work: Option<&Path>) -> Box<dyn ContentParser> {
    let source = match entry {
        Some(entry) => BookSource::zip_entry(path, entry),
        None => BookSource::file(path),
    };
    let config = RenderConfig { show_images: work.is_some(), ..config() };
    paperust_app::book::open(&source, config, work.unwrap_or(Path::new("/nonexistent"))).unwrap()
}

fn paginate(path: &Path, first_batch: u32) -> (Vec<Page>, Box<dyn ContentParser>) {
    paginate_with(parser(path, None, None), first_batch)
}

fn paginate_with<P: ContentParser + ?Sized>(mut parser: Box<P>, first_batch: u32) -> (Vec<Page>, Box<P>) {
    let measure = FontMeasure::new(common::reader_family());
    let mut pages = Vec::new();
    let mut batch = first_batch;
    while parser.has_more_content() {
        let before = pages.len();
        assert!(parser.parse_pages(&measure, &mut |page| pages.push(page), batch, &mut || false), "parse failed");
        assert!(pages.len() > before || !parser.has_more_content(), "no progress after {} pages", pages.len());
        if batch != 0 {
            batch = if pages.len() >= 30 { 50 } else { 5 };
        }
    }
    (pages, parser)
}

/// One line per text line, every word followed by a space, pages separated by a marker.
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
fn fb2_pages_match_the_snapshot() {
    let (pages, parser) = paginate(&testdata("books/reference.fb2"), 5);
    common::assert_snapshot("reference.fb2.txt", &dump(&pages));
    // Every section starts on its own page; the chapter starts of the snapshot.
    let sections: Vec<(u32, &str)> = parser.sections().iter().map(|s| (s.page, s.title.as_str())).collect();
    assert_eq!(sections, [(0, "Lorem Ipsum"), (10, "Лорем ипсум долор"), (19, "Dolor Sit Amet")]);
}

/// Thai text has no spaces between words, Arabic and Hebrew text runs right to left; Chinese,
/// Japanese, Korean, Devanagari, pseudo-localised Latin and emoji have no glyphs or only some in
/// the built-in fonts. Arabic and Thai words are measured shaped, as the renderer draws them.
#[test]
fn many_scripts_pages_match_the_snapshot() {
    let (pages, parser) = paginate(&testdata("books/scripts.fb2"), 5);
    common::assert_snapshot("scripts.fb2.txt", &dump(&pages));
    let sections: Vec<&str> = parser.sections().iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        sections,
        [
            "ซิทลอเร็ม",
            "سيت أليكوا",
            "埃利特拉博雷",
            "しっと根施句帝",
            "에이우스모드 아멧",
            "אמט סיט",
            "ईयुस्मॉड टेम्पोर",
            "[Ðîçţå Éŕŕöŕ]",
            "Architecto Adipisci📚"
        ]
    );
}

#[test]
fn zipped_fb2_gives_the_same_pages() {
    let (plain, _) = paginate(&testdata("books/reference.fb2"), 5);
    let zipped = parser(&testdata("books/reference.fb2.zip"), Some("reference.fb2"), None);
    let (from_zip, zipped) = paginate_with(zipped, 5);
    assert!(from_zip == plain, "the archive must not change the pages");
    assert_eq!(zipped.progress().0, zipped.progress().1, "the whole book was read");
    // A missing entry is refused.
    let measure = FontMeasure::new(common::reader_family());
    let mut wrong = parser(&testdata("books/reference.fb2.zip"), Some("other.fb2"), None);
    assert!(!wrong.parse_pages(&measure, &mut |_| {}, 0, &mut || false));
}

#[test]
fn batch_size_does_not_change_pages() {
    let path = testdata("books/reference.fb2");
    let (unlimited, _) = paginate(&path, 0);
    for batch in [1, 2, 5] {
        let (batched, _) = paginate(&path, batch);
        assert!(batched == unlimited, "batch size {batch} gives different pages");
    }
}

#[test]
fn windows_1251_books_give_the_same_pages() {
    let utf8 = std::fs::read_to_string(testdata("books/reference.fb2")).unwrap();
    // Characters outside Windows-1251 would be lost, so the comparison is on the Cyrillic chapter
    // and ASCII punctuation only.
    let text: String = utf8
        .replace("encoding=\"utf-8\"", "encoding=\"windows-1251\"")
        .chars()
        .filter(|ch| ch.is_ascii() || ('\u{0400}'..='\u{04FF}').contains(ch))
        .collect();
    let encoded: Vec<u8> = text
        .chars()
        .map(|ch| match ch {
            'А'..='я' => (ch as u32 - 0x0410 + 0xC0) as u8,
            'ё' => 0xB8,
            'Ё' => 0xA8,
            _ => ch as u8,
        })
        .collect();
    let dir = std::env::temp_dir().join(format!("paperust-fb2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("utf8.fb2"), text.replace("windows-1251", "utf-8")).unwrap();
    std::fs::write(dir.join("cp1251.fb2"), encoded).unwrap();

    let (from_utf8, _) = paginate(&dir.join("utf8.fb2"), 5);
    let (from_cp1251, _) = paginate(&dir.join("cp1251.fb2"), 5);
    assert!(from_utf8.len() > 20);
    // The positions differ by the length of the name of the encoding in the header.
    let unplaced = |pages: Vec<Page>| -> Vec<Page> {
        pages.into_iter().map(|page| Page { start: SourcePos::START, ..page }).collect()
    };
    assert!(unplaced(from_utf8) == unplaced(from_cp1251), "the encoding must not change the pages");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn write_book(name: &str, body: &str, tail: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-fb2-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("book.fb2");
    let book = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><FictionBook><description><title-info><lang>ru</lang>\
         </title-info></description><body>{body}</body>{tail}</FictionBook>"
    );
    std::fs::write(&path, book).unwrap();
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
fn embedded_images_are_skipped_without_buffering() {
    // A 3 MB "image" between two paragraphs: far above the event size limit.
    let image = "QUJD".repeat(750_000);
    let tail = format!("<binary id=\"cover.jpg\" content-type=\"image/jpeg\">{image}</binary>");
    let path = write_book("binary", "<section><p>перед картинкой</p></section>", &tail);
    let (pages, _) = paginate(&path, 5);
    assert_eq!(words(&pages), ["перед", "картинкой"]);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_huge_paragraph_is_laid_out_in_pieces() {
    let paragraph = "слово ".repeat(5000);
    let path = write_book("long", &format!("<section><p>{paragraph}</p><p>конец</p></section>"), "");
    let (pages, _) = paginate(&path, 5);
    let all = words(&pages);
    assert_eq!(all.len(), 5001);
    assert_eq!(all.last().map(String::as_str), Some("конец"));
    // The same pages come out whatever the batch size, although the paragraph is cut in pieces.
    let (unlimited, _) = paginate(&path, 0);
    assert!(pages == unlimited);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn words_split_by_markup_are_bounded_too() {
    // No whitespace at all: every word ends at a tag.
    let paragraph = "<emphasis>сл</emphasis>".repeat(4000);
    let path = write_book("markup", &format!("<section><p>{paragraph}</p></section>"), "");
    let (pages, _) = paginate(&path, 5);
    assert_eq!(words(&pages).len(), 4000);
    let (unlimited, _) = paginate(&path, 0);
    assert!(pages == unlimited);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn section_titles_come_from_the_first_title_only() {
    let body = "<title><p>Название книги</p></title>\
        <section><title><p>Часть <emphasis>первая</emphasis></p><p>Начало</p></title>\
        <section><title><p>Глава 1</p></title><p>текст</p><title><p>не название</p></title></section>\
        <section><p>без названия</p></section></section>";
    let path = write_book("titles", body, "");
    let (_, parser) = paginate(&path, 1);
    let titles: Vec<&str> = parser.sections().iter().map(|section| section.title.as_str()).collect();
    // The book title belongs to no section; a title of several paragraphs is joined.
    assert_eq!(titles, ["Часть первая Начало", "Глава 1", ""]);
    let pages: Vec<u32> = parser.sections().iter().map(|section| section.page).collect();
    assert!(pages.windows(2).all(|pair| pair[0] < pair[1]), "{pages:?}");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn oversized_markup_is_rejected() {
    // 300 KB of text without a single tag is over the event limit.
    let path = write_book("oversized", &format!("<section><p>{}</p></section>", "x".repeat(300_000)), "");
    let measure = FontMeasure::new(common::reader_family());
    let mut parser = parser(&path, None, None);
    assert!(!parser.parse_pages(&measure, &mut |_| {}, 0, &mut || false));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn unclosed_elements_do_not_end_a_long_book() {
    // `<empty-line>` without its slash never closes. More of them than the XML reader may keep
    // open must not make the book fail (`paginate` asserts that every batch parses); the text
    // after them is deeper than 100 levels and skipped, as in C++.
    let body = format!("<section><p>first</p>{}<p>deep</p></section>", "<empty-line>".repeat(12_000));
    let path = write_book("unclosed", &body, "");
    let (pages, _) = paginate(&path, 5);
    assert_eq!(words(&pages), ["first"]);
}

/// Like [`dump`], with the pictures.
fn dump_with_pictures(pages: &[Page]) -> String {
    let mut out = String::new();
    for page in pages {
        out.push_str("--- page ---\n");
        for element in &page.elements {
            match element {
                PageElement::Image { x, y, width, height, .. } => {
                    writeln!(out, "[image {width}x{height} at {x},{y}]").unwrap();
                }
                PageElement::Line { line, .. } => {
                    for word in &line.words {
                        out.push_str(&String::from_utf8_lossy(&word.text));
                        out.push(' ');
                    }
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// The parser of the reader with pictures, converted into `work/images`.
fn picture_parser(path: &Path, entry: Option<&str>, work: &Path) -> Box<dyn ContentParser> {
    parser(path, entry, Some(work))
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-fb2-pictures-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn pictures_are_skipped_without_a_folder() {
    let (pages, parser) = paginate(&testdata("books/images.fb2"), 5);
    common::assert_snapshot("images.fb2.txt", &dump(&pages));
    assert_eq!(parser.sections().len(), 2);
}

#[test]
fn pictures_are_placed_and_text_before_them_is_unchanged() {
    let dir = fresh_dir("placed");
    let (pages, parser) = paginate_with(picture_parser(&testdata("books/images.fb2"), None, &dir), 5);
    let text = dump_with_pictures(&pages);
    // Up to the first picture the pages are those without pictures.
    let first = text.find("[image").unwrap();
    let before = &text[..text[..first].rfind("--- page ---").unwrap()];
    assert!(before.lines().count() > 10);
    let without = dump(&paginate(&testdata("books/images.fb2"), 5).0);
    assert!(without.starts_with(before), "pages before the first picture differ from those without pictures");

    let pictures: Vec<&str> = text.lines().filter(|line| line.starts_with("[image")).collect();
    assert_eq!(
        pictures,
        [
            "[image 200x150 at 132,",
            "[image 180x120 at 142,",
            "[image 459x765 at 2,0]",
            "[image 300x500 at 82,132]",
            "[image 200x150 at 132,",
            "[image 464x116 at 0,",
        ]
        .iter()
        .zip(&pictures)
        .map(|(prefix, line)| {
            assert!(line.starts_with(prefix), "{line} should start with {prefix}");
            *line
        })
        .collect::<Vec<_>>()
    );
    let placeholders: Vec<&str> = text.lines().filter(|line| line.contains("[Image")).collect();
    assert_eq!(placeholders, ["[Image: Lost & found] ", "[Image] ", "[Image] ", "[Image] "]);
    // The inline picture splits its paragraph; the words after it go on.
    assert!(text.contains("Before the palette \n") && text.contains("after the palette. \n"), "{text}");
    let sections: Vec<&str> = parser.sections().iter().map(|section| section.title.as_str()).collect();
    assert_eq!(sections, ["Кульпа Консекват", "More"]);

    let mut files: Vec<String> = std::fs::read_dir(dir.join("images"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files.iter().filter(|name| name.ends_with(".bmp")).count(), 6, "{files:?}");
    assert_eq!(files.iter().filter(|name| name.ends_with(".failed")).count(), 3, "{files:?}");
    assert_eq!(files.len(), 9, "no temporary files are left: {files:?}");

    // A second layout finds the pictures and gives the same pages, and so does a first layout
    // in any batch size, the stops falling before, on and after every picture.
    for batch in [0, 1, 2, 7] {
        let (again, _) = paginate_with(picture_parser(&testdata("books/images.fb2"), None, &dir), batch);
        assert!(again == pages, "batch size {batch} gives different pages from the cache");
    }
    for batch in 1..=pages.len() as u32 {
        let cold = fresh_dir(&format!("cold-{batch}"));
        let (again, _) = paginate_fixed(picture_parser(&testdata("books/images.fb2"), None, &cold), batch);
        assert!(file_names(again) == file_names(pages.clone()), "batch size {batch} gives different pages");
        std::fs::remove_dir_all(&cold).unwrap();
    }
    // The book in a (deflated) archive is the same book.
    let zipped = fresh_dir("zipped");
    let (from_zip, _) =
        paginate_with(picture_parser(&testdata("books/images.fb2.zip"), Some("images.fb2"), &zipped), 3);
    assert!(file_names(from_zip) == file_names(pages), "the archive gives different pages");
}

/// The pages with only the file names of their pictures, which are in different folders.
fn file_names(mut pages: Vec<Page>) -> Vec<Page> {
    for element in pages.iter_mut().flat_map(|page| page.elements.iter_mut()) {
        if let PageElement::Image { path, .. } = element {
            *path = Path::new(path.as_str()).file_name().unwrap().to_string_lossy().into_owned();
        }
    }
    pages
}

/// Like [`paginate_with`], every batch of the same size.
fn paginate_fixed(mut parser: Box<dyn ContentParser>, batch: u32) -> (Vec<Page>, Box<dyn ContentParser>) {
    let measure = FontMeasure::new(common::reader_family());
    let mut pages = Vec::new();
    while parser.has_more_content() {
        assert!(parser.parse_pages(&measure, &mut |page| pages.push(page), batch, &mut || false), "parse failed");
    }
    (pages, parser)
}

#[test]
fn a_request_to_stop_ends_the_batch_at_a_picture() {
    let dir = fresh_dir("abort");
    let measure = FontMeasure::new(common::reader_family());
    let mut parser = picture_parser(&testdata("books/images.fb2"), None, &dir);
    let mut calls = 0;
    let mut pages = 0;
    let finished = parser.parse_pages(&measure, &mut |_| pages += 1, 0, &mut || {
        calls += 1;
        calls > 3
    });
    assert!(!finished);
    assert!(pages < 3, "stopped at the first picture, after {pages} pages");
    let left: Vec<_> = std::fs::read_dir(dir.join("images"))
        .map(|dir| dir.flatten().map(|entry| entry.file_name()).collect())
        .unwrap_or_default();
    assert!(left.iter().all(|name| !name.to_string_lossy().starts_with(".tmp")), "{left:?}");
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-fb2-digests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 64-bit FNV-1a.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn digest(book: &Book, work: &Path, typesetting: Typesetting, css: CssRules) -> (usize, usize, u64) {
    let (mut pages, mut pictures) = (0, 0);
    let mut all = String::new();
    for config in configs() {
        let config = RenderConfig { typesetting, css, ..config };
        for schedule in SCHEDULES {
            let batches = new_run(book, &config, schedule, work);
            pages += batches.lines().filter(|line| line.starts_with("Page")).count();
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
    let all = corpus::fb2(&testdata(""), &dir);
    assert!(all.len() >= 8 + 80 + 5, "only {} FB2 books found", all.len());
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
    assert!(pages > 50_000, "{pages} pages laid out");
    assert!(pictures > 1_000, "{pictures} pictures placed");
    let expected: String =
        expected.iter().map(|(name, digest)| format!("    ({name:?}, 0x{digest:016x}),\n")).collect();
    assert!(digests == expected, "the digests differ; now:\n{digests}");
}

/// With the typesetting rules of layout version 4 off, the pages are those of version 3, with the
/// reader faces that kern now: the baseline the tests of version 4 (`tests/typesetting.rs`)
/// compare with.
#[test]
fn fb2_pages_of_version_3_keep_their_digests() {
    check_digests(Typesetting::VERSION_3, CssRules::VERSION_5, VERSION_3_DIGESTS);
}

/// Without the heading sizes of layout version 5, the pages are those of version 4: the
/// baseline that `tests/scale.rs` compares with.
#[test]
fn fb2_pages_of_version_4_keep_their_digests() {
    check_digests(Typesetting::VERSION_4, CssRules::VERSION_5, VERSION_4_DIGESTS);
}

/// Without the tables of layout and parser version 6, the pages are those of version 5: the
/// baseline that `tests/tables.rs` compares with.
#[test]
fn fb2_pages_of_version_5_keep_their_digests() {
    check_digests(Typesetting::VERSION_5, CssRules::VERSION_5, VERSION_5_DIGESTS);
}

/// The pages of the reader, with every typesetting rule on.
#[test]
fn fb2_pages_keep_their_digests() {
    check_digests(Typesetting::CURRENT, CssRules::CURRENT, DIGESTS);
}

/// Digests of the batches of every book, in every layout and batch size, with every typesetting
/// rule on, measured with the four sizes of the reader font (layout version 6, parser version 6;
/// `tests/scale.rs` shows what changed from layout version 4, `tests/notes.rs` what the notes of
/// parser version 4 changed, `tests/links.rs` what the links of parser version 5 changed,
/// `tests/tables.rs` what the tables of version 6 changed).
const DIGESTS: &[(&str, u64)] = &[
    ("images.fb2", 0x1840a4e213934f3d),
    ("images.fb2.zip:images.fb2", 0x1840a4e213934f3d),
    ("library.zip:reference.fb2", 0x729190da927e48ca),
    ("library.zip:__MACOSX/._reference.fb2", 0x60ab8ac5f46d8f4d),
    ("reference.fb2", 0x729190da927e48ca),
    ("reference.fb2.zip:reference.fb2", 0x729190da927e48ca),
    ("scripts.fb2", 0x6706351b96cb21af),
    ("hostile/empty.fb2", 0x3c05fada339f62ed),
    ("hostile/garbage.fb2", 0x8ff17e287c875e7d),
    ("hostile/laughs.fb2", 0x52a066e69892c67d),
    ("hostile/long-names.fb2.zip:long-names.fb2", 0x4b881a106f4d00cd),
    ("hostile/nested.fb2.zip:nested.fb2", 0x404c249f85bc7b0d),
    ("hostile/truncated.fb2", 0xf08bb1ea679f5188),
    ("hostile/utf16.fb2", 0x4dbd937a7036f6a5),
    ("empty body", 0xb2637a0e6f59401d),
    ("text outside paragraphs", 0x3a4567b869268541),
    ("every element", 0xfe625ceb37527ec0),
    ("nested sections", 0x58934c5347c51c73),
    ("empty sections", 0xcf95c838b800d291),
    ("titles before sections", 0x6f4e234b5d5c030a),
    ("long titles", 0x995b15224ca9de25),
    ("many sections", 0x6899878ac0767bff),
    ("paragraph 511", 0xd06c34cc0659ffef),
    ("paragraph 512", 0x110cc7745bf09c99),
    ("paragraph 513", 0x5b7ddfbcbc05ee49),
    ("paragraph 5000", 0x6e3cc6c95b694290),
    ("styled long paragraph", 0x4ad326cc3ac27384),
    ("words cut by markup", 0x0fdd20d6974e1a79),
    ("long words", 0x83ee71b7147e3dd7),
    ("long poem", 0x22ccebbbdcdeb1c0),
    ("empty lines", 0xe5705b2e8e5739d0),
    ("empty blocks", 0xbbe055445f88d0a9),
    ("nested paragraphs", 0xc380c07fe93b131c),
    ("references", 0x05387f0178d70334),
    ("cdata", 0x86ea80963821571b),
    ("pictures", 0xb4e03902dce140e0),
    ("pictures in a long paragraph", 0x3c0f8d3409a2187f),
    ("pictures between sections", 0x74c1ea2b77be8cc0),
    ("deep nesting", 0xc00e8a102f5a2431),
    ("unclosed", 0xb71132abf8b6c415),
    ("arabic", 0x9ec061e819a04359),
    ("arabic after 512", 0x6c7a4d245dd53aba),
    ("nfd", 0xc350e54a0c648ad5),
    ("crlf", 0x2338faecb47ec09d),
    ("truncated", 0xf2d6e7e3089a8d45),
    ("broken markup", 0xcf4612d1a38bc794),
    ("bad attribute", 0xa5fd618e8bf0f897),
    ("no lang", 0x046ebadb4fc4cdcc),
    ("cp1251", 0x535125ef9bafcd63),
    ("random 0", 0x2c9ebc74a8751469),
    ("random 1", 0x39b4c1aac30948b7),
    ("random 2", 0xfac919326c5c2d3f),
    ("random 3", 0x737e68586cb71d39),
    ("random 4", 0x7a610bffd03bbe2d),
    ("random 5", 0x99276d3d9cd7118c),
    ("random 6", 0x3b3d0da0e3527073),
    ("random 7", 0xe9abe8068a0ab6c8),
    ("random 8", 0x8fbb31bfab05cf11),
    ("random 9", 0xc4ff599ca9784663),
    ("random 10", 0x9a6aea33012a8aa3),
    ("random 11", 0x619f9e7aef5693a1),
    ("random 12", 0x3bf1172bd82bef42),
    ("random 13", 0x843c84dfa49a06b7),
    ("random 14", 0x50713fc733297ee0),
    ("random 15", 0x6cc9695d78c08b98),
    ("random 16", 0x088fe4e85649bb7c),
    ("random 17", 0x75fb8de88b02b1e6),
    ("random 18", 0xad6e7b14782c3d3f),
    ("random 19", 0x4cbd123134418e77),
    ("random 20", 0x7027a419f349f167),
    ("random 21", 0xac3641d597106c93),
    ("random 22", 0xe6984db212106828),
    ("random 23", 0x84009f08f55c2ccd),
    ("random 24", 0x07555da5f7dea798),
    ("random 25", 0x462f88a31e7321bc),
    ("random 26", 0x4e7d6b12eb275721),
    ("random 27", 0x4ceffd262e14ffbb),
    ("random 28", 0x372b34133a8ede9c),
    ("random 29", 0xa23989475a063a50),
    ("random 30", 0x7ba49143b4f50c45),
    ("random 31", 0x88d28718a55bb1ae),
    ("random 32", 0x15b6a17c9977222f),
    ("random 33", 0xd3cb8faa580f40df),
    ("random 34", 0x929ec0a00f519958),
    ("random 35", 0x2a1c606d16f657d9),
    ("random 36", 0x51c73a3878c92b5d),
    ("random 37", 0x3bd28a17a4a8213a),
    ("random 38", 0xff4050f76cb805ae),
    ("random 39", 0x4080ba47d7e9b7de),
    ("notes", 0x43b84e4519032a23),
    ("links", 0x9d42951991e72b45),
    ("tables", 0xf7ae5a9eb3ac635e),
    ("huge table", 0x10246dbae43be586),
    ("generated.fb2.zip:every-element.fb2", 0xfe625ceb37527ec0),
    ("generated.fb2.zip:pictures.fb2", 0xb4e03902dce140e0),
    ("generated.fb2.zip:paragraph-5000.fb2", 0x6e3cc6c95b694290),
    ("generated.fb2.zip:cp1251.fb2", 0x535125ef9bafcd63),
    ("generated.fb2.zip:truncated.fb2", 0xf2d6e7e3089a8d45),
];

/// The digests of layout and parser version 5, without tables.
const VERSION_5_DIGESTS: &[(&str, u64)] = &[
    ("images.fb2", 0x1840a4e213934f3d),
    ("images.fb2.zip:images.fb2", 0x1840a4e213934f3d),
    ("library.zip:reference.fb2", 0x729190da927e48ca),
    ("library.zip:__MACOSX/._reference.fb2", 0x60ab8ac5f46d8f4d),
    ("reference.fb2", 0x729190da927e48ca),
    ("reference.fb2.zip:reference.fb2", 0x729190da927e48ca),
    ("scripts.fb2", 0x6706351b96cb21af),
    ("hostile/empty.fb2", 0x3c05fada339f62ed),
    ("hostile/garbage.fb2", 0x8ff17e287c875e7d),
    ("hostile/laughs.fb2", 0x52a066e69892c67d),
    ("hostile/long-names.fb2.zip:long-names.fb2", 0x4b881a106f4d00cd),
    ("hostile/nested.fb2.zip:nested.fb2", 0x404c249f85bc7b0d),
    ("hostile/truncated.fb2", 0xf08bb1ea679f5188),
    ("hostile/utf16.fb2", 0x4dbd937a7036f6a5),
    ("empty body", 0xb2637a0e6f59401d),
    ("text outside paragraphs", 0x3a4567b869268541),
    ("every element", 0xe3658f6676337ffc),
    ("nested sections", 0x58934c5347c51c73),
    ("empty sections", 0xcf95c838b800d291),
    ("titles before sections", 0x6f4e234b5d5c030a),
    ("long titles", 0x995b15224ca9de25),
    ("many sections", 0x6899878ac0767bff),
    ("paragraph 511", 0xd06c34cc0659ffef),
    ("paragraph 512", 0x110cc7745bf09c99),
    ("paragraph 513", 0x5b7ddfbcbc05ee49),
    ("paragraph 5000", 0x6e3cc6c95b694290),
    ("styled long paragraph", 0x4ad326cc3ac27384),
    ("words cut by markup", 0x0fdd20d6974e1a79),
    ("long words", 0x83ee71b7147e3dd7),
    ("long poem", 0x22ccebbbdcdeb1c0),
    ("empty lines", 0xe5705b2e8e5739d0),
    ("empty blocks", 0xbbe055445f88d0a9),
    ("nested paragraphs", 0xc380c07fe93b131c),
    ("references", 0x05387f0178d70334),
    ("cdata", 0x86ea80963821571b),
    ("pictures", 0xb4e03902dce140e0),
    ("pictures in a long paragraph", 0x3c0f8d3409a2187f),
    ("pictures between sections", 0x74c1ea2b77be8cc0),
    ("deep nesting", 0xc00e8a102f5a2431),
    ("unclosed", 0xb71132abf8b6c415),
    ("arabic", 0x9ec061e819a04359),
    ("arabic after 512", 0x6c7a4d245dd53aba),
    ("nfd", 0xc350e54a0c648ad5),
    ("crlf", 0x2338faecb47ec09d),
    ("truncated", 0xf2d6e7e3089a8d45),
    ("broken markup", 0xcf4612d1a38bc794),
    ("bad attribute", 0xa5fd618e8bf0f897),
    ("no lang", 0x046ebadb4fc4cdcc),
    ("cp1251", 0x535125ef9bafcd63),
    ("random 0", 0x2c9ebc74a8751469),
    ("random 1", 0x39b4c1aac30948b7),
    ("random 2", 0xfac919326c5c2d3f),
    ("random 3", 0x737e68586cb71d39),
    ("random 4", 0x7a610bffd03bbe2d),
    ("random 5", 0x99276d3d9cd7118c),
    ("random 6", 0x3b3d0da0e3527073),
    ("random 7", 0xe9abe8068a0ab6c8),
    ("random 8", 0x8fbb31bfab05cf11),
    ("random 9", 0xc4ff599ca9784663),
    ("random 10", 0x9a6aea33012a8aa3),
    ("random 11", 0x619f9e7aef5693a1),
    ("random 12", 0x3bf1172bd82bef42),
    ("random 13", 0x843c84dfa49a06b7),
    ("random 14", 0x50713fc733297ee0),
    ("random 15", 0x6cc9695d78c08b98),
    ("random 16", 0x088fe4e85649bb7c),
    ("random 17", 0x75fb8de88b02b1e6),
    ("random 18", 0xad6e7b14782c3d3f),
    ("random 19", 0x4cbd123134418e77),
    ("random 20", 0x7027a419f349f167),
    ("random 21", 0xac3641d597106c93),
    ("random 22", 0xe6984db212106828),
    ("random 23", 0x84009f08f55c2ccd),
    ("random 24", 0x07555da5f7dea798),
    ("random 25", 0x462f88a31e7321bc),
    ("random 26", 0x4e7d6b12eb275721),
    ("random 27", 0x4ceffd262e14ffbb),
    ("random 28", 0x372b34133a8ede9c),
    ("random 29", 0xa23989475a063a50),
    ("random 30", 0x7ba49143b4f50c45),
    ("random 31", 0x88d28718a55bb1ae),
    ("random 32", 0x15b6a17c9977222f),
    ("random 33", 0xd3cb8faa580f40df),
    ("random 34", 0x929ec0a00f519958),
    ("random 35", 0x2a1c606d16f657d9),
    ("random 36", 0x51c73a3878c92b5d),
    ("random 37", 0x3bd28a17a4a8213a),
    ("random 38", 0xff4050f76cb805ae),
    ("random 39", 0x4080ba47d7e9b7de),
    ("notes", 0x43b84e4519032a23),
    ("links", 0x9d42951991e72b45),
    ("tables", 0x2f762e0801cff99f),
    ("huge table", 0xa8b77a097a673d9f),
    ("generated.fb2.zip:every-element.fb2", 0xe3658f6676337ffc),
    ("generated.fb2.zip:pictures.fb2", 0xb4e03902dce140e0),
    ("generated.fb2.zip:paragraph-5000.fb2", 0x6e3cc6c95b694290),
    ("generated.fb2.zip:cp1251.fb2", 0x535125ef9bafcd63),
    ("generated.fb2.zip:truncated.fb2", 0xf2d6e7e3089a8d45),
];

/// The digests of layout version 4 (`Typesetting::VERSION_4`): those of the reader before the
/// heading sizes (`tests/typesetting.rs` shows what changed from version 3), with the links of
/// parser version 5 (`tests/links.rs`).
const VERSION_4_DIGESTS: &[(&str, u64)] = &[
    ("images.fb2", 0xbbb4a4f952aa272a),
    ("images.fb2.zip:images.fb2", 0xbbb4a4f952aa272a),
    ("library.zip:reference.fb2", 0xbacd5b870c6d67da),
    ("library.zip:__MACOSX/._reference.fb2", 0x60ab8ac5f46d8f4d),
    ("reference.fb2", 0xbacd5b870c6d67da),
    ("reference.fb2.zip:reference.fb2", 0xbacd5b870c6d67da),
    ("scripts.fb2", 0x428b4276827b424b),
    ("hostile/empty.fb2", 0x3c05fada339f62ed),
    ("hostile/garbage.fb2", 0x8ff17e287c875e7d),
    ("hostile/laughs.fb2", 0x52a066e69892c67d),
    ("hostile/long-names.fb2.zip:long-names.fb2", 0x4b881a106f4d00cd),
    ("hostile/nested.fb2.zip:nested.fb2", 0x404c249f85bc7b0d),
    ("hostile/truncated.fb2", 0x991a2b915327449e),
    ("hostile/utf16.fb2", 0x4dbd937a7036f6a5),
    ("empty body", 0xb2637a0e6f59401d),
    ("text outside paragraphs", 0x3a4567b869268541),
    ("every element", 0xb7930a88d1617c71),
    ("nested sections", 0xbbbe1e4038e17eeb),
    ("empty sections", 0xcf95c838b800d291),
    ("titles before sections", 0x9b4cf10187384a88),
    ("long titles", 0x02f5864f3e0109d6),
    ("many sections", 0x2dffa97e0a5e2c69),
    ("paragraph 511", 0xd06c34cc0659ffef),
    ("paragraph 512", 0x110cc7745bf09c99),
    ("paragraph 513", 0x5b7ddfbcbc05ee49),
    ("paragraph 5000", 0x6e3cc6c95b694290),
    ("styled long paragraph", 0x431215ef5d44e220),
    ("words cut by markup", 0x0b4f504f2eeb99b4),
    ("long words", 0x83ee71b7147e3dd7),
    ("long poem", 0x22ccebbbdcdeb1c0),
    ("empty lines", 0xe5705b2e8e5739d0),
    ("empty blocks", 0x7a52913a023fff72),
    ("nested paragraphs", 0xc380c07fe93b131c),
    ("references", 0x05387f0178d70334),
    ("cdata", 0x86ea80963821571b),
    ("pictures", 0xbf399f9f5794943e),
    ("pictures in a long paragraph", 0x3c0f8d3409a2187f),
    ("pictures between sections", 0x74c1ea2b77be8cc0),
    ("deep nesting", 0xc00e8a102f5a2431),
    ("unclosed", 0xb71132abf8b6c415),
    ("arabic", 0x4122eb5ce5965a8b),
    ("arabic after 512", 0x6c7a4d245dd53aba),
    ("nfd", 0xced612d91803661d),
    ("crlf", 0x2338faecb47ec09d),
    ("truncated", 0xf2d6e7e3089a8d45),
    ("broken markup", 0xcf4612d1a38bc794),
    ("bad attribute", 0xa5fd618e8bf0f897),
    ("no lang", 0x046ebadb4fc4cdcc),
    ("cp1251", 0x52655a415a25d695),
    ("random 0", 0xf6e94297dbd6a304),
    ("random 1", 0xab249163fef8eef0),
    ("random 2", 0xf32b6cfc214c4ffe),
    ("random 3", 0x11603420ee7468c4),
    ("random 4", 0x326586c4ea7d4b54),
    ("random 5", 0x24fe42140d131085),
    ("random 6", 0x442b6e891ceb3fc8),
    ("random 7", 0x91bdac6ae405b163),
    ("random 8", 0xd1f621329e3b9856),
    ("random 9", 0x00f1ba3f7ff56add),
    ("random 10", 0x50fe63ddc1ad0ea1),
    ("random 11", 0xfd43909a4a14d7e4),
    ("random 12", 0x3d27ebc54894b421),
    ("random 13", 0xde99cb3756c5a2f6),
    ("random 14", 0xf6b12c462c137fa4),
    ("random 15", 0xc13548706e01cafe),
    ("random 16", 0x0bed8f1f3441e8c6),
    ("random 17", 0x75fb8de88b02b1e6),
    ("random 18", 0x49ae31ca279ad784),
    ("random 19", 0xbb1104303742a0e1),
    ("random 20", 0xe26cae7c5801dd17),
    ("random 21", 0x6219efae44cc0592),
    ("random 22", 0x202b194631fc3417),
    ("random 23", 0x4438b6fff82497f8),
    ("random 24", 0x5150fd9e8a03af7a),
    ("random 25", 0x5cba5d815388a70f),
    ("random 26", 0xf13cccb13a0d9023),
    ("random 27", 0xe234b1c38aeb4bdf),
    ("random 28", 0x4da2fa74bac9095e),
    ("random 29", 0x657593ffda8145b1),
    ("random 30", 0xec86e6b665ce1731),
    ("random 31", 0x4a4e7e554c6b5572),
    ("random 32", 0x15b6a17c9977222f),
    ("random 33", 0x5ca9372f4e71d10a),
    ("random 34", 0xa841d0a4252732d9),
    ("random 35", 0x96bc10413be6ab0b),
    ("random 36", 0xc0d5c028c5fa58b1),
    ("random 37", 0xc9a2830b0779a3b9),
    ("random 38", 0x12a6d5c1f713892c),
    ("random 39", 0xc049cd96e35e6ed0),
    ("notes", 0x9c226083d1f2565c),
    ("links", 0x2f673fb51603c4ef),
    ("tables", 0x1b1d02037efdad44),
    ("huge table", 0xb9982ab263867a85),
    ("generated.fb2.zip:every-element.fb2", 0xb7930a88d1617c71),
    ("generated.fb2.zip:pictures.fb2", 0xbf399f9f5794943e),
    ("generated.fb2.zip:paragraph-5000.fb2", 0x6e3cc6c95b694290),
    ("generated.fb2.zip:cp1251.fb2", 0x52655a415a25d695),
    ("generated.fb2.zip:truncated.fb2", 0xf2d6e7e3089a8d45),
];
/// The digests of layout version 3 (`Typesetting::VERSION_3`), unchanged since then but for the
/// links of parser version 5 (`tests/links.rs`): the kerned reader faces leave the pages of
/// version 3 alone.
const VERSION_3_DIGESTS: &[(&str, u64)] = &[
    ("images.fb2", 0xbc9a09cab7c50224),
    ("images.fb2.zip:images.fb2", 0xbc9a09cab7c50224),
    ("library.zip:reference.fb2", 0x02fb9fea05939744),
    ("library.zip:__MACOSX/._reference.fb2", 0x60ab8ac5f46d8f4d),
    ("reference.fb2", 0x02fb9fea05939744),
    ("reference.fb2.zip:reference.fb2", 0x02fb9fea05939744),
    ("scripts.fb2", 0xf0c177748bfc4ab2),
    ("hostile/empty.fb2", 0x3c05fada339f62ed),
    ("hostile/garbage.fb2", 0x8ff17e287c875e7d),
    ("hostile/laughs.fb2", 0x52a066e69892c67d),
    ("hostile/long-names.fb2.zip:long-names.fb2", 0x4b881a106f4d00cd),
    ("hostile/nested.fb2.zip:nested.fb2", 0x404c249f85bc7b0d),
    ("hostile/truncated.fb2", 0x91429de17537ce78),
    ("hostile/utf16.fb2", 0x4dbd937a7036f6a5),
    ("empty body", 0xb2637a0e6f59401d),
    ("text outside paragraphs", 0x6f89177b3b9d10eb),
    ("every element", 0x379894aca5c06297),
    ("nested sections", 0xa735907e951d3993),
    ("empty sections", 0xcf95c838b800d291),
    ("titles before sections", 0x454daf3c891772b0),
    ("long titles", 0xcfb3c537a2392c06),
    ("many sections", 0xd21f237b17c697a3),
    ("paragraph 511", 0x2215e4275bd7eebd),
    ("paragraph 512", 0xc5c75b48a6e43cb3),
    ("paragraph 513", 0xea3b1b162b8f4ac3),
    ("paragraph 5000", 0x2ee54d71a3166ca2),
    ("styled long paragraph", 0x6d2d58b04056e052),
    ("words cut by markup", 0x0b4f504f2eeb99b4),
    ("long words", 0xb0249740dd76e0e7),
    ("long poem", 0xf1697caa991827c0),
    ("empty lines", 0xe5705b2e8e5739d0),
    ("empty blocks", 0x7a52913a023fff72),
    ("nested paragraphs", 0xc380c07fe93b131c),
    ("references", 0x11c0d81655d50aae),
    ("cdata", 0x6782e3474a0e1bc1),
    ("pictures", 0xe79b3b18ec4ec350),
    ("pictures in a long paragraph", 0x3c0f8d3409a2187f),
    ("pictures between sections", 0x74c1ea2b77be8cc0),
    ("deep nesting", 0xc00e8a102f5a2431),
    ("unclosed", 0x870a571df728d4f1),
    ("arabic", 0xee48eff05d43d3af),
    ("arabic after 512", 0x77925f66d056bf84),
    ("nfd", 0xa827c396c1bb7e13),
    ("crlf", 0x88b64d0d1a4df245),
    ("truncated", 0x68fd4cba1c62b293),
    ("broken markup", 0x461437a914b95c0c),
    ("bad attribute", 0xf5fb5d8b8f6b6037),
    ("no lang", 0x8fbc1e0616972c36),
    ("cp1251", 0x26b0186bb32da555),
    ("random 0", 0x3efd5954b4ba9ae8),
    ("random 1", 0xe75aa3c58a90d082),
    ("random 2", 0xbe284c725ad9ccb0),
    ("random 3", 0xada780f96db39834),
    ("random 4", 0xc3c2ef473a48869a),
    ("random 5", 0x138fde96ad43b76f),
    ("random 6", 0x06a1fa12365e0e7e),
    ("random 7", 0x33101d6e807be10b),
    ("random 8", 0x5252a6c65ffcf071),
    ("random 9", 0x27773af284e4ad47),
    ("random 10", 0x1d3b20a59fa81bf9),
    ("random 11", 0x1fe1f69ae87e54ec),
    ("random 12", 0x534e6bbc7e6c3411),
    ("random 13", 0x90e5879084ddb8b4),
    ("random 14", 0x0345b7f93a240dec),
    ("random 15", 0xcb1a6ae70107c862),
    ("random 16", 0x2db338ba02b70458),
    ("random 17", 0xb07c553fb8614800),
    ("random 18", 0xac03c1b083e0e0c8),
    ("random 19", 0xbe833d95b4f90079),
    ("random 20", 0xeb888285b6e601b9),
    ("random 21", 0xc245ce799d70d180),
    ("random 22", 0x5cf40298d94f6197),
    ("random 23", 0x580c40489c2dedbe),
    ("random 24", 0x2c755f5c0154218c),
    ("random 25", 0x934be5f1dd121039),
    ("random 26", 0x875f098ea34aa407),
    ("random 27", 0xeb49823ae9d458d9),
    ("random 28", 0x16b04faaa7bd644a),
    ("random 29", 0x2e0bccf59e3596ff),
    ("random 30", 0x19c3f1bbb9cc15b9),
    ("random 31", 0xef4aa08037c3c47a),
    ("random 32", 0x15b6a17c9977222f),
    ("random 33", 0x15f36949ea2f271e),
    ("random 34", 0xc07de5f7d6a44d79),
    ("random 35", 0x0560ce147871c345),
    ("random 36", 0xd6f9d821af867deb),
    ("random 37", 0xb30fbaf174e78f9b),
    ("random 38", 0xfe964111d86481f4),
    ("random 39", 0xbc188d589ef8299f),
    ("notes", 0x6b5edd4e64f35a90),
    ("links", 0x54580b95b9b93d79),
    ("tables", 0xbf56bf8361296394),
    ("huge table", 0x6ff3be9f5334ec07),
    ("generated.fb2.zip:every-element.fb2", 0x379894aca5c06297),
    ("generated.fb2.zip:pictures.fb2", 0xe79b3b18ec4ec350),
    ("generated.fb2.zip:paragraph-5000.fb2", 0x2ee54d71a3166ca2),
    ("generated.fb2.zip:cp1251.fb2", 0x26b0186bb32da555),
    ("generated.fb2.zip:truncated.fb2", 0x68fd4cba1c62b293),
];
