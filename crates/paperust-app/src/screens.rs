//! Simple full-screen messages.

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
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

/// The message of long work with a bar of how far it got: `done` of `total` parts.
pub fn draw_working(renderer: &mut Renderer, title: &str, hint: &str, (done, total): (u64, u64)) {
    draw_message(renderer, title, hint);
    let y = renderer.screen_height() / 2 + renderer.line_height(builtin::UI) + 24;
    // The bar counts in thousandths, which any size of book fits.
    let done = done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0) as i32;
    paperust_ui::draw_progress(renderer, &paperust_ui::Theme::light(), y, done, 1000);
}
