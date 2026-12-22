//! Hyphenation patterns from the card (G9): books in Polish, Dutch and Portuguese hyphenate by the
//! pattern files of paperust-hyphen (`PAPERUST_HYPHEN_DIR`) in the reader's folder, with the same
//! words as without them; no book of the corpus of paperust-formats (all in built-in languages or
//! in none with patterns) asks for a file that is there, so their pages are those laid out without
//! the files.

mod common;
#[allow(dead_code)]
mod corpus {
    include!(concat!(env!("PAPERUST_FORMATS_DIR"), "/tests/corpus/mod.rs"));
}

use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_app::book::{BookLimits, CardPatterns, RenderConfig};
use paperust_formats::{BookSource, CssRules};
use paperust_hal::storage::StdStorage;
use paperust_layout::{BlockStyle, ContentParser, Page, Typesetting};
use paperust_platform::Profile;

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

/// Sentences of each language, with long words.
const PROSE: [(&str, &str); 3] = [
    (
        "pl",
        "Przedsiębiorstwo państwowe odpowiedzialne za bezpieczeństwo społeczeństwa najprawdopodobniej \
         przygotowało ogólnopolskie sprawozdanie. Rzeczywistość uniwersytecka i niebezpieczeństwo \
         podróżowania nie przeszkadzały konstantynopolitańczykowi w zwiedzaniu Gdańska. Częstotliwość \
         interpunkcji w literaturze dziewiętnastowiecznej jest przedmiotem nieustających dyskusji.",
    ),
    (
        "nl",
        "De verantwoordelijkheid voor de samenwerking tussen de universiteit en het ziekenhuis ligt \
         waarschijnlijk bij de overheid. Tegenwoordig zijn weersverwachtingen nauwkeuriger dan ooit, \
         maar de fietsenstalling bij het straatnaambordje blijft een ontwikkeling van rechtvaardigheid. \
         Kinderboekenweekgeschenken worden aandachtstrekkers in de boekenkasten van Scheveningen.",
    ),
    (
        "pt",
        "O desenvolvimento da responsabilidade institucional depende da transparência das universidades \
         portuguesas. Inconstitucionalidade e anticonstitucionalissimamente são palavras compridas da \
         literatura brasileira. A informação sobre a educação e o paralelepípedo do espetáculo trouxe \
         felicidade e saudade aos quinquagésimos participantes.",
    ),
];

/// An FB2 book in `language` of many paragraphs of its sentences.
fn book(dir: &Path, language: &str, prose: &str) -> PathBuf {
    let paragraph = format!("<p>{prose}</p>");
    let fb2 = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><FictionBook><description><title-info><lang>{language}</lang>\
         </title-info></description><body><section><title><p>{language}</p></title>{}</section></body></FictionBook>",
        paragraph.repeat(40)
    );
    let path = dir.join(format!("{language}.fb2"));
    std::fs::write(&path, fb2).unwrap();
    path
}

/// A reader's folder with the pattern files shipped by paperust-hyphen.
fn card(name: &str, languages: &[&str]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("paperust-app-hyphen-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(paperust_app::HYPHEN_DIR)).unwrap();
    for language in languages {
        let file = format!("{language}.{}", paperust_app::HYPHEN_EXTENSION);
        let shipped = Path::new(env!("PAPERUST_HYPHEN_DIR")).join("patterns").join(&file);
        std::fs::copy(&shipped, root.join(paperust_app::HYPHEN_DIR).join(&file)).unwrap();
    }
    root
}

/// The pages of the book at `source`, laid out to its end with the pattern files of `patterns`.
fn pages(source: &BookSource, config: &RenderConfig, work: &Path, patterns: &CardPatterns, limit: u32) -> Vec<Page> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).unwrap();
    let measure = common::sized_measure(config.typesetting.shaper());
    let Ok(parser) = paperust_app::book::open_at(source, config.clone(), work, None, BookLimits::DEFAULT) else {
        return Vec::new();
    };
    let mut parser = parser.with_card_patterns(patterns);
    let mut pages = Vec::new();
    while parser.has_more_content() && (limit == 0 || pages.len() < limit as usize) {
        if !parser.parse_pages(&measure, &mut |page| pages.push(page), 50, &mut || false) {
            break;
        }
    }
    pages
}

/// The words of the pages with the pieces of every hyphenated word joined (the prose has no
/// hyphens of its own), and the number of lines that end with a piece.
fn words(pages: &[Page]) -> (Vec<String>, usize) {
    let mut words: Vec<String> = Vec::new();
    let mut pieces = 0;
    let mut joining = false;
    for page in pages {
        for (line, ..) in page.lines() {
            let count = line.words.len();
            for (index, word) in line.words.iter().enumerate() {
                let mut text = String::from_utf8_lossy(&word.text).into_owned();
                let piece = index + 1 == count && text.len() > 1 && text.ends_with('-');
                if piece {
                    text.pop();
                    pieces += 1;
                }
                match (joining, words.last_mut()) {
                    (true, Some(last)) => last.push_str(&text),
                    _ => words.push(text),
                }
                joining = piece;
            }
        }
    }
    (words, pieces)
}

