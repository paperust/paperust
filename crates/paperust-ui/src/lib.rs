//! UI elements of the reader: free functions `draw_*(renderer, theme, ...)` ported from
//! `src/ui/Elements.cpp` of the C++ firmware, and its themes (`Theme.h`).
//!
//! Not ported yet: `bookCard` (with covers) and the logos of the network screens. Texts the
//! C++ elements take from `I18n` are parameters here; text is bytes, as in C++.

mod clock;
mod game2048;
mod home;
mod keyboard;
mod qr;

pub use clock::{ClockView, draw_clock, format_date, local_time};
pub use game2048::{Game2048Layout, draw_game2048, game2048_arrow_at, game2048_layout};
pub use home::{
    CardDimensions, HomeHit, HomeView, MAX_AUTHOR_BYTES, MAX_TITLE_BYTES, copy_utf8_safe, draw_home, draw_home_battery,
};
pub use keyboard::{
    CTRL_BACKSPACE, CTRL_CONFIRM, KeyboardHit, KeyboardState, KeyboardView, draw_keyboard, draw_keyboard_view,
};
use paperust_builtin_fonts as builtin;
use paperust_fonts::Style;
use paperust_gfx::Renderer;
use paperust_platform::Color;
pub use qr::{QR_MODULE_SIZE, QR_MODULES, QR_PADDING, QR_SIZE, QR_VERSION, draw_qr_code};

/// Colours, layout and fonts of the interface (`Theme`). Colours are true for black, as in C++.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub inverted_mode: bool,
    pub selection_fill_black: bool,
    pub selection_text_black: bool,
    pub primary_text_black: bool,
    pub secondary_text_black: bool,
    /// Colour the screen is cleared with: 0x00 black, 0xFF white.
    pub background_color: u8,
    pub screen_margin_top: u8,
    pub screen_margin_side: u8,
    pub item_height: u8,
    pub item_spacing: u8,
    pub item_padding_x: u8,
    pub item_value_padding: u8,
    pub ui_font_id: i32,
    pub small_font_id: i32,
    pub reader_font_id: i32,
    pub reader_font_id_xsmall: i32,
    pub reader_font_id_medium: i32,
    pub reader_font_id_large: i32,
}

impl Theme {
    /// `getBuiltinLightTheme`.
    pub fn light() -> Self {
        Self {
            inverted_mode: false,
            selection_fill_black: true,
            selection_text_black: false,
            primary_text_black: true,
            secondary_text_black: true,
            background_color: 0xFF,
            screen_margin_top: 9,
            screen_margin_side: 3,
            item_height: 30,
            item_spacing: 0,
            item_padding_x: 8,
            item_value_padding: 20,
            ui_font_id: builtin::UI,
            small_font_id: builtin::SMALL,
            reader_font_id: builtin::READER_SMALL,
            reader_font_id_xsmall: builtin::READER_XSMALL,
            reader_font_id_medium: builtin::READER_MEDIUM,
            reader_font_id_large: builtin::READER_LARGE,
        }
    }

    /// `getBuiltinDarkTheme`.
    pub fn dark() -> Self {
        Self {
            inverted_mode: true,
            selection_fill_black: false,
            selection_text_black: true,
            primary_text_black: false,
            secondary_text_black: false,
            background_color: 0x00,
            ..Self::light()
        }
    }

    /// The colour the screen is cleared with.
    pub fn background(&self) -> Color {
        if self.background_color == 0x00 { Color::Black } else { Color::White }
    }
}

fn ink(black: bool) -> Color {
    if black { Color::Black } else { Color::White }
}

/// `title`: bold reader text centred across the screen.
pub fn draw_title(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>) {
    let text = text.as_ref();
    r.draw_centered_text(t.reader_font_id, y, text, t.primary_text_black, Style::Bold);
}

/// `brandTitle`.
pub fn draw_brand_title(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>) {
    let text = text.as_ref();
    r.draw_text(t.reader_font_id, 10, y, text, t.primary_text_black, Style::Bold);
}

/// The row box of list elements: x, width and the top of the text.
fn row(r: &Renderer, t: &Theme, y: i32, height: i32, font_id: i32) -> (i32, i32, i32) {
    let x = i32::from(t.screen_margin_side);
    let w = r.screen_width() - 2 * i32::from(t.screen_margin_side);
    (x, w, y + (height - r.line_height(font_id)) / 2)
}

