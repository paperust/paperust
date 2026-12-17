//! The status line under the page of a book: the page of how many and the battery charge on
//! the left, the name of the book on the right when it fits.

use std::fmt::Write;

use paperust_fonts::Style;
use paperust_gfx::Canvas;

use crate::Theme;

/// What the status line shows of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// The page shown, counted from 1.
    pub page: usize,
    /// The pages laid out so far.
    pub pages: usize,
    /// More pages are still being laid out: a `+` follows their count.
    pub growing: bool,
    /// The battery charge in percent: `None` without a gauge, `Some(None)` while unknown, which
    /// shows `--%` as the C++ status bar does.
    pub battery: Option<Option<u16>>,
}

/// The status line of a book. It keeps the name of the book and the text of the page number,
/// so that a page turn writes the line without allocating.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusBar {
    name: String,
    position: String,
}

impl StatusBar {
    pub fn new(name: String) -> Self {
        Self { name, position: String::new() }
    }

    /// Draws the line at height `y`, `margin` from both sides of the screen.
    pub fn draw(&mut self, r: &mut Canvas, t: &Theme, margin: i32, y: i32, status: Status) {
        let font = t.metrics.small_font;
        let more = if status.growing { "+" } else { "" };
        self.position.clear();
        let _ = write!(self.position, "{} / {}{more}", status.page, status.pages);
        let _ = match status.battery {
            Some(Some(percentage)) => write!(self.position, "    {percentage}%"),
            Some(None) => self.position.write_str("    --%"),
            None => Ok(()),
        };
        r.draw_text(font, margin, y, &self.position, t.ink_black(), Style::Regular);
        let name_width = r.text_width(font, &self.name, Style::Regular);
        let name_x = r.screen_width() - margin - name_width;
        if name_x > margin + r.text_width(font, &self.position, Style::Regular) + 16 {
            r.draw_text(font, name_x, y, &self.name, t.ink_black(), Style::Regular);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_gfx::{Orientation, Rect, Renderer};
    use paperust_platform::Framebuffer;

    #[test]
    fn the_line_writes_only_its_text_at_the_bottom() {
        // What the canvas notes is what a partial refresh of the panel would send: for the
        // status line alone, the page number, the charge and the name, in the strip of its
        // height at the bottom of the page.
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        let mut canvas = renderer.canvas(Orientation::LandscapeCounterClockwise);
        let status = Status { page: 12, pages: 345, growing: true, battery: Some(Some(87)) };
        StatusBar::new("A book".into()).draw(&mut canvas, &Theme::light(), 20, 455, status);
        let line = canvas.line_height(Theme::light().metrics.small_font);
        let dirty = canvas.dirty();
        assert_eq!(dirty.len(), 3, "the page, the charge and the name apart: {dirty:?}");
        let strip = Rect { x: 20, y: 455, width: 760, height: line };
        assert!(dirty.iter().all(|rect| strip.contains(rect)), "{dirty:?} in {strip:?}");
    }
}
