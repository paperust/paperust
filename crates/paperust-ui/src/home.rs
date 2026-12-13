//! The home screen (`src/ui/views/HomeView.cpp`): the brand, the battery, the card of the
//! current book with its cover or a placeholder, its title and author, and the button bar.
//! The cover itself is drawn by the caller into [`CardDimensions::cover_area`] before
//! [`draw_home`], as `HomeState` does.

use paperust_fonts::Style;
use paperust_gfx::Renderer;
use paperust_image::{THUMBNAIL_MAX_HEIGHT, THUMBNAIL_MAX_WIDTH};

use crate::{
    BUTTON_HINT_WIDTH, Rect, Theme, button_bar_button_rect, draw_battery, draw_book_placeholder, draw_brand_title,
    draw_button_bar, draw_centered_text_wrapped, ink,
};

/// Lines of the hint on the card without a book (`MAX_EMPTY_HINT_LINES`).
const MAX_EMPTY_HINT_LINES: i32 = 2;
/// Bytes of the title and the author kept, as in the C++ buffers (`MAX_TITLE_LEN`,
/// `MAX_AUTHOR_LEN`, without the NUL).
pub const MAX_TITLE_BYTES: usize = 255;
pub const MAX_AUTHOR_BYTES: usize = 95;

/// The card of the book (`CardDimensions`): 70 % of the screen wide, from y = 50.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardDimensions {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl CardDimensions {
    pub fn calculate(screen_width: i32, screen_height: i32) -> Self {
        let width = screen_width * 7 / 10;
        Self { x: (screen_width - width) / 2, y: 50, width, height: screen_height / 2 + 100 }
    }

    /// The area of the cover: the thumbnail size at most, centred in the card.
    pub fn cover_area(&self) -> Rect {
        let width = self.width.min(THUMBNAIL_MAX_WIDTH);
        let height = self.height.min(THUMBNAIL_MAX_HEIGHT);
        Rect { x: self.x + (self.width - width) / 2, y: self.y + (self.height - height) / 2, width, height }
    }
}

/// Keeps at most `cap` bytes of a text, up to a NUL, and drops a code point cut at the end
/// (`HomeView::copyUtf8Safe`).
pub fn copy_utf8_safe(text: &[u8], cap: usize) -> Vec<u8> {
    let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    let mut kept = text[..text.len().min(cap)].to_vec();
    let Some(last) = kept.len().checked_sub(1) else { return kept };
    let mut lead = last;
    while lead > 0 && kept[lead] & 0xC0 == 0x80 {
        lead -= 1;
    }
    let expect = match kept[lead] {
        byte if byte < 0x80 => 1,
        byte if byte >> 5 == 0x6 => 2,
        byte if byte >> 4 == 0xE => 3,
        byte if byte >> 3 == 0x1E => 4,
        _ => 1,
    };
    if kept.len() - lead < expect {
        kept.truncate(lead);
    }
    kept
}

/// What the home screen shows (`HomeView`). Texts the C++ view takes from `I18n` are fields.
#[derive(Debug, Clone, Default)]
pub struct HomeView<'a> {
    pub brand: &'a [u8],
    /// Title and author, already cut with [`copy_utf8_safe`]; empty without a book.
    pub title: Vec<u8>,
    pub author: Vec<u8>,
    pub has_book: bool,
    /// The caller drew the cover into the card; no placeholder, no clearing of the screen.
    pub has_cover: bool,
    /// Font of the title and the author, the theme's UI font when `None`.
    pub title_font_id: Option<i32>,
    pub battery_percent: i32,
    pub battery_charging: bool,
    /// Labels of the four buttons; the first is shown only with a book.
    pub labels: [&'a [u8]; 4],
    pub no_book: &'a [u8],
    /// Text of the placeholder without a cover (`NO_COVER`).
    pub no_cover: &'a [u8],
    pub hint: &'a [u8],
    pub front_lrbc: bool,
}

/// Where a tap on the home screen lands (`HomeView::Hit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeHit {
    None,
    /// The first button, or the card, with a book.
    Read,
    Browse,
    Apps,
    Settings,
}