/// `menuItem`.
pub fn draw_menu_item(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>, selected: bool) {
    let text = text.as_ref();
    let (x, w, text_y) = row(r, t, y, i32::from(t.item_height), t.ui_font_id);
    if selected {
        r.fill_rect(x, y, w, i32::from(t.item_height), ink(t.selection_fill_black));
        r.draw_text(
            t.ui_font_id,
            x + i32::from(t.item_padding_x),
            text_y,
            text,
            t.selection_text_black,
            Style::Regular,
        );
    } else {
        r.draw_text(t.ui_font_id, x + i32::from(t.item_padding_x), text_y, text, t.primary_text_black, Style::Regular);
    }
}

/// `toggle`; `value` is the text of the state (`ON` or `OFF` in C++).
pub fn draw_toggle(
    r: &mut Renderer,
    t: &Theme,
    y: i32,
    label: impl AsRef<[u8]>,
    value: impl AsRef<[u8]>,
    selected: bool,
) {
    let label = label.as_ref();
    let value = value.as_ref();
    let (x, w, text_y) = row(r, t, y, i32::from(t.item_height), t.ui_font_id);
    let value_x = r.screen_width() - i32::from(t.screen_margin_side) - 50;
    let (label_black, value_black) = if selected {
        r.fill_rect(x, y, w, i32::from(t.item_height), ink(t.selection_fill_black));
        (t.selection_text_black, t.selection_text_black)
    } else {
        (t.primary_text_black, t.secondary_text_black)
    };
    r.draw_text(t.ui_font_id, x + i32::from(t.item_padding_x), text_y, label, label_black, Style::Regular);
    r.draw_text(t.ui_font_id, value_x, text_y, value, value_black, Style::Regular);
}

/// `enumValue`: a label with its value on the right.
pub fn draw_enum_value(
    r: &mut Renderer,
    t: &Theme,
    y: i32,
    label: impl AsRef<[u8]>,
    value: impl AsRef<[u8]>,
    selected: bool,
    height: i32,
) {
    let label = label.as_ref();
    let value = value.as_ref();
    let (x, w, text_y) = row(r, t, y, height, t.ui_font_id);
    let value_width = r.text_width(t.ui_font_id, value, Style::Regular);
    let value_x = r.screen_width() - i32::from(t.screen_margin_side) - value_width - i32::from(t.item_value_padding);
    let (label_black, value_black) = if selected {
        r.fill_rect(x, y, w, height, ink(t.selection_fill_black));
        (t.selection_text_black, t.selection_text_black)
    } else {
        (t.primary_text_black, t.secondary_text_black)
    };
    r.draw_text(t.ui_font_id, x + i32::from(t.item_padding_x), text_y, label, label_black, Style::Regular);
    r.draw_text(t.ui_font_id, value_x, text_y, value, value_black, Style::Regular);
}

/// `progress`: a bar with the percentage below it.
pub fn draw_progress(r: &mut Renderer, t: &Theme, y: i32, current: i32, total: i32) {
    let x = i32::from(t.screen_margin_side) + 20;
    let w = r.screen_width() - 2 * (i32::from(t.screen_margin_side) + 20);
    let h = 16;
    let bar_y = y + 2;
    r.draw_rect(x, bar_y, w, h, ink(t.primary_text_black));
    if total > 0 {
        let fill = (w - 4).saturating_mul(current) / total;
        if fill > 0 {
            r.fill_rect(x + 2, bar_y + 2, fill, h - 4, ink(t.primary_text_black));
        }
    }
    let text = if total > 0 { format!("{}%", current.saturating_mul(100) / total) } else { "0%".to_string() };
    r.draw_centered_text(t.small_font_id, y + h + 5, &text, t.primary_text_black, Style::Regular);
}

/// `text`: a line of UI text at the left margin.
pub fn draw_text_line(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>) {
    let text = text.as_ref();
    r.draw_text(
        t.ui_font_id,
        i32::from(t.screen_margin_side) + i32::from(t.item_padding_x),
        y,
        text,
        t.primary_text_black,
        Style::Regular,
    );
}

