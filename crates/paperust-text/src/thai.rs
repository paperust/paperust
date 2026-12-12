//! Thai shaping: grapheme clusters with mark positions, and cluster boundaries for line
//! breaking. Port of `lib/ThaiShaper` of the C++ firmware.
//!
//! Thai needs reordering only in the sense that a cluster is collected first and laid out
//! after: leading vowels (เ แ โ ใ ไ) come first in the cluster, marks above and below the base
//! consonant take no advance.

use crate::Codepoints;

/// Kind of a Thai character, for positioning and cluster building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharType {
    NonThai,
    /// Base consonant (ก-ฮ).
    Consonant,
    /// Vowel shown before the consonant it follows in the text (เ แ โ ใ ไ).
    LeadingVowel,
    /// Vowel above the consonant (ั ิ ี ึ ื ็).
    AboveVowel,
    /// Vowel below the consonant (ุ ู ฺ).
    BelowVowel,
    /// Vowel after the consonant (ะ า ำ ๅ).
    FollowVowel,
    /// Tone mark (่ ้ ๊ ๋).
    ToneMark,
    /// Nikhahit (ํ).
    Nikhahit,
    /// Thanthakhat (์) and yamakkan (๎).
    Yamakkan,
    /// Thai digit (๐-๙).
    Digit,
    /// Thai punctuation and anything else of the block.
    Symbol,
}

/// True for the Thai block, U+0E00..=U+0E7F.
pub const fn is_thai_codepoint(cp: u32) -> bool {
    matches!(cp, 0x0E00..=0x0E7F)
}

pub fn char_type(cp: u32) -> CharType {
    match cp {
        _ if !is_thai_codepoint(cp) => CharType::NonThai,
        0x0E01..=0x0E2E => CharType::Consonant,
        0x0E40..=0x0E44 => CharType::LeadingVowel,
        0x0E31 | 0x0E34..=0x0E37 | 0x0E47 => CharType::AboveVowel,
        0x0E38..=0x0E3A => CharType::BelowVowel,
        0x0E48..=0x0E4B => CharType::ToneMark,
        0x0E30 | 0x0E32 | 0x0E33 | 0x0E45 => CharType::FollowVowel,
        0x0E4D => CharType::Nikhahit,
        0x0E4C | 0x0E4E => CharType::Yamakkan,
        0x0E50..=0x0E59 => CharType::Digit,
        _ => CharType::Symbol,
    }
}

/// True for the marks that attach to a base consonant.
pub fn is_combining(cp: u32) -> bool {
    matches!(char_type(cp), CharType::AboveVowel | CharType::BelowVowel | CharType::ToneMark)
        || matches!(cp, 0x0E4C..=0x0E4E)
}

/// True if the text has a Thai character.
pub fn contains_thai(text: &[u8]) -> bool {
    Codepoints::new(text).any(is_thai_codepoint)
}

/// Vertical offsets of marks, in the units of a 26-pixel font; negative is up.
pub mod offset {
    pub const ABOVE_VOWEL: i8 = -2;
    /// Tone mark over an above vowel.
    pub const TONE_MARK: i8 = -4;
    /// Tone mark with no above vowel: where the vowel would be.
    pub const TONE_MARK_ALONE: i8 = -2;
    pub const BELOW_VOWEL: i8 = 3;
    /// Horizontal shift of marks over tall consonants (ป ฝ ฟ ฬ); none for the fonts in use.
    pub const ASCENDER_X_SHIFT: i8 = 0;
}

/// A glyph of a cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionedGlyph {
    pub codepoint: u32,
    pub x_offset: i8,
    pub y_offset: i8,
    /// Drawn at the base position without moving the cursor.
    pub zero_advance: bool,
}

impl PositionedGlyph {
    const fn plain(codepoint: u32) -> Self {
        Self { codepoint, x_offset: 0, y_offset: 0, zero_advance: false }
    }

