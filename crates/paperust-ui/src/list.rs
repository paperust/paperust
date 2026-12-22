//! A full-screen list with a title, a selected row and a footer line. Its rows come from a
//! [`RowSource`] one at a time, and only the rows on the screen are asked for, into a buffer
//! the list keeps: a step through a long list makes no text for the rows out of sight.

use paperust_fonts::Style;
use paperust_gfx::Canvas;
use paperust_platform::Color;

use crate::{Rect, Theme};

/// Margin of the list at the sides and above the title; screens laid out like a list use it.
pub const MARGIN: i32 = 12;
const ROW_PADDING: i32 = 6;

/// The text of a row: a label on the left, an optional note at the right edge and a mark after
/// it. A [`RowSource`] writes into it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub note: String,
    pub mark: Mark,
}

/// What a row shows at its right edge, after its note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    /// The value in use, in a list of values: a check mark.
    Check,
    /// The row opens a list or a screen: `›`.
    Chevron,
}

/// The chevron of [`Mark::Chevron`]: in the UI font.
const CHEVRON: &str = "›";
/// Room between the note and the mark.
const MARK_GAP: i32 = 6;

/// Draws a check mark in a box of `size` pixels whose top left corner is at `x`, `y`: two
/// strokes, two pixels thick (the UI font has no `✓`).
pub fn draw_check(renderer: &mut Canvas, x: i32, y: i32, size: i32, color: Color) {
    let (left, middle, right) = (x + size / 8, x + size * 3 / 8, x + size - size / 8);
    let (top, mid, bottom) = (y + size / 4, y + size / 2, y + size * 3 / 4);
    for thickness in 0..2 {
        renderer.draw_line(left, mid + thickness, middle, bottom + thickness, color);
        renderer.draw_line(middle, bottom + thickness, right, top + thickness, color);
    }
}

/// The rows of a list.
pub trait RowSource {
    /// How many rows there are.
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Writes the row `index`, below [`RowSource::len`], into `row`, which comes empty.
    fn row(&self, index: usize, row: &mut Row);
}

/// Rows that are labels alone.
impl RowSource for &[&str] {
    fn len(&self) -> usize {
        <[&str]>::len(self)
    }

    fn row(&self, index: usize, row: &mut Row) {
        if let Some(label) = self.get(index) {
            row.label.push_str(label);
        }
    }
}

/// Rows that are labels alone.
impl<const N: usize> RowSource for [&str; N] {
    fn len(&self) -> usize {
        N
    }

    fn row(&self, index: usize, row: &mut Row) {
        self.as_slice().row(index, row);
    }
}

/// Selection and scroll position of a list, and the buffer its rows are written into.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListState {
    pub selected: usize,
    /// First visible row.
    top: usize,
    /// Put the selected row in the middle of the screen at the next draw.
    centre: bool,
    /// Where the rows were drawn last: top of the first one, height of each, how many fit on
    /// the screen and how many there are.
    rows_y: i32,
    row_height: i32,
    visible: usize,
    count: usize,
    /// The row being drawn, kept so that its text is allocated once.
    row: Row,
}

impl ListState {
    /// A list opened on a row. The row is shown in the middle of the screen, so that its
    /// neighbours on both sides are visible.
    pub fn at(selected: usize) -> Self {
        Self { selected, centre: true, ..Self::default() }
    }

