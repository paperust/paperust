//! UTF-8 decoding and Unicode helpers for text layout.
//!
//! Book text is not guaranteed to be valid UTF-8, so decoding works on bytes and replaces broken
//! sequences the same way as the C++ firmware. Layout parity depends on this.

pub mod arabic;
mod nfc;
mod nfc_table;
pub mod thai;

pub use nfc::normalize_nfc;

/// Code point substituted for a broken sequence.
pub const REPLACEMENT: u32 = 0xFFFD;

/// Length of a UTF-8 sequence from its lead byte; 1 for an invalid lead byte.
const fn sequence_len(lead: u8) -> usize {
    if lead < 0x80 {
        1
    } else if lead >> 5 == 0x6 {
        2
    } else if lead >> 4 == 0xE {
        3
    } else if lead >> 3 == 0x1E {
        4
    } else {
        1
    }
}

/// Iterator over the code points of a byte string.
///
/// A broken sequence (bad continuation byte, overlong form, surrogate, value above U+10FFFF)
/// yields [`REPLACEMENT`] and consumes one byte. Iteration stops at a NUL byte, as C strings do.
#[derive(Debug, Clone)]
pub struct Codepoints<'a> {
    bytes: &'a [u8],
}

impl<'a> Codepoints<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// Bytes not consumed yet.
    pub fn rest(&self) -> &'a [u8] {
        self.bytes
    }
}

impl Iterator for Codepoints<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        let lead = *self.bytes.first()?;
        if lead == 0 {
            return None;
        }
        let len = sequence_len(lead);
        if len == 1 {
            self.bytes = &self.bytes[1..];
            return Some(if lead < 0x80 { u32::from(lead) } else { REPLACEMENT });
        }

        let broken = (1..len).any(|i| self.bytes.get(i).is_none_or(|byte| byte & 0xC0 != 0x80));
        if broken {
            self.bytes = &self.bytes[1..];
            return Some(REPLACEMENT);
        }

        let mut cp = u32::from(lead) & ((1 << (7 - len)) - 1);
        for byte in &self.bytes[1..len] {
            cp = (cp << 6) | u32::from(byte & 0x3F);
        }
        let overlong = (len == 2 && cp < 0x80) || (len == 3 && cp < 0x800) || (len == 4 && cp < 0x1_0000);
        if overlong || (0xD800..=0xDFFF).contains(&cp) || cp > 0x10_FFFF {
            self.bytes = &self.bytes[1..];
            return Some(REPLACEMENT);
        }

        self.bytes = &self.bytes[len..];
        Some(cp)
    }
}

/// Combining marks that are drawn over the previous base glyph instead of advancing.
pub const fn is_combining_mark(cp: u32) -> bool {
    matches!(cp, 0x0300..=0x036F | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Scripts of a text that need shaping, as `detectTextScripts` of the C++ renderer finds them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Scripts {
    pub arabic: bool,
    pub thai: bool,
}

impl Scripts {
    pub fn detect(text: &[u8]) -> Self {
        let mut scripts = Self::default();
        for cp in Codepoints::new(text) {
            scripts.arabic |= arabic::is_arabic_codepoint(cp);
            scripts.thai |= thai::is_thai_codepoint(cp);
            if scripts.arabic && scripts.thai {
                break;
            }
        }
        scripts
    }
}

/// Bytes of a sample examined by [`detect_language`]; the rest is ignored.
pub const LANGUAGE_SAMPLE_BYTES: usize = 4096;

/// Guesses the language of a text without markup from the letters of its first
/// [`LANGUAGE_SAMPLE_BYTES`] bytes of UTF-8: `ru` when Cyrillic letters outnumber Latin ones
/// (`uk` when the Ukrainian letters ї, і, є or ґ occur), `en` for Latin, `None` for anything
/// else. The result only selects hyphenation patterns, so a rough guess is enough.
pub fn detect_language(sample: &[u8]) -> Option<&'static str> {
    let sample = &sample[..sample.len().min(LANGUAGE_SAMPLE_BYTES)];
    let (mut latin, mut cyrillic, mut ukrainian) = (0u32, 0u32, false);
    for cp in Codepoints::new(sample) {
        match cp {
            0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F => latin += 1,
            0x400..=0x4FF => {
                cyrillic += 1;
                // Ґґ, Єє, Іі, Її: letters Russian does not have.
                ukrainian |= matches!(cp, 0x490 | 0x491 | 0x404 | 0x454 | 0x406 | 0x456 | 0x407 | 0x457);
            }
            _ => {}
        }
    }
    if cyrillic > latin {
        Some(if ukrainian { "uk" } else { "ru" })
    } else if latin > 0 {
        Some("en")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_language_of_a_sample() {
        assert_eq!(detect_language("Жили-были дед да баба.".as_bytes()), Some("ru"));
        assert_eq!(detect_language("Реве та стогне Дніпр широкий, їх є".as_bytes()), Some("uk"));
        assert_eq!(detect_language(b"Once upon a time"), Some("en"));
        assert_eq!(detect_language("Глава 1. Chapter One — дом, где жил кот".as_bytes()), Some("ru"));
        assert_eq!(detect_language("1234 — !?".as_bytes()), None);
        assert_eq!(detect_language("東京は日本の首都です".as_bytes()), None);
        assert_eq!(detect_language(b""), None);
        assert_eq!(detect_language(&[0xFF, 0xFE, 0x80]), None, "broken bytes are not letters");
    }

    #[test]
    fn looks_only_at_the_start_of_the_sample() {
        let mut sample = "word ".repeat(LANGUAGE_SAMPLE_BYTES / 5).into_bytes();
        sample.extend("слово ".repeat(10_000).as_bytes());
        assert_eq!(detect_language(&sample), Some("en"));
    }

    fn decode(bytes: &[u8]) -> Vec<u32> {
        Codepoints::new(bytes).collect()
    }

    #[test]
    fn decodes_valid_text_like_std() {
        let text = "Aя€😀 e\u{301}";
        assert_eq!(decode(text.as_bytes()), text.chars().map(u32::from).collect::<Vec<_>>());
    }

    #[test]
    fn broken_sequences_cost_one_byte() {
        // Truncated two-byte sequence, then a lone continuation byte.
        assert_eq!(decode(b"a\xC3b"), [0x61, REPLACEMENT, 0x62]);
        assert_eq!(decode(b"\x80x"), [REPLACEMENT, 0x78]);
        // Truncated three-byte sequence at the end: the lead and the continuation are replaced.
        assert_eq!(decode(b"\xE2\x82"), [REPLACEMENT, REPLACEMENT]);
    }

    #[test]
    fn rejects_overlong_surrogates_and_out_of_range() {
        assert_eq!(decode(b"\xC0\x80"), [REPLACEMENT, REPLACEMENT]);
        assert_eq!(decode(b"\xED\xA0\x80"), [REPLACEMENT, REPLACEMENT, REPLACEMENT]);
        assert_eq!(decode(b"\xF4\x90\x80\x80"), [REPLACEMENT; 4]);
    }

    #[test]
    fn stops_at_nul() {
        let mut codepoints = Codepoints::new(b"ab\0cd");
        assert_eq!(codepoints.by_ref().collect::<Vec<_>>(), [0x61, 0x62]);
        assert_eq!(codepoints.rest(), b"\0cd");
    }

    #[test]
    fn combining_ranges() {
        assert!(is_combining_mark(0x0301));
        assert!(!is_combining_mark(0x02FF));
        assert!(is_combining_mark(0xFE2F));
    }
}