    const fn mark(codepoint: u32, x_offset: i8, y_offset: i8) -> Self {
        Self { codepoint, x_offset, y_offset, zero_advance: true }
    }
}

/// A grapheme cluster: the glyphs in drawing order.
pub type Cluster = Vec<PositionedGlyph>;

/// Consonants with a tall ascender.
fn is_ascender_consonant(cp: u32) -> bool {
    matches!(cp, 0x0E1B | 0x0E1D | 0x0E1F | 0x0E2C)
}

/// The next code point and the bytes after it.
fn next(text: &[u8]) -> Option<(u32, &[u8])> {
    let mut codepoints = Codepoints::new(text);
    codepoints.next().map(|cp| (cp, codepoints.rest()))
}

/// Splits a text into clusters. A NUL byte ends the text, as in C.
pub fn build_clusters(text: &[u8]) -> Vec<Cluster> {
    let mut clusters = Vec::new();
    let mut rest = text;
    while rest.first().is_some_and(|byte| *byte != 0) {
        let (cluster, after) = build_next_cluster(rest);
        rest = after;
        if !cluster.is_empty() {
            clusters.push(cluster);
        }
    }
    clusters
}

/// Builds the cluster at the start of a text and returns it with the bytes after it.
pub fn build_next_cluster(text: &[u8]) -> (Cluster, &[u8]) {
    let Some((first, after_first)) = next(text) else { return (Vec::new(), text) };
    if !is_thai_codepoint(first) {
        return (vec![PositionedGlyph::plain(first)], after_first);
    }

    let (mut leading, mut base, mut above, mut below, mut tone, mut follow, mut thanthakhat) = (0, 0, 0, 0, 0, 0, 0);
    let mut rest = text;
    while let Some((cp, after)) = next(rest) {
        if !is_thai_codepoint(cp) {
            break;
        }
        let slot = match char_type(cp) {
            CharType::LeadingVowel => {
                if leading != 0 || base != 0 {
                    break;
                }
                &mut leading
            }
            CharType::Consonant => &mut base,
            CharType::AboveVowel => &mut above,
            CharType::BelowVowel => &mut below,
            CharType::ToneMark => &mut tone,
            CharType::FollowVowel => {
                if follow != 0 {
                    break;
                }
                follow = cp;
                rest = after;
                // A follow vowel ends the syllable.
                break;
            }
            CharType::Nikhahit | CharType::Yamakkan => &mut thanthakhat,
            CharType::Digit | CharType::Symbol => {
                if leading == 0 && base == 0 {
                    // A digit or a symbol is a cluster of its own.
                    return (vec![PositionedGlyph::plain(cp)], after);
                }
                break;
            }
            CharType::NonThai => break,
        };
        if *slot != 0 {
            break;
        }
        *slot = cp;
        rest = after;
    }

    let mut cluster = Vec::new();
    if leading != 0 {
        cluster.push(PositionedGlyph::plain(leading));
    }
    if base != 0 {
        cluster.push(PositionedGlyph::plain(base));
        let shift = if is_ascender_consonant(base) { offset::ASCENDER_X_SHIFT } else { 0 };
        if above != 0 {
            cluster.push(PositionedGlyph::mark(above, shift, offset::ABOVE_VOWEL));
        }
        if below != 0 {
            cluster.push(PositionedGlyph::mark(below, 0, offset::BELOW_VOWEL));
        }
        if tone != 0 {
            let y = if above != 0 { offset::TONE_MARK } else { offset::TONE_MARK_ALONE };
            cluster.push(PositionedGlyph::mark(tone, shift, y));
        }
        if thanthakhat != 0 {
            let y = if tone != 0 {
                offset::TONE_MARK - 2
            } else if above != 0 {
                offset::TONE_MARK
            } else {
                offset::TONE_MARK_ALONE
            };
            cluster.push(PositionedGlyph::mark(thanthakhat, 0, y));
        }
    }
    if follow != 0 {
        cluster.push(PositionedGlyph::plain(follow));
    }
    (cluster, rest)
}

