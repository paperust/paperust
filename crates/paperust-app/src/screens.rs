//! Simple full-screen messages.

use paperust_fonts::{Style, builtin};
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::Color;

/// Draws a short centred message with a hint below it, in portrait like every screen but the
/// page of a book.
pub fn draw_message(renderer: &mut Renderer, title: &str, hint: &str) {
    renderer.set_orientation(Orientation::Portrait);
    renderer.clear_screen(Color::White);
    let centre = |renderer: &Renderer, font: i32, text: &str, style: Style| {
        (renderer.screen_width() - renderer.text_width(font, text, style)) / 2
    };
    let y = renderer.screen_height() / 2 - renderer.line_height(builtin::READER_LARGE);
    let x = centre(renderer, builtin::READER_LARGE, title, Style::Bold);
    renderer.draw_text(builtin::READER_LARGE, x, y, title, true, Style::Bold);
    let x = centre(renderer, builtin::UI, hint, Style::Regular);
    renderer.draw_text(builtin::UI, x, y + renderer.line_height(builtin::READER_LARGE) + 8, hint, true, Style::Regular);
}
