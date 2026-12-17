//! UI elements of the reader: free functions `draw_*(renderer, theme, ...)` ported from
//! `src/ui/Elements.cpp` of the C++ firmware, and its themes (`Theme.h`).
//!
//! Texts the C++ elements take from `I18n` are parameters here, as `&str`: a caller with bytes
//! of unknown encoding (a network name) makes them text first.

mod clock;
mod game2048;
mod home;
mod keyboard;
pub mod list;
mod qr;
#[cfg(test)]
mod tests;

pub use clock::{ClockView, draw_clock, format_date};
pub use game2048::{Game2048Layout, draw_game2048, game2048_arrow_at, game2048_layout};
pub use home::{CardDimensions, HomeHit, HomeView, MAX_AUTHOR_BYTES, MAX_TITLE_BYTES, copy_utf8_safe, draw_home};
pub use keyboard::{Key, KeyboardHit, KeyboardState, KeyboardView, draw_keyboard_view};
pub use list::{ListState, Row, RowSource};
use paperust_builtin_fonts as builtin;
use paperust_fonts::Style;
use paperust_gfx::Renderer;
use paperust_platform::Color;
pub use qr::{QR_PADDING, QR_SIZE, draw_qr_code};

/// Colours and metrics of the interface (`Theme` of C++). The app draws in the light theme;
/// the dark one is the platform's inversion of the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Text, frames and the fill of a selected row.
    pub ink: Color,
    /// The background, and the text of a selected row.
    pub paper: Color,
    pub metrics: Metrics,
}

/// Margins, row sizes and fonts of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metrics {
    pub margin_top: i32,
    pub margin_side: i32,
    pub item_height: i32,
    pub item_padding_x: i32,
    /// Room right of the value of a row.
    pub item_value_padding: i32,
    pub ui_font: i32,
    pub small_font: i32,
    /// Font of titles.
    pub title_font: i32,
}

impl Theme {
    /// `getBuiltinLightTheme`: black on white.
    pub const fn light() -> Self {
        Self {
            ink: Color::Black,
            paper: Color::White,
            metrics: Metrics {
                margin_top: 9,
                margin_side: 3,
                item_height: 30,
                item_padding_x: 8,
                item_value_padding: 20,
                ui_font: builtin::UI,
                small_font: builtin::SMALL,
                title_font: builtin::READER_SMALL,
            },
        }
    }

    /// `getBuiltinDarkTheme`: white on black.
    pub const fn dark() -> Self {
        Self { ink: Color::White, paper: Color::Black, metrics: Self::light().metrics }
    }

    /// Whether the ink is black, as the renderer takes the colour of text.
    pub(crate) fn ink_black(&self) -> bool {
        self.ink == Color::Black
    }

    /// Whether the paper is black: the colour of the text of a selected row.
    pub(crate) fn paper_black(&self) -> bool {
        self.paper == Color::Black
    }

    /// The paper as a byte of the frame buffer, for `clear_area`.
    pub(crate) fn paper_byte(&self) -> u8 {
        if self.paper_black() { 0x00 } else { 0xFF }
    }
}

/// `title`: bold reader text centred across the screen.
pub fn draw_title(r: &mut Renderer, t: &Theme, y: i32, text: &str) {
    r.draw_centered_text(t.metrics.title_font, y, text, t.ink_black(), Style::Bold);
}

/// `brandTitle`.
pub(crate) fn draw_brand_title(r: &mut Renderer, t: &Theme, y: i32, text: &str) {
    r.draw_text(t.metrics.title_font, 10, y, text, t.ink_black(), Style::Bold);
}

/// The row box of list elements: x, width and the top of the text.
fn row(r: &Renderer, t: &Theme, y: i32, height: i32, font_id: i32) -> (i32, i32, i32) {
    let x = t.metrics.margin_side;
    let w = r.screen_width() - 2 * t.metrics.margin_side;
    (x, w, y + (height - r.line_height(font_id)) / 2)
}

/// `enumValue`: a label with its value on the right.
pub fn draw_enum_value(r: &mut Renderer, t: &Theme, y: i32, label: &str, value: &str, selected: bool, height: i32) {
    let (x, w, text_y) = row(r, t, y, height, t.metrics.ui_font);
    let value_width = r.text_width(t.metrics.ui_font, value, Style::Regular);
    let value_x = r.screen_width() - t.metrics.margin_side - value_width - t.metrics.item_value_padding;
    let (label_black, value_black) = if selected {
        r.fill_rect(x, y, w, height, t.ink);
        (t.paper_black(), t.paper_black())
    } else {
        (t.ink_black(), t.ink_black())
    };
    r.draw_text(t.metrics.ui_font, x + t.metrics.item_padding_x, text_y, label, label_black, Style::Regular);
    r.draw_text(t.metrics.ui_font, value_x, text_y, value, value_black, Style::Regular);
}

