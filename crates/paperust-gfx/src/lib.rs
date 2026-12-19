//! Renderer for the one-bit framebuffer.
//!
//! Coordinates are logical: the origin is the top-left corner of the screen as the user holds
//! the device. The framebuffer keeps the panel's native landscape layout, so every pixel goes
//! through the orientation mapping. Pixel output matches `GfxRenderer` of the C++ firmware;
//! `tests/text.rs` compares whole frames.
//!
//! The [`Renderer`] owns the framebuffer and the [`Fonts`]; it has no orientation and no render
//! mode of its own. A frame is drawn through a [`Canvas`] made for it, in one orientation and one
//! mode, which notes the rectangles of the panel it writes to; a [`View`] is the same screen
//! without drawing, for measuring and mapping touch points.

use std::io::{Read, Seek};

use paperust_fonts::{FontFamily, Glyph, Spacing, Style};
use paperust_image::BmpReader;
use paperust_platform::{Color, Framebuffer};
use paperust_text::{Codepoints, Scripts, arabic, is_combining_mark, thai};

/// How the user holds the device, relative to the panel's native landscape layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Default reading orientation; logical size is panel height by panel width.
    Portrait,
    /// Native layout rotated by 180 degrees.
    LandscapeClockwise,
    PortraitInverted,
    /// Native panel layout.
    LandscapeCounterClockwise,
}

/// Which plane a draw call produces. Anti-aliased glyphs and bitmaps have four levels: 3 is
/// background, 0 is full ink, 1 and 2 are the gray levels (1 the darker), as in the C++ renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Black-and-white frame: every non-background level is drawn.
    Bw,
    /// Least significant grayscale plane: marks the darker gray level.
    GrayscaleLsb,
    /// Most significant grayscale plane: marks both gray levels.
    GrayscaleMsb,
}

/// Longest prefix, in code points, that truncation and word breaking try for Arabic and Thai
/// text, where each prefix is shaped anew. C++ tries every prefix; a line of the screen never
/// holds this many visible letters, so only text of invisible marks is cut sooner.
const MAX_SCANNED_CODEPOINTS: usize = 512;

/// The identifier a font family is registered under in the renderer: the number that page
/// caches, settings and themes keep for it. The built-in families have theirs in
/// paperust-builtin-fonts; a newtype, so that a font cannot be passed where a coordinate is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(i32);

impl FontId {
    pub const fn new(raw: i32) -> Self {
        Self(raw)
    }

    /// The number, as page caches and the layout keep it.
    pub const fn get(self) -> i32 {
        self.0
    }
}

impl std::fmt::Display for FontId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A rectangle of the panel, in its native coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Sets the pixels `start..end` of a row of the panel to `color`: the whole bytes at once, and
/// the bits of the bytes at the ends through a mask. The most significant bit is the leftmost
/// pixel, and a set bit is white.
fn fill_bits(row: &mut [u8], start: usize, end: usize, color: Color) {
    if start >= end {
        return;
    }
    let (first, last) = (start / 8, (end - 1) / 8);
    // The bits from `start` to the end of its byte, and from the start of the last byte to
    // `end - 1`.
    let head = 0xFF_u8 >> (start % 8);
    let tail = 0xFF_u8 << (7 - (end - 1) % 8);
    let apply = |byte: &mut u8, mask: u8| match color {
        Color::Black => *byte &= !mask,
        Color::White => *byte |= mask,
    };
    let Some(span) = row.get_mut(first..=last) else { return };
    match span {
        [only] => apply(only, head & tail),
        [head_byte, middle @ .., tail_byte] => {
            apply(head_byte, head);
            middle.fill(if color == Color::Black { 0x00 } else { 0xFF });
            apply(tail_byte, tail);
        }
        [] => {}
    }
}

/// Most rectangles a [`Canvas`] keeps apart; past them, a new one is merged into the one it
/// grows least.
const MAX_DIRTY: usize = 8;

/// Rectangles closer than this, in pixels, are merged: the glyphs of a line, and the lines of
/// a page, make one rectangle.
const MERGE_GAP: i32 = 8;

impl Rect {
    fn right(&self) -> i32 {
        self.x + self.width
    }

    fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// Whether every pixel of `other` is in this one.
    pub fn contains(&self, other: &Rect) -> bool {
        other.x >= self.x && other.y >= self.y && other.right() <= self.right() && other.bottom() <= self.bottom()
    }

    /// The smallest rectangle around both.
    pub fn union(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect { x, y, width: self.right().max(other.right()) - x, height: self.bottom().max(other.bottom()) - y }
    }

    fn area(&self) -> i64 {
        i64::from(self.width) * i64::from(self.height)
    }

    /// Whether the two are no further than `gap` pixels apart, either way.
    fn near(&self, other: &Rect, gap: i32) -> bool {
        other.x <= self.right() + gap
            && self.x <= other.right() + gap
            && other.y <= self.bottom() + gap
            && self.y <= other.bottom() + gap
    }
}

/// The rectangles of the panel a frame wrote to, at most [`MAX_DIRTY`] of them, kept without
/// allocating. Together they cover every pixel written; they may overlap, and cover pixels that
/// were not written.
#[derive(Debug, Clone, Copy)]
struct Dirty {
    rects: [Rect; MAX_DIRTY],
    len: usize,
}

impl Dirty {
    const EMPTY: Rect = Rect { x: 0, y: 0, width: 0, height: 0 };

    fn new() -> Self {
        Self { rects: [Self::EMPTY; MAX_DIRTY], len: 0 }
    }

    fn rects(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    /// Adds a rectangle that is not empty.
    fn add(&mut self, rect: Rect) {
        let rects = &mut self.rects[..self.len];
        if rects.iter().any(|kept| kept.contains(&rect)) {
            return;
        }
        if let Some(kept) = rects.iter_mut().find(|kept| kept.near(&rect, MERGE_GAP)) {
            *kept = kept.union(&rect);
            return;
        }
        if self.len < MAX_DIRTY {
            self.rects[self.len] = rect;
            self.len += 1;
            return;
        }
        // Full: the rectangle that grows least takes it in.
        if let Some(kept) = rects.iter_mut().min_by_key(|kept| kept.union(&rect).area() - kept.area()) {
            *kept = kept.union(&rect);
        }
    }

    /// The whole panel was written: one rectangle replaces the others.
    fn set_all(&mut self, rect: Rect) {
        self.rects[0] = rect;
        self.len = 1;
    }
}

/// The font families of a renderer, each under its [`FontId`], and the measuring of text with
/// them, which needs no orientation.
#[derive(Default)]
pub struct Fonts<'f> {
    families: Vec<(FontId, FontFamily<'f>)>,
}

impl<'f> Fonts<'f> {
    /// Registers a font family under an identifier, replacing a previous one.
    pub fn insert(&mut self, id: FontId, family: FontFamily<'f>) {
        match self.families.iter_mut().find(|(existing, _)| *existing == id) {
            Some(entry) => entry.1 = family,
            None => self.families.push((id, family)),
        }
    }

