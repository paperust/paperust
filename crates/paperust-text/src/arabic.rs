//! Arabic shaping: contextual forms, Lam-Alef ligatures and a simplified bidi reordering into
//! visual order. Port of `lib/ArabicShaper` of the C++ firmware.

/// How a character joins its neighbours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoiningType {
    NonJoining,
    /// Joins only the character before it (Alef, Dal, Thal, Ra, Zain, Waw, Teh Marbuta).
    RightJoining,
    /// Joins on both sides.
    DualJoining,
    /// Diacritics: they do not break joining.
    Transparent,
}

/// True for the Arabic blocks: Arabic, Arabic Supplement and the presentation forms (without
/// U+FEFF, the byte order mark).
pub const fn is_arabic_codepoint(cp: u32) -> bool {
    matches!(cp, 0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE)
}

pub const fn is_diacritic(cp: u32) -> bool {
    matches!(cp, 0x064B..=0x065F | 0x0670)
}

pub const fn is_base_char(cp: u32) -> bool {
    matches!(cp, 0x0621..=0x064A) && !is_diacritic(cp)
}

pub const fn joining_type(cp: u32) -> JoiningType {
    if is_diacritic(cp) {
        return JoiningType::Transparent;
    }
    match cp {
        0x0622 | 0x0623 | 0x0624 | 0x0625 | 0x0627 | 0x0629 | 0x062F | 0x0630 | 0x0631 | 0x0632 | 0x0648 => {
            JoiningType::RightJoining
        }
        // Lam-Alef ligatures.
        0xFEF5..=0xFEFC => JoiningType::RightJoining,
        0x0621 => JoiningType::NonJoining,
        _ if is_base_char(cp) => JoiningType::DualJoining,
        _ => JoiningType::NonJoining,
    }
}

/// Base letter and its isolated, final, initial and medial forms; 0 for a form it lacks.
const FORMS: [[u16; 5]; 37] = [
    [0x0621, 0xFE80, 0x0000, 0x0000, 0x0000],
    [0x0622, 0xFE81, 0xFE82, 0x0000, 0x0000],
    [0x0623, 0xFE83, 0xFE84, 0x0000, 0x0000],
    [0x0624, 0xFE85, 0xFE86, 0x0000, 0x0000],
    [0x0625, 0xFE87, 0xFE88, 0x0000, 0x0000],
    [0x0626, 0xFE89, 0xFE8A, 0xFE8B, 0xFE8C],
    [0x0627, 0xFE8D, 0xFE8E, 0x0000, 0x0000],
    [0x0628, 0xFE8F, 0xFE90, 0xFE91, 0xFE92],
    [0x0629, 0xFE93, 0xFE94, 0x0000, 0x0000],
    [0x062A, 0xFE95, 0xFE96, 0xFE97, 0xFE98],
    [0x062B, 0xFE99, 0xFE9A, 0xFE9B, 0xFE9C],
    [0x062C, 0xFE9D, 0xFE9E, 0xFE9F, 0xFEA0],
    [0x062D, 0xFEA1, 0xFEA2, 0xFEA3, 0xFEA4],
    [0x062E, 0xFEA5, 0xFEA6, 0xFEA7, 0xFEA8],
    [0x062F, 0xFEA9, 0xFEAA, 0x0000, 0x0000],
    [0x0630, 0xFEAB, 0xFEAC, 0x0000, 0x0000],
    [0x0631, 0xFEAD, 0xFEAE, 0x0000, 0x0000],
    [0x0632, 0xFEAF, 0xFEB0, 0x0000, 0x0000],
    [0x0633, 0xFEB1, 0xFEB2, 0xFEB3, 0xFEB4],
    [0x0634, 0xFEB5, 0xFEB6, 0xFEB7, 0xFEB8],
    [0x0635, 0xFEB9, 0xFEBA, 0xFEBB, 0xFEBC],
    [0x0636, 0xFEBD, 0xFEBE, 0xFEBF, 0xFEC0],
    [0x0637, 0xFEC1, 0xFEC2, 0xFEC3, 0xFEC4],
    [0x0638, 0xFEC5, 0xFEC6, 0xFEC7, 0xFEC8],
    [0x0639, 0xFEC9, 0xFECA, 0xFECB, 0xFECC],
    [0x063A, 0xFECD, 0xFECE, 0xFECF, 0xFED0],
    // Tatweel (kashida).
    [0x0640, 0x0640, 0x0640, 0x0640, 0x0640],
    [0x0641, 0xFED1, 0xFED2, 0xFED3, 0xFED4],
    [0x0642, 0xFED5, 0xFED6, 0xFED7, 0xFED8],
    [0x0643, 0xFED9, 0xFEDA, 0xFEDB, 0xFEDC],
    [0x0644, 0xFEDD, 0xFEDE, 0xFEDF, 0xFEE0],
    [0x0645, 0xFEE1, 0xFEE2, 0xFEE3, 0xFEE4],
    [0x0646, 0xFEE5, 0xFEE6, 0xFEE7, 0xFEE8],
    [0x0647, 0xFEE9, 0xFEEA, 0xFEEB, 0xFEEC],
    [0x0648, 0xFEED, 0xFEEE, 0x0000, 0x0000],
    [0x0649, 0xFEEF, 0xFEF0, 0x0000, 0x0000],
    [0x064A, 0xFEF1, 0xFEF2, 0xFEF3, 0xFEF4],
];