impl HomeView<'_> {
    /// `HomeView::hitTest`: the buttons by their meaning, then the card.
    pub fn hit_test(&self, x: i32, y: i32, screen_width: i32, screen_height: i32) -> HomeHit {
        let inside = |rect: Rect| {
            rect.width > 0
                && rect.height > 0
                && x >= rect.x
                && y >= rect.y
                && x < rect.x + rect.width
                && y < rect.y + rect.height
        };
        let visual =
            (0..4).find(|&index| inside(button_bar_button_rect(index, screen_width, screen_height, BUTTON_HINT_WIDTH)));
        let action = match visual {
            Some(visual) if self.front_lrbc => Some([2, 3, 0, 1][visual as usize]),
            other => other,
        };
        match action {
            Some(0) => return if self.has_book { HomeHit::Read } else { HomeHit::None },
            Some(1) => return HomeHit::Browse,
            Some(2) => return HomeHit::Apps,
            Some(3) => return HomeHit::Settings,
            _ => {}
        }
        let card = CardDimensions::calculate(screen_width, screen_height);
        let bounds = Rect { x: card.x, y: card.y, width: card.width, height: card.height };
        if self.has_book && inside(bounds) { HomeHit::Read } else { HomeHit::None }
    }
}

/// `render(HomeView)`: everything but the cover; the platform shows the frame.
pub fn draw_home(r: &mut Renderer, t: &Theme, v: &HomeView) {
    if !v.has_cover {
        r.clear_screen(t.background());
    }
    let page_width = r.screen_width();
    let page_height = r.screen_height();
    draw_brand_title(r, t, 10, v.brand);
    draw_battery(r, t, page_width - 90, 10, v.battery_percent, v.battery_charging);

    let card = CardDimensions::calculate(page_width, page_height);
    if v.has_book {
        if !v.has_cover {
            let area = card.cover_area();
            draw_book_placeholder(r, t, area.x, area.y, area.width, area.height, v.no_cover);
        }
        let font = v.title_font_id.unwrap_or(t.ui_font_id);
        let line_height = r.line_height(font);
        const TEXT_SPACING: i32 = 10;
        const BUTTON_BAR_HEIGHT: i32 = 50;
        let text_start_y = card.y + card.height + TEXT_SPACING;
        let available = page_height - text_start_y - BUTTON_BAR_HEIGHT - TEXT_SPACING;
        let has_author = v.author.first().is_some_and(|byte| *byte != 0);
        let author_height = if has_author { line_height * 3 / 2 } else { 0 };
        // A font without height would divide by zero in C++; it has at least one line here.
        let max_title_lines = ((available - author_height).checked_div(line_height).unwrap_or(1)).max(1);
        let lines =
            r.wrap_text_with_hyphenation(font, &v.title, card.width, max_title_lines.min(4) as usize, Style::Regular);
        let mut text_y = text_start_y;
        for line in &lines {
            let x = card.x + (card.width - r.text_width(font, line, Style::Regular)) / 2;
            r.draw_text(font, x, text_y, line, t.primary_text_black, Style::Regular);
            text_y += line_height;
        }
        if has_author {
            text_y += line_height / 4;
            let author = r.truncated_text(font, &v.author, card.width, Style::Regular);
            let x = card.x + (card.width - r.text_width(font, &author, Style::Regular)) / 2;
            r.draw_text(font, x, text_y, author, t.secondary_text_black, Style::Regular);
        }
    } else {
        r.draw_rect(card.x, card.y, card.width, card.height, ink(t.primary_text_black));
        let line_height = r.line_height(t.ui_font_id);
        let center_y = card.y + card.height / 2;
        let x = card.x + (card.width - r.text_width(t.ui_font_id, v.no_book, Style::Regular)) / 2;
        r.draw_text(t.ui_font_id, x, center_y - line_height, v.no_book, t.primary_text_black, Style::Regular);
        draw_centered_text_wrapped(
            r,
            t.ui_font_id,
            center_y + line_height / 2,
            v.hint,
            card.width,
            MAX_EMPTY_HINT_LINES,
            t.secondary_text_black,
            Style::Regular,
        );
    }
    let first: &[u8] = if v.has_book { v.labels[0] } else { b"" };
    draw_button_bar(r, t, [first, v.labels[1], v.labels[2], v.labels[3]], v.front_lrbc);
}

/// `renderBatteryOnly`: clears and redraws the battery; returns the area to refresh.
pub fn draw_home_battery(r: &mut Renderer, t: &Theme, v: &HomeView) -> Rect {
    let x = r.screen_width() - 90;
    let area = Rect { x, y: 6, width: 90, height: 24 };
    r.clear_area(area.x, area.y, area.width, area.height, t.background_color);
    draw_battery(r, t, x, 10, v.battery_percent, v.battery_charging);
    area
}
