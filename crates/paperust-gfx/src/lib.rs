//! Renderer for the one-bit framebuffer.
//!
//! Coordinates are logical: the origin is the top-left corner of the screen as the user holds
//! the device. The framebuffer keeps the panel's native landscape layout, so every pixel goes
//! through the orientation mapping. Pixel output matches `GfxRenderer` of the C++ firmware;
//! `tests/text.rs` compares whole frames.

use paperust_fonts::{FontFamily, Glyph, Style};
use paperust_platform::{Color, Framebuffer};
use paperust_text::{Codepoints, is_combining_mark};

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

/// Which plane a draw call produces. Anti-aliased glyphs have four levels: 0 is background,
/// 3 is full ink, 1 and 2 are the gray levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Black-and-white frame: every non-background level is drawn.
    Bw,
    /// Least significant grayscale plane: marks the darker gray level.
    GrayscaleLsb,
    /// Most significant grayscale plane: marks both gray levels.
    GrayscaleMsb,
}

pub struct Renderer<'f> {
    framebuffer: Framebuffer,
    orientation: Orientation,
    mode: RenderMode,
    fonts: Vec<(i32, FontFamily<'f>)>,
}

impl<'f> Renderer<'f> {
    pub fn new(framebuffer: Framebuffer) -> Self {
        Self { framebuffer, orientation: Orientation::Portrait, mode: RenderMode::Bw, fonts: Vec::new() }
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.framebuffer
    }

    pub fn framebuffer_mut(&mut self) -> &mut Framebuffer {
        &mut self.framebuffer
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    pub fn set_render_mode(&mut self, mode: RenderMode) {
        self.mode = mode;
    }

    /// Registers a font family under an identifier, replacing a previous one.
    pub fn insert_font(&mut self, id: i32, family: FontFamily<'f>) {
        match self.fonts.iter_mut().find(|(existing, _)| *existing == id) {
            Some(entry) => entry.1 = family,
            None => self.fonts.push((id, family)),
        }
    }

    fn family(&self, id: i32) -> Option<&FontFamily<'f>> {
        self.fonts.iter().find(|(existing, _)| *existing == id).map(|(_, family)| family)
    }

    /// Logical screen width in the current orientation.
    pub fn screen_width(&self) -> i32 {
        match self.orientation {
            Orientation::Portrait | Orientation::PortraitInverted => i32::from(self.framebuffer.height()),
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => {
                i32::from(self.framebuffer.width())
            }
        }
    }

    /// Logical screen height in the current orientation.
    pub fn screen_height(&self) -> i32 {
        match self.orientation {
            Orientation::Portrait | Orientation::PortraitInverted => i32::from(self.framebuffer.width()),
            Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => {
                i32::from(self.framebuffer.height())
            }
        }
    }

    /// Fills the framebuffer with one colour.
    pub fn clear_screen(&mut self, color: Color) {
        self.framebuffer.clear(color);
    }

    /// Maps logical coordinates to panel coordinates; `None` outside the screen.
    pub fn to_panel(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        if x < 0 || y < 0 || x >= self.screen_width() || y >= self.screen_height() {
            return None;
        }
        let (panel_width, panel_height) = (i32::from(self.framebuffer.width()), i32::from(self.framebuffer.height()));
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
        let (panel_width, panel_height) = (i32::from(self.framebuffer.width()), i32::from(self.framebuffer.height()));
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

    /// Sets a pixel at logical coordinates. Pixels outside the screen are ignored.
    pub fn draw_pixel(&mut self, x: i32, y: i32, color: Color) {
        if let Some((panel_x, panel_y)) = self.to_panel(x, y) {
            self.framebuffer.set(panel_x, panel_y, color);
        }
    }

    /// Fills a rectangle; the part outside the screen is ignored.
    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: Color) {
        for row in y.max(0)..(y + height).min(self.screen_height()) {
            for column in x.max(0)..(x + width).min(self.screen_width()) {
                self.draw_pixel(column, row, color);
            }
        }
    }

    /// Reads a pixel at logical coordinates; `None` outside the screen.
    pub fn pixel(&self, x: i32, y: i32) -> Option<Color> {
        let (panel_x, panel_y) = self.to_panel(x, y)?;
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

    /// Distance between baselines of a font; 0 for an unknown font.
    pub fn line_height(&self, font_id: i32) -> i32 {
        self.family(font_id).map_or(0, |family| i32::from(family.regular.advance_y()))
    }

    pub fn ascender(&self, font_id: i32) -> i32 {
        self.family(font_id).map_or(0, |family| i32::from(family.regular.ascender()))
    }

    /// Advance of the space glyph of the regular face.
    pub fn space_width(&self, font_id: i32) -> i32 {
        self.family(font_id)
            .and_then(|family| family.glyph(u32::from(b' '), Style::Regular))
            .map_or(0, |glyph| i32::from(glyph.advance_x))
    }

    /// Width of a text in pixels; 0 for an unknown font.
    pub fn text_width(&self, font_id: i32, text: impl AsRef<[u8]>, style: Style) -> i32 {
        self.family(font_id).map_or(0, |family| family.font(style).text_width(text.as_ref()))
    }

    /// Draws a line of text. `y` is the top of the line; the baseline is `y` plus the ascender.
    /// `black` selects ink colour in black-and-white mode.
    pub fn draw_text(&mut self, font_id: i32, x: i32, y: i32, text: impl AsRef<[u8]>, black: bool, style: Style) {
        let Some(family) = self.family(font_id).copied() else { return };
        let baseline = y + i32::from(family.regular.ascender());
        let mut cursor = x;
        let mut last_base_x = x;
        let mut last_base_advance = 0;
        for cp in Codepoints::new(text.as_ref()) {
            if is_combining_mark(cp) {
                // Centre the mark over the previous base glyph, one pixel higher.
                if let Some(glyph) = family.glyph(cp, style) {
                    let mark_x = last_base_x + last_base_advance / 2 - i32::from(glyph.width) / 2;
                    self.render_char(&family, cp, mark_x, baseline - 1, black, style);
                }
            } else {
                last_base_x = cursor;
                cursor = self.render_char(&family, cp, cursor, baseline, black, style);
                last_base_advance = cursor - last_base_x;
            }
        }
    }

    /// Draws one glyph with its origin at `(x, baseline)` and returns the next cursor position.
    fn render_char(
        &mut self,
        family: &FontFamily<'f>,
        cp: u32,
        x: i32,
        baseline: i32,
        black: bool,
        style: Style,
    ) -> i32 {
        let font = *family.font(style);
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

        self.blit_glyph(&glyph, font.bitmap(&glyph), font.is_two_bit(), x, baseline, black);
        if is_combining_mark(cp) { x } else { x + i32::from(glyph.advance_x) }
    }

    fn blit_glyph(&mut self, glyph: &Glyph, bitmap: &[u8], two_bit: bool, x: i32, baseline: i32, black: bool) {
        let (width, height) = (i32::from(glyph.width), i32::from(glyph.height));
        let left = x + i32::from(glyph.left);
        let top = baseline - i32::from(glyph.top);
        let ink = if black { Color::Black } else { Color::White };
        for row in 0..height {
            for column in 0..width {
                let position = (row * width + column) as usize;
                let color = if two_bit {
                    let byte = bitmap[position / 4];
                    // Stored values are inverted: 3 in the file is background.
                    let level = 3 - ((byte >> ((3 - position % 4) * 2)) & 0x3);
                    match self.mode {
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
                self.draw_pixel(left + column, top + row, color);
            }
        }
    }
}