/// Alef variant and the isolated and final forms of its ligature with Lam.
const LAM_ALEF: [[u16; 3]; 4] =
    [[0x0622, 0xFEF5, 0xFEF6], [0x0623, 0xFEF7, 0xFEF8], [0x0625, 0xFEF9, 0xFEFA], [0x0627, 0xFEFB, 0xFEFC]];

/// The form of a letter between neighbours that join it (`prev_joins`) and that it joins
/// (`next_joins`); the letter itself when it has no forms.
pub fn contextual_form(cp: u32, prev_joins: bool, next_joins: bool) -> u32 {
    let Some(&[_, isolated, final_, initial, medial]) = FORMS.iter().find(|entry| u32::from(entry[0]) == cp) else {
        return cp;
    };
    let form = if prev_joins && next_joins && medial != 0 {
        medial
    } else if prev_joins && final_ != 0 {
        final_
    } else if next_joins && initial != 0 {
        initial
    } else if isolated != 0 {
        isolated
    } else {
        return cp;
    };
    u32::from(form)
}

/// The Lam-Alef ligature for an Alef variant, final when the character before Lam joins it;
/// `None` for another character.
pub fn lam_alef_ligature(alef: u32, prev_joins: bool) -> Option<u32> {
    LAM_ALEF
        .iter()
        .find(|entry| u32::from(entry[0]) == alef)
        .map(|entry| u32::from(if prev_joins { entry[2] } else { entry[1] }))
}

const fn joins_to_left(joining: JoiningType) -> bool {
    matches!(joining, JoiningType::DualJoining)
}

const fn joins_to_right(joining: JoiningType) -> bool {
    matches!(joining, JoiningType::DualJoining | JoiningType::RightJoining)
}

/// The mirrored glyph of a bracket or a quote drawn right to left.
const fn bidi_mirror(cp: u32) -> u32 {
    match cp {
        0x28 => 0x29,
        0x29 => 0x28,
        0x5B => 0x5D,
        0x5D => 0x5B,
        0x7B => 0x7D,
        0x7D => 0x7B,
        0x3C => 0x3E,
        0x3E => 0x3C,
        0xAB => 0xBB,
        0xBB => 0xAB,
        0x2039 => 0x203A,
        0x203A => 0x2039,
        _ => cp,
    }
}