/// Byte offset of the end of the cluster that starts at `start`: a leading vowel with the
/// character after it, then every mark and follow vowel. `start` itself at the end of the text.
pub fn next_cluster_boundary(text: &[u8], start: usize) -> usize {
    let Some(tail) = text.get(start..).filter(|tail| tail.first().is_some_and(|byte| *byte != 0)) else {
        return start;
    };
    let Some((cp, mut rest)) = next(tail) else { return start };
    if is_thai_codepoint(cp) {
        if char_type(cp) == CharType::LeadingVowel
            && let Some((_, after)) = next(rest)
        {
            rest = after;
        }
        while let Some((cp, after)) = next(rest) {
            let attaches = matches!(
                char_type(cp),
                CharType::AboveVowel
                    | CharType::BelowVowel
                    | CharType::ToneMark
                    | CharType::Nikhahit
                    | CharType::Yamakkan
                    | CharType::FollowVowel
            );
            if !attaches {
                break;
            }
            rest = after;
        }
    }
    text.len() - rest.len()
}

/// Longest text [`segment_words`] looks at, as the static buffer of the C++ firmware.
pub const MAX_SEGMENT_TEXT_BYTES: usize = 511;
/// Most segments [`segment_words`] returns.
pub const MAX_SEGMENTS: usize = 128;

/// Splits a text into clusters and single whitespace characters, for line breaking. Only the
/// first [`MAX_SEGMENT_TEXT_BYTES`] bytes and [`MAX_SEGMENTS`] segments are kept.
pub fn segment_words(text: &[u8]) -> Vec<&[u8]> {
    let end = text.iter().position(|byte| *byte == 0).unwrap_or(text.len()).min(MAX_SEGMENT_TEXT_BYTES);
    let text = &text[..end];
    let mut segments = Vec::new();
    let mut offset = 0;
    while offset < text.len() && segments.len() < MAX_SEGMENTS {
        if matches!(text[offset], b' ' | b'\n' | b'\t') {
            segments.push(&text[offset..=offset]);
            offset += 1;
            continue;
        }
        let mut boundary = next_cluster_boundary(text, offset);
        if boundary <= offset {
            boundary = offset + 1;
            while boundary < text.len() && text[boundary] & 0xC0 == 0x80 {
                boundary += 1;
            }
        }
        segments.push(&text[offset..boundary]);
        offset = boundary;
    }
    segments
}

#[cfg(test)]
mod tests {
    //! The cases of `test/unit/thaishaper/ThaiShaperTest.cpp`.
    use super::*;

    #[test]
    fn classifies_characters() {
        let cases = [
            (0x0E01, CharType::Consonant),
            (0x0E2E, CharType::Consonant),
            (0x0E40, CharType::LeadingVowel),
            (0x0E34, CharType::AboveVowel),
            (0x0E47, CharType::AboveVowel),
            (0x0E38, CharType::BelowVowel),
            (0x0E32, CharType::FollowVowel),
            (0x0E48, CharType::ToneMark),
            (0x0E4D, CharType::Nikhahit),
            (0x0E4C, CharType::Yamakkan),
            (0x0E50, CharType::Digit),
            (0x0E2F, CharType::Symbol),
            (0x41, CharType::NonThai),
            (0x0E80, CharType::NonThai),
            (0x0DFF, CharType::NonThai),
            (0x0E7F, CharType::Symbol),
        ];
        for (cp, expected) in cases {
            assert_eq!(char_type(cp), expected, "U+{cp:04X}");
        }
    }

    #[test]
    fn knows_combining_marks() {
        for cp in [0x0E34, 0x0E38, 0x0E48, 0x0E4C, 0x0E4D, 0x0E4E] {
            assert!(is_combining(cp), "U+{cp:04X}");
        }
        for cp in [0x0E01, 0x0E50, 0x41] {
            assert!(!is_combining(cp), "U+{cp:04X}");
        }
    }