/// `drawBatteryBody`: a 30 × 14 battery filled to `percent`, with a bolt when charging.
fn draw_battery_body(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    const BATT_W: i32 = 30;
    const BATT_H: i32 = 14;
    const TIP_W: i32 = 3;
    const TIP_H: i32 = 6;
    let primary = ink(t.primary_text_black);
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
        r.fill_rect(cx - 3, top - 1, 7, bottom - top + 3, ink(t.background_color == 0x00));
        r.draw_line(cx + 2, top, cx - 1, middle, primary);
        r.draw_line(cx - 1, middle, cx + 1, middle, primary);
        r.draw_line(cx + 1, middle, cx - 2, bottom, primary);
    }
}

/// `batteryIcon`: the battery filled in quarters.
pub fn draw_battery_icon(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    let bounded = percent.min(100);
    let level = if bounded > 0 { (bounded + 12) / 25 } else { 0 };
    draw_battery_body(r, t, x, y, level * 25, charging);
}

/// `battery`: the battery and its percentage; `--%` for a negative one.
pub fn draw_battery(r: &mut Renderer, t: &Theme, x: i32, y: i32, percent: i32, charging: bool) {
    draw_battery_body(r, t, x, y + 3, percent, charging);
    let text = if percent < 0 { "--%".to_string() } else { format!("{percent}%") };
    r.draw_text(t.small_font_id, x + 30 + 3 + 5, y, text, t.primary_text_black, Style::Regular);
}

/// `statusBar`: page numbers on the left, percentage on the right.
pub fn draw_status_bar(r: &mut Renderer, t: &Theme, page: i32, total: i32, percent: i32) {
    let y = r.screen_height() - 25;
    let x = i32::from(t.screen_margin_side);
    r.draw_text(t.small_font_id, x + 5, y, format!("{page} / {total}"), t.primary_text_black, Style::Regular);
    let text = format!("{percent}%");
    let width = r.text_width(t.small_font_id, &text, Style::Regular);
    r.draw_text(t.small_font_id, r.screen_width() - x - width - 5, y, text, t.primary_text_black, Style::Regular);
}

/// The selection box and the colour of a list row's text.
fn selectable(r: &mut Renderer, t: &Theme, x: i32, y: i32, w: i32, selected: bool) -> bool {
    if selected {
        r.fill_rect(x, y, w, i32::from(t.item_height), ink(t.selection_fill_black));
        t.selection_text_black
    } else {
        t.primary_text_black
    }
}

/// `fileEntry`: a file name, a folder with `/` after it, cut to the row.
pub fn draw_file_entry(r: &mut Renderer, t: &Theme, y: i32, name: impl AsRef<[u8]>, is_dir: bool, selected: bool) {
    let name = name.as_ref();
    let (x, w, text_y) = row(r, t, y, i32::from(t.item_height), t.ui_font_id);
    let black = selectable(r, t, x, y, w, selected);
    // C++ copies the name, up to a NUL, into 132 bytes with the slash: at most 131 bytes stay,
    // cut even inside a character.
    let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
    let mut shown = name.to_vec();
    if is_dir {
        shown.push(b'/');
    }
    shown.truncate(131);
    let text = r.truncated_text(t.ui_font_id, &shown, w - 2 * i32::from(t.item_padding_x), Style::Regular);
    r.draw_text(t.ui_font_id, x + i32::from(t.item_padding_x), text_y, text, black, Style::Regular);
}

/// `chapterItem`: a chapter indented by its depth, `>` before the current one.
#[allow(clippy::too_many_arguments)]
pub fn draw_chapter_item(
    r: &mut Renderer,
    t: &Theme,
    font_id: i32,
    y: i32,
    title: impl AsRef<[u8]>,
    depth: u8,
    selected: bool,
    is_current: bool,
) {
    let title = title.as_ref();
    let x = i32::from(t.screen_margin_side) + i32::from(depth) * 12;
    let w = (r.screen_width() - x - i32::from(t.screen_margin_side)).max(50);
    let text_y = y + (i32::from(t.item_height) - r.line_height(font_id)) / 2;
    let black = selectable(r, t, x, y, w, selected);
    if is_current {
        r.draw_text(font_id, i32::from(t.screen_margin_side), text_y, ">", t.primary_text_black, Style::Regular);
    }
    let text = r.truncated_text(font_id, title, w - i32::from(t.item_padding_x) * 2, Style::Regular);
    r.draw_text(font_id, x + i32::from(t.item_padding_x), text_y, text, black, Style::Regular);
}