    /// Forgets a font family, freeing what it holds.
    pub fn remove(&mut self, id: FontId) {
        self.families.retain(|(existing, _)| *existing != id);
    }

    /// The family registered under `id`.
    pub fn family(&self, id: FontId) -> Option<&FontFamily<'f>> {
        self.families.iter().find(|(existing, _)| *existing == id).map(|(_, family)| family)
    }

    /// Distance between baselines of a font; 0 for an unknown font.
    pub fn line_height(&self, font_id: FontId) -> i32 {
        self.family(font_id).map_or(0, |family| i32::from(family.regular.advance_y()))
    }

    pub fn ascender(&self, font_id: FontId) -> i32 {
        self.family(font_id).map_or(0, |family| i32::from(family.regular.ascender()))
    }

    /// Advance of the space glyph of the regular face.
    pub fn space_width(&self, font_id: FontId) -> i32 {
        self.family(font_id)
            .and_then(|family| family.glyph(u32::from(b' '), Style::Regular))
            .map_or(0, |glyph| i32::from(glyph.advance_x))
    }

    /// Width of a text in pixels; 0 for an unknown font. Arabic and Thai text is measured
    /// shaped, as it is drawn.
    pub fn text_width(&self, font_id: FontId, text: impl AsRef<[u8]>, style: Style) -> i32 {
        self.family(font_id).map_or(0, |family| family.font(style).render_width(text.as_ref()))
    }

    /// Width of a text with its glyphs spaced by `spacing`, as
    /// [`Canvas::draw_text_spaced`] draws it; 0 for an unknown font.
    pub fn text_width_spaced(&self, font_id: FontId, text: impl AsRef<[u8]>, style: Style, spacing: Spacing) -> i32 {
        self.family(font_id).map_or(0, |family| family.font(style).render_width_spaced(text.as_ref(), spacing))
    }

    /// The longest prefix of `text` that fits `max_width` with `...` after it, or the whole
    /// text if it fits (`truncatedText`). Arabic and Thai shaping make the width of a prefix
    /// not grow with its length, so for them every prefix is tried from the longest.
    ///
    /// Bytes, as in C++: invalid UTF-8 is measured and cut as the decoder of `draw_text` reads
    /// it, and the text ends at a NUL byte.
    pub fn truncated_text(&self, font_id: FontId, text: impl AsRef<[u8]>, max_width: i32, style: Style) -> Vec<u8> {
        let full = text.as_ref();
        if max_width <= 0 {
            return Vec::new();
        }
        // `std::string item = text` stops at a NUL.
        let text = full.split(|byte| *byte == 0).next().unwrap_or_default();
        if self.text_width(font_id, text, style) <= max_width {
            return text.to_vec();
        }
        if self.text_width(font_id, "...", style) > max_width {
            return Vec::new();
        }
        // Byte offsets after each code point, as the decoder of `draw_text` reads them.
        let mut boundaries = vec![0];
        let mut codepoints = Codepoints::new(text);
        while codepoints.next().is_some() {
            boundaries.push(text.len() - codepoints.rest().len());
        }
        let candidate = |end: usize| {
            let mut candidate = text.get(..end).unwrap_or_default().to_vec();
            candidate.extend_from_slice(b"...");
            candidate
        };
        let fits = |end: usize| self.text_width(font_id, candidate(end), style) <= max_width;
        let scripts = Scripts::detect(text);
        let mut best = 0;
        if scripts.arabic || scripts.thai {
            // Every prefix is shaped anew: a hostile title of thousands of letters would take
            // quadratic time. No line fits more than `MAX_SCANNED_CODEPOINTS` of visible ones.
            let last = (boundaries.len() - 1).min(MAX_SCANNED_CODEPOINTS);
            best = (1..=last).rev().find(|&i| fits(boundaries[i])).unwrap_or(0);
        } else {
            let (mut left, mut right) = (0usize, boundaries.len() - 1);
            while left <= right {
                let mid = left + (right - left) / 2;
                if fits(boundaries[mid]) {
                    best = mid;
                    left = mid + 1;
                } else {
                    if mid == 0 {
                        break;
                    }
                    right = mid - 1;
                }
            }
        }
        if best == 0 { b"...".to_vec() } else { candidate(boundaries[best]) }
    }

    /// Splits text into at most `max_lines` lines of `max_width` (`wrapTextWithHyphenation`):
    /// at spaces, a word too long for a line in pieces ending with `-`, the last line cut with
    /// `...` when text remains. Bytes, as in C++; the text ends at a NUL byte.
    pub fn wrap_text_with_hyphenation(
        &self,
        font_id: FontId,
        text: impl AsRef<[u8]>,
        max_width: i32,
        max_lines: usize,
        style: Style,
    ) -> Vec<Vec<u8>> {
        let mut lines: Vec<Vec<u8>> = Vec::new();
        let text = text.as_ref().split(|byte| *byte == 0).next().unwrap_or_default();
        if text.is_empty() || max_lines == 0 {
            return lines;
        }
        let width = |bytes: &[u8]| self.text_width(font_id, bytes, style);
        let skip_spaces = |bytes: &[u8], mut at: usize| {
            while bytes.get(at) == Some(&b' ') {
                at += 1;
            }
            at
        };
        let mut remaining = text.to_vec();
        while !remaining.is_empty() && lines.len() < max_lines {
            let is_last_line = lines.len() == max_lines - 1;
            if width(&remaining) <= max_width {
                lines.push(std::mem::take(&mut remaining));
                break;
            }
            let mut current: Vec<u8> = Vec::new();
            let mut last_break: Option<usize> = None;
            let mut line_at_break: Vec<u8> = Vec::new();
            let mut at = 0;
            while at < remaining.len() {
                // The end of the word, a whole code point at a time.
                let mut word_end = at;
                while word_end < remaining.len() && remaining[word_end] != b' ' {
                    let mut codepoints = Codepoints::new(&remaining[word_end..]);
                    codepoints.next();
                    let consumed = remaining.len() - word_end - codepoints.rest().len();
                    word_end += consumed.max(1);
                }
                let word_end = word_end.min(remaining.len());
                let mut test_line = current.clone();
                if !test_line.is_empty() {
                    test_line.push(b' ');
                }
                test_line.extend_from_slice(&remaining[at..word_end]);
                if width(&test_line) <= max_width {
                    current = test_line;
                    last_break = Some(word_end);
                    line_at_break = current.clone();
                    at = skip_spaces(&remaining, word_end);
                } else if current.is_empty() {
                    // A word longer than a line, in pieces.
                    // Only the pieces that still have a line are made: a hostile word of a
                    // megabyte is not cut up whole.
                    let room = max_lines - lines.len();
                    lines.extend(self.break_word(font_id, &remaining[at..word_end], max_width, style, room));
                    remaining = remaining[skip_spaces(&remaining, word_end)..].to_vec();
                    break;
                } else if let Some(break_at) = last_break {
                    lines.push(std::mem::take(&mut line_at_break));
                    remaining = remaining[skip_spaces(&remaining, break_at)..].to_vec();
                    break;
                }
                if at >= remaining.len() {
                    if !current.is_empty() {
                        lines.push(std::mem::take(&mut current));
                    }
                    remaining.clear();
                    break;
                }
            }
            if is_last_line
                && !remaining.is_empty()
                && lines.len() == max_lines
                && let Some(last) = lines.last_mut()
            {
                *last = self.truncated_text(font_id, &*last, max_width, style);
            }
        }
        if !remaining.is_empty()
            && lines.len() == max_lines
            && let Some(last) = lines.last_mut()
        {
            *last = if width(last) < max_width {
                let mut combined = std::mem::take(last);
                combined.push(b' ');
                combined.extend_from_slice(&remaining);
                self.truncated_text(font_id, combined, max_width, style)
            } else {
                self.truncated_text(font_id, &*last, max_width, style)
            };
        }
        lines
    }

