//! The 2048 board (`src/ui/views/Game2048View.cpp`).

use paperust_fonts::Style;
use paperust_gfx::Renderer;

use crate::{Rect, Theme, draw_button_bar, draw_title, ink};

/// Where the board and the touch arrows go (`Game2048Layout`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Game2048Layout {
    pub board: Rect,
    /// Left, up, down, right; empty without touch.
    pub arrows: [Rect; 4],
    pub hint_y: i32,
}

/// `game2048Layout`, with the `int16_t` boxes of C++.
pub fn game2048_layout(width: i32, height: i32, has_touch: bool) -> Game2048Layout {
    let mut layout = Game2048Layout::default();
    let available = height - if has_touch { 300 } else { 220 };
    let cell = ((width * 9 / 10).min(available) - 18) / 4;
    let side = cell * 4 + 18;
    let top = height * if has_touch { 18 } else { 20 } / 100;
    let short = |value: i32| value as i16 as i32;
    layout.board = Rect { x: short((width - side) / 2), y: short(top), width: short(side), height: short(side) };
    layout.hint_y = top + side + 24;
    if has_touch {
        let arrow_width = (side - 36) / 4;
        for (index, arrow) in (0..).zip(layout.arrows.iter_mut()) {
            *arrow = Rect {
                x: short(layout.board.x + index * (arrow_width + 12)),
                y: short(layout.hint_y + 46),
                width: short(arrow_width),
                height: 50,
            };
        }
    }
    layout
}

/// `game2048ArrowAt`: the arrow under a point, left, up, down or right.
pub fn game2048_arrow_at(layout: &Game2048Layout, x: i32, y: i32) -> Option<usize> {
    layout.arrows.iter().position(|arrow| arrow.contains(x, y))
}

/// `renderGame2048`. `cells` are exponents (0 empty, 1 for 2, up to 17); `labels` are the score
/// word, the hint for touch or for buttons, and the four buttons.
#[allow(clippy::too_many_arguments)]
pub fn draw_game2048(
    r: &mut Renderer,
    t: &Theme,
    cells: &[u8; 16],
    score: u32,
    has_touch: bool,
    score_label: &[u8],
    hint: &[u8],
    buttons: [&[u8]; 4],
) {
    let layout = game2048_layout(r.screen_width(), r.screen_height(), has_touch);
    r.clear_screen(t.background());
    draw_title(r, t, i32::from(t.screen_margin_top), "2048");
    let mut line = score_label.to_vec();
    line.extend_from_slice(format!(": {score}").as_bytes());
    r.draw_centered_text(t.ui_font_id, 70, &line, t.primary_text_black, Style::Regular);
    let cell = (layout.board.width - 18) / 4;
    for (index, value) in (0..).zip(cells.iter().copied()) {
        let x = layout.board.x + (index % 4) * (cell + 6);
        let y = layout.board.y + (index / 4) * (cell + 6);
        let high = value >= 6;
        if high {
            r.fill_rect(x, y, cell, cell, ink(t.selection_fill_black));
        } else {
            r.draw_rect(x, y, cell, cell, ink(t.primary_text_black));
        }
        if value == 0 || value > 17 {
            continue;
        }
        let number = format!("{}", 1u32 << value);
        let fonts = [
            t.reader_font_id_large,
            t.reader_font_id_medium,
            t.reader_font_id,
            t.reader_font_id_xsmall,
            t.ui_font_id,
            t.small_font_id,
        ];
        let font = fonts
            .into_iter()
            .find(|font| r.text_width(*font, &number, Style::Bold) <= cell - 12)
            .unwrap_or(t.small_font_id);
        let text_width = r.text_width(font, &number, Style::Bold);
        let black = if high { t.selection_text_black } else { t.primary_text_black };
        let text_y = y + (cell - r.line_height(font)) / 2;
        r.draw_text(font, x + (cell - text_width) / 2, text_y, &number, black, Style::Bold);
    }
    r.draw_centered_text(t.small_font_id, layout.hint_y, hint, t.primary_text_black, Style::Regular);
    if has_touch {
        let color = ink(t.primary_text_black);
        for (index, rect) in (0..).zip(layout.arrows) {
            r.draw_rect(rect.x, rect.y, rect.width, rect.height, color);
            let (cx, cy) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
            let dx = match index {
                0 => -1,
                3 => 1,
                _ => 0,
            };
            let dy = match index {
                1 => -1,
                2 => 1,
                _ => 0,
            };
            for offset in -1..=2 {
                let x = cx + if dy != 0 { offset } else { 0 };
                let y = cy + if dx != 0 { offset } else { 0 };
                r.draw_line(x - dx * 10, y - dy * 10, x + dx * 10, y + dy * 10, color);
                r.draw_line(x + dx * 10, y + dy * 10, x + dy * 7, y - dx * 7, color);
                r.draw_line(x + dx * 10, y + dy * 10, x - dy * 7, y + dx * 7, color);
            }
        }
    }
    draw_button_bar(r, t, buttons, false);
}