/// `wifiEntry`: a network name, four signal bars and `*` for a locked one.
pub fn draw_wifi_entry(
    r: &mut Renderer,
    t: &Theme,
    y: i32,
    ssid: impl AsRef<[u8]>,
    signal: i32,
    locked: bool,
    selected: bool,
) {
    let ssid = ssid.as_ref();
    let (x, w, text_y) = row(r, t, y, i32::from(t.item_height), t.ui_font_id);
    let black = selectable(r, t, x, y, w, selected);
    let text = r.truncated_text(t.ui_font_id, ssid, w - 80, Style::Regular);
    r.draw_text(t.ui_font_id, x + i32::from(t.item_padding_x), text_y, text, black, Style::Regular);
    let signal_x = w - 45;
    let base_y = y + i32::from(t.item_height) - 8;
    for i in 0..4 {
        let bar_h = 4 + i * 4;
        let bar_x = signal_x + i * 6;
        if signal >= 25 * (i + 1) {
            r.fill_rect(bar_x, base_y - bar_h, 4, bar_h, ink(black));
        } else {
            r.draw_rect(bar_x, base_y - bar_h, 4, bar_h, ink(black));
        }
    }
    if locked {
        r.draw_text(t.small_font_id, w - 15, y + 8, "*", black, Style::Regular);
    }
}

/// `bookPlaceholder`: a drawn book with `no_cover` on it (`NO_COVER` in C++).
pub fn draw_book_placeholder(
    r: &mut Renderer,
    t: &Theme,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    no_cover: impl AsRef<[u8]>,
) {
    let no_cover = no_cover.as_ref();
    if width <= 0 || height <= 0 {
        return;
    }
    let fg = ink(t.primary_text_black);
    r.fill_rect(x, y, width, height, ink(!t.primary_text_black));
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
    let text_x = center_x - r.text_width(t.ui_font_id, no_cover, Style::Regular) / 2;
    let text_y = center_y - r.line_height(t.ui_font_id) / 2;
    r.draw_text(t.ui_font_id, text_x, text_y, no_cover, t.primary_text_black, Style::Regular);
}

/// `overlayBox`: a message in a framed box centred across the screen.
pub fn draw_overlay_box(r: &mut Renderer, t: &Theme, font_id: i32, y: i32, message: impl AsRef<[u8]>) {
    let message = message.as_ref();
    const MARGIN: i32 = 20;
    let box_w = r.text_width(font_id, message, Style::Regular) + MARGIN * 2;
    let box_h = r.line_height(font_id) + MARGIN * 2;
    let box_x = (r.screen_width() - box_w) / 2;
    r.fill_rect(box_x, y, box_w, box_h, ink(!t.primary_text_black));
    r.draw_text(font_id, box_x + MARGIN, y + MARGIN, message, t.primary_text_black, Style::Regular);
    r.draw_rect(box_x + 5, y + 5, box_w - 10, box_h - 10, ink(t.primary_text_black));
}

/// `twoColumnRow`: a label and its value from the middle of the screen.
pub fn draw_two_column_row(r: &mut Renderer, t: &Theme, y: i32, label: impl AsRef<[u8]>, value: impl AsRef<[u8]>) {
    let label = label.as_ref();
    let value = value.as_ref();
    let label_x = i32::from(t.screen_margin_side) + i32::from(t.item_padding_x);
    let value_x = r.screen_width() / 2;
    r.draw_text(t.ui_font_id, label_x, y, label, t.primary_text_black, Style::Regular);
    r.draw_text(t.ui_font_id, value_x, y, value, t.secondary_text_black, Style::Regular);
}

/// What the status bar of a book shows (`ReaderStatusBarData`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderStatus<'a> {
    /// 0 hides the bar (`StatusNone`).
    pub mode: u8,
    /// Negative while unknown.
    pub battery_percent: i32,
    pub current_page: i32,
    /// 0 or less while unknown.
    pub total_pages: i32,
    /// The page count still grows.
    pub is_partial: bool,
    pub title: &'a [u8],
}