/// The UTF-8 decoder of the C++ shaper, which differs from [`crate::Codepoints`]: a broken
/// continuation skips the bytes read so far, and overlong forms and surrogates are accepted.
/// The end of the slice acts as a NUL byte.
fn decode(text: &[u8]) -> Vec<u32> {
    let mut codepoints = Vec::new();
    let mut at = 0;
    while let Some(&lead) = text.get(at) {
        if lead == 0 {
            break;
        }
        let (mut cp, len) = match lead {
            0x00..=0x7F => (u32::from(lead), 1),
            _ if lead >> 5 == 0x6 => (u32::from(lead & 0x1F), 2),
            _ if lead >> 4 == 0xE => (u32::from(lead & 0x0F), 3),
            _ if lead >> 3 == 0x1E => (u32::from(lead & 0x07), 4),
            _ => {
                at += 1;
                codepoints.push(crate::REPLACEMENT);
                continue;
            }
        };
        let mut broken = None;
        for i in 1..len {
            match text.get(at + i) {
                Some(byte) if byte & 0xC0 == 0x80 => cp = (cp << 6) | u32::from(byte & 0x3F),
                _ => {
                    broken = Some(i);
                    break;
                }
            }
        }
        match broken {
            Some(read) => {
                at += read;
                codepoints.push(crate::REPLACEMENT);
            }
            None => {
                at += len;
                // A decoded NUL (an overlong form) ends the text, as in C.
                if cp == 0 {
                    break;
                }
                codepoints.push(cp);
            }
        }
    }
    codepoints
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Ltr,
    Rtl,
    Neutral,
}

/// Shapes a text in logical order and returns its code points in visual order, to be drawn
/// left to right: contextual forms, Lam-Alef ligatures, runs of left-to-right text kept in
/// order inside a right-to-left line, and mirrored brackets in right-to-left runs.
pub fn shape_text(text: &[u8]) -> Vec<u32> {
    let codepoints = decode(text);
    if codepoints.is_empty() {
        return Vec::new();
    }

    // Lam-Alef ligatures.
    let mut ligated: Vec<u32> = Vec::with_capacity(codepoints.len());
    let mut i = 0;
    while i < codepoints.len() {
        if codepoints[i] == 0x0644 && i + 1 < codepoints.len() {
            let mut alef = i + 1;
            while alef < codepoints.len() && is_diacritic(codepoints[alef]) {
                alef += 1;
            }
            if alef < codepoints.len() {
                let prev_joins = ligated
                    .iter()
                    .rev()
                    .map(|cp| joining_type(*cp))
                    .find(|joining| *joining != JoiningType::Transparent)
                    .is_some_and(joins_to_left);
                if let Some(ligature) = lam_alef_ligature(codepoints[alef], prev_joins) {
                    ligated.push(ligature);
                    ligated.extend_from_slice(&codepoints[i + 1..alef]);
                    i = alef + 1;
                    continue;
                }
            }
        }
        ligated.push(codepoints[i]);
        i += 1;
    }

    // Contextual forms.
    let shaped: Vec<u32> = ligated
        .iter()
        .enumerate()
        .map(|(i, &cp)| {
            if !is_base_char(cp) {
                return cp;
            }
            let strong = |joining: &JoiningType| *joining != JoiningType::Transparent;
            let prev = ligated[..i].iter().rev().map(|cp| joining_type(*cp)).find(strong);
            let next = ligated[i + 1..].iter().map(|cp| joining_type(*cp)).find(strong);
            contextual_form(cp, prev.is_some_and(joins_to_left), next.is_some_and(joins_to_right))
        })
        .collect();

    // Directions.
    let mut directions: Vec<Direction> = shaped
        .iter()
        .map(|&c| match c {
            0x30..=0x39 | 0x0660..=0x0669 | 0x06F0..=0x06F9 => Direction::Ltr,
            0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Direction::Rtl,
            0x00..=0x20
            | 0x28
            | 0x29
            | 0x5B
            | 0x5D
            | 0x7B
            | 0x7D
            | 0x3C
            | 0x3E
            | 0x2C
            | 0x2E
            | 0x3A
            | 0x3B
            | 0x2D
            | 0x21
            | 0x3F
            | 0x2F
            | 0x27
            | 0x22
            | 0xAB
            | 0xBB
            | 0x2039
            | 0x203A => Direction::Neutral,
            _ => Direction::Ltr,
        })
        .collect();

    // Neutrals, resolved in place from left to right as in C++: a resolved neutral counts as
    // strong for the ones after it.
    let first_strong = |directions: &[Direction], range: &mut dyn Iterator<Item = usize>| {
        range.map(|j| directions[j]).find(|direction| *direction != Direction::Neutral).unwrap_or(Direction::Rtl)
    };
    for i in 0..shaped.len() {
        if directions[i] != Direction::Neutral {
            continue;
        }
        directions[i] = match shaped[i] {
            // An opening bracket takes the direction of what it encloses, a closing one of
            // what it closes.
            0x28 | 0x5B => first_strong(&directions, &mut (i + 1..shaped.len())),
            0x29 | 0x5D => first_strong(&directions, &mut (0..i).rev()),
            _ => {
                let left = first_strong(&directions, &mut (0..i).rev());
                let right = first_strong(&directions, &mut (i + 1..shaped.len()));
                if left == right { left } else { Direction::Rtl }
            }
        };
    }

    // Runs, in reverse order; right-to-left runs reversed and mirrored.
    let mut runs = Vec::new();
    let mut start = 0;
    for i in 1..=shaped.len() {
        if i == shaped.len() || directions[i] != directions[start] {
            runs.push((start, i, directions[start]));
            start = i;
        }
    }
    let mut visual = Vec::with_capacity(shaped.len());
    for &(start, end, direction) in runs.iter().rev() {
        if direction == Direction::Rtl {
            visual.extend(shaped[start..end].iter().rev().map(|cp| bidi_mirror(*cp)));
        } else {
            visual.extend_from_slice(&shaped[start..end]);
        }
    }
    visual
}