    #[test]
    fn finds_thai() {
        assert!(!contains_thai(b""));
        assert!(!contains_thai(b"Hello"));
        assert!(contains_thai("ก".as_bytes()));
        assert!(contains_thai("Hello ก World".as_bytes()));
        assert!(!contains_thai("ب".as_bytes()));
    }

    #[test]
    fn builds_clusters() {
        assert!(build_clusters(b"").is_empty());

        let clusters = build_clusters("ก".as_bytes());
        assert_eq!(clusters, [vec![PositionedGlyph::plain(0x0E01)]]);

        let clusters = build_clusters("กิ".as_bytes());
        assert_eq!(clusters, [vec![PositionedGlyph::plain(0x0E01), PositionedGlyph::mark(0x0E34, 0, -2)]]);

        let clusters = build_clusters("กี่".as_bytes());
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].len(), 3);
        assert_eq!(clusters[0][2].y_offset, offset::TONE_MARK);
        assert!(clusters[0][2].y_offset < clusters[0][1].y_offset);

        let clusters = build_clusters("เก".as_bytes());
        assert_eq!(clusters, [vec![PositionedGlyph::plain(0x0E40), PositionedGlyph::plain(0x0E01)]]);

        let clusters = build_clusters("กุ".as_bytes());
        assert_eq!(clusters, [vec![PositionedGlyph::plain(0x0E01), PositionedGlyph::mark(0x0E38, 0, 3)]]);

        let clusters = build_clusters("ปิ่".as_bytes());
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0][1].x_offset, offset::ASCENDER_X_SHIFT);
        assert_eq!(clusters[0][2].x_offset, offset::ASCENDER_X_SHIFT);

        assert_eq!(build_clusters(b"A"), [vec![PositionedGlyph::plain(u32::from(b'A'))]]);
        assert_eq!(build_clusters("Aก".as_bytes()).len(), 2);
    }

    #[test]
    fn builds_longer_words() {
        // เกี่ยว: [เ ก ี ่] [ย] [ว].
        let clusters = build_clusters("เกี่ยว".as_bytes());
        let codepoints: Vec<Vec<u32>> =
            clusters.iter().map(|cluster| cluster.iter().map(|glyph| glyph.codepoint).collect()).collect();
        assert_eq!(codepoints, [vec![0x0E40, 0x0E01, 0x0E35, 0x0E48], vec![0x0E22], vec![0x0E27]]);
        // A follow vowel ends a cluster; a stray mark with no consonant is dropped.
        let clusters = build_clusters("กาิ".as_bytes());
        assert_eq!(clusters, [vec![PositionedGlyph::plain(0x0E01), PositionedGlyph::plain(0x0E32)]]);
        // Thanthakhat over a tone mark sits higher still.
        let clusters = build_clusters("ก่์".as_bytes());
        assert_eq!(clusters[0][2], PositionedGlyph::mark(0x0E4C, 0, offset::TONE_MARK - 2));
    }

    #[test]
    fn segments_words() {
        assert!(segment_words(b"").is_empty());
        assert_eq!(segment_words("กา".as_bytes()), ["กา".as_bytes()]);
        assert_eq!(segment_words("ก า".as_bytes()), ["ก".as_bytes(), b" ", "า".as_bytes()]);
        let long = "ก".repeat(200);
        let segments = segment_words(long.as_bytes());
        assert_eq!(segments.len(), MAX_SEGMENTS);
        // Broken bytes still advance.
        assert_eq!(segment_words(&[0xE0, 0xB8]), [&[0xE0][..], &[0xB8][..]]);
    }

    #[test]
    fn finds_cluster_boundaries() {
        assert_eq!(next_cluster_boundary("เก".as_bytes(), 0), 6);
        assert_eq!(next_cluster_boundary("กา".as_bytes(), 0), 6);
        assert_eq!(next_cluster_boundary(b"A", 0), 1);
        assert_eq!(next_cluster_boundary(b"A", 1), 1);
        assert_eq!(next_cluster_boundary(b"A", 5), 5);
    }
}