    /// Splits a word into pieces of `max_width`, each but the last ending with `-`
    /// (`breakWordWithHyphenation`); at least one code point per piece.
    pub fn break_word_with_hyphenation(
        &self,
        font_id: FontId,
        word: &[u8],
        max_width: i32,
        style: Style,
    ) -> Vec<Vec<u8>> {
        self.break_word(font_id, word, max_width, style, usize::MAX)
    }

    /// The first `max_chunks` pieces of [`Self::break_word_with_hyphenation`].
    fn break_word(
        &self,
        font_id: FontId,
        word: &[u8],
        max_width: i32,
        style: Style,
        max_chunks: usize,
    ) -> Vec<Vec<u8>> {
        let mut chunks = Vec::new();
        let word = word.split(|byte| *byte == 0).next().unwrap_or_default();
        let scripts = Scripts::detect(word);
        let non_monotonic = scripts.arabic || scripts.thai;
        let mut remaining = word;
        while !remaining.is_empty() && chunks.len() < max_chunks {
            if self.text_width(font_id, remaining, style) <= max_width {
                chunks.push(remaining.to_vec());
                break;
            }
            let mut boundaries = vec![0];
            let mut codepoints = Codepoints::new(remaining);
            while codepoints.next().is_some() {
                boundaries.push(remaining.len() - codepoints.rest().len());
            }
            let candidate = |end: usize| {
                let mut candidate = remaining[..end].to_vec();
                if end < remaining.len() {
                    candidate.push(b'-');
                }
                candidate
            };
            let fits = |end: usize| self.text_width(font_id, candidate(end), style) <= max_width;
            let mut best = 0;
            if non_monotonic {
                let last = (boundaries.len() - 1).min(MAX_SCANNED_CODEPOINTS);
                best = (1..=last).rev().find(|&i| fits(boundaries[i])).unwrap_or(0);
            } else {
                let (mut left, mut right) = (1usize, boundaries.len() - 1);
                while left <= right {
                    let mid = left + (right - left) / 2;
                    if fits(boundaries[mid]) {
                        best = mid;
                        left = mid + 1;
                    } else {
                        right = mid - 1;
                    }
                }
            }
            let best = best.max(1).min(boundaries.len() - 1);
            let end = boundaries[best];
            chunks.push(candidate(end));
            remaining = &remaining[end..];
        }
        chunks
    }
}

/// The framebuffer of the panel and the fonts. It keeps no orientation and no render mode:
/// each frame is drawn through a [`Canvas`] made for it ([`Renderer::canvas`]), and touch
/// points are mapped through a [`View`] of the orientation shown ([`Renderer::view`]).
pub struct Renderer<'f> {
    framebuffer: Framebuffer,
    fonts: Fonts<'f>,
}

impl<'f> Renderer<'f> {
    pub fn new(framebuffer: Framebuffer) -> Self {
        Self { framebuffer, fonts: Fonts::default() }
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    pub fn framebuffer_mut(&mut self) -> &mut Framebuffer {
        &mut self.framebuffer
    }

    pub fn fonts(&self) -> &Fonts<'f> {
        &self.fonts
    }

    /// Registers a font family under an identifier, replacing a previous one.
    pub fn insert_font(&mut self, id: FontId, family: FontFamily<'f>) {
        self.fonts.insert(id, family);
    }

    /// Forgets a font family, freeing what it holds.
    pub fn remove_font(&mut self, id: FontId) {
        self.fonts.remove(id);
    }

    /// The screen in `orientation`, to measure, lay out and hit-test without drawing.
    pub fn view(&self, orientation: Orientation) -> View<'_, 'f> {
        View::new(&self.fonts, &self.framebuffer, orientation)
    }

    /// A frame drawn in `orientation`, in black and white ([`Canvas::with_mode`] for a gray
    /// plane). What it writes stays in the framebuffer after it.
    pub fn canvas(&mut self, orientation: Orientation) -> Canvas<'_, 'f> {
        let view = View::new(&self.fonts, &self.framebuffer, orientation);
        Canvas { view, framebuffer: &mut self.framebuffer, mode: RenderMode::Bw, dirty: Dirty::new() }
    }
}

/// The screen as an orientation shows it: its logical size, the mapping between logical and
/// panel coordinates (touch points come in panel coordinates), and the fonts to measure text
/// with. What a screen hit-tests against is the view of the frame on the panel.
#[derive(Clone, Copy)]
pub struct View<'a, 'f> {
    fonts: &'a Fonts<'f>,
    orientation: Orientation,
    panel_width: i32,
    panel_height: i32,
}

