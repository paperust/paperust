//! Compares HTML pagination with the C++ firmware (`testdata/golden/pages/reference.html.txt`)
//! and checks the element handling ported from `ChapterHtmlSlimParser.cpp`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use paperust_fonts::{FontFamily, Style, builtin};
use paperust_formats::html::HtmlChapterParser;
use paperust_hyphen::Hyphenator;
use paperust_layout::{BlockStyle, ContentParser, FontMeasure, Page, PageElement, RenderConfig, WidthMode};
use paperust_text::Codepoints;

fn testdata(path: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata")).join(path)
}

fn reader_family() -> &'static FontFamily<'static> {
    &builtin::families().iter().find(|(id, _)| *id == builtin::READER_SMALL).expect("reader font").1
}

/// The configuration of the C++ `reader-test` tool.
fn config() -> RenderConfig {
    RenderConfig {
        font_id: builtin::READER_SMALL,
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

fn parser(path: &Path) -> HtmlChapterParser {
    HtmlChapterParser::new(path, None, config(), Hyphenator::new()).with_header_sections()
}

fn paginate_with(mut parser: HtmlChapterParser, first_batch: u32) -> (Vec<Page>, HtmlChapterParser) {
    let measure = FontMeasure::new(reader_family(), WidthMode::AdvanceSum);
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

fn paginate(path: &Path, first_batch: u32) -> (Vec<Page>, HtmlChapterParser) {
    paginate_with(parser(path), first_batch)
}

/// One line per text line, every word followed by a space, pages separated by a marker.
fn dump(pages: &[Page]) -> String {
    let family = reader_family();
    let mut out = String::new();
    for page in pages {
        out.push_str("--- page ---\n");
        for PageElement::Line { line, .. } in &page.elements {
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

fn golden(name: &str) -> String {
    let text = std::fs::read_to_string(testdata(&format!("golden/pages/{name}"))).expect("golden dump exists");
    let mut out = String::new();
    for line in text.lines().filter(|line| !line.starts_with("HTML:")) {
        if line.starts_with("    --- Page ") {
            out.push_str("--- page ---\n");
        } else {
            writeln!(out, "{line}").unwrap();
        }
    }
    out
}

fn assert_same(actual: &str, expected: &str) {
    let mismatch = actual.lines().zip(expected.lines()).enumerate().find(|(_, (a, e))| a != e);
    if let Some((line, (ours, theirs))) = mismatch {
        panic!("line {} differs\n  rust: {ours:?}\n  c++:  {theirs:?}", line + 1);
    }
    assert_eq!(actual.lines().count(), expected.lines().count(), "number of lines");
}

/// Lays out an HTML text and returns its lines as words joined by spaces, with the style of
/// each word marked: `*bold*`, `_italic_`.
fn lines_of(html: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("paperust-html-{}-{}", std::process::id(), html.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.html");
    std::fs::write(&path, html).unwrap();
    let (pages, _) = paginate(&path, 0);
    std::fs::remove_dir_all(&dir).unwrap();
    let mut lines = Vec::new();
    for page in &pages {
        for PageElement::Line { line, .. } in &page.elements {
            let words: Vec<String> = line
                .words
                .iter()
                .map(|word| {
                    let text = String::from_utf8_lossy(&word.text).into_owned();
                    match word.style {
                        Style::Bold => format!("*{text}*"),
                        Style::Italic => format!("_{text}_"),
                        Style::BoldItalic => format!("*_{text}_*"),
                        Style::Regular => text,
                    }
                })
                .collect();
            lines.push(words.join(" "));
        }
    }
    lines
}

#[test]
fn html_pages_match_cpp() {
    let (pages, parser) = paginate(&testdata("books/reference.html"), 5);
    assert_same(&dump(&pages), &golden("reference.html.txt"));
    let titles: Vec<&str> = parser.sections().iter().map(|section| section.title.as_str()).collect();
    assert_eq!(titles, ["Chapter One", "Глава вторая", "Chapter Three"]);
    let pages_of: Vec<u32> = parser.sections().iter().map(|section| section.page).collect();
    assert_eq!(pages_of[0], 0);
    assert!(pages_of.windows(2).all(|pair| pair[0] < pair[1]), "{pages_of:?}");
    assert_eq!(parser.progress().0, parser.progress().1, "the whole file was read");
}

#[test]
fn batch_size_does_not_change_pages() {
    let path = testdata("books/reference.html");
    let (unlimited, whole) = paginate(&path, 0);
    for batch in [1, 2, 5] {
        let (batched, parser) = paginate(&path, batch);
        assert!(batched == unlimited, "batch size {batch} gives different pages");
        assert_eq!(parser.sections(), whole.sections(), "batch size {batch}");
    }
}

#[test]
fn blocks_emphasis_and_lists() {
    let lines = lines_of(
        "<html><head><title>Not shown</title></head><body>\
         <h2>Head <em>line</em></h2>\
         <p>One <b>bold</b> and <i>italic</i> and <code>code</code>.</p>\
         <ul><li>first</li><li>second</li></ul>\
         <ol><li>one</li><li>two</li></ol>\
         <p>line<br/>break</p>\
         </body></html>",
    );
    assert_eq!(
        lines,
        [
            "*Head* *_line_*",
            // The style changes inside "code.": two words, as in the C++ firmware.
            "One *bold* and _italic_ and _code_ .",
            "\u{2022} first",
            "\u{2022} second",
            "1. one",
            "2. two",
            "line",
            "break",
        ]
    );
}

#[test]
fn skipped_and_replaced_elements() {
    let lines = lines_of(
        "<body><p>before</p>\
         <p hidden=\"\">hidden text</p>\
         <div role=\"doc-pagebreak\">12</div>\
         <a href=\"#x\" aria-hidden=\"true\">anchor</a>\
         <table><tr><td>cell</td></tr></table>\
         <img src=\"a.gif\"/>\
         <img src=\"pic.jpg\" alt=\"A &amp; B\"/>\
         <img src=\"pic.png\"/>\
         <p>after</p></body>",
    );
    assert_eq!(lines, ["before", "_[Table omitted]_", "_[Image: A & B]_", "_[Image]_", "after"]);
}

#[test]
fn entities_and_whitespace() {
    let lines = lines_of("<body><p>a&nbsp;b &mdash; &#1046;&#x416; &unknown; \u{FEFF}c   \n d</p></body>");
    assert_eq!(lines, ["a\u{A0}b \u{2014} ЖЖ c d"]);
}

#[test]
fn preformatted_text_keeps_lines_and_spaces() {
    let lines = lines_of("<body><pre>first  line\n\tindented\n</pre><p>after</p></body>");
    assert_eq!(lines, ["first \u{A0}line", "\u{A0}\u{A0}\u{A0}\u{A0}indented", "after"]);
}

#[test]
fn text_after_a_closed_paragraph_joins_it() {
    // As in the C++ firmware: a block is laid out when the next one starts.
    assert_eq!(lines_of("<body><p>one</p>two<p>three</p></body>"), ["one two", "three"]);
}

#[test]
fn hostile_documents_are_bounded() {
    // Deep nesting; a word of 20 000 letters, cut into parts of 200 bytes; a paragraph of 30 000
    // words, longer than the largest XML event the reader accepts, so it must arrive in pieces.
    let deep = format!("<body>{}text{}</body>", "<div>".repeat(5000), "</div>".repeat(5000));
    assert_eq!(lines_of(&deep), ["text"]);
    let long_word = format!("<body><p>{}</p></body>", "x".repeat(20_000));
    assert!(lines_of(&long_word).iter().all(|line| line.len() <= 200));
    let long_paragraph = format!("<body><p>{}</p></body>", "word ".repeat(30_000));
    let lines = lines_of(&long_paragraph);
    assert_eq!(lines.iter().map(|line| line.split(' ').count()).sum::<usize>(), 30_000);
    // A million spaces in `pre` make at most one line of no-break spaces before the word.
    let spaces = format!("<body><pre>{}x</pre></body>", " ".repeat(1_000_000));
    let lines = lines_of(&spaces);
    assert_eq!(lines.last().map(|line| line.ends_with('x')), Some(true));
    assert!(lines.iter().map(String::len).sum::<usize>() < 1000, "{} lines", lines.len());
    // Mismatched closing tags do not keep blocks open: alignment comes back to the document's.
    let mismatched = format!("<body>{}<p>text</p></body>", "<h1></span>".repeat(10_000));
    assert_eq!(lines_of(&mismatched), ["text"]);
    // Broken markup ends the document with what was read; nothing panics.
    for broken in ["<body><p>a & b</p></body>", "<body><p>unclosed", "<<<>>>", "", "<p attr=\"x</p>"] {
        let _ = lines_of(broken);
    }
}

#[test]
fn html_books_open_from_files_and_archives() {
    use paperust_formats::{BookSource, open};
    let dir = std::env::temp_dir().join(format!("paperust-html-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let html = std::fs::read(testdata("books/reference.html")).unwrap();
    std::fs::write(dir.join("book.htm"), &html).unwrap();
    // A zip archive with the one file, stored without compression.
    let mut zip = Vec::new();
    {
        let name = b"book.html";
        let crc = {
            let mut crc = 0xFFFF_FFFFu32;
            for byte in &html {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        };
        let size = html.len() as u32;
        let local = |out: &mut Vec<u8>| {
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(crc.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name);
        };
        local(&mut zip);
        zip.extend(&html);
        let directory_at = zip.len() as u32;
        zip.extend(0x0201_4b50u32.to_le_bytes());
        zip.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        zip.extend(crc.to_le_bytes());
        zip.extend(size.to_le_bytes());
        zip.extend(size.to_le_bytes());
        zip.extend((name.len() as u16).to_le_bytes());
        zip.extend([0u8; 12]);
        zip.extend(0u32.to_le_bytes());
        zip.extend(name);
        let directory_size = zip.len() as u32 - directory_at;
        zip.extend(0x0605_4b50u32.to_le_bytes());
        zip.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        zip.extend(directory_size.to_le_bytes());
        zip.extend(directory_at.to_le_bytes());
        zip.extend(0u16.to_le_bytes());
    }
    std::fs::write(dir.join("book.html.zip"), zip).unwrap();

    let measure = FontMeasure::new(reader_family(), WidthMode::AdvanceSum);
    let mut results = Vec::new();
    for source in
        [BookSource::file(dir.join("book.htm")), BookSource::zip_entry(dir.join("book.html.zip"), "book.html")]
    {
        let mut parser = open(&source, config(), &dir.join("work")).unwrap();
        let mut pages = Vec::new();
        while parser.has_more_content() {
            assert!(parser.parse_pages(&measure, &mut |page| pages.push(page), 5, &mut || false));
        }
        assert_eq!(parser.sections().len(), 3);
        results.push(pages);
    }
    assert!(results[0] == results[1], "the archive must not change the pages");
    assert_same(&dump(&results[0]), &golden("reference.html.txt"));
    std::fs::remove_dir_all(&dir).unwrap();
}