    /// First row to show among `count` rows when `visible` rows fit on the screen.
    fn scroll(&mut self, count: usize, visible: usize) -> usize {
        self.selected = self.selected.min(count.saturating_sub(1));
        if std::mem::take(&mut self.centre) {
            self.top = self.selected.saturating_sub(visible / 2);
        } else if self.selected < self.top {
            // Scroll just enough to keep the selection visible.
            self.top = self.selected;
        } else if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }
        // Do not leave empty space below the last row.
        self.top = self.top.min(count.saturating_sub(visible));
        self.top
    }

    /// Moves the selection by one row among `count` rows, wrapping around. Returns false if
    /// nothing changed.
    pub fn step(&mut self, down: bool, count: usize) -> bool {
        if count < 2 {
            return false;
        }
        self.selected = if down { (self.selected + 1) % count } else { (self.selected + count - 1) % count };
        true
    }

    /// The row drawn at a height of the screen, if there is one.
    pub fn row_at(&self, y: i32) -> Option<usize> {
        if self.row_height <= 0 || y < self.rows_y {
            return None;
        }
        let row = self.top + ((y - self.rows_y) / self.row_height) as usize;
        (row < self.count.min(self.top + self.visible)).then_some(row)
    }

    /// Scrolls by one screenful of the list as it was drawn last, moving the selection with
    /// it. Returns false at the end of the list.
    pub fn page(&mut self, down: bool) -> bool {
        let last_top = self.count.saturating_sub(self.visible);
        let top = if down { (self.top + self.visible).min(last_top) } else { self.top.saturating_sub(self.visible) };
        if top == self.top {
            return false;
        }
        // The selection keeps its place on the screen.
        let offset = self.selected.saturating_sub(self.top);
        self.top = top;
        self.selected = (top + offset).min(self.count.saturating_sub(1));
        true
    }

    /// Draws the list: the rows on the screen, or `empty` when there are none.
    pub fn draw(
        &mut self,
        renderer: &mut Canvas,
        theme: &Theme,
        title: &str,
        rows: &dyn RowSource,
        empty: &str,
        footer: &str,
    ) {
        let (ui, small) = (theme.metrics.ui_font, theme.metrics.small_font);
        renderer.clear_screen(theme.paper);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());

        let mut y = MARGIN;
        renderer.draw_text(ui, MARGIN, y, title, theme.ink_black(), Style::Bold);
        y += renderer.line_height(ui) + 4;
        renderer.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, theme.ink);
        y += 8;

        let footer_height = renderer.line_height(small) + MARGIN;
        self.draw_rows(renderer, theme, Rect { x: 0, y, width, height: height - footer_height - y }, rows, empty);

        renderer.draw_text(small, MARGIN, height - footer_height, footer, theme.ink_black(), Style::Regular);
    }

    /// The height of a row of a list.
    pub fn row_height(view: &paperust_gfx::View, theme: &Theme) -> i32 {
        view.line_height(theme.metrics.ui_font) + ROW_PADDING
    }

    /// Draws the rows that fit `area` (at least one), from its top, or `empty` when there are
    /// none; the selected one inverted. A row spans the area less [`MARGIN`] at each side for its
    /// text and half of it for the selection.
    pub fn draw_rows(&mut self, renderer: &mut Canvas, theme: &Theme, area: Rect, rows: &dyn RowSource, empty: &str) {
        let ui = theme.metrics.ui_font;
        let (left, right) = (area.x, area.x + area.width);
        let mut y = area.y;
        let row_height = Self::row_height(renderer, theme);
        let visible = ((area.height / row_height).max(1)) as usize;
        let count = rows.len();
        let top = self.scroll(count, visible);
        (self.rows_y, self.row_height, self.visible, self.count) = (y, row_height, visible, count);

        if count == 0 {
            renderer.draw_text(ui, left + MARGIN, y, empty, theme.ink_black(), Style::Regular);
        }
        let mut row = std::mem::take(&mut self.row);
        for index in top..count.min(top + visible) {
            row.label.clear();
            row.note.clear();
            row.mark = Mark::None;
            rows.row(index, &mut row);
            let selected = index == self.selected;
            let (ink, paper, ink_black) = if selected {
                (theme.paper, theme.ink, theme.paper_black())
            } else {
                (theme.ink, theme.paper, theme.ink_black())
            };
            if selected {
                renderer.fill_rect(left + MARGIN / 2, y, area.width - MARGIN, row_height, theme.ink);
            }
            let text_y = y + ROW_PADDING / 2;
            let mark_width = match row.mark {
                Mark::None => 0,
                Mark::Check => renderer.line_height(ui),
                Mark::Chevron => renderer.text_width(ui, CHEVRON, Style::Regular),
            };
            let note_width = if row.note.is_empty() { 0 } else { renderer.text_width(ui, &row.note, Style::Regular) };
            let gap = if note_width > 0 && mark_width > 0 { MARK_GAP } else { 0 };
            let end_width = note_width + gap + mark_width;
            // On a sheet a long label ends before its border; a list as wide as the screen runs
            // off it.
            let room = area.width - 2 * MARGIN - if end_width > 0 { end_width + 8 } else { 0 };
            if left > 0 && renderer.text_width(ui, &row.label, Style::Regular) > room {
                let label = renderer.truncated_text(ui, &row.label, room, Style::Regular);
                renderer.draw_text(ui, left + MARGIN, text_y, &label, ink_black, Style::Regular);
            } else {
                renderer.draw_text(ui, left + MARGIN, text_y, &row.label, ink_black, Style::Regular);
            }
            if end_width > 0 {
                // The note sits at the right edge on a cleared patch, over a long label, which
                // the patch hides up to the edge of the area past the selection.
                let note_x = right - MARGIN - end_width;
                renderer.fill_rect(note_x - 8, y, end_width + 8 + MARGIN / 2, row_height, paper);
                renderer.fill_rect(right - MARGIN / 2, y, MARGIN / 2, row_height, theme.paper);
                if note_width > 0 {
                    renderer.draw_text(ui, note_x, text_y, &row.note, ink_black, Style::Regular);
                }
                let mark_x = right - MARGIN - mark_width;
                match row.mark {
                    Mark::None => {}
                    Mark::Check => draw_check(renderer, mark_x, text_y, mark_width, ink),
                    Mark::Chevron => renderer.draw_text(ui, mark_x, text_y, CHEVRON, ink_black, Style::Regular),
                }
            }
            y += row_height;
        }
        self.row = row;
    }

    /// The first row on the screen.
    pub fn top(&self) -> usize {
        self.top
    }

    /// How many rows fit where the list was drawn last; 0 before it was drawn.
    pub fn visible(&self) -> usize {
        self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_opened_on_a_row_shows_it_in_the_middle() {
        // 37 rows, 19 visible, opened on row 25: rows 16..=34 are shown.
        let mut list = ListState::at(25);
        assert_eq!(list.scroll(37, 19), 16);
        // Moving inside the visible rows does not scroll.
        list.step(true, 37);
        assert_eq!(list.scroll(37, 19), 16);
        // Near either end the list does not scroll past its edge.
        assert_eq!(ListState::at(2).scroll(37, 19), 0);
        assert_eq!(ListState::at(36).scroll(37, 19), 18);
        // A short list is not scrolled at all.
        assert_eq!(ListState::at(3).scroll(5, 19), 0);
    }

    #[test]
    fn scrolling_keeps_the_selection_visible() {
        let mut list = ListState::default();
        for _ in 0..20 {
            list.step(true, 37);
        }
        // Row 20 is the last of 19 visible rows.
        assert_eq!(list.scroll(37, 19), 2);
        // Wrapping from the first row to the last scrolls to the end.
        let mut list = ListState::default();
        list.step(false, 37);
        assert_eq!((list.selected, list.scroll(37, 19)), (36, 18));
    }

    #[test]
    fn rows_are_found_by_height_and_paged() {
        // As drawn: 37 rows of 30 pixels from y = 50, 19 on screen, scrolled to row 16.
        let mut list = ListState {
            selected: 25,
            top: 16,
            rows_y: 50,
            row_height: 30,
            visible: 19,
            count: 37,
            ..ListState::default()
        };
        assert_eq!(list.row_at(49), None, "above the rows");
        assert_eq!(list.row_at(50), Some(16));
        assert_eq!(list.row_at(50 + 30 * 18 + 29), Some(34));
        assert_eq!(list.row_at(50 + 30 * 19), None, "below the last visible row");

        // A page down stops at the end of the list; the selection keeps its place on screen.
        assert!(list.page(true));
        assert_eq!((list.top, list.selected), (18, 27));
        assert!(!list.page(true));
        assert!(list.page(false));
        assert_eq!((list.top, list.selected), (0, 9));
        assert!(!list.page(false));

        // A short list has no rows below its last one and does not page.
        let mut short = ListState { rows_y: 50, row_height: 30, visible: 19, count: 3, ..ListState::default() };
        assert_eq!(short.row_at(50 + 30 * 2), Some(2));
        assert_eq!(short.row_at(50 + 30 * 3), None);
        assert!(!short.page(true));
        // A list that was never drawn has no rows to touch.
        assert_eq!(ListState::default().row_at(100), None);
    }

    #[test]
    fn only_the_rows_on_screen_are_asked_for() {
        use std::cell::Cell;
        use std::fmt::Write;

        struct Numbers(Cell<usize>);
        impl RowSource for Numbers {
            fn len(&self) -> usize {
                1000
            }
            fn row(&self, index: usize, row: &mut Row) {
                self.0.set(self.0.get() + 1);
                let _ = write!(row.label, "Row {index}");
            }
        }

        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        let numbers = Numbers(Cell::new(0));
        let mut list = ListState::at(500);
        list.draw(
            &mut renderer.canvas(paperust_gfx::Orientation::Portrait),
            &Theme::light(),
            "Numbers",
            &numbers,
            "",
            "",
        );
        assert!(list.visible > 10 && list.visible < 40, "{} rows fit", list.visible);
        assert_eq!(numbers.0.get(), list.visible, "one call a row on the screen");
        assert_eq!(list.row_at(list.rows_y + list.row_height / 2), Some(500 - list.visible / 2));
    }

    #[test]
    fn selection_wraps_around() {
        let mut list = ListState::default();
        assert!(!list.step(true, 1));
        assert!(list.step(false, 3));
        assert_eq!(list.selected, 2);
        assert!(list.step(true, 3));
        assert_eq!(list.selected, 0);
    }
}