/// `readerStatusBar`: battery on the left, page numbers on the right, the title between them.
pub fn draw_reader_status_bar(
    r: &mut Renderer,
    t: &Theme,
    margin_left: i32,
    margin_right: i32,
    margin_bottom: i32,
    data: &ReaderStatus,
) {
    if data.mode == 0 {
        return;
    }
    let screen_w = r.screen_width();
    let text_y = r.screen_height() - margin_bottom - 2;
    let primary = ink(t.primary_text_black);

    let (percentage, percentage_text) = if data.battery_percent < 0 {
        (0, "--%".to_string())
    } else {
        (data.battery_percent, format!("{}%", data.battery_percent))
    };
    let percentage_w = r.text_width(t.small_font_id, &percentage_text, Style::Regular);
    r.draw_text(t.small_font_id, 20 + margin_left, text_y, &percentage_text, t.primary_text_black, Style::Regular);

    // The 15 × 10 battery.
    const W: i32 = 15;
    const H: i32 = 10;
    let (x, y) = (margin_left, text_y + 5);
    r.draw_line(x, y, x + W - 4, y, primary);
    r.draw_line(x, y + H - 1, x + W - 4, y + H - 1, primary);
    r.draw_line(x, y, x, y + H - 1, primary);
    r.draw_line(x + W - 4, y, x + W - 4, y + H - 1, primary);
    r.draw_line(x + W - 3, y + 2, x + W - 1, y + 2, primary);
    r.draw_line(x + W - 3, y + H - 3, x + W - 1, y + H - 3, primary);
    r.draw_line(x + W - 1, y + 2, x + W - 1, y + H - 3, primary);
    let filled = (percentage.saturating_mul(W - 5) / 100 + 1).min(W - 5);
    if filled > 0 {
        r.fill_rect(x + 1, y + 1, filled, H - 2, primary);
    }

    let pages = if data.total_pages <= 0 {
        format!("{}/-", data.current_page)
    } else if data.is_partial {
        format!("{}/{}~", data.current_page, data.total_pages)
    } else {
        format!("{}/{}", data.current_page, data.total_pages)
    };
    let pages_w = r.text_width(t.small_font_id, &pages, Style::Regular);
    r.draw_text(
        t.small_font_id,
        screen_w - margin_right - pages_w,
        text_y,
        &pages,
        t.primary_text_black,
        Style::Regular,
    );

    if data.title.first().is_none_or(|byte| *byte == 0) {
        return;
    }
    let title_left = 20 + percentage_w + 30 + margin_left;
    let title_right = margin_right + pages_w + 10;
    let available = screen_w - title_left - title_right;
    if available <= 0 {
        return;
    }
    let mut title = data.title.to_vec();
    let mut title_w = r.text_width(t.small_font_id, &title, Style::Regular);
    if title_w > available {
        title = r.truncated_text(t.small_font_id, &title, available, Style::Regular);
        title_w = r.text_width(t.small_font_id, &title, Style::Regular);
    }
    r.draw_text(
        t.small_font_id,
        title_left + (available - title_w) / 2,
        text_y,
        title,
        t.primary_text_black,
        Style::Regular,
    );
}

