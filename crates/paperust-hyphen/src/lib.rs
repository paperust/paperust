//! Hyphenation.
//!
//! A word can break at explicit hyphens and at the points found by Liang patterns of the book's
//! language. Port of `lib/Hyphenation` of the C++ firmware; the pattern tries come from the
//! `hypher` project and are exported from the C++ sources by `just oracle hyphen`.
//! `tests/breaks.rs` compares the results with the C++ library.

mod chars;
mod liang;

use chars::{Codepoint, collect_codepoints, is_alphabetic, is_explicit_hyphen, trim_punctuation_and_footnote};
use liang::Patterns;

/// Default minimum number of letters before and after a break.
const DEFAULT_MIN_PREFIX: usize = 2;
const DEFAULT_MIN_SUFFIX: usize = 2;

/// A point where a word may be broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Break {
    /// Byte offset of the first byte after the break.
    pub byte_offset: usize,
    /// True if a hyphen must be drawn at the end of the line; false if the word already has one.
    pub inserts_hyphen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
}

/// Patterns and rules of one language.
struct Language {
    tag: &'static str,
    trie: &'static [u8],
    script: Script,
    min_prefix: usize,
    min_suffix: usize,
}

macro_rules! trie {
    ($lang:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/hyphenation/", $lang, ".trie")).as_slice()
    };
}

const fn language(tag: &'static str, trie: &'static [u8], script: Script) -> Language {
    Language { tag, trie, script, min_prefix: DEFAULT_MIN_PREFIX, min_suffix: DEFAULT_MIN_SUFFIX }
}

static LANGUAGES: [Language; 7] = [
    Language { min_prefix: 3, min_suffix: 3, ..language("en", trie!("en"), Script::Latin) },
    language("fr", trie!("fr"), Script::Latin),
    language("de", trie!("de"), Script::Latin),
    language("ru", trie!("ru"), Script::Cyrillic),
    language("es", trie!("es"), Script::Latin),
    language("it", trie!("it"), Script::Latin),
    language("uk", trie!("uk"), Script::Cyrillic),
];

/// Three-letter ISO 639-2 codes and their two-letter equivalents.
const ISO_639: [(&str, &str); 9] = [
    ("eng", "en"),
    ("fra", "fr"),
    ("fre", "fr"),
    ("deu", "de"),
    ("ger", "de"),
    ("rus", "ru"),
    ("spa", "es"),
    ("ita", "it"),
    ("ukr", "uk"),
];

impl Language {
    fn is_letter(&self, cp: u32) -> bool {
        match self.script {
            Script::Latin => chars::is_latin_letter(cp),
            Script::Cyrillic => chars::is_cyrillic_letter(cp),
        }
    }

    fn to_lower(&self, cp: u32) -> u32 {
        match self.script {
            Script::Latin => chars::to_lower_latin(cp),
            Script::Cyrillic => chars::to_lower_cyrillic(cp),
        }
    }

    /// Indexes of the code points before which the patterns allow a break.
    fn break_indexes(&self, cps: &[Codepoint]) -> Vec<usize> {
        let Some(patterns) = Patterns::new(self.trie) else { return Vec::new() };
        liang::break_indexes(
            cps,
            &patterns,
            |cp| self.is_letter(cp),
            |cp| self.to_lower(cp),
            self.min_prefix,
            self.min_suffix,
        )
    }
}

/// Finds break points of words in one language, or with explicit hyphens only when the language
/// is unknown.
#[derive(Clone, Copy, Default)]
pub struct Hyphenator {
    language: Option<&'static Language>,
}

impl Hyphenator {
    /// A hyphenator without language patterns.
    pub const fn new() -> Self {
        Self { language: None }
    }

    /// Selects patterns by a language tag such as `en`, `en-US`, `rus` or `DE_at`. An unknown or
    /// empty tag selects no patterns.
    pub fn for_language(tag: &str) -> Self {
        let primary: String =
            tag.chars().take_while(|c| *c != '-' && *c != '_').map(|c| c.to_ascii_lowercase()).collect();
        let primary = ISO_639.iter().find(|(long, _)| *long == primary).map_or(primary.as_str(), |(_, short)| short);
        Self { language: LANGUAGES.iter().find(|language| language.tag == primary) }
    }

    /// The two-letter tag of the selected language.
    pub fn language(&self) -> Option<&'static str> {
        self.language.map(|language| language.tag)
    }

    /// Break points of a word in ascending order.
    ///
    /// With `include_fallback`, a word without any break point may be broken between any two
    /// code points that respect the minimum prefix and suffix; the layout uses this for words
    /// wider than the line.
    pub fn break_offsets(&self, word: &[u8], include_fallback: bool) -> Vec<Break> {
        if word.is_empty() {
            return Vec::new();
        }
        let mut cps = collect_codepoints(word);
        trim_punctuation_and_footnote(&mut cps);
        let offset_at = |index: usize| cps.get(index).or(cps.last()).map_or(0, |cp| cp.byte_offset);

        // A hyphen between two letters is a break point; a soft hyphen needs a visible one.
        let mut breaks: Vec<Break> = (1..cps.len().saturating_sub(1))
            .filter(|&i| {
                is_explicit_hyphen(cps[i].value) && is_alphabetic(cps[i - 1].value) && is_alphabetic(cps[i + 1].value)
            })
            .map(|i| Break { byte_offset: cps[i + 1].byte_offset, inserts_hyphen: cps[i].value == chars::SOFT_HYPHEN })
            .collect();

        if !breaks.is_empty() {
            let Some(language) = self.language else { return breaks };
            // Patterns also apply to the segments between the explicit hyphens.
            let mut segment_start = 0;
            for i in 0..=cps.len() {
                if i == cps.len() || is_explicit_hyphen(cps[i].value) {
                    for index in language.break_indexes(&cps[segment_start..i]) {
                        breaks.push(Break { byte_offset: offset_at(segment_start + index), inserts_hyphen: true });
                    }
                    segment_start = i + 1;
                }
            }
            // Stable sort and dedup keep the explicit break when both kinds meet at one offset.
            breaks.sort_by_key(|info| info.byte_offset);
            breaks.dedup_by_key(|info| info.byte_offset);
            return breaks;
        }

        let mut indexes = self.language.map(|language| language.break_indexes(&cps)).unwrap_or_default();
        if include_fallback && indexes.is_empty() {
            let (min_prefix, min_suffix) = self.language.map_or((DEFAULT_MIN_PREFIX, DEFAULT_MIN_SUFFIX), |language| {
                (language.min_prefix, language.min_suffix)
            });
            indexes = (min_prefix..).take_while(|index| index + min_suffix <= cps.len()).collect();
        }
        indexes.into_iter().map(|index| Break { byte_offset: offset_at(index), inserts_hyphen: true }).collect()
    }
}
