//! The clock face shown while the device sleeps: the "Big" face of the C++ clock app
//! (`src/apps/ClockFrame.cpp`, `ClockFaces.cpp`, `ClockFacePrimitives.cpp`) in its standby form.

use paperust_fonts::Style;
use paperust_gfx::Renderer;
use paperust_platform::rtc::{DateTime, EARLIEST_VALID_UTC};

use crate::{Theme, draw_battery_icon, ink};

const TOP_ZONE_HEIGHT: i32 = 58;
const BOTTOM_SYSTEM_HEIGHT: i32 = 56;
const CONTENT_BOTTOM_GAP: i32 = 8;

/// 5 x 7 cells of each digit, the top bit of five on the left.
const BLOCK_DIGITS: [[u8; 7]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x10, 0x1E, 0x01, 0x01, 0x1E],
    [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
];

/// What the clock shows, as `ClockFrame` without the interactive parts.
#[derive(Debug, Clone, Copy)]
pub struct ClockView<'a> {
    pub utc_seconds: i64,
    /// Hours east of UTC.
    pub utc_offset: i8,
    pub use_24h: bool,
    /// 0 `YYYY/MM/DD`, 1 `DD/MM/YYYY`, 2 `MM/DD/YYYY`, 3 `DD.MM.YYYY`.
    pub date_format: u8,
    /// Negative when unknown.
    pub battery_percent: i32,
    pub external_power: bool,
    /// Names of the days from Sunday.
    pub weekdays: [&'a [u8]; 7],
    /// Shown instead of the time before the clock was set.
    pub not_set: &'a [u8],
    /// The line at the bottom.
    pub hint: &'a [u8],
}

/// `formatDate`: the weekday and the date.
pub fn format_date(time: &DateTime, date_format: u8, weekdays: &[&[u8]; 7]) -> Vec<u8> {
    let (year, month, day) = (time.year, time.month, time.day);
    let date = match date_format {
        1 => format!(" {day:02}/{month:02}/{year:04}"),
        2 => format!(" {month:02}/{day:02}/{year:04}"),
        3 => format!(" {day:02}.{month:02}.{year:04}"),
        _ => format!(" {year:04}/{month:02}/{day:02}"),
    };
    let weekday: &[u8] = weekdays.get(usize::from(time.weekday)).copied().unwrap_or(b"---");
    [weekday, date.as_bytes()].concat()
}

fn draw_block_digit(r: &mut Renderer, x: i32, y: i32, digit: i32, cell: i32, black: bool) {
    let Some(rows) = usize::try_from(digit).ok().and_then(|digit| BLOCK_DIGITS.get(digit)) else { return };
    for (row, bits) in (0..).zip(rows) {
        for column in 0..5 {
            if bits & (1 << (4 - column)) != 0 {
                r.fill_rect(x + column * cell, y + row * cell, cell, cell, ink(black));
            }
        }
    }
}

/// `drawBlockNumber`: two digits (or one without a leading zero) centred on `center_x`.
fn draw_block_number(r: &mut Renderer, center_x: i32, y: i32, value: i32, leading_zero: bool, cell: i32, black: bool) {
    let one_digit = !leading_zero && value < 10;
    let mut x = center_x - if one_digit { 5 * cell } else { 11 * cell } / 2;
    if !one_digit {
        draw_block_digit(r, x, y, value / 10, cell, black);
        x += 6 * cell;
    }
    draw_block_digit(r, x, y, value % 10, cell, black);
}

/// `drawBig`: hours above minutes in block digits, AM or PM under them, the date at the top.
fn draw_big(r: &mut Renderer, t: &Theme, time: &DateTime, view: &ClockView) {
    const CELL: i32 = 26;
    const DIGIT_HEIGHT: i32 = 7 * CELL;
    const ROW_GAP: i32 = 26;
    let center_x = r.screen_width() / 2;
    let bottom = r.screen_height() - BOTTOM_SYSTEM_HEIGHT - CONTENT_BOTTOM_GAP;
    let (hour, leading_zero, period): (i32, bool, &[u8]) = if view.use_24h {
        (i32::from(time.hour), true, b"")
    } else {
        let hour = i32::from(time.hour % 12);
        (if hour == 0 { 12 } else { hour }, false, if time.hour < 12 { b"AM" } else { b"PM" })
    };
    let period_height = if view.use_24h { 0 } else { 8 + r.line_height(t.small_font_id) };
    let content_height = 2 * DIGIT_HEIGHT + ROW_GAP + period_height;
    let y = TOP_ZONE_HEIGHT + (bottom - TOP_ZONE_HEIGHT - content_height) / 2;
    draw_block_number(r, center_x, y, hour, leading_zero, CELL, t.primary_text_black);
    let minute_y = y + DIGIT_HEIGHT + ROW_GAP;
    draw_block_number(r, center_x, minute_y, i32::from(time.minute), true, CELL, t.primary_text_black);
    if !view.use_24h {
        r.draw_centered_text(
            t.small_font_id,
            minute_y + DIGIT_HEIGHT + 8,
            period,
            t.secondary_text_black,
            Style::Regular,
        );
    }
    let date = format_date(time, view.date_format, &view.weekdays);
    r.draw_centered_text(t.ui_font_id, TOP_ZONE_HEIGHT + 12, date, t.secondary_text_black, Style::Regular);
}

/// The time of `view` in its zone; `None` before the clock was set.
pub fn local_time(view: &ClockView) -> Option<DateTime> {
    if view.utc_seconds < EARLIEST_VALID_UTC {
        return None;
    }
    DateTime::from_unix_seconds(view.utc_seconds.checked_add(i64::from(view.utc_offset) * 3600)?)
}

/// `renderFrame` of a standby frame: clears the screen and draws the clock, the battery and the
/// hint.
pub fn draw_clock(r: &mut Renderer, t: &Theme, view: &ClockView) {
    r.clear_screen(t.background());
    match local_time(view) {
        Some(time) => draw_big(r, t, &time, view),
        None => {
            let y = (r.screen_height() - r.line_height(t.ui_font_id)) / 2;
            r.draw_centered_text(t.ui_font_id, y, view.not_set, t.primary_text_black, Style::Regular);
        }
    }
    const BATTERY_BODY_WIDTH: i32 = 30;
    const BATTERY_TIP_WIDTH: i32 = 3;
    const BATTERY_RIGHT_MARGIN: i32 = 20;
    let x = r.screen_width() - BATTERY_RIGHT_MARGIN - BATTERY_BODY_WIDTH - BATTERY_TIP_WIDTH;
    draw_battery_icon(r, t, x, 22, view.battery_percent, view.external_power);
    let y = r.screen_height() - 34;
    r.draw_centered_text(t.small_font_id, y, view.hint, t.secondary_text_black, Style::Regular);
}