/// `centeredTextWrapped`: text wrapped to `max_width`, each line centred; returns the lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_centered_text_wrapped(
    r: &mut Renderer,
    font_id: i32,
    y: i32,
    text: impl AsRef<[u8]>,
    max_width: i32,
    max_lines: i32,
    black: bool,
    style: Style,
) -> i32 {
    let text = text.as_ref();
    if text.first().is_none_or(|byte| *byte == 0) || max_width <= 0 || max_lines <= 0 {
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
pub fn draw_centered_text(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>) -> i32 {
    let max_width = r.screen_width() - 2 * (i32::from(t.screen_margin_side) + i32::from(t.item_padding_x));
    draw_centered_text_wrapped(r, t.ui_font_id, y, text, max_width, 2, t.primary_text_black, Style::Regular)
}

/// `textWrapped`: UI text wrapped from the left margin; returns the lines.
pub fn draw_text_wrapped(r: &mut Renderer, t: &Theme, y: i32, text: impl AsRef<[u8]>, max_lines: i32) -> i32 {
    let left = i32::from(t.screen_margin_side) + i32::from(t.item_padding_x);
    let max_width = r.screen_width() - 2 * left;
    let lines = r.wrap_text_with_hyphenation(t.ui_font_id, text, max_width, max_lines.max(0) as usize, Style::Regular);
    let line_height = r.line_height(t.ui_font_id);
    let mut line_y = y;
    for line in &lines {
        r.draw_text(t.ui_font_id, left, line_y, line, t.primary_text_black, Style::Regular);
        line_y += line_height;
    }
    lines.len() as i32
}

/// `centeredMessage`: a cleared screen with a bold message in its middle. The platform shows
/// the frame (C++ calls `displayBuffer` here).
pub fn draw_centered_message(r: &mut Renderer, t: &Theme, font_id: i32, message: impl AsRef<[u8]>) {
    r.clear_screen(t.background());
    let y = r.screen_height() / 2 - r.line_height(font_id) / 2;
    let max_width = r.screen_width() - 2 * (i32::from(t.screen_margin_side) + i32::from(t.item_padding_x));
    draw_centered_text_wrapped(r, font_id, y, message, max_width, 3, t.primary_text_black, Style::Bold);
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
pub fn confirmation_dialog_layout(screen_width: i32, screen_height: i32, dialog_height: i32) -> DialogLayout {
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
pub fn confirmation_dialog_bounds(r: &Renderer, t: &Theme, message: impl AsRef<[u8]>) -> DialogLayout {
    let dialog_width = r.screen_width() - 60;
    let wraps = r.text_width(t.ui_font_id, message, Style::Regular) > dialog_width - 40;
    let height = 160 + if wraps { r.line_height(t.ui_font_id) } else { 0 };
    confirmation_dialog_layout(r.screen_width(), r.screen_height(), height)
}

/// `dialog`: a title, a message and two buttons, `yes` and `no` (`YES` and `NO` in C++);
/// `selected` 0 or 1 marks one.
#[allow(clippy::too_many_arguments)]
pub fn draw_dialog(
    r: &mut Renderer,
    t: &Theme,
    title: impl AsRef<[u8]>,
    message: impl AsRef<[u8]>,
    selected: i32,
    yes: impl AsRef<[u8]>,
    no: impl AsRef<[u8]>,
) {
    let (message, yes, no) = (message.as_ref(), yes.as_ref(), no.as_ref());
    let layout = confirmation_dialog_bounds(r, t, message);
    let Rect { x, y, width, height } = layout.bounds;
    r.clear_area(x, y, width, height, t.background_color);
    r.draw_rect(x, y, width, height, ink(t.primary_text_black));
    r.draw_centered_text(t.reader_font_id, y + 20, title, t.primary_text_black, Style::Bold);
    draw_centered_text_wrapped(r, t.ui_font_id, y + 60, message, width - 40, 2, t.primary_text_black, Style::Regular);

    let [yes_box, no_box] = layout.choices;
    let text_y = yes_box.y + (yes_box.height - r.line_height(t.ui_font_id)) / 2;
    if selected == 0 {
        r.fill_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, ink(t.selection_fill_black));
        // C++ also draws the word across the whole screen here.
        r.draw_centered_text(t.ui_font_id, text_y, yes, t.selection_text_black, Style::Regular);
    } else {
        r.draw_rect(yes_box.x, yes_box.y, yes_box.width, yes_box.height, ink(t.primary_text_black));
    }
    let yes_x = yes_box.x + (yes_box.width - r.text_width(t.ui_font_id, yes, Style::Regular)) / 2;
    let yes_black = if selected == 0 { t.selection_text_black } else { t.primary_text_black };
    r.draw_text(t.ui_font_id, yes_x, text_y, yes, yes_black, Style::Regular);

    if selected == 1 {
        r.fill_rect(no_box.x, no_box.y, no_box.width, no_box.height, ink(t.selection_fill_black));
    } else {
        r.draw_rect(no_box.x, no_box.y, no_box.width, no_box.height, ink(t.primary_text_black));
    }
    let no_x = no_box.x + (no_box.width - r.text_width(t.ui_font_id, no, Style::Regular)) / 2;
    let no_black = if selected == 1 { t.selection_text_black } else { t.primary_text_black };
    r.draw_text(t.ui_font_id, no_x, text_y, no, no_black, Style::Regular);
}

/// Width of a button of the button bar (`GfxRenderer::BUTTON_HINT_WIDTH`).
pub const BUTTON_HINT_WIDTH: i32 = 106;
/// Widest label of a button (`BUTTON_HINT_MAX_TEXT_WIDTH`).
pub const BUTTON_HINT_MAX_TEXT_WIDTH: i32 = BUTTON_HINT_WIDTH - 2 * 6;

/// `buttonBarButtonRect`: the button `index` of four, along the bottom of the screen.
pub fn button_bar_button_rect(index: i32, screen_width: i32, screen_height: i32, button_width: i32) -> Rect {
    if !(0..4).contains(&index) || screen_width <= 0 || screen_height <= 0 || button_width <= 0 {
        return Rect::default();
    }
    let total_gap = if screen_width > 4 * button_width { screen_width - 4 * button_width } else { 0 };
    let x = total_gap * (index + 1) / 5 + index * button_width;
    Rect { x: x as i16 as i32, y: (screen_height - 50) as i16 as i32, width: button_width, height: 46 }
}

/// `semanticButtonBarIndex`: the button of the button bar under a point, by meaning (with the
/// front buttons in the order left, right, back, confirm the halves swap).
pub fn semantic_button_bar_index(
    x: i32,
    y: i32,
    screen_width: i32,
    screen_height: i32,
    front_lrbc: bool,
) -> Option<i32> {
    let visual = (0..4)
        .find(|&index| button_bar_button_rect(index, screen_width, screen_height, BUTTON_HINT_WIDTH).contains(x, y))?;
    Some(if front_lrbc { [2, 3, 0, 1][visual as usize] } else { visual })
}

/// `buttonBar`: four framed labels; an empty one is left out. With the front buttons in the
/// order left, right, back, confirm (`FrontLRBC`) the halves swap.
pub fn draw_button_bar(r: &mut Renderer, t: &Theme, labels: [&[u8]; 4], front_lrbc: bool) {
    let labels = if front_lrbc { [labels[2], labels[3], labels[0], labels[1]] } else { labels };
    for (index, label) in (0..).zip(labels) {
        if label.first().is_none_or(|byte| *byte == 0) {
            continue;
        }
        let bounds = button_bar_button_rect(index, r.screen_width(), r.screen_height(), BUTTON_HINT_WIDTH);
        r.draw_rect(bounds.x, bounds.y, bounds.width, bounds.height, ink(t.primary_text_black));
        let label = r.truncated_text(t.ui_font_id, label, BUTTON_HINT_MAX_TEXT_WIDTH, Style::Regular);
        let text_x = bounds.x + (bounds.width - 1 - r.text_width(t.ui_font_id, &label, Style::Regular)) / 2;
        r.draw_text(t.ui_font_id, text_x, bounds.y + 10, label, t.primary_text_black, Style::Regular);
    }
}

/// `popupMenu`: a framed menu of `items` with a bold title in the middle of the screen.
pub fn draw_popup_menu(r: &mut Renderer, t: &Theme, title: impl AsRef<[u8]>, items: &[&[u8]], selected: i32) {
    let title = title.as_ref();
    let item_height = i32::from(t.item_height);
    let menu_w = 200;
    let count = i32::try_from(items.len()).unwrap_or(i32::MAX);
    let menu_h = count.saturating_mul(item_height + 8).saturating_add(50);
    let menu_x = (r.screen_width() - menu_w) / 2;
    let menu_y = (r.screen_height() - menu_h) / 2;
    r.clear_area(menu_x, menu_y, menu_w, menu_h, t.background_color);
    r.draw_rect(menu_x, menu_y, menu_w, menu_h, ink(t.primary_text_black));
    let title_x = menu_x + (menu_w - r.text_width(t.ui_font_id, title, Style::Bold)) / 2;
    r.draw_text(t.ui_font_id, title_x, menu_y + 10, title, t.primary_text_black, Style::Bold);
    r.draw_line(menu_x + 10, menu_y + 35, menu_x + menu_w - 10, menu_y + 35, ink(t.primary_text_black));
    let mut item_y = menu_y + 45;
    for (index, item) in (0..).zip(items) {
        let (item_x, item_w) = (menu_x + 10, menu_w - 20);
        let text_x = item_x + (item_w - r.text_width(t.ui_font_id, item, Style::Regular)) / 2;
        let text_y = item_y + (item_height - r.line_height(t.ui_font_id)) / 2;
        if index == selected {
            r.fill_rect(item_x, item_y, item_w, item_height, ink(t.selection_fill_black));
            r.draw_text(t.ui_font_id, text_x, text_y, item, t.selection_text_black, Style::Regular);
        } else {
            r.draw_text(t.ui_font_id, text_x, text_y, item, t.primary_text_black, Style::Regular);
        }
        item_y = item_y.saturating_add(item_height + 8);
    }
}