#[test]
fn books_in_languages_from_the_card_hyphenate_with_the_same_words() {
    let languages: Vec<&str> = PROSE.iter().map(|(language, _)| *language).collect();
    let root = card("languages", &languages);
    let work = root.join("work");
    for (language, prose) in PROSE {
        let source = BookSource::file(book(&root, language, prose));
        let without = pages(&source, &config(), &work, &CardPatterns::none(), 0);
        // The X4 Pro: Dutch (64 KiB) is past what the C3 reads.
        let patterns = CardPatterns::in_folder(Arc::new(StdStorage), &root, &Profile::Full.limits());
        let with = pages(&source, &config(), &work, &patterns, 0);
        assert_eq!(patterns.take_lookups(), [format!("{language}={language}")], "{language}: the file was used");
        let ((plain, plain_pieces), (hyphenated, pieces)) = (words(&without), words(&with));
        assert_eq!(plain, hyphenated, "{language}: the words changed");
        println!(
            "{language}: {} pages ({} without the file), {pieces} lines end with a piece ({plain_pieces} without)",
            with.len(),
            without.len()
        );
        assert!(pieces > plain_pieces + 20, "{language}: {pieces} lines end with a piece, {plain_pieces} without");
        assert!(with.len() <= without.len(), "{language}: {} pages, {} without", with.len(), without.len());
        // Hyphenation off: no file is asked for, and the pages are those without the files.
        let off = RenderConfig { hyphenation: false, ..config() };
        let unhyphenated = pages(&source, &off, &work, &patterns, 0);
        assert!(patterns.take_lookups().is_empty());
        assert_eq!(unhyphenated, pages(&source, &off, &work, &CardPatterns::none(), 0));
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_book_whose_file_is_missing_or_damaged_breaks_at_explicit_hyphens_only() {
    let root = card("damaged", &["pl"]);
    let file = root.join(paperust_app::HYPHEN_DIR).join("pl.hyph");
    let mut bytes = std::fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x55;
    std::fs::write(&file, &bytes).unwrap();
    let work = root.join("work");
    let source = BookSource::file(book(&root, "pl", PROSE[0].1));
    let patterns = CardPatterns::in_folder(Arc::new(StdStorage), &root, &Profile::Lite.limits());
    let damaged = pages(&source, &config(), &work, &patterns, 0);
    assert_eq!(patterns.take_lookups(), ["pl=-pl"]);
    assert_eq!(damaged, pages(&source, &config(), &work, &CardPatterns::none(), 0));
    std::fs::remove_file(&file).unwrap();
    let patterns = CardPatterns::in_folder(Arc::new(StdStorage), &root, &Profile::Lite.limits());
    assert_eq!(pages(&source, &config(), &work, &patterns, 0), damaged);
    assert_eq!(patterns.take_lookups(), ["pl="]);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Every book of the corpus, its first pages laid out with every shipped pattern file on the
/// card: none finds a file, so the pattern files change none of their pages (the digests of the
/// other tests are those laid out without them).
#[test]
fn no_book_of_the_corpus_finds_a_pattern_file() {
    let shipped = ["da", "et", "lt", "nl", "pl", "pt", "sl"];
    let root = card("corpus", &shipped);
    let work = root.join("work");
    let generated = root.join("generated");
    std::fs::create_dir_all(&generated).unwrap();
    let testdata = common::testdata();
    let mut sources: Vec<(String, BookSource)> = Vec::new();
    for (name, path) in corpus::txt(&testdata, &generated).into_iter().chain(corpus::markdown(&testdata, &generated)) {
        sources.push((name, BookSource::file(path)));
    }
    for book in corpus::fb2(&testdata, &generated).into_iter().chain(corpus::html(&testdata, &generated)) {
        let source = book.source();
        sources.push((book.name, source));
    }
    assert!(sources.len() > 300, "{} books", sources.len());
    let patterns = CardPatterns::in_folder(Arc::new(StdStorage), &root, &Profile::Full.limits());
    let mut asked = Vec::new();
    for (name, source) in &sources {
        pages(source, &config(), &work, &patterns, 1);
        for lookup in patterns.take_lookups() {
            assert!(lookup.ends_with('='), "{name}: {lookup}");
            asked.push(lookup);
        }
    }
    asked.sort();
    asked.dedup();
    // Thai and the other languages without patterns ask, and find nothing.
    println!("languages asked for: {asked:?}");
    std::fs::remove_dir_all(&root).unwrap();
}
