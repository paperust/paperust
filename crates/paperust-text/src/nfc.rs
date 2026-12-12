//! Canonical composition (NFC) for Latin, Greek and Cyrillic text.
//!
//! Books often store accented letters as a base letter plus a combining mark. The fonts have
//! glyphs for the composed forms, so words are composed before layout. Port of
//! `utf8NormalizeNfc` of the C++ firmware; `tests/nfc.rs` compares the results.

use crate::nfc_table::NFC_TABLE;

/// Decodes one code point starting at `pos`. A malformed sequence yields `?` and consumes one
/// byte, so the result never grows beyond the input.
fn decode(bytes: &[u8], pos: &mut usize) -> u32 {
    let lead = bytes[*pos];
    if lead < 0x80 {
        *pos += 1;
        return u32::from(lead);
    }
    let (len, mut cp) = match lead {
        0xC2..=0xDF => (2, u32::from(lead & 0x1F)),
        0xE0..=0xEF => (3, u32::from(lead & 0x0F)),
        0xF0..=0xF4 => (4, u32::from(lead & 0x07)),
        _ => (0, 0),
    };
    let sequence = if len == 0 { None } else { bytes.get(*pos..*pos + len) };
    let valid = sequence.is_some_and(|sequence| {
        let second = sequence[1];
        sequence[1..].iter().all(|byte| byte & 0xC0 == 0x80)
            // Overlong forms, surrogates and values above U+10FFFF.
            && !matches!((lead, second), (0xE0, ..0xA0) | (0xED, 0xA0..) | (0xF0, ..0x90) | (0xF4, 0x90..))
    });
    if !valid {
        *pos += 1;
        return u32::from(b'?');
    }
    for byte in &bytes[*pos + 1..*pos + len] {
        cp = (cp << 6) | u32::from(byte & 0x3F);
    }
    *pos += len;
    cp
}

fn compose(base: u32, combining: u32) -> Option<u32> {
    let key = (u16::try_from(base).ok()?, u16::try_from(combining).ok()?);
    let index = NFC_TABLE.binary_search_by_key(&key, |(base, combining, _)| (*base, *combining)).ok()?;
    Some(u32::from(NFC_TABLE[index].2))
}

fn is_combining_mark(cp: u32) -> bool {
    matches!(cp, 0x0300..=0x036F | 0x0483..=0x0489 | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF)
}

/// Composes base letters with the combining marks that follow them, in place. Malformed UTF-8
/// becomes `?`; text after a NUL byte is dropped.
pub fn normalize_nfc(text: &mut Vec<u8>) {
    if text.is_ascii() {
        return;
    }
    let mut composed: Vec<u32> = Vec::with_capacity(text.len());
    let mut pos = 0;
    while pos < text.len() {
        let cp = decode(text, &mut pos);
        if cp == 0 {
            break;
        }
        if is_combining_mark(cp)
            && let Some(last) = composed.last_mut()
            && let Some(result) = compose(*last, cp)
        {
            *last = result;
            continue;
        }
        composed.push(cp);
    }

    text.clear();
    for cp in composed {
        // `decode` yields only valid scalar values, so the conversion cannot fail.
        let ch = char::from_u32(cp).unwrap_or('?');
        text.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normalized(text: &[u8]) -> Vec<u8> {
        let mut text = text.to_vec();
        normalize_nfc(&mut text);
        text
    }

    #[test]
    fn composes_marks_with_base_letters() {
        assert_eq!(normalized("cafe\u{301}".as_bytes()), "café".as_bytes());
        assert_eq!(normalized("и\u{306}".as_bytes()), "й".as_bytes());
        // Two marks compose one after another.
        assert_eq!(normalized("u\u{308}\u{301}".as_bytes()), "ǘ".as_bytes());
        // A mark without a composition stays.
        assert_eq!(normalized("q\u{301}".as_bytes()), "q\u{301}".as_bytes());
    }

    #[test]
    fn malformed_bytes_become_question_marks() {
        assert_eq!(normalized(b"\xC3 e\xCC\x81"), "? é".as_bytes());
        assert_eq!(normalized(b"\xED\xA0\x80"), b"???");
    }

    #[test]
    fn table_is_sorted_for_binary_search() {
        assert!(NFC_TABLE.windows(2).all(|pair| (pair[0].0, pair[0].1) < (pair[1].0, pair[1].1)));
    }
}