impl<'a, 'f> View<'a, 'f> {
    fn new(fonts: &'a Fonts<'f>, framebuffer: &Framebuffer, orientation: Orientation) -> Self {
        let (panel_width, panel_height) = (i32::from(framebuffer.width()), i32::from(framebuffer.height()));
        Self { fonts, orientation, panel_width, panel_height }
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub fn fonts(&self) -> &'a Fonts<'f> {
        self.fonts
    }

    /// Logical screen width in this orientation.
    pub fn screen_width(&self) -> i32 {
        match self.orientation {
            Orientation::Portrait | Orientation::PortraitInverted => self.panel_height,
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => self.panel_width,
        }
    }

    /// Logical screen height in this orientation.
    pub fn screen_height(&self) -> i32 {
        match self.orientation {
            Orientation::Portrait | Orientation::PortraitInverted => self.panel_width,
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => self.panel_height,
        }
    }

    /// Maps logical coordinates to panel coordinates; `None` outside the screen.
    pub fn to_panel(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        if x < 0 || y < 0 || x >= self.screen_width() || y >= self.screen_height() {
            return None;
        }
        let (panel_width, panel_height) = (self.panel_width, self.panel_height);
        Some(match self.orientation {
            Orientation::LandscapeCounterClockwise => (x, y),
            Orientation::Portrait => (y, panel_height - 1 - x),
            Orientation::LandscapeClockwise => (panel_width - 1 - x, panel_height - 1 - y),
            Orientation::PortraitInverted => (panel_width - 1 - y, x),
        })
    }

    /// Maps panel coordinates, as a touch screen reports them, to logical coordinates; `None`
    /// outside the panel.
    pub fn from_panel(&self, panel_x: i32, panel_y: i32) -> Option<(i32, i32)> {
        let (panel_width, panel_height) = (self.panel_width, self.panel_height);
        if panel_x < 0 || panel_y < 0 || panel_x >= panel_width || panel_y >= panel_height {
            return None;
        }
        Some(match self.orientation {
            Orientation::LandscapeCounterClockwise => (panel_x, panel_y),
            Orientation::Portrait => (panel_height - 1 - panel_y, panel_x),
            Orientation::LandscapeClockwise => (panel_width - 1 - panel_x, panel_height - 1 - panel_y),
            Orientation::PortraitInverted => (panel_y, panel_width - 1 - panel_x),
        })
    }

    /// The panel point of logical `(x, y)`, on the screen or not, with the steps on the panel of
    /// one pixel to the right and one pixel down: a run of pixels is mapped by adding a step
    /// rather than by mapping each. Points off the screen map to points off the panel.
    fn panel_steps(&self, x: i32, y: i32) -> ((i32, i32), (i32, i32), (i32, i32)) {
        let (panel_width, panel_height) = (self.panel_width, self.panel_height);
        match self.orientation {
            Orientation::LandscapeCounterClockwise => ((x, y), (1, 0), (0, 1)),
            Orientation::Portrait => ((y, panel_height - 1 - x), (0, -1), (1, 0)),
            Orientation::LandscapeClockwise => ((panel_width - 1 - x, panel_height - 1 - y), (-1, 0), (0, -1)),
            Orientation::PortraitInverted => ((panel_width - 1 - y, x), (0, 1), (-1, 0)),
        }
    }

    /// The part of a logical rectangle on the screen, in panel coordinates; `None` when none
    /// of it is.
    pub fn panel_rect(&self, x: i32, y: i32, width: i32, height: i32) -> Option<Rect> {
        let (left, top) = (x.max(0), y.max(0));
        let right = x.saturating_add(width).min(self.screen_width());
        let bottom = y.saturating_add(height).min(self.screen_height());
        if left >= right || top >= bottom {
            return None;
        }
        let (panel_width, panel_height) = (self.panel_width, self.panel_height);
        // The logical corners are mapped as `to_panel` maps pixels: a half-open range turns
        // into the half-open range of the mirrored pixels.
        let (panel_x, panel_y, panel_right, panel_bottom) = match self.orientation {
            Orientation::LandscapeCounterClockwise => (left, top, right, bottom),
            Orientation::Portrait => (top, panel_height - right, bottom, panel_height - left),
            Orientation::LandscapeClockwise => {
                (panel_width - right, panel_height - bottom, panel_width - left, panel_height - top)
            }
            Orientation::PortraitInverted => (panel_width - bottom, left, panel_width - top, right),
        };
        Some(Rect { x: panel_x, y: panel_y, width: panel_right - panel_x, height: panel_bottom - panel_y })
    }

    /// Distance between baselines of a font; 0 for an unknown font.
    pub fn line_height(&self, font_id: FontId) -> i32 {
        self.fonts.line_height(font_id)
    }

    pub fn ascender(&self, font_id: FontId) -> i32 {
        self.fonts.ascender(font_id)
    }

    /// Advance of the space glyph of the regular face.
    pub fn space_width(&self, font_id: FontId) -> i32 {
        self.fonts.space_width(font_id)
    }

    /// [`Fonts::text_width`].
    pub fn text_width(&self, font_id: FontId, text: impl AsRef<[u8]>, style: Style) -> i32 {
        self.fonts.text_width(font_id, text, style)
    }

    /// [`Fonts::truncated_text`].
    pub fn truncated_text(&self, font_id: FontId, text: impl AsRef<[u8]>, max_width: i32, style: Style) -> Vec<u8> {
        self.fonts.truncated_text(font_id, text, max_width, style)
    }

    /// [`Fonts::wrap_text_with_hyphenation`].
    pub fn wrap_text_with_hyphenation(
        &self,
        font_id: FontId,
        text: impl AsRef<[u8]>,
        max_width: i32,
        max_lines: usize,
        style: Style,
    ) -> Vec<Vec<u8>> {
        self.fonts.wrap_text_with_hyphenation(font_id, text, max_width, max_lines, style)
    }

    /// [`Fonts::break_word_with_hyphenation`].
    pub fn break_word_with_hyphenation(
        &self,
        font_id: FontId,
        word: &[u8],
        max_width: i32,
        style: Style,
    ) -> Vec<Vec<u8>> {
        self.fonts.break_word_with_hyphenation(font_id, word, max_width, style)
    }
}

/// One frame being drawn: the framebuffer seen in one orientation, in one render mode, with the
/// rectangles of the panel it wrote to ([`Canvas::dirty`]). Made per frame by
/// [`Renderer::canvas`]; what it measures and maps is its [`View`], which it dereferences to.
pub struct Canvas<'a, 'f> {
    view: View<'a, 'f>,
    framebuffer: &'a mut Framebuffer,
    mode: RenderMode,
    dirty: Dirty,
}

impl<'a, 'f> std::ops::Deref for Canvas<'a, 'f> {
    type Target = View<'a, 'f>;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl<'a, 'f> Canvas<'a, 'f> {
    /// The same frame drawn in `mode`: a grayscale plane of anti-aliased text and gray images.
    pub fn with_mode(mut self, mode: RenderMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn mode(&self) -> RenderMode {
        self.mode
    }

    /// The view the frame is drawn in, apart from the canvas.
    pub fn view(&self) -> View<'a, 'f> {
        self.view
    }

    /// The rectangles of the panel, in its native coordinates, that the frame wrote to so far:
    /// they cover every pixel written (and may cover more), at most a few of them.
    pub fn dirty(&self) -> &[Rect] {
        self.dirty.rects()
    }

    /// Notes a logical rectangle as written, the part of it on the screen.
    fn mark(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if let Some(rect) = self.view.panel_rect(x, y, width, height) {
            self.dirty.add(rect);
        }
    }

    /// Sets a pixel the caller has marked written. Pixels outside the screen are ignored.
    fn put(&mut self, x: i32, y: i32, color: Color) {
        if let Some((panel_x, panel_y)) = self.view.to_panel(x, y) {
            self.framebuffer.set(panel_x, panel_y, color);
        }
    }

    /// Fills the framebuffer with one colour.
    pub fn clear_screen(&mut self, color: Color) {
        self.framebuffer.clear(color);
        let (width, height) = (self.view.panel_width, self.view.panel_height);
        self.dirty.set_all(Rect { x: 0, y: 0, width, height });
    }

    /// Sets a pixel at logical coordinates. Pixels outside the screen are ignored.
    pub fn draw_pixel(&mut self, x: i32, y: i32, color: Color) {
        self.mark(x, y, 1, 1);
        self.put(x, y, color);
    }

    /// Draws a line with Bresenham's algorithm, both ends included (`drawLine`).
    pub fn draw_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: Color) {
        // A line wholly off the screen draws nothing; skipping it keeps the cost bounded.
        if x1.max(x2) < 0 || y1.max(y2) < 0 || x1.min(x2) >= self.screen_width() || y1.min(y2) >= self.screen_height() {
            return;
        }
        let (left, top) = (x1.min(x2), y1.min(y2));
        let width = x1.max(x2).saturating_sub(left).saturating_add(1);
        let height = y1.max(y2).saturating_sub(top).saturating_add(1);
        self.mark(left, top, width, height);
        // Wide enough that no coordinate overflows.
        let (mut x1, mut y1, x2, y2) = (i64::from(x1), i64::from(y1), i64::from(x2), i64::from(y2));
        let dx = (x2 - x1).abs();
        let dy = (y2 - y1).abs();
        let sx = if x1 < x2 { 1 } else { -1 };
        let sy = if y1 < y2 { 1 } else { -1 };
        let mut err = dx - dy;
        loop {
            self.put(x1 as i32, y1 as i32, color);
            if x1 == x2 && y1 == y2 {
                break;
            }
            let e2 = 2 * err;
            if e2 > -dy {
                err -= dy;
                x1 += sx;
            }
            if e2 < dx {
                err += dx;
                y1 += sy;
            }
        }
    }

    /// Draws the outline of a rectangle (`drawRect`).
    pub fn draw_rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        let right = x.saturating_add(width).saturating_sub(1);
        let bottom = y.saturating_add(height).saturating_sub(1);
        self.draw_line(x, y, right, y, color);
        self.draw_line(right, y, right, bottom, color);
        self.draw_line(right, bottom, x, bottom, color);
        self.draw_line(x, y, x, bottom, color);
    }