#[cfg(test)]
mod tests {
    //! The cases of `test/unit/arabicshaper/ArabicShaperTest.cpp`.
    use super::*;

    #[test]
    fn classifies_characters() {
        for cp in [0x064B, 0x0650, 0x065F, 0x0670] {
            assert!(is_diacritic(cp), "U+{cp:04X}");
        }
        assert!(!is_diacritic(0x0628) && !is_diacritic(0x41));
        for cp in [0x0621, 0x0628, 0x064A] {
            assert!(is_base_char(cp), "U+{cp:04X}");
        }
        assert!(!is_base_char(0x064B) && !is_base_char(0x41));
        let cases = [
            (0x0621, JoiningType::NonJoining),
            (0x0627, JoiningType::RightJoining),
            (0x062F, JoiningType::RightJoining),
            (0x0631, JoiningType::RightJoining),
            (0x0648, JoiningType::RightJoining),
            (0x0628, JoiningType::DualJoining),
            (0x0633, JoiningType::DualJoining),
            (0x064A, JoiningType::DualJoining),
            (0x064B, JoiningType::Transparent),
            (0x41, JoiningType::NonJoining),
        ];
        for (cp, expected) in cases {
            assert_eq!(joining_type(cp), expected, "U+{cp:04X}");
        }
    }

    #[test]
    fn picks_contextual_forms() {
        assert_eq!(contextual_form(0x0628, false, false), 0xFE8F);
        assert_eq!(contextual_form(0x0628, false, true), 0xFE91);
        assert_eq!(contextual_form(0x0628, true, true), 0xFE92);
        assert_eq!(contextual_form(0x0628, true, false), 0xFE90);
        assert_eq!(contextual_form(0x0627, false, false), 0xFE8D);
        assert_eq!(contextual_form(0x0627, true, false), 0xFE8E);
        assert_eq!(contextual_form(0x0627, false, true), 0xFE8D);
        assert_eq!(contextual_form(0x41, true, true), 0x41);
    }

    #[test]
    fn ligates_lam_alef() {
        assert_eq!(lam_alef_ligature(0x0627, false), Some(0xFEFB));
        assert_eq!(lam_alef_ligature(0x0627, true), Some(0xFEFC));
        assert_eq!(lam_alef_ligature(0x0622, false), Some(0xFEF5));
        assert_eq!(lam_alef_ligature(0x0623, false), Some(0xFEF7));
        assert_eq!(lam_alef_ligature(0x0628, false), None);
    }