/// `progress`: a bar with the percentage below it.
pub fn draw_progress(r: &mut Renderer, t: &Theme, y: i32, current: i32, total: i32) {
    let x = t.metrics.margin_side + 20;
    let w = r.screen_width() - 2 * (t.metrics.margin_side + 20);
    let h = 16;
    let bar_y = y + 2;
    r.draw_rect(x, bar_y, w, h, t.ink);
    if total > 0 {
        let fill = (w - 4).saturating_mul(current) / total;
        if fill > 0 {
            r.fill_rect(x + 2, bar_y + 2, fill, h - 4, t.ink);
        }
    }
    let text = if total > 0 { format!("{}%", current.saturating_mul(100) / total) } else { "0%".to_string() };
    r.draw_centered_text(t.metrics.small_font, y + h + 5, &text, t.ink_black(), Style::Regular);
}

/// `drawBatteryBody`: a 30 × 14 battery filled to `percent`, with a bolt when charging.
fn draw_battery_body(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    const BATT_W: i32 = 30;
    const BATT_H: i32 = 14;
    const TIP_W: i32 = 3;
    const TIP_H: i32 = 6;
    let primary = t.ink;
    r.draw_rect(x, y, BATT_W, BATT_H, primary);
    r.fill_rect(x + BATT_W, y + (BATT_H - TIP_H) / 2, TIP_W, TIP_H, primary);
    let bounded = percent.min(100);
    let fill = if bounded > 0 { (BATT_W - 4) * bounded / 100 } else { 0 };
    if fill > 0 {
        r.fill_rect(x + 2, y + 2, fill, BATT_H - 4, primary);
    }
    if charging {
        let cx = x + BATT_W / 2;
        let top = y + 2;
        let bottom = y + BATT_H - 3;
        let middle = (top + bottom) / 2;
        r.fill_rect(cx - 3, top - 1, 7, bottom - top + 3, t.paper);
        r.draw_line(cx + 2, top, cx - 1, middle, primary);
        r.draw_line(cx - 1, middle, cx + 1, middle, primary);
        r.draw_line(cx + 1, middle, cx - 2, bottom, primary);
    }
}

/// `batteryIcon`: the battery filled in quarters.
pub(crate) fn draw_battery_icon(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    let bounded = percent.min(100);
    let level = if bounded > 0 { (bounded + 12) / 25 } else { 0 };
    draw_battery_body(r, t, x, y, level * 25, charging);
}

/// `battery`: the battery and its percentage; `--%` for a negative one.
pub(crate) fn draw_battery(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    draw_battery_body(r, t, x, y + 3, percent, charging);
    let text = if percent < 0 { "--%".to_string() } else { format!("{percent}%") };
    r.draw_text(t.metrics.small_font, x + 30 + 3 + 5, y, text, t.ink_black(), Style::Regular);
}

/// `bookPlaceholder`: a drawn book with `no_cover` on it (`NO_COVER` in C++).
pub(crate) fn draw_book_placeholder(
    r: &mut Renderer,
    t: &Theme,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    no_cover: &str,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let fg = t.ink;
    r.fill_rect(x, y, width, height, t.paper);
    if width < 50 || height < 50 {
        return;
    }
    let scale = (width as f32 / 400.0).min(height as f32 / 500.0);
    let design_w = (400.0 * scale) as i32;
    let design_h = (500.0 * scale) as i32;
    let offset_x = x + (width - design_w) / 2;
    let offset_y = y + (height - design_h) / 2;
    let sx = |v: i32| offset_x + (v as f32 * scale) as i32;
    let sy = |v: i32| offset_y + (v as f32 * scale) as i32;
    let sw = |v: i32| ((v as f32 * scale) as i32).max(1);
    let thick = sw(4).max(2);
    let thick_rect = |r: &mut Renderer, rx: i32, ry: i32, rw: i32, rh: i32| {
        r.fill_rect(rx, ry, rw, thick, fg);
        r.fill_rect(rx, ry + rh - thick, rw, thick, fg);
        r.fill_rect(rx, ry, thick, rh, fg);
        r.fill_rect(rx + rw - thick, ry, thick, rh, fg);
    };
    r.fill_rect(sx(20), sy(35), sw(20), sw(430), fg);
    thick_rect(r, sx(330), sy(35), sw(50), sw(430));
    for page_y in [65, 110, 155, 200, 245] {
        r.fill_rect(sx(340), sy(page_y), sw(35), thick, fg);
    }
    thick_rect(r, sx(35), sy(35), sw(295), sw(430));
    let (bm_x, bm_y, bm_w, bm_h) = (sx(280), sy(35), sw(40), sw(45));
    r.fill_rect(bm_x, bm_y, bm_w, bm_h, fg);
    let triangle_top = bm_y + bm_h;
    let triangle_tip = sy(100);
    let bm_center = bm_x + bm_w / 2;
    // The tip is at least two rows below the top for any area of 50 × 50 or more: no division
    // by zero.
    for ty in triangle_top..=triangle_tip {
        let half = (bm_w / 2 * (triangle_tip - ty)).checked_div(triangle_tip - triangle_top).unwrap_or(0);
        if half > 0 {
            r.draw_line(bm_center - half, ty, bm_center + half, ty, fg);
        }
    }
    let center_x = sx(35) + sw(295) / 2;
    let center_y = sy(35) + sw(430) / 2;
    let text_x = center_x - r.text_width(t.metrics.ui_font, no_cover, Style::Regular) / 2;
    let text_y = center_y - r.line_height(t.metrics.ui_font) / 2;
    r.draw_text(t.metrics.ui_font, text_x, text_y, no_cover, t.ink_black(), Style::Regular);
}