    /// Draws a line of text centred across the screen (`drawCenteredText`).
    pub fn draw_centered_text(&mut self, font_id: FontId, y: i32, text: impl AsRef<[u8]>, black: bool, style: Style) {
        let text = text.as_ref();
        let x = (self.screen_width() - self.text_width(font_id, text, style)) / 2;
        self.draw_text(font_id, x, y, text, black, style);
    }

    /// Clears a rectangle with a byte of the framebuffer, 0x00 black or 0xFF white (`clearArea`).
    /// As in C++, whole bytes are written: along the panel's rows the area grows to the
    /// nearest 8 pixels on both sides.
    pub fn clear_area(&mut self, x: i32, y: i32, width: i32, height: i32, color: u8) {
        if width <= 0 || height <= 0 {
            return;
        }
        let panel_w = i64::from(self.view.panel_width);
        let panel_h = i64::from(self.view.panel_height);
        let (x, y, width, height) = (i64::from(x), i64::from(y), i64::from(width), i64::from(height));
        let (px, py, pw, ph) = match self.view.orientation {
            Orientation::Portrait => (y, panel_h - 1 - (x + width - 1), height, width),
            Orientation::LandscapeClockwise => {
                (panel_w - 1 - (x + width - 1), panel_h - 1 - (y + height - 1), width, height)
            }
            Orientation::PortraitInverted => (panel_w - 1 - (y + height - 1), x, height, width),
            Orientation::LandscapeCounterClockwise => (x, y, width, height),
        };
        if px >= panel_w || py >= panel_h || px + pw <= 0 || py + ph <= 0 {
            return;
        }
        let x_byte_start = (px.max(0) / 8) as usize;
        let x_byte_end = ((px + pw - 1).min(panel_w - 1) / 8) as usize;
        let (first_row, last_row) = (py.max(0), (py + ph - 1).min(panel_h - 1));
        // The whole bytes, cut at the panel's width.
        let left = x_byte_start as i64 * 8;
        let right = ((x_byte_end as i64 + 1) * 8).min(panel_w);
        self.dirty.add(Rect {
            x: left as i32,
            y: first_row as i32,
            width: (right - left) as i32,
            height: (last_row - first_row + 1) as i32,
        });
        let stride = self.framebuffer.stride();
        let bytes = self.framebuffer.as_bytes_mut();
        for row in first_row..=last_row {
            let offset = row as usize * stride;
            if let Some(span) = bytes.get_mut(offset + x_byte_start..=offset + x_byte_end) {
                span.fill(color);
            }
        }
    }

    /// Fills a rectangle; the part outside the screen is ignored. Each row of the panel is
    /// written a byte at a time, with masks for the bytes at its ends.
    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        let Some(area) = self.view.panel_rect(x, y, width, height) else { return };
        self.dirty.add(area);
        let stride = self.framebuffer.stride();
        let bytes = self.framebuffer.as_bytes_mut();
        for row in area.y..area.y + area.height {
            let start = row as usize * stride;
            if let Some(row) = bytes.get_mut(start..start + stride) {
                fill_bits(row, area.x as usize, (area.x + area.width) as usize, color);
            }
        }
    }

    /// Reads a pixel at logical coordinates; `None` outside the screen.
    pub fn pixel(&self, x: i32, y: i32) -> Option<Color> {
        let (panel_x, panel_y) = self.view.to_panel(x, y)?;
        self.framebuffer.get(panel_x, panel_y)
    }

    /// Encodes the screen as a binary PGM (P5) image in logical orientation.
    pub fn to_pgm(&self) -> Vec<u8> {
        let (width, height) = (self.screen_width(), self.screen_height());
        let mut out = format!("P5\n{width} {height}\n255\n").into_bytes();
        for y in 0..height {
            for x in 0..width {
                out.push(if self.pixel(x, y) == Some(Color::Black) { 0 } else { 255 });
            }
        }
        out
    }

    /// Draws a line of text. `y` is the top of the line; the baseline is `y` plus the ascender.
    /// `black` selects ink colour in black-and-white mode.
    pub fn draw_text(&mut self, font_id: FontId, x: i32, y: i32, text: impl AsRef<[u8]>, black: bool, style: Style) {
        // The fonts are borrowed apart from the framebuffer: nothing is cloned per call.
        let Some(family) = self.view.fonts.family(font_id) else { return };
        let text = text.as_ref();
        let baseline = y + i32::from(family.regular.ascender());
        // Text with Arabic letters is shaped and drawn in visual order, text with Thai ones in
        // clusters; Arabic first, as in C++.
        let scripts = Scripts::detect(text);
        if scripts.arabic {
            let mut cursor = x;
            for cp in arabic::shape_text(text) {
                cursor = self.render_char(family, cp, cursor, baseline, black, style);
            }
            return;
        }
        if scripts.thai {
            let mut cursor = x;
            for cluster in thai::build_clusters(text) {
                cursor = self.render_thai_cluster(family, &cluster, cursor, baseline, black, style);
            }
            return;
        }
        let mut cursor = x;
        let mut last_base_x = x;
        let mut last_base_advance = 0;
        for cp in Codepoints::new(text) {
            if is_combining_mark(cp) {
                // Centre the mark over the previous base glyph, one pixel higher.
                if let Some(glyph) = family.glyph(cp, style) {
                    let mark_x = last_base_x + last_base_advance / 2 - i32::from(glyph.width) / 2;
                    self.render_char(family, cp, mark_x, baseline - 1, black, style);
                }
            } else {
                last_base_x = cursor;
                cursor = self.render_char(family, cp, cursor, baseline, black, style);
                last_base_advance = cursor - last_base_x;
            }
        }
    }