    fn shape(text: &str) -> Vec<u32> {
        shape_text(text.as_bytes())
    }

    #[test]
    fn shapes_words() {
        assert!(shape("").is_empty());
        assert_eq!(shape("ب"), [0xFE8F]);
        assert_eq!(shape("با"), [0xFE8E, 0xFE91]);
        assert_eq!(shape("بسم"), [0xFEE2, 0xFEB4, 0xFE91]);
        assert_eq!(shape("لا"), [0xFEFB]);
        assert_eq!(shape("بلا"), [0xFEFC, 0xFE91]);
        assert_eq!(shape("ء"), [0xFE80]);
        assert_eq!(shape("AB"), [0x41, 0x42]);
        assert_eq!(shape("بَا"), [0xFE8E, 0x064E, 0xFE91]);
    }

    #[test]
    fn reorders_mixed_text() {
        let result = shape("أحمد Ahmed");
        assert_eq!(result.len(), 10);
        assert_eq!(&result[..5], "Ahmed".chars().map(u32::from).collect::<Vec<_>>());

        let result = shape("أحمد (Ahmed)");
        let open = result.iter().position(|cp| *cp == 0x28).unwrap();
        let close = result.iter().position(|cp| *cp == 0x29).unwrap();
        assert!(open < close);
        assert_eq!(result[open + 1], u32::from(b'A'));

        let result = shape("صفحة 42");
        assert_eq!(result.len(), 7);
        let four = result.iter().position(|cp| *cp == u32::from(b'4')).unwrap();
        let two = result.iter().position(|cp| *cp == u32::from(b'2')).unwrap();
        assert!(four < two);

        let result = shape("لويس كارول (Lewis Carroll)");
        let latin: String = result.iter().filter_map(|cp| char::from_u32(*cp)).filter(char::is_ascii).collect();
        assert!(latin.contains("(Lewis Carroll)"), "{latin}");
    }

    #[test]
    fn mirrors_brackets_and_keeps_digits_in_order() {
        let result = shape("(جدًا)");
        assert_eq!((result.len(), result[0], result[5]), (6, 0x28, 0x29));
        assert_eq!(shape("«ا»"), [0xAB, 0xFE8D, 0xBB]);
        assert_eq!(shape("١٨٩٤-١٩٦٢"), [0x661, 0x668, 0x669, 0x664, 0x2D, 0x661, 0x669, 0x666, 0x662]);
        let result = shape("ص١٢");
        assert_eq!(&result[..2], [0x661, 0x662]);
        assert!((0x0600..=0xFEFF).contains(&result[2]));
        assert_eq!(shape("[ا]"), [0x5B, 0xFE8D, 0x5D]);
        assert_eq!(shape("{ا}"), [0x7B, 0xFE8D, 0x7D]);
        assert_eq!(shape("‹ا›"), [0x2039, 0xFE8D, 0x203A]);
        assert_eq!(shape("<ا>"), [0x3C, 0xFE8D, 0x3E]);
        assert_eq!(shape("۱۲۳"), [0x6F1, 0x6F2, 0x6F3]);
        let result = shape("ص۱۲");
        assert_eq!(&result[..2], [0x6F1, 0x6F2]);
        assert_eq!(shape("(Hi)"), [0x28, 0x48, 0x69, 0x29]);
    }

    #[test]
    fn decodes_broken_bytes_as_cpp() {
        // A broken continuation skips the bytes read so far; the end is a NUL.
        assert_eq!(decode(&[0xD8, 0x41]), [0xFFFD, 0x41]);
        assert_eq!(decode(&[0xE0, 0xB8, 0x41]), [0xFFFD, 0x41]);
        assert_eq!(decode(&[0xE0, 0xB8]), [0xFFFD]);
        assert_eq!(decode(&[0xFF, 0x41, 0x00, 0x42]), [0xFFFD, 0x41]);
        // Overlong forms are accepted.
        assert_eq!(decode(&[0xC1, 0x81]), [0x41]);
    }
}
