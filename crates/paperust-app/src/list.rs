//! A full-screen list with a title, a selected row and a footer line.

use paperust_fonts::{Style, builtin};
use paperust_gfx::Renderer;
use paperust_platform::Color;

const MARGIN: i32 = 12;
const ROW_PADDING: i32 = 6;

/// One row: a label on the left and an optional note at the right edge.
pub struct Row {
    pub label: String,
    pub note: String,
}

impl Row {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), note: String::new() }
    }

    pub fn with_note(label: impl Into<String>, note: impl Into<String>) -> Self {
        Self { label: label.into(), note: note.into() }
    }
}

/// Selection and scroll position of a list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListState {
    pub selected: usize,
    /// First visible row.
    top: usize,
    /// Put the selected row in the middle of the screen at the next draw.
    centre: bool,
}

impl ListState {
    /// A list opened on a row. The row is shown in the middle of the screen, so that its
    /// neighbours on both sides are visible.
    pub fn at(selected: usize) -> Self {
        Self { selected, top: 0, centre: true }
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

    /// Draws the list. `empty` is shown when there are no rows.
    pub fn draw(&mut self, renderer: &mut Renderer, title: &str, rows: &[Row], empty: &str, footer: &str) {
        renderer.clear_screen(Color::White);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());

        let mut y = MARGIN;
        renderer.draw_text(builtin::UI, MARGIN, y, title, true, Style::Bold);
        y += renderer.line_height(builtin::UI) + 4;
        renderer.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, Color::Black);
        y += 8;

        let footer_height = renderer.line_height(builtin::SMALL) + MARGIN;
        let row_height = renderer.line_height(builtin::UI) + ROW_PADDING;
        let visible = (((height - footer_height - y) / row_height).max(1)) as usize;
        let top = self.scroll(rows.len(), visible);

        if rows.is_empty() {
            renderer.draw_text(builtin::UI, MARGIN, y, empty, true, Style::Regular);
        }
        for (index, row) in rows.iter().enumerate().skip(top).take(visible) {
            let selected = index == self.selected;
            let (paper, ink_is_black) = if selected { (Color::Black, false) } else { (Color::White, true) };
            if selected {
                renderer.fill_rect(MARGIN / 2, y, width - MARGIN, row_height, Color::Black);
            }
            let text_y = y + ROW_PADDING / 2;
            renderer.draw_text(builtin::UI, MARGIN, text_y, &row.label, ink_is_black, Style::Regular);
            if !row.note.is_empty() {
                // The note sits at the right edge on a cleared patch, over a long label.
                let note_width = renderer.text_width(builtin::UI, &row.note, Style::Regular);
                let note_x = width - MARGIN - note_width;
                renderer.fill_rect(note_x - 8, y, note_width + 8 + MARGIN / 2, row_height, paper);
                renderer.draw_text(builtin::UI, note_x, text_y, &row.note, ink_is_black, Style::Regular);
            }
            y += row_height;
        }

        renderer.draw_text(builtin::SMALL, MARGIN, height - footer_height, footer, true, Style::Regular);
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
    fn selection_wraps_around() {
        let mut list = ListState::default();
        assert!(!list.step(true, 1));
        assert!(list.step(false, 3));
        assert_eq!(list.selected, 2);
        assert!(list.step(true, 3));
        assert_eq!(list.selected, 0);
    }
}