    /// Draws a line of text as [`Canvas::draw_text`] does, with its glyphs spaced by `spacing`
    /// as [`Fonts::text_width_spaced`] measures them ([`paperust_fonts::EpdFont::place`]).
    /// Arabic and Thai text, and [`Spacing::WHOLE`], are drawn as by `draw_text`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_spaced(
        &mut self,
        font_id: FontId,
        x: i32,
        y: i32,
        text: impl AsRef<[u8]>,
        black: bool,
        style: Style,
        spacing: Spacing,
    ) {
        let text = text.as_ref();
        let scripts = Scripts::detect(text);
        if spacing == Spacing::WHOLE || scripts.arabic || scripts.thai {
            return self.draw_text(font_id, x, y, text, black, style);
        }
        let Some(family) = self.view.fonts.family(font_id) else { return };
        let baseline = y + i32::from(family.regular.ascender());
        let font = family.font(style);
        let two_bit = font.is_two_bit();
        font.place(text, spacing, true, &mut |placed, bitmap| {
            if let Some(bitmap) = bitmap {
                // A mark one pixel higher, as `draw_text` draws it.
                let baseline = if placed.mark { baseline - 1 } else { baseline };
                self.blit_glyph(&placed.glyph, bitmap, two_bit, x + placed.x, baseline, black);
            }
        });
    }

    /// Draws a Thai cluster from `x` and returns the cursor after it (`renderThaiCluster`).
    /// Marks are drawn from the end of the glyph before them; the higher marks are lifted in
    /// proportion to the font, the rest stay on the baseline.
    fn render_thai_cluster(
        &mut self,
        family: &FontFamily<'_>,
        cluster: &[thai::PositionedGlyph],
        mut x: i32,
        baseline: i32,
        black: bool,
        style: Style,
    ) -> i32 {
        let font = family.font(style);
        // Offsets are in units of a 26-pixel font.
        let y_scale = f32::from(font.advance_y()) / 26.0;
        let mut base_x = x;
        for positioned in cluster {
            let Some(glyph) = font.glyph(positioned.codepoint).or_else(|| font.glyph(u32::from(b'?'))) else {
                continue;
            };
            let glyph_x = if positioned.zero_advance { base_x } else { x } + i32::from(positioned.x_offset);
            // Truncated toward zero, as the C++ cast.
            let y_offset = if positioned.y_offset < -2 { (f32::from(positioned.y_offset) * y_scale) as i32 } else { 0 };
            let two_bit = font.is_two_bit();
            font.with_bitmap(&glyph, |bitmap| {
                self.blit_glyph(&glyph, bitmap, two_bit, glyph_x, baseline + y_offset, black);
            });
            if !positioned.zero_advance {
                x += i32::from(glyph.advance_x);
                base_x = x;
            }
        }
        x
    }

    /// Draws one glyph with its origin at `(x, baseline)` and returns the next cursor position.
    fn render_char(
        &mut self,
        family: &FontFamily<'_>,
        cp: u32,
        x: i32,
        baseline: i32,
        black: bool,
        style: Style,
    ) -> i32 {
        let font = family.font(style);
        let glyph = match font.glyph(cp) {
            Some(glyph) => glyph,
            None => {
                // Spaces missing from the font advance by the space width instead of drawing '?'.
                if matches!(cp, 0x2002 | 0x2003 | 0x00A0)
                    && let Some(space) = font.glyph(u32::from(b' '))
                {
                    let advance = i32::from(space.advance_x);
                    return x + if cp == 0x2003 { 2 * advance } else { advance };
                }
                match font.glyph(u32::from(b'?')) {
                    Some(glyph) => glyph,
                    None => return x,
                }
            }
        };

        let two_bit = font.is_two_bit();
        font.with_bitmap(&glyph, |bitmap| self.blit_glyph(&glyph, bitmap, two_bit, x, baseline, black));
        if is_combining_mark(cp) { x } else { x + i32::from(glyph.advance_x) }
    }

    /// The size a bitmap is drawn at within `max_width` by `max_height` (0 for no limit): scaled
    /// down to fit, never up. Returns the scale too; `f32`, as in C++, so sizes round the same.
    fn bitmap_scale(width: i32, height: i32, max_width: i32, max_height: i32) -> Option<f32> {
        let mut scale = None;
        if max_width > 0 && width > max_width {
            scale = Some(max_width as f32 / width as f32);
        }
        if max_height > 0 && height > max_height {
            let fit = max_height as f32 / height as f32;
            scale = Some(scale.map_or(fit, |scale: f32| scale.min(fit)));
        }
        scale
    }

    /// Draws a BMP with its top-left corner at `(x, y)`, scaled down to fit `max_width` by
    /// `max_height` (0 for no limit) by picking source pixels. Colour images are quantized or
    /// dithered by the reader. In black-and-white mode every pixel but white is drawn black; the
    /// grayscale planes mark the gray levels as glyphs do. A row that cannot be read ends the
    /// drawing there, as in C++.
    pub fn draw_bitmap<R: Read + Seek>(
        &mut self,
        bitmap: &mut BmpReader<R>,
        x: i32,
        y: i32,
        max_width: i32,
        max_height: i32,
    ) {
        let (width, height) = (bitmap.width(), bitmap.height());
        let scale = Self::bitmap_scale(width, height, max_width, max_height);
        // The C++ renderer keeps row buffers for the panel width: wider images are not drawn.
        let panel_width = usize::from(self.framebuffer.width());
        let out_bytes = (width as usize).div_ceil(4);
        if out_bytes > panel_width.div_ceil(4) || bitmap.row_bytes() > panel_width * 3 {
            return;
        }
        let (dest_width, dest_height) = match scale {
            Some(scale) => ((width as f32 * scale) as i32, (height as f32 * scale) as i32),
            None => (width, height),
        };
        // Fixed point 16.16: source pixels per drawn pixel.
        let inverse = scale.map_or(1 << 16, |scale| ((1.0 / scale) * 65536.0 + 0.5) as u32);
        let source = |dest: i32, limit: i32| {
            let index = if scale.is_some() { ((dest as u32).wrapping_mul(inverse) >> 16) as i32 } else { dest };
            index.min(limit - 1)
        };
        let dx_start = x.saturating_neg().max(0);
        let dx_end = dest_width.min(self.screen_width().saturating_sub(x));
        if dx_start >= dx_end {
            return;
        }

        self.mark(x + dx_start, y, dx_end - dx_start, dest_height);
        let mut row = vec![0u8; out_bytes];
        let mut raw = vec![0u8; bitmap.row_bytes()];
        let mut last_row = None;
        for dest_y in 0..dest_height {
            let screen_y = if bitmap.is_top_down() { y + dest_y } else { y + dest_height - 1 - dest_y };
            if screen_y < 0 || screen_y >= self.screen_height() {
                continue;
            }
            let source_y = source(dest_y, height);
            if last_row != Some(source_y) {
                if bitmap.read_row(&mut row, &mut raw, source_y).is_err() {
                    return;
                }
                last_row = Some(source_y);
            }
            // The row's pixels by steps from its left end, as glyphs are drawn.
            let ((start_x, start_y), right, _) = self.view.panel_steps(x, screen_y);
            for dx in dx_start..dx_end {
                let bmp_x = source(dx, width) as usize;
                let level = (row[bmp_x >> 2] >> (6 - ((bmp_x & 3) << 1))) & 0x3;
                let color = match self.mode {
                    RenderMode::Bw if level < 3 => Color::Black,
                    RenderMode::GrayscaleMsb if level == 1 || level == 2 => Color::White,
                    RenderMode::GrayscaleLsb if level == 1 => Color::White,
                    _ => continue,
                };
                self.framebuffer.set(start_x + dx * right.0, start_y + dx * right.1, color);
            }
        }
    }

    /// [`Self::draw_bitmap`] over white ground of the drawn size: black-and-white drawing only
    /// paints ink, so a dark page would otherwise show through the image's white.
    pub fn draw_bitmap_on_white<R: Read + Seek>(
        &mut self,
        bitmap: &mut BmpReader<R>,
        x: i32,
        y: i32,
        max_width: i32,
        max_height: i32,
    ) {
        let (width, height) = (bitmap.width(), bitmap.height());
        let scale = Self::bitmap_scale(width, height, max_width, max_height).unwrap_or(1.0);
        self.fill_rect(x, y, (width as f32 * scale) as i32, (height as f32 * scale) as i32, Color::White);
        self.draw_bitmap(bitmap, x, y, max_width, max_height);
    }

    /// Draws a 1-bit BMP that fits the screen row by row onto white ground, unscaled; a pixel
    /// whose palette entry is the darker one is black. Returns false, drawing nothing, for any
    /// other bitmap or an incomplete file, and clears the ground again if a row fails.
    pub fn draw_bitmap_streamed<R: Read + Seek>(&mut self, bitmap: &mut BmpReader<R>, x: i32, y: i32) -> bool {
        let (width, height) = (bitmap.width(), bitmap.height());
        if bitmap.bpp() != 1
            || width > self.screen_width()
            || height > self.screen_height()
            || bitmap.row_bytes() > 128
            || !bitmap.has_complete_pixel_data()
        {
            return false;
        }
        // 1-bit palettes run either way: the brighter entry is white.
        let white_bit = u8::from(bitmap.palette_luminance(0) <= bitmap.palette_luminance(1));
        let all_white = if white_bit == 1 { 0xFF } else { 0x00 };
        self.fill_rect(x, y, width, height, Color::White);
        let mut row = [0u8; 128];
        for row_y in 0..height {
            if bitmap.read_raw_row(&mut row, row_y).is_err() {
                self.fill_rect(x, y, width, height, Color::White);
                return false;
            }
            let mut row_x = 0;
            while row_x < width {
                let byte = row[(row_x >> 3) as usize];
                // Whole white bytes are ground already; pages are mostly white.
                if byte == all_white {
                    row_x = (row_x & !7) + 8;
                    continue;
                }
                let bits = (width - row_x).min(8);
                for bit in 0..bits {
                    let set = byte & (0x80 >> bit) != 0;
                    if (white_bit == 1) != set {
                        self.put(x + row_x + bit, y + row_y, Color::Black);
                    }
                }
                row_x += bits;
            }
        }
        true
    }

    fn blit_glyph(&mut self, glyph: &Glyph, bitmap: &[u8], two_bit: bool, x: i32, baseline: i32, black: bool) {
        let (width, height) = (i32::from(glyph.width), i32::from(glyph.height));
        let left = x.saturating_add(i32::from(glyph.left));
        let top = baseline.saturating_sub(i32::from(glyph.top));
        // A glyph off the screen is skipped before its corner is mapped, which far off the
        // screen would overflow; one on it has its corner within a glyph of the screen.
        let Some(rect) = self.view.panel_rect(left, top, width, height) else { return };
        self.dirty.add(rect);
        let ink = if black { Color::Black } else { Color::White };
        // The pixels are mapped by steps from the glyph's corner; the framebuffer ignores the
        // ones off the panel, which are the ones off the screen.
        let ((corner_x, corner_y), right, down) = self.view.panel_steps(left, top);
        let mode = self.mode;
        let framebuffer = &mut *self.framebuffer;
        for row in 0..height {
            let (row_x, row_y) = (corner_x + row * down.0, corner_y + row * down.1);
            for column in 0..width {
                let position = (row * width + column) as usize;
                let color = if two_bit {
                    let byte = bitmap[position / 4];
                    // Stored values are inverted: 3 in the file is background.
                    let level = 3 - ((byte >> ((3 - position % 4) * 2)) & 0x3);
                    match mode {
                        RenderMode::Bw if level < 3 => ink,
                        RenderMode::GrayscaleMsb if level == 1 || level == 2 => Color::White,
                        RenderMode::GrayscaleLsb if level == 1 => Color::White,
                        _ => continue,
                    }
                } else if (bitmap[position / 8] >> (7 - position % 8)) & 1 != 0 {
                    ink
                } else {
                    continue;
                };
                framebuffer.set(row_x + column * right.0, row_y + column * right.1, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIENTATIONS: [Orientation; 4] = [
        Orientation::Portrait,
        Orientation::LandscapeClockwise,
        Orientation::PortraitInverted,
        Orientation::LandscapeCounterClockwise,
    ];

    /// A xorshift generator: the same cases every run.
    fn generator() -> impl FnMut(i32) -> i32 {
        let mut seed = 0x2545_f491_u32;
        move |limit: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % (limit as u32)) as i32
        }
    }

    /// The pixels of a rectangle one at a time, as `fill_rect` drew them before it wrote spans.
    fn fill_by_pixels(canvas: &mut Canvas, x: i32, y: i32, width: i32, height: i32, color: Color) {
        for row in y.max(0)..y.saturating_add(height).min(canvas.screen_height()) {
            for column in x.max(0)..x.saturating_add(width).min(canvas.screen_width()) {
                canvas.draw_pixel(column, row, color);
            }
        }
    }

    #[test]
    fn spans_fill_the_pixels_one_at_a_time_would() {
        // A panel whose rows end inside a byte, and rectangles across every edge and byte end.
        let mut next = generator();
        for orientation in ORIENTATIONS {
            let mut spans = Renderer::new(Framebuffer::new(37, 21));
            let mut pixels = Renderer::new(Framebuffer::new(37, 21));
            let (mut spans, mut pixels) = (spans.canvas(orientation), pixels.canvas(orientation));
            for step in 0..2000 {
                let (x, y) = (next(50) - 8, next(50) - 8);
                let (width, height) = (next(45) - 2, next(45) - 2);
                let color = if step % 3 == 0 { Color::White } else { Color::Black };
                spans.fill_rect(x, y, width, height, color);
                fill_by_pixels(&mut pixels, x, y, width, height, color);
                assert_eq!(
                    *spans.framebuffer, *pixels.framebuffer,
                    "{orientation:?}: fill_rect({x}, {y}, {width}, {height}, {color:?})"
                );
            }
        }
    }

    #[test]
    fn huge_rectangles_are_clipped_without_overflow() {
        for orientation in ORIENTATIONS {
            let mut renderer = Renderer::new(Framebuffer::new(16, 8));
            let mut canvas = renderer.canvas(orientation);
            canvas.fill_rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX, Color::Black);
            canvas.fill_rect(-5, -5, i32::MAX, i32::MAX, Color::Black);
            canvas.fill_rect(i32::MAX, i32::MAX, i32::MAX, i32::MAX, Color::White);
            assert_eq!(canvas.dirty(), [Rect { x: 0, y: 0, width: 16, height: 8 }], "{orientation:?}");
            assert!(renderer.framebuffer().as_bytes().iter().all(|byte| *byte == 0), "{orientation:?}");
        }
    }

    /// Whether the panel pixel lies in one of the rectangles.
    fn covered(rects: &[Rect], x: i32, y: i32) -> bool {
        rects.iter().any(|rect| rect.contains(&Rect { x, y, width: 1, height: 1 }))
    }

    #[test]
    fn the_dirty_rectangles_cover_every_pixel_written() {
        // Random lines, rectangles, cleared areas and pixels, partly off the screen, on a white
        // or a black frame: every panel pixel that changed lies in a dirty rectangle.
        let mut next = generator();
        for orientation in ORIENTATIONS {
            for round in 0..200 {
                let mut renderer = Renderer::new(Framebuffer::new(53, 30));
                let ground = if round % 2 == 0 { Color::White } else { Color::Black };
                renderer.framebuffer_mut().clear(ground);
                let before = renderer.framebuffer().clone();
                let mut canvas = renderer.canvas(orientation);
                let ink = if ground == Color::White { Color::Black } else { Color::White };
                for _ in 0..(1 + next(12)) {
                    let (x, y, a, b) = (next(80) - 15, next(80) - 15, next(40) - 5, next(40) - 5);
                    match next(5) {
                        0 => canvas.fill_rect(x, y, a, b, ink),
                        1 => canvas.draw_line(x, y, x + a, y - b, ink),
                        2 => canvas.draw_rect(x, y, a, b, ink),
                        3 => canvas.clear_area(x, y, a, b, if ink == Color::White { 0xFF } else { 0x00 }),
                        _ => canvas.draw_pixel(x, y, ink),
                    }
                }
                let rects = canvas.dirty().to_vec();
                assert!(rects.len() <= MAX_DIRTY);
                let after = renderer.framebuffer();
                for y in 0..30 {
                    for x in 0..53 {
                        if before.get(x, y) != after.get(x, y) {
                            assert!(
                                covered(&rects, x, y),
                                "{orientation:?} round {round}: ({x}, {y}) not in {rects:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn far_apart_drawing_keeps_its_rectangles_apart() {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        let mut canvas = renderer.canvas(Orientation::Portrait);
        assert!(canvas.dirty().is_empty(), "nothing drawn yet");
        // Two rows of a list, far apart; the second one in two parts close together.
        canvas.fill_rect(0, 100, 480, 40, Color::Black);
        canvas.fill_rect(0, 600, 200, 40, Color::Black);
        canvas.fill_rect(204, 600, 276, 40, Color::Black);
        // Portrait: logical x runs up the panel, logical y along its rows.
        assert_eq!(
            canvas.dirty(),
            [Rect { x: 100, y: 0, width: 40, height: 480 }, Rect { x: 600, y: 0, width: 40, height: 480 }]
        );
        canvas.clear_screen(Color::White);
        assert_eq!(canvas.dirty(), [Rect { x: 0, y: 0, width: 800, height: 480 }]);
    }

    #[test]
    fn many_rectangles_merge_into_a_few() {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        let mut canvas = renderer.canvas(Orientation::LandscapeCounterClockwise);
        let mut next = generator();
        let mut drawn = Vec::new();
        for _ in 0..100 {
            let (x, y) = (next(780), next(460));
            canvas.draw_pixel(x, y, Color::Black);
            drawn.push((x, y));
        }
        assert_eq!(canvas.dirty().len(), MAX_DIRTY);
        assert!(drawn.iter().all(|&(x, y)| covered(canvas.dirty(), x, y)));
    }

    #[test]
    fn steps_map_the_pixels_to_panel_points_as_to_panel_does() {
        // Glyphs and bitmap rows are mapped by steps from a corner: the same panel points as
        // `to_panel` on the screen, and points off the panel off it.
        let renderer = Renderer::new(Framebuffer::new(37, 21));
        let mut next = generator();
        for orientation in ORIENTATIONS {
            let view = renderer.view(orientation);
            for _ in 0..500 {
                let (x, y) = (next(60) - 10, next(60) - 10);
                let ((corner_x, corner_y), right, down) = view.panel_steps(x, y);
                let (column, row) = (next(12), next(12));
                let panel = (corner_x + column * right.0 + row * down.0, corner_y + column * right.1 + row * down.1);
                let on_panel = (0..37).contains(&panel.0) && (0..21).contains(&panel.1);
                match view.to_panel(x + column, y + row) {
                    Some(mapped) => assert_eq!(panel, mapped, "{orientation:?} ({x}, {y}) + ({column}, {row})"),
                    None => assert!(!on_panel, "{orientation:?} ({x}, {y}) + ({column}, {row}) lands on {panel:?}"),
                }
            }
        }
    }

    #[test]
    fn a_view_maps_touch_points_back_to_where_they_were_drawn() {
        let renderer = Renderer::new(Framebuffer::new(800, 480));
        for orientation in ORIENTATIONS {
            let view = renderer.view(orientation);
            for (x, y) in [(0, 0), (10, 20), (view.screen_width() - 1, view.screen_height() - 1)] {
                let (panel_x, panel_y) = view.to_panel(x, y).expect("on the screen");
                assert_eq!(view.from_panel(panel_x, panel_y), Some((x, y)), "{orientation:?}");
            }
            assert_eq!(view.to_panel(view.screen_width(), 0), None);
            assert_eq!(view.from_panel(800, 0), None);
        }
    }
}
