//! A question with two answers, "yes" and "no" (`dialog` of `Elements.cpp`), drawn over the
//! screen in a framed box, and the hit test of its two buttons.

use paperust_fonts::Style;
use paperust_gfx::Renderer;

use crate::{Rect, Theme, draw_centered_text_wrapped};

/// The box of a confirmation dialog and its two buttons (`touch::DialogLayout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DialogLayout {
    bounds: Rect,
    choices: [Rect; 2],
}

/// `confirmationDialogLayout`, with the `int16_t` arithmetic of C++.
fn confirmation_dialog_layout(screen_width: i32, screen_height: i32, dialog_height: i32) -> DialogLayout {
    let width = (screen_width - 60) as i16 as i32;
    let y = ((screen_height - dialog_height) / 2) as i16 as i32;
    let button_y = (y + dialog_height - 50) as i16 as i32;
    DialogLayout {
        bounds: Rect { x: 30, y, width, height: dialog_height },
        choices: [
            Rect { x: (30 + width / 2 - 100) as i16 as i32, y: button_y, width: 80, height: 30 },
            Rect { x: (30 + width / 2 + 20) as i16 as i32, y: button_y, width: 80, height: 30 },
        ],
    }
}

/// `confirmationDialogBounds`: one line taller when the message wraps.
fn confirmation_dialog_bounds(r: &Renderer, t: &Theme, message: &str) -> DialogLayout {
    let dialog_width = r.screen_width() - 60;
    let wraps = r.text_width(t.metrics.ui_font, message, Style::Regular) > dialog_width - 40;
    let height = 160 + if wraps { r.line_height(t.metrics.ui_font) } else { 0 };
    confirmation_dialog_layout(r.screen_width(), r.screen_height(), height)
}

/// A question: a title, the message and the words of its two answers (`YES` and `NO` in C++).
/// The screen that asks keeps which answer is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dialog<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub yes: &'a str,
    pub no: &'a str,
}

impl Dialog<'_> {
    /// The buttons "yes" and "no" on the screen: lower when the message takes two lines.
    pub fn buttons(&self, r: &Renderer, t: &Theme) -> [Rect; 2] {
        confirmation_dialog_bounds(r, t, self.message).choices
    }

    /// The answer whose button is at a point of the screen: true for "yes".
    pub fn answer_at(&self, r: &Renderer, t: &Theme, x: i32, y: i32) -> Option<bool> {
        let [yes, no] = self.buttons(r, t);
        if yes.contains(x, y) {
            Some(true)
        } else if no.contains(x, y) {
            Some(false)
        } else {
            None
        }
    }

    /// `dialog`: draws the question over what is on the screen, the answer `yes` marked if
    /// true, "no" otherwise.
    pub fn draw(&self, r: &mut Renderer, t: &Theme, yes_marked: bool) {
        let Self { title, message, yes, no } = *self;
        let layout = confirmation_dialog_bounds(r, t, message);
        let Rect { x, y, width, height } = layout.bounds;
        r.clear_area(x, y, width, height, t.paper_byte());
        r.draw_rect(x, y, width, height, t.ink);
        r.draw_centered_text(t.metrics.title_font, y + 20, title, t.ink_black(), Style::Bold);
        draw_centered_text_wrapped(r, t.metrics.ui_font, y + 60, message, width - 40, 2, t.ink_black(), Style::Regular);

        let [yes_box, no_box] = layout.choices;
        let text_y = yes_box.y + (yes_box.height - r.line_height(t.metrics.ui_font)) / 2;
        if yes_marked {
            r.fill_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, t.ink);
            // C++ also draws the word across the whole screen here.
            r.draw_centered_text(t.metrics.ui_font, text_y, yes, t.paper_black(), Style::Regular);
        } else {
            r.draw_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, t.ink);
        }
        let yes_x = yes_box.x + (yes_box.width - r.text_width(t.metrics.ui_font, yes, Style::Regular)) / 2;
        let yes_black = if yes_marked { t.paper_black() } else { t.ink_black() };
        r.draw_text(t.metrics.ui_font, yes_x, text_y, yes, yes_black, Style::Regular);

        if !yes_marked {
            r.fill_rect(no_box.x, no_box.y, no_box.width, no_box.height, t.ink);
        } else {
            r.draw_rect(no_box.x, no_box.y, no_box.width, no_box.height, t.ink);
        }
        let no_x = no_box.x + (no_box.width - r.text_width(t.metrics.ui_font, no, Style::Regular)) / 2;
        let no_black = if !yes_marked { t.paper_black() } else { t.ink_black() };
        r.draw_text(t.metrics.ui_font, no_x, text_y, no, no_black, Style::Regular);
    }
}
