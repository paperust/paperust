//! Character classes used by hyphenation.

use paperust_text::Codepoints;

pub const SOFT_HYPHEN: u32 = 0x00AD;

/// A code point of a word and the byte offset where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Codepoint {
    pub value: u32,
    pub byte_offset: usize,
}

pub fn to_lower_latin(cp: u32) -> u32 {
    match cp {
        0x41..=0x5A | 0x00C0..=0x00D6 | 0x00D8..=0x00DE => cp + 0x20,
        0x0152 => 0x0153, // Œ
        0x0178 => 0x00FF, // Ÿ
        0x1E9E => 0x00DF, // ẞ
        _ => cp,
    }
}

pub fn to_lower_cyrillic(cp: u32) -> u32 {
    match cp {
        0x0410..=0x042F => cp + 0x20,
        0x0400..=0x040F => cp + 0x50,
        0x0490 => 0x0491,
        _ => cp,
    }
}

pub fn is_latin_letter(cp: u32) -> bool {
    matches!(cp,
        0x41..=0x5A | 0x61..=0x7A
        | 0x00C0..=0x00D6 | 0x00D8..=0x00F6 | 0x00F8..=0x00FF
        | 0x0152 | 0x0153 | 0x0178 | 0x1E9E)
}

pub fn is_cyrillic_letter(cp: u32) -> bool {
    (0x0400..=0x052F).contains(&cp)
}

pub fn is_alphabetic(cp: u32) -> bool {
    is_latin_letter(cp) || is_cyrillic_letter(cp)
}

fn is_punctuation(cp: u32) -> bool {
    matches!(
        char::from_u32(cp),
        Some(
            '-' | '.'
                | ','
                | '!'
                | '?'
                | ';'
                | ':'
                | '"'
                | '\''
                | ')'
                | '('
                | '«'
                | '»'
                | '‘'
                | '’'
                | '‚'
                | '“'
                | '”'
                | '„'
                | '\u{A0}'
                | '{'
                | '}'
                | '['
                | ']'
                | '/'
                | '‹'
                | '›'
                | '…'
        )
    )
}

fn is_ascii_digit(cp: u32) -> bool {
    (0x30..=0x39).contains(&cp)
}

/// Hyphens, dashes and a few other separators that allow a break after them.
pub fn is_explicit_hyphen(cp: u32) -> bool {
    matches!(
        cp,
        0x2D | SOFT_HYPHEN | 0x058A | 0x2010
            ..=0x2015
                | 0x2043
                | 0x207B
                | 0x208B
                | 0x2212
                | 0x2E17
                | 0x2E3A
                | 0x2E3B
                | 0xFE58
                | 0xFE63
                | 0xFF0D
                | 0x5F
                | 0x2026
    )
}

/// Removes punctuation around a word and a trailing footnote reference such as `[12]`.
/// Square brackets count as punctuation, so `note[3]` becomes `note[3`.
pub fn trim_punctuation_and_footnote(cps: &mut Vec<Codepoint>) {
    if cps.len() >= 3 {
        // `end` and `pos` are exclusive bounds: `end` is past the last non-punctuation code
        // point, `pos` past the last one that is not a trailing digit.
        let end = cps.iter().rposition(|cp| !is_punctuation(cp.value)).map_or(0, |i| i + 1);
        let pos = cps[..end].iter().rposition(|cp| !is_ascii_digit(cp.value)).map_or(0, |i| i + 1);
        // A reference needs at least two digits, as in the C++ firmware.
        if end - pos >= 2 && pos > 0 && cps[pos - 1].value == u32::from(b'[') {
            cps.truncate(pos - 1);
        }
    }

    let first = cps.iter().position(|cp| !is_punctuation(cp.value)).unwrap_or(cps.len());
    cps.drain(..first);
    while cps.last().is_some_and(|cp| is_punctuation(cp.value)) {
        cps.pop();
    }
}

/// Composes a Latin base letter with a combining mark, for the marks that occur in the
/// supported languages.
fn compose(base: u32, combining: u32) -> Option<u32> {
    let base = char::from_u32(base)?;
    let composed = match combining {
        0x0300 => match base {
            'A' => 'À',
            'E' => 'È',
            'I' => 'Ì',
            'O' => 'Ò',
            'U' => 'Ù',
            'a' => 'à',
            'e' => 'è',
            'i' => 'ì',
            'o' => 'ò',
            'u' => 'ù',
            _ => return None,
        },
        0x0301 => match base {
            'A' => 'Á',
            'E' => 'É',
            'I' => 'Í',
            'O' => 'Ó',
            'U' => 'Ú',
            'Y' => 'Ý',
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ó',
            'u' => 'ú',
            'y' => 'ý',
            _ => return None,
        },
        0x0302 => match base {
            'A' => 'Â',
            'E' => 'Ê',
            'I' => 'Î',
            'O' => 'Ô',
            'U' => 'Û',
            'a' => 'â',
            'e' => 'ê',
            'i' => 'î',
            'o' => 'ô',
            'u' => 'û',
            _ => return None,
        },
        0x0303 => match base {
            'A' => 'Ã',
            'N' => 'Ñ',
            'O' => 'Õ',
            'a' => 'ã',
            'n' => 'ñ',
            'o' => 'õ',
            _ => return None,
        },
        0x0308 => match base {
            'A' => 'Ä',
            'E' => 'Ë',
            'I' => 'Ï',
            'O' => 'Ö',
            'U' => 'Ü',
            'a' => 'ä',
            'e' => 'ë',
            'i' => 'ï',
            'o' => 'ö',
            'u' => 'ü',
            'y' => 'ÿ',
            _ => return None,
        },
        0x0327 => match base {
            'C' => 'Ç',
            'c' => 'ç',
            _ => return None,
        },
        _ => return None,
    };
    Some(u32::from(composed))
}

/// Decodes a word into code points, composing base letters with combining marks so that
/// decomposed text matches the patterns.
pub fn collect_codepoints(word: &[u8]) -> Vec<Codepoint> {
    let mut cps: Vec<Codepoint> = Vec::with_capacity(word.len());
    let mut iter = Codepoints::new(word);
    loop {
        let byte_offset = word.len() - iter.rest().len();
        let Some(value) = iter.next() else { break };
        if (0x0300..=0x036F).contains(&value)
            && let Some(last) = cps.last_mut()
            && let Some(composed) = compose(last.value, value)
        {
            last.value = composed;
            continue;
        }
        cps.push(Codepoint { value, byte_offset });
    }
    cps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(cps: &[Codepoint]) -> String {
        cps.iter().filter_map(|cp| char::from_u32(cp.value)).collect()
    }

    fn trimmed(word: &str) -> String {
        let mut cps = collect_codepoints(word.as_bytes());
        trim_punctuation_and_footnote(&mut cps);
        text(&cps)
    }

    #[test]
    fn trims_punctuation_and_footnotes() {
        assert_eq!(trimmed("\"word,\""), "word");
        assert_eq!(trimmed("word[12]."), "word");
        assert_eq!(trimmed("a[b]"), "a[b");
        assert_eq!(trimmed("[12]"), "");
        assert_eq!(trimmed("x[1"), "x[1");
        assert_eq!(trimmed("note[3],"), "note[3");
    }

    #[test]
    fn composes_decomposed_letters() {
        let cps = collect_codepoints("cafe\u{301}s".as_bytes());
        assert_eq!(text(&cps), "cafés");
        // The offset of the following letter still points into the original bytes.
        assert_eq!(cps[4].byte_offset, 6);
    }
}
