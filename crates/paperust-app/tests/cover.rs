//! Covers and thumbnails of books: the images paperust-formats finds, converted for the screen.

#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use paperust_app::book::cover::{CoverOutcome, CoverRequest, book_cover, book_thumbnail};
use paperust_formats::{BookSource, ZipArchive, ZipLimits};
use paperust_image::{BmpReader, ConvertConfig, MemoryBudget, convert_image, is_packed_cover};

const SCREEN: CoverRequest =
    CoverRequest { max_width: 480, max_height: 800, zip: ZipLimits::DEFAULT, images: MemoryBudget::DEFAULT };

fn testdata(path: &str) -> PathBuf {
    PathBuf::from(concat!(env!("PAPERUST_FORMATS_DIR"), "/testdata")).join(path)
}

fn image(name: &str) -> Vec<u8> {
    std::fs::read(testdata(&format!("images/{name}"))).unwrap()
}

/// A picture larger than a thumbnail, from the book with pictures.
fn tall_png() -> Vec<u8> {
    let archive = ZipArchive::open(&testdata("books/images.epub")).unwrap();
    let entry = archive.find("OEBPS/images/tall.png").unwrap().unwrap();
    let mut data = Vec::new();
    archive.read(&entry).unwrap().read_to_end(&mut data).unwrap();
    data
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-app-cover-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("card")).unwrap();
    dir
}

const CONTAINER: &str = r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;

fn epub(dir: &Path, name: &str, opf_extra: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let opf = format!(
        r#"<package xmlns="http://www.idpf.org/2007/opf"><metadata/>{opf_extra}<spine><itemref idref="t"/></spine></package>"#
    );
    let opf = if opf.contains("<manifest>") {
        opf
    } else {
        opf.replace("<spine>", r#"<manifest><item id="t" href="t.xhtml"/></manifest><spine>"#)
    };
    let text = b"<html><body><p>Text</p></body></html>";
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTAINER.as_bytes()),
        ("OEBPS/content.opf", opf.as_bytes()),
        ("OEBPS/t.xhtml", text),
    ];
    entries.extend_from_slice(files);
    let path = dir.join("card").join(name);
    std::fs::write(&path, corpus::zip_stored(&entries)).unwrap();
    path
}

/// The cover the converter makes of these image bytes.
fn converted(data: &[u8]) -> Vec<u8> {
    let config = ConvertConfig::new(480, 800, true);
    let mut out = Vec::new();
    convert_image(Cursor::new(data.to_vec()), &mut out, &config, &mut || false).unwrap();
    out
}

fn cover_of(source: &BookSource, work: &Path) -> Vec<u8> {
    match book_cover(source, work, SCREEN, &mut || false) {
        CoverOutcome::Ready(path) => std::fs::read(path).unwrap(),
        other => panic!("no cover: {other:?}"),
    }
}

#[test]
fn epub_cover_image_property() {
    let dir = fresh_dir("property");
    let manifest = r#"<manifest><item id="t" href="t.xhtml"/><item id="x" href="img/c.jpg" properties="cover-image"/><item id="cover" href="img/other.png"/></manifest>"#;
    let jpeg = image("jpeg444.jpg");
    let book = epub(
        &dir,
        "book.epub",
        manifest,
        &[("OEBPS/img/c.jpg", &jpeg), ("OEBPS/img/other.png", &image("png_rgb.png"))],
    );
    let work = dir.join("work");
    assert_eq!(cover_of(&BookSource::file(&book), &work), converted(&jpeg));
    // Made once: the next request finds it.
    std::fs::remove_file(&book).unwrap();
    assert_eq!(cover_of(&BookSource::file(&book), &work), converted(&jpeg));
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 1, "only cover.bmp is left");
}

#[test]
fn epub_cover_page_gives_its_largest_picture() {
    let dir = fresh_dir("page");
    let guide = r#"<guide><reference type="cover" href="text/cover.xhtml"/></guide>"#;
    let page = br#"<html xmlns="http://www.w3.org/1999/xhtml"><body><img src="../img/small.png"/><img src="../img/big.jpg"/><img src="../img/missing.jpg"/></body></html>"#;
    let jpeg = image("jpeg444.jpg");
    let book = epub(
        &dir,
        "book.epub",
        guide,
        &[
            ("OEBPS/text/cover.xhtml", page),
            ("OEBPS/img/small.png", &image("png_palette.png")),
            ("OEBPS/img/big.jpg", &jpeg),
        ],
    );
    // 200 x 150 beats 180 x 120.
    assert_eq!(cover_of(&BookSource::file(&book), &dir.join("work")), converted(&jpeg));
}