/// `centeredTextWrapped`: text wrapped to `max_width`, each line centred; returns the lines.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_centered_text_wrapped(
    r: &mut Renderer,
    font_id: i32,
    y: i32,
    text: &str,
    max_width: i32,
    max_lines: i32,
    black: bool,
    style: Style,
) -> i32 {
    if text.as_bytes().first().is_none_or(|byte| *byte == 0) || max_width <= 0 || max_lines <= 0 {
        return 0;
    }
    let lines = r.wrap_text_with_hyphenation(font_id, text, max_width, max_lines as usize, style);
    let line_height = r.line_height(font_id);
    let mut line_y = y;
    for line in &lines {
        r.draw_centered_text(font_id, line_y, line, black, style);
        line_y += line_height;
    }
    lines.len() as i32
}

/// `centeredText`: UI text in at most two centred lines.
pub fn draw_centered_text(r: &mut Renderer, t: &Theme, y: i32, text: &str) -> i32 {
    let max_width = r.screen_width() - 2 * (t.metrics.margin_side + t.metrics.item_padding_x);
    draw_centered_text_wrapped(r, t.metrics.ui_font, y, text, max_width, 2, t.ink_black(), Style::Regular)
}

/// `CoverHelpers::calculateCenteredRect`: where an image goes in a viewport. A smaller image
/// is centred as it is; a larger one keeps its ratio and touches two sides, its size given by
/// the viewport as C++ passes it to `drawBitmap`, which scales it down.
pub fn centered_rect(image_width: i32, image_height: i32, x: i32, y: i32, width: i32, height: i32) -> Rect {
    let mut rect = Rect { x: 0, y: 0, width, height };
    if image_width > width || image_height > height {
        let image_ratio = image_width as f32 / image_height.max(1) as f32;
        let viewport_ratio = width as f32 / height.max(1) as f32;
        if image_ratio > viewport_ratio {
            rect.x = x;
            rect.y = y + (height - (width as f32 / image_ratio) as i32) / 2;
        } else {
            rect.x = x + (width - (height as f32 * image_ratio) as i32) / 2;
            rect.y = y;
        }
    } else {
        rect.x = x + (width - image_width) / 2;
        rect.y = y + (height - image_height) / 2;
    }
    rect
}

/// A rectangle of the screen (`touch::Rect`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    /// `touch::Rect::contains`.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.width > 0
            && self.height > 0
            && x >= self.x
            && y >= self.y
            && x < self.x + self.width
            && y < self.y + self.height
    }
}

/// The box of a confirmation dialog and its two buttons (`touch::DialogLayout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogLayout {
    pub bounds: Rect,
    pub choices: [Rect; 2],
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
pub fn confirmation_dialog_bounds(r: &Renderer, t: &Theme, message: &str) -> DialogLayout {
    let dialog_width = r.screen_width() - 60;
    let wraps = r.text_width(t.metrics.ui_font, message, Style::Regular) > dialog_width - 40;
    let height = 160 + if wraps { r.line_height(t.metrics.ui_font) } else { 0 };
    confirmation_dialog_layout(r.screen_width(), r.screen_height(), height)
}

