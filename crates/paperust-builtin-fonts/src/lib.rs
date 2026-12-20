//! The fonts built into the Paperust firmware, with the identifiers that page caches, settings
//! and themes use.
//!
//! Reader text: Roboto with 2 bits per pixel in four sizes. UI: Ubuntu, 1 bit per pixel.
//! Small UI text: Noto Sans.

use std::sync::OnceLock;

use paperust_fonts::{EpdFont, FontFamily};
use paperust_gfx::FontId;

/// Font identifiers of the C++ firmware. Page caches and themes refer to fonts by these numbers.
pub const READER_XSMALL: FontId = FontId::new(1_482_658_666);
pub const READER_SMALL: FontId = FontId::new(-1_039_698_260);
pub const READER_MEDIUM: FontId = FontId::new(55_684_430);
pub const READER_LARGE: FontId = FontId::new(871_335_967);
pub const UI: FontId = FontId::new(124_520_636);
/// The sizes of the reader font, from the smallest: a heading or a style sheet's size is drawn
/// at the one nearest to it (layout version 5).
pub const READER_SIZES: [FontId; 4] = [READER_XSMALL, READER_SMALL, READER_MEDIUM, READER_LARGE];
pub const SMALL: FontId = FontId::new(347_147_518);

macro_rules! font_bytes {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/", $name, ".epdfont")).as_slice()
    };
}

fn face(bytes: &'static [u8]) -> EpdFont<'static> {
    EpdFont::parse(bytes).expect("built-in fonts are valid")
}

fn reader(regular: &'static [u8], bold: &'static [u8], italic: &'static [u8]) -> FontFamily<'static> {
    // The built-in set has no bold-italic face; bold stands in, as in the C++ firmware.
    FontFamily {
        regular: face(regular),
        bold: Some(face(bold)),
        italic: Some(face(italic)),
        bold_italic: Some(face(bold)),
    }
}

/// The built-in families with their identifiers, parsed once.
pub fn families() -> &'static [(FontId, FontFamily<'static>)] {
    static FAMILIES: OnceLock<Vec<(FontId, FontFamily<'static>)>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        vec![
            (SMALL, FontFamily::new(face(font_bytes!("small")))),
            (UI, FontFamily { bold: Some(face(font_bytes!("ui_bold"))), ..FontFamily::new(face(font_bytes!("ui"))) }),
            (
                READER_XSMALL,
                reader(
                    font_bytes!("reader_xsmall"),
                    font_bytes!("reader_xsmall_bold"),
                    font_bytes!("reader_xsmall_italic"),
                ),
            ),
            (
                READER_SMALL,
                reader(
                    font_bytes!("reader_small"),
                    font_bytes!("reader_small_bold"),
                    font_bytes!("reader_small_italic"),
                ),
            ),
            (
                READER_MEDIUM,
                reader(
                    font_bytes!("reader_medium"),
                    font_bytes!("reader_medium_bold"),
                    font_bytes!("reader_medium_italic"),
                ),
            ),
            (
                READER_LARGE,
                reader(
                    font_bytes!("reader_large"),
                    font_bytes!("reader_large_bold"),
                    font_bytes!("reader_large_italic"),
                ),
            ),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_fonts::Style;

    #[test]
    fn all_builtin_fonts_parse() {
        let families = families();
        assert_eq!(families.len(), 6);
        for (id, family) in families {
            for style in [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic] {
                let font = family.font(style);
                assert!(font.glyph(u32::from(b'A')).is_some(), "font {id} {style:?} has no 'A'");
                assert!(font.glyph(0x416).is_some(), "font {id} {style:?} has no Cyrillic");
            }
        }
    }

    /// The faces are `.epdfont` version 2; the reader faces have advances in sixteenths of a
    /// pixel and the kerning of Roboto, and whole advances of version 1 for the whole spacing.
    #[test]
    fn faces_are_version_2_and_reader_faces_have_fine_metrics() {
        for (id, family) in families() {
            let reader = !matches!(*id, UI | SMALL);
            for style in [Style::Regular, Style::Bold, Style::Italic] {
                let font = family.font(style);
                assert_eq!(font.version(), 2, "font {id} {style:?}");
                // The reader faces kern (layout version 4), the UI faces do not.
                assert_eq!(font.has_kerning(), reader, "font {id} {style:?}");
                if reader {
                    let (a, v) = (font.glyph(u32::from(b'A')).unwrap(), font.glyph(u32::from(b'V')).unwrap());
                    assert!(font.kerning(&a, &v) < 0, "font {id} {style:?}: AV does not kern");
                }
                assert!(font.name(paperust_fonts::names::LICENSE).is_some_and(|text| text.contains("Licen")));
                let fractional = (0x20..0x7f)
                    .filter_map(|cp| font.glyph(cp))
                    .filter(|glyph| glyph.advance != u16::from(glyph.advance_x) * 16)
                    .count();
                if reader {
                    assert!(fractional > 50, "font {id} {style:?}: {fractional} fractional advances");
                    assert_eq!(font.name(paperust_fonts::names::FAMILY).as_deref(), Some("Roboto"));
                } else {
                    assert_eq!(fractional, 0, "font {id}: whole advances");
                }
            }
        }
    }

    #[test]
    fn reader_fonts_are_antialiased_and_ui_fonts_are_not() {
        for (id, family) in families() {
            let expected = !matches!(*id, UI | SMALL);
            assert_eq!(family.regular.is_two_bit(), expected, "font {id}");
        }
    }
}
