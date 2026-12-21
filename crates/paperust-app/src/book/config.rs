//! The reader's settings a book is laid out for, and the key of its page cache.

use paperust_formats::CssRules;
use paperust_layout::{BlockStyle, LAYOUT_VERSION, LayoutSettings, Typesetting};

/// Everything that determines the pages of a book: the font, the settings of the paginator and
/// whether pictures are shown. A page cache is valid only for the configuration it was built
/// with.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderConfig {
    pub font_id: i32,
    /// Factor applied to the font's line height.
    pub line_compression: f32,
    /// First-line indent: 0 none, 1 small, 2 normal, 3 large.
    pub indent_level: u8,
    /// Space between paragraphs: 1 a quarter line, 3 a full line, other values none.
    pub spacing_level: u8,
    pub paragraph_alignment: BlockStyle,
    /// Hyphenation by patterns. Text and Markdown files guess their language for the patterns
    /// from the letters at their start.
    pub hyphenation: bool,
    pub show_images: bool,
    pub viewport_width: u16,
    pub viewport_height: u16,
    /// The typesetting rules of the paginator: all of them in the reader, some turned off in
    /// the tests that show what each one changes.
    pub typesetting: Typesetting,
    /// What the HTML and EPUB parser reads of the style sheets: everything in the reader, some
    /// of it turned off in the tests that show what each part changes.
    pub css: CssRules,
}

impl RenderConfig {
    /// The settings of the paginator.
    pub fn layout(&self) -> LayoutSettings {
        LayoutSettings {
            line_compression: self.line_compression,
            indent_level: self.indent_level,
            spacing_level: self.spacing_level,
            paragraph_alignment: self.paragraph_alignment,
            hyphenation: self.hyphenation,
            viewport_width: self.viewport_width,
            viewport_height: self.viewport_height,
            typesetting: self.typesetting,
        }
    }

    /// A stable key of the settings and [`LAYOUT_VERSION`] of paperust-layout: equal keys give
    /// equal pages for the same book and fonts. Every field is hashed explicitly, in a fixed
    /// order, so the key does not depend on how the type prints or is laid out in memory.
    pub fn cache_key(&self) -> u64 {
        // Naming every field makes a new one a compile error here until it is hashed.
        let Self {
            font_id,
            line_compression,
            indent_level,
            spacing_level,
            paragraph_alignment,
            hyphenation,
            show_images,
            viewport_width,
            viewport_height,
            typesetting,
            css,
        } = self;
        let alignment = match paragraph_alignment {
            BlockStyle::Justified => 0u8,
            BlockStyle::Left => 1,
            BlockStyle::Center => 2,
            BlockStyle::Right => 3,
        };
        let mut hash = Fnv::default();
        hash.write(&LAYOUT_VERSION.to_le_bytes());
        hash.write(&font_id.to_le_bytes());
        hash.write(&line_compression.to_bits().to_le_bytes());
        hash.write(&[*indent_level, *spacing_level, alignment]);
        hash.write(&[u8::from(*hyphenation), u8::from(*show_images)]);
        if *show_images {
            hash.write(&PICTURE_RULES.to_le_bytes());
        }
        hash.write(&viewport_width.to_le_bytes());
        hash.write(&viewport_height.to_le_bytes());
        // The reader's rules are those of LAYOUT_VERSION; others only in tests.
        if *typesetting != Typesetting::CURRENT {
            hash.write(&typesetting.bits().to_le_bytes());
        }
        // Those of PARSER_VERSION, which the page files key on, likewise.
        if *css != CssRules::CURRENT {
            hash.write(&[0xc5]);
            hash.write(&css.bits().to_le_bytes());
        }
        hash.0
    }
}

/// Which pictures of a book convert, as far as the pages depend on it: version 1 is the memory
/// budget of the board, the markers that keep the cause of a failure, and the markers of older
/// firmware tried once more (progressive JPEG over 512 KiB converts now). Pages laid out under
/// other rules hold a placeholder where a picture may now be, so they are laid out again.
const PICTURE_RULES: u16 = 1;

/// 64-bit FNV-1a: small, stable across builds and platforms.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> RenderConfig {
        RenderConfig {
            font_id: -1,
            line_compression: 1.0,
            indent_level: 2,
            spacing_level: 1,
            paragraph_alignment: BlockStyle::Justified,
            hyphenation: true,
            show_images: true,
            viewport_width: 464,
            viewport_height: 760,
            typesetting: Typesetting::default(),
            css: CssRules::default(),
        }
    }

    #[test]
    fn every_setting_changes_the_cache_key() {
        let base = config().cache_key();
        assert_eq!(config().cache_key(), base, "the key is deterministic");
        let changes: [fn(&mut RenderConfig); 11] = [
            |c| c.font_id = 7,
            |c| c.line_compression = 1.1,
            |c| c.indent_level = 3,
            |c| c.spacing_level = 3,
            |c| c.paragraph_alignment = BlockStyle::Left,
            |c| c.hyphenation = false,
            |c| c.show_images = false,
            |c| c.viewport_width = 465,
            |c| c.viewport_height = 761,
            |c| c.typesetting = Typesetting::VERSION_3,
            |c| c.css = CssRules { cascade: false, ..CssRules::CURRENT },
        ];
        let mut keys = vec![base];
        for change in changes {
            let mut changed = config();
            change(&mut changed);
            keys.push(changed.cache_key());
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 12, "every change gives a key of its own");
    }

    /// The key is part of files on the card: it must not change between builds or platforms
    /// unless [`LAYOUT_VERSION`] or the settings do. It changed with layout version 4 (bidi, CJK
    /// breaks, fine metrics), so the page caches of version 3 on the cards are laid out again,
    /// with [`PICTURE_RULES`] 1 for books whose pictures are shown, and with the tables of layout
    /// version 6 (the typesetting rules it keys on).
    #[test]
    fn the_cache_key_is_stable() {
        assert_eq!(config().cache_key(), STABLE_KEY);
    }

    const STABLE_KEY: u64 = 0xcd26_bb5a_eae2_d0eb;
}