/// `dialog`: a title, a message and two buttons, `yes` and `no` (`YES` and `NO` in C++);
/// `selected` 0 or 1 marks one.
#[allow(clippy::too_many_arguments)]
pub fn draw_dialog(r: &mut Renderer, t: &Theme, title: &str, message: &str, selected: i32, yes: &str, no: &str) {
    let layout = confirmation_dialog_bounds(r, t, message);
    let Rect { x, y, width, height } = layout.bounds;
    r.clear_area(x, y, width, height, t.paper_byte());
    r.draw_rect(x, y, width, height, t.ink);
    r.draw_centered_text(t.metrics.title_font, y + 20, title, t.ink_black(), Style::Bold);
    draw_centered_text_wrapped(r, t.metrics.ui_font, y + 60, message, width - 40, 2, t.ink_black(), Style::Regular);

    let [yes_box, no_box] = layout.choices;
    let text_y = yes_box.y + (yes_box.height - r.line_height(t.metrics.ui_font)) / 2;
    if selected == 0 {
        r.fill_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, t.ink);
        // C++ also draws the word across the whole screen here.
        r.draw_centered_text(t.metrics.ui_font, text_y, yes, t.paper_black(), Style::Regular);
    } else {
        r.draw_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, t.ink);
    }
    let yes_x = yes_box.x + (yes_box.width - r.text_width(t.metrics.ui_font, yes, Style::Regular)) / 2;
    let yes_black = if selected == 0 { t.paper_black() } else { t.ink_black() };
    r.draw_text(t.metrics.ui_font, yes_x, text_y, yes, yes_black, Style::Regular);

    if selected == 1 {
        r.fill_rect(no_box.x, no_box.y, no_box.width, no_box.height, t.ink);
    } else {
        r.draw_rect(no_box.x, no_box.y, no_box.width, no_box.height, t.ink);
    }
    let no_x = no_box.x + (no_box.width - r.text_width(t.metrics.ui_font, no, Style::Regular)) / 2;
    let no_black = if selected == 1 { t.paper_black() } else { t.ink_black() };
    r.draw_text(t.metrics.ui_font, no_x, text_y, no, no_black, Style::Regular);
}

/// Width of a button of the button bar (`GfxRenderer::BUTTON_HINT_WIDTH`).
pub const BUTTON_HINT_WIDTH: i32 = 106;
/// Widest label of a button (`BUTTON_HINT_MAX_TEXT_WIDTH`).
const BUTTON_HINT_MAX_TEXT_WIDTH: i32 = BUTTON_HINT_WIDTH - 2 * 6;

/// `buttonBarButtonRect`: the button `index` of four, along the bottom of the screen.
pub fn button_bar_button_rect(index: i32, screen_width: i32, screen_height: i32, button_width: i32) -> Rect {
    if !(0..4).contains(&index) || screen_width <= 0 || screen_height <= 0 || button_width <= 0 {
        return Rect::default();
    }
    let total_gap = if screen_width > 4 * button_width { screen_width - 4 * button_width } else { 0 };
    let x = total_gap * (index + 1) / 5 + index * button_width;
    Rect { x: x as i16 as i32, y: (screen_height - 50) as i16 as i32, width: button_width, height: 46 }
}

/// The button of the button bar under a point (`semanticButtonBarIndex` with the buttons in
/// their usual order).
pub fn button_bar_index(x: i32, y: i32, screen_width: i32, screen_height: i32) -> Option<i32> {
    (0..4).find(|&index| button_bar_button_rect(index, screen_width, screen_height, BUTTON_HINT_WIDTH).contains(x, y))
}

/// `buttonBar`: four framed labels; an empty one is left out.
pub fn draw_button_bar(r: &mut Renderer, t: &Theme, labels: [&str; 4]) {
    for (index, label) in (0..).zip(labels) {
        if label.as_bytes().first().is_none_or(|byte| *byte == 0) {
            continue;
        }
        let bounds = button_bar_button_rect(index, r.screen_width(), r.screen_height(), BUTTON_HINT_WIDTH);
        r.draw_rect(bounds.x, bounds.y, bounds.width, bounds.height, t.ink);
        let label = r.truncated_text(t.metrics.ui_font, label, BUTTON_HINT_MAX_TEXT_WIDTH, Style::Regular);
        let text_x = bounds.x + (bounds.width - 1 - r.text_width(t.metrics.ui_font, &label, Style::Regular)) / 2;
        r.draw_text(t.metrics.ui_font, text_x, bounds.y + 10, label, t.ink_black(), Style::Regular);
    }
}