#[test]
fn epub_landmarks_and_usual_paths() {
    let dir = fresh_dir("landmarks");
    let manifest =
        r#"<manifest><item id="t" href="t.xhtml"/><item id="nav" href="nav.xhtml" properties="nav"/></manifest>"#;
    let nav = br#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="landmarks"><a epub:type="cover" href="img/front.png"/></nav></body></html>"#;
    let png = image("png_gray8.png");
    let book = epub(&dir, "nav.epub", manifest, &[("OEBPS/nav.xhtml", nav), ("OEBPS/img/front.png", &png)]);
    assert_eq!(cover_of(&BookSource::file(&book), &dir.join("work-nav")), converted(&png));

    let usual = epub(&dir, "usual.epub", "", &[("OEBPS/Images/cover.png", &png)]);
    assert_eq!(cover_of(&BookSource::file(&usual), &dir.join("work-usual")), converted(&png));

    let none = epub(&dir, "none.epub", "", &[]);
    assert_eq!(
        book_cover(&BookSource::file(&none), &dir.join("work-none"), SCREEN, &mut || false),
        CoverOutcome::Unavailable
    );
}

#[test]
fn an_image_next_to_the_book_comes_first() {
    let dir = fresh_dir("sidecar");
    let manifest =
        r#"<manifest><item id="t" href="t.xhtml"/><item id="x" href="c.jpg" properties="cover-image"/></manifest>"#;
    let book = epub(&dir, "Книга.epub", manifest, &[("OEBPS/c.jpg", &image("jpeg444.jpg"))]);
    let png = image("png_rgb.png");
    std::fs::write(dir.join("card/Книга.png"), &png).unwrap();
    std::fs::write(dir.join("card/cover.jpg"), b"not an image").unwrap();
    assert_eq!(cover_of(&BookSource::file(&book), &dir.join("work")), converted(&png));

    // A text file has only the image next to it; without one the search is not repeated.
    std::fs::write(dir.join("card/notes.txt"), "text").unwrap();
    let notes = BookSource::file(dir.join("card/notes.txt"));
    let work = dir.join("work-txt");
    assert_eq!(book_cover(&notes, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
    std::fs::write(dir.join("card/notes.png"), &png).unwrap();
    assert_eq!(book_cover(&notes, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
    std::fs::remove_file(work.join(".cover.failed")).unwrap();
    assert_eq!(cover_of(&notes, &work), converted(&png));
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for (index, chunk) in data.chunks(3).enumerate() {
        if index % 19 == 0 {
            out.push('\n');
        }
        let bits = chunk.iter().enumerate().fold(0u32, |bits, (i, byte)| bits | u32::from(*byte) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn fb2(cover: &[u8], encoding: &str) -> Vec<u8> {
    format!(
        r##"<?xml version="1.0" encoding="{encoding}"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
<description><title-info><book-title>Ti&amp;tle</book-title><coverpage><image l:href="#other.png"/><image l:href="#cover.png"/></coverpage></title-info>
<document-info><book-title>Other</book-title></document-info></description>
<body><section><p>Text</p></section></body>
<binary id="cover.png" content-type="image/png">AAAA</binary>
<binary id="other.png" content-type="image/png">AAAA</binary>
<binary content-type="image/png" id="cover.png">{}</binary>
</FictionBook>"##,
        base64(cover)
    )
    .into_bytes()
}

#[test]
fn fb2_cover_is_decoded_from_its_binary() {
    let dir = fresh_dir("fb2");
    let png = image("png_palette.png");
    let book = dir.join("card/book.fb2");
    std::fs::write(&book, fb2(&png, "utf-8")).unwrap();
    assert_eq!(cover_of(&BookSource::file(&book), &dir.join("work")), converted(&png));

    // In a zip archive, and named after its title next to it.
    let zipped = dir.join("card/book.fb2.zip");
    std::fs::write(&zipped, corpus::zip_stored(&[("book.fb2", &fb2(&png, "windows-1251"))])).unwrap();
    assert_eq!(cover_of(&BookSource::zip_entry(&zipped, "book.fb2"), &dir.join("work-zip")), converted(&png));
    let jpeg = image("jpeg444.jpg");
    std::fs::write(dir.join("card/Ti&tle.jpg"), &jpeg).unwrap();
    assert_eq!(cover_of(&BookSource::file(&book), &dir.join("work-title")), converted(&jpeg));

    // A broken binary gives no cover.
    std::fs::remove_file(dir.join("card/Ti&tle.jpg")).unwrap();
    let mut broken = fb2(&png, "utf-8");
    let at = broken.windows(6).rposition(|window| window == b"cover.").unwrap() + 40;
    broken[at] = b'*';
    std::fs::write(dir.join("card/broken.fb2"), broken).unwrap();
    let source = BookSource::file(dir.join("card/broken.fb2"));
    let work = dir.join("work-broken");
    assert_eq!(book_cover(&source, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
    // Not searched again while the mark is there.
    assert!(work.join(".cover.failed").exists());
    std::fs::write(dir.join("card/broken.png"), &png).unwrap();
    assert_eq!(book_cover(&source, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
}

fn bmp_size(path: &Path) -> (i32, i32) {
    let bitmap = BmpReader::new(std::fs::File::open(path).unwrap(), false).unwrap();
    assert!(is_packed_cover(&bitmap, 0, 0));
    (bitmap.width(), bitmap.height())
}

#[test]
fn thumbnails_are_reduced_covers() {
    let dir = fresh_dir("thumb");
    let manifest =
        r#"<manifest><item id="t" href="t.xhtml"/><item id="x" href="c.png" properties="cover-image"/></manifest>"#;
    let book = epub(&dir, "book.epub", manifest, &[("OEBPS/c.png", &tall_png())]);
    let work = dir.join("work");
    let CoverOutcome::Ready(thumbnail) = book_thumbnail(&BookSource::file(&book), &work, SCREEN, &mut || false) else {
        panic!("no thumbnail")
    };
    // 600 x 1000 is converted to 480 x 800 and reduced to 264 x 440.
    assert_eq!(bmp_size(&work.join("cover.bmp")), (480, 800));
    assert_eq!(bmp_size(&thumbnail), (264, 440));

    // A small cover is its own thumbnail.
    let small = epub(&dir, "small.epub", manifest, &[("OEBPS/c.png", &image("png_rgb.png"))]);
    let work = dir.join("work-small");
    let CoverOutcome::Ready(thumbnail) = book_thumbnail(&BookSource::file(&small), &work, SCREEN, &mut || false) else {
        panic!("no thumbnail")
    };
    assert_eq!(std::fs::read(thumbnail).unwrap(), std::fs::read(work.join("cover.bmp")).unwrap());
}

#[test]
fn a_request_to_stop_leaves_nothing_behind() {
    let dir = fresh_dir("abort");
    let manifest =
        r#"<manifest><item id="t" href="t.xhtml"/><item id="x" href="c.png" properties="cover-image"/></manifest>"#;
    let book = epub(&dir, "book.epub", manifest, &[("OEBPS/c.png", &tall_png())]);
    let work = dir.join("work");
    for stop_after in [0, 1, 3, 10, 100] {
        let mut calls = 0;
        let outcome = book_thumbnail(&BookSource::file(&book), &work, SCREEN, &mut || {
            calls += 1;
            calls > stop_after
        });
        assert_eq!(outcome, CoverOutcome::Cancelled, "stop after {stop_after} checks");
        let left: Vec<_> =
            std::fs::read_dir(&work).map(|dir| dir.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
        assert!(left.is_empty(), "stop after {stop_after}: {left:?}");
    }
    assert!(matches!(book_thumbnail(&BookSource::file(&book), &work, SCREEN, &mut || false), CoverOutcome::Ready(_)));
}

/// A cover over the memory budget leaves no mark: a request with a larger budget (the card in
/// an X4 Pro) makes it. A mark of an older firmware (empty) is searched past once more.
#[test]
fn covers_over_the_budget_and_old_marks_are_tried_again() {
    let dir = fresh_dir("budget");
    std::fs::write(dir.join("card/notes.txt"), "text").unwrap();
    // A 1-bit picture of 3000 x 40: wider than the default budget's 2048.
    let mut wide = Vec::new();
    paperust_image::write_header(&mut wide, 3000, 40, 1).unwrap();
    wide.resize(wide.len() + paperust_image::row_size(3000, 1) * 40, 0x0F);
    std::fs::write(dir.join("card/notes.bmp"), wide).unwrap();
    let notes = BookSource::file(dir.join("card/notes.txt"));
    let work = dir.join("work");
    assert_eq!(book_cover(&notes, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
    assert!(!work.join(".cover.failed").exists(), "no mark for a picture over the budget");
    let full = CoverRequest { images: MemoryBudget::new(1 << 20, 8192, 8192), ..SCREEN };
    assert!(matches!(book_cover(&notes, &work, full, &mut || false), CoverOutcome::Ready(_)));

    let png = image("png_rgb.png");
    let work = dir.join("work-old");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join(".cover.failed"), b"").unwrap();
    std::fs::write(dir.join("card/notes.png"), &png).unwrap();
    std::fs::remove_file(dir.join("card/notes.bmp")).unwrap();
    assert_eq!(cover_of(&notes, &work), converted(&png), "an old mark is tried once more");
    std::fs::remove_file(dir.join("card/notes.png")).unwrap();
    let work = dir.join("work-new");
    assert_eq!(book_cover(&notes, &work, SCREEN, &mut || false), CoverOutcome::Unavailable);
    assert_eq!(std::fs::read(work.join(".cover.failed")).unwrap(), b"failed");
    std::fs::write(dir.join("card/notes.png"), &png).unwrap();
    assert_eq!(book_cover(&notes, &work, SCREEN, &mut || false), CoverOutcome::Unavailable, "a new mark holds");
}
