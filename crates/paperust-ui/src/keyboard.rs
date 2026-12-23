//! The on-screen keyboard (`KeyboardState`, `keyboard` of `Elements.cpp`) and the text entry
//! screen around it (`KeyboardView` of `src/ui/views/UtilityViews`).

use paperust_fonts::Style;
use paperust_gfx::Canvas;

use crate::{Rect, Theme, button_bar_index, draw_button_bar, draw_title};

pub const NUM_ROWS: i32 = 10;
pub const KEYS_PER_ROW: i32 = 10;
const CONTROL_ROW: i32 = 0;
const BACKSPACE_START: i32 = 0;
const BACKSPACE_END: i32 = 2;
const SPACE_START: i32 = 3;
const SPACE_END: i32 = 6;
const CONFIRM_START: i32 = 7;
const CONFIRM_END: i32 = 9;

/// A key of the keyboard (`getKeyboardChar`, which gives Backspace and Confirm as control
/// codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// An ASCII character, the space included.
    Char(u8),
    /// A letter beyond ASCII, of [`Layout::Search`].
    Letter(char),
    Backspace,
    Confirm,
}

/// The characters of the keyboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Layout {
    /// Lower case, upper case, digits and symbols, as `KEYBOARD_GRID`: for network names and
    /// passwords.
    #[default]
    Latin,
    /// Latin and Cyrillic letters in lower case, digits and symbols: for a search, which does not
    /// tell the cases apart.
    Search,
}

/// The rows of characters of `KEYBOARD_GRID`, below its control row: lower case, upper case,
/// digits and symbols.
const GRID: [[u8; 10]; 9] = [
    *b"abcdefghij",
    *b"klmnopqrst",
    *b"uvwxyz.-_@",
    *b"ABCDEFGHIJ",
    *b"KLMNOPQRST",
    *b"UVWXYZ!#$%",
    *b"1234567890",
    *b"^&*()+ []\\",
    *b"/:;~?='\",<",
];

/// The rows of [`Layout::Search`], below its control row: Latin, Cyrillic (Russian without `ё`,
/// which a search takes as `е`, then `ё` and the letters of Ukrainian and Belarusian), digits and
/// symbols.
const SEARCH_GRID: [&str; 9] = [
    "abcdefghij",
    "klmnopqrst",
    "uvwxyz'-.,",
    "абвгдежзий",
    "клмнопрсту",
    "фхцчшщъыьэ",
    "юяёіїєґў!?",
    "1234567890",
    ":;\"()&/@#%",
];

impl Layout {
    /// The row and the column of the key of `character` (the space is in the control row);
    /// `None` without such a key.
    pub fn position(self, character: char) -> Option<(i32, i32)> {
        if character == ' ' {
            return Some((CONTROL_ROW, (SPACE_START + SPACE_END) / 2));
        }
        (0..9).find_map(|row| {
            (0..10)
                .find(|&column| grid_char(self, row, column) == Some(character))
                .map(|column| (row as i32 + 1, column as i32))
        })
    }
}

/// The character of a key of a layout, by its row below the control row and its column.
fn grid_char(layout: Layout, row: usize, column: usize) -> Option<char> {
    match layout {
        Layout::Latin => GRID.get(row)?.get(column).map(|byte| char::from(*byte)),
        Layout::Search => SEARCH_GRID.get(row)?.chars().nth(column),
    }
}

/// Rows after which a line separates the zones (`ZONE_SEPARATORS`).
const ZONE_SEPARATORS: [i32; 3] = [0, 3, 6];

/// The key under the cursor (`KeyboardState`); it starts on the first letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyboardState {
    pub cursor_x: i32,
    pub cursor_y: i32,
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self { cursor_x: 0, cursor_y: 1 }
    }
}

impl KeyboardState {
    pub fn is_on_backspace(&self) -> bool {
        self.cursor_y == CONTROL_ROW && (BACKSPACE_START..=BACKSPACE_END).contains(&self.cursor_x)
    }

    pub fn is_on_space(&self) -> bool {
        self.cursor_y == CONTROL_ROW && (SPACE_START..=SPACE_END).contains(&self.cursor_x)
    }

    pub fn is_on_confirm(&self) -> bool {
        self.cursor_y == CONTROL_ROW && (CONFIRM_START..=CONFIRM_END).contains(&self.cursor_x)
    }

    pub fn move_up(&mut self) {
        if self.cursor_y > 0 {
            self.cursor_y -= 1;
            // Entering the control row: the middle of the nearest control key.
            if self.cursor_y == CONTROL_ROW {
                self.cursor_x = if self.cursor_x <= BACKSPACE_END {
                    (BACKSPACE_START + BACKSPACE_END) / 2
                } else if self.cursor_x <= SPACE_END {
                    (SPACE_START + SPACE_END) / 2
                } else {
                    (CONFIRM_START + CONFIRM_END) / 2
                };
            }
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor_y < NUM_ROWS - 1 {
            self.cursor_y += 1;
        }
    }

    pub fn move_left(&mut self) {
        if self.cursor_y == CONTROL_ROW {
            if self.cursor_x >= CONFIRM_START {
                self.cursor_x = (SPACE_START + SPACE_END) / 2;
            } else if self.cursor_x >= SPACE_START {
                self.cursor_x = (BACKSPACE_START + BACKSPACE_END) / 2;
            }
        } else if self.cursor_x > 0 {
            self.cursor_x -= 1;
        } else if self.cursor_y > 1 {
            self.cursor_y -= 1;
            self.cursor_x = KEYS_PER_ROW - 1;
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor_y == CONTROL_ROW {
            if self.cursor_x <= BACKSPACE_END {
                self.cursor_x = (SPACE_START + SPACE_END) / 2;
            } else if self.cursor_x <= SPACE_END {
                self.cursor_x = (CONFIRM_START + CONFIRM_END) / 2;
            }
        } else if self.cursor_x < KEYS_PER_ROW - 1 {
            self.cursor_x += 1;
        } else if self.cursor_y < NUM_ROWS - 1 {
            self.cursor_y += 1;
            self.cursor_x = 0;
        }
    }

    /// `getKeyboardChar`: the key under the cursor of [`Layout::Latin`]; `None` off the grid.
    pub fn key(&self) -> Option<Key> {
        self.key_in(Layout::Latin)
    }

    /// The key under the cursor of a layout; `None` off the grid.
    pub fn key_in(&self, layout: Layout) -> Option<Key> {
        if self.cursor_y == CONTROL_ROW {
            return if self.is_on_backspace() {
                Some(Key::Backspace)
            } else if self.is_on_space() {
                Some(Key::Char(b' '))
            } else if self.is_on_confirm() {
                Some(Key::Confirm)
            } else {
                None
            };
        }
        let row = usize::try_from(self.cursor_y - 1).ok()?;
        let column = usize::try_from(self.cursor_x).ok()?;
        let key = grid_char(layout, row, column)?;
        Some(u8::try_from(key).ok().filter(u8::is_ascii).map_or(Key::Letter(key), Key::Char))
    }
}

/// `keyboard`: the grid from `y`, the key under the cursor in brackets.
fn draw_keyboard(r: &mut Canvas, t: &Theme, y: i32, state: &KeyboardState, layout: Layout) {
    let margin = t.metrics.margin_side;
    const BORDER_PADDING: i32 = 10;
    const KEY_SPACING_H: i32 = 2;
    const KEY_SPACING_V: i32 = 6;
    const KEY_H: i32 = 20;
    const SEPARATOR_HEIGHT: i32 = 18;
    let grid_width = r.screen_width() - 2 * margin - 2 * BORDER_PADDING;
    let key_w = (grid_width - (KEYS_PER_ROW - 1) * KEY_SPACING_H) / KEYS_PER_ROW;
    let start_x = margin + BORDER_PADDING;
    let font = t.metrics.ui_font;
    let black = t.ink_black();
    let mut current_y = y + BORDER_PADDING;
    let mut zone = 0;
    for row in 0..NUM_ROWS {
        if row == CONTROL_ROW {
            let mut x = start_x;
            let backspace_width = 3 * key_w + 2 * KEY_SPACING_H;
            if state.is_on_backspace() {
                r.draw_text(font, x, current_y, "[Backspace]", black, Style::Regular);
            } else {
                r.draw_text(font, x + 5, current_y, "Backspace", black, Style::Regular);
            }
            x += backspace_width + KEY_SPACING_H;
            let space_width = 4 * key_w + 3 * KEY_SPACING_H;
            let space_x = x + (space_width - r.text_width(font, "Space", Style::Regular)) / 2;
            if state.is_on_space() {
                r.draw_text(font, space_x - 6, current_y, "[Space]", black, Style::Regular);
            } else {
                r.draw_text(font, space_x, current_y, "Space", black, Style::Regular);
            }
            x += space_width + KEY_SPACING_H;
            if state.is_on_confirm() {
                r.draw_text(font, x, current_y, "[Confirm]", black, Style::Regular);
            } else {
                r.draw_text(font, x + 5, current_y, "Confirm", black, Style::Regular);
            }
        } else {
            for column in 0..KEYS_PER_ROW {
                let mut bytes = [0u8; 4];
                let character = grid_char(layout, row as usize - 1, column as usize).unwrap_or(' ');
                let key = character.encode_utf8(&mut bytes).as_bytes();
                let key_x = start_x + column * (key_w + KEY_SPACING_H);
                let char_w = r.text_width(font, key, Style::Regular);
                let char_x = key_x + (key_w - char_w) / 2;
                if state.cursor_y == row && state.cursor_x == column {
                    r.draw_text(font, char_x - 6, current_y, "[", black, Style::Regular);
                    r.draw_text(font, char_x, current_y, key, black, Style::Regular);
                    r.draw_text(font, char_x + char_w, current_y, "]", black, Style::Regular);
                } else {
                    r.draw_text(font, char_x, current_y, key, black, Style::Regular);
                }
            }
        }
        current_y += KEY_H + KEY_SPACING_V;
        if ZONE_SEPARATORS.get(zone) == Some(&row) {
            let separator_y = current_y + SEPARATOR_HEIGHT / 2 - 1;
            r.draw_line(start_x, separator_y, start_x + grid_width, separator_y, t.ink);
            current_y += SEPARATOR_HEIGHT;
            zone += 1;
        }
    }
}

/// Where a tap on the text entry screen lands (`KeyboardView::Hit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardHit {
    None,
    Key { row: i32, column: i32 },
    Back,
    Select,
    MoveLeft,
    MoveRight,
}

/// The text entry screen (`KeyboardView`): a title, the text typed so far and the keyboard.
#[derive(Clone, Default)]
pub struct KeyboardView {
    pub title: String,
    input: Vec<u8>,
    pub keyboard: KeyboardState,
    pub password: bool,
    /// The characters of the keys.
    pub layout: Layout,
    /// Characters the text holds past [`KeyboardView::MAX_INPUT_LEN`].
    pub more_input: usize,
}

impl std::fmt::Debug for KeyboardView {
    // The text may be a password: only its length shows, so that it never reaches a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyboardView")
            .field("title", &self.title)
            .field("input_len", &self.input.len())
            .field("keyboard", &self.keyboard)
            .field("password", &self.password)
            .field("layout", &self.layout)
            .finish()
    }
}

impl KeyboardView {
    /// Top of the keyboard on screen.
    pub const KEYBOARD_Y: i32 = 110;
    /// Characters the text holds (`MAX_INPUT_LEN` without the NUL).
    pub const MAX_INPUT_LEN: usize = 64;
    /// Bytes of the title kept (`MAX_TITLE_LEN` without the NUL), without cutting a character.
    pub const MAX_TITLE_LEN: usize = 47;

    pub fn set_title(&mut self, title: &str) {
        self.title = crate::copy_utf8_safe(title, Self::MAX_TITLE_LEN);
    }

    /// The text typed so far.
    pub fn input(&self) -> &[u8] {
        &self.input
    }

    pub fn append_char(&mut self, c: u8) {
        if self.input.len() < Self::MAX_INPUT_LEN + self.more_input {
            self.input.push(c);
        }
    }

    /// The text of `bytes` (UTF-8) after the text typed, if all of it fits.
    pub fn append_text(&mut self, bytes: &[u8]) {
        if self.input.len() + bytes.len() <= Self::MAX_INPUT_LEN + self.more_input {
            self.input.extend_from_slice(bytes);
        }
    }

    /// Deletes the last character: a byte, or the bytes of a UTF-8 character that ends the text.
    pub fn backspace(&mut self) {
        let len = self.input.len();
        let char_len = (2..=4.min(len))
            .find(|&n| std::str::from_utf8(&self.input[len - n..]).is_ok_and(|text| text.chars().count() == 1));
        self.input.truncate(len - char_len.unwrap_or(1).min(len));
    }

    pub fn clear(&mut self) {
        self.input.clear();
    }

    /// `confirmKey`: presses the key under the cursor; true for Confirm.
    pub fn confirm_key(&mut self) -> bool {
        match self.keyboard.key_in(self.layout) {
            Some(Key::Letter(letter)) => {
                self.append_text(letter.encode_utf8(&mut [0; 4]).as_bytes());
                false
            }
            Some(Key::Backspace) => {
                self.backspace();
                false
            }
            Some(Key::Confirm) => true,
            Some(Key::Char(c)) => {
                self.append_char(c);
                false
            }
            None => false,
        }
    }

    /// `keyBounds`: the box of a key on screen.
    pub fn key_bounds(row: i32, column: i32, screen_width: i32, screen_margin_side: i32) -> Rect {
        if !(0..NUM_ROWS).contains(&row) || !(0..KEYS_PER_ROW).contains(&column) {
            return Rect::default();
        }
        let grid_width = screen_width - 2 * screen_margin_side - 2 * 10;
        let key_width = (grid_width - (KEYS_PER_ROW - 1) * 2) / KEYS_PER_ROW;
        let separators = i32::from(row > 0) + i32::from(row > 3) + i32::from(row > 6);
        Rect {
            x: screen_margin_side + 10 + column * (key_width + 2),
            y: Self::KEYBOARD_Y + 10 + row * 26 + separators * 18,
            width: key_width,
            height: 20,
        }
    }

    /// `hitTest`: the buttons by their meaning, then the keys.
    pub fn hit_test(&self, x: i32, y: i32, screen_width: i32, screen_height: i32, margin: i32) -> KeyboardHit {
        match button_bar_index(x, y, screen_width, screen_height) {
            Some(0) => return KeyboardHit::Back,
            Some(1) => return KeyboardHit::Select,
            Some(2) => return KeyboardHit::MoveLeft,
            Some(3) => return KeyboardHit::MoveRight,
            _ => {}
        }
        for row in 0..NUM_ROWS {
            for column in 0..KEYS_PER_ROW {
                if Self::key_bounds(row, column, screen_width, margin).contains(x, y) {
                    return KeyboardHit::Key { row, column };
                }
            }
        }
        KeyboardHit::None
    }
}

/// `render(KeyboardView)`: everything but showing the frame. `labels` are the four buttons
/// (`BACK`, `SELECT`, `<`, `>` in C++).
pub fn draw_keyboard_view(r: &mut Canvas, t: &Theme, v: &KeyboardView, labels: [&str; 4]) {
    r.clear_screen(t.paper);
    draw_title(r, t, t.metrics.margin_top, &v.title);
    let input_y = 50;
    let input_x = t.metrics.margin_side + 10;
    let input_w = r.screen_width() - 2 * input_x;
    r.draw_rect(input_x, input_y, input_w, 40, t.ink);
    if v.input.is_empty() {
        r.draw_text(t.metrics.ui_font, input_x + 8, input_y + 10, "_", t.ink_black(), Style::Regular);
    } else {
        let mut shown: Vec<u8> = if v.password { vec![b'*'; v.input.len()] } else { v.input.clone() };
        shown.push(b'_');
        // Cut from the left, a byte at a time as C++ does, until it fits; never inside a
        // character.
        let max_w = input_w - 16;
        let mut start = 0;
        while start < shown.len() && r.text_width(t.metrics.ui_font, &shown[start..], Style::Regular) > max_w {
            start += 1;
            while shown.get(start).is_some_and(|byte| byte & 0xC0 == 0x80) {
                start += 1;
            }
        }
        r.draw_text(t.metrics.ui_font, input_x + 8, input_y + 10, &shown[start..], t.ink_black(), Style::Regular);
    }
    draw_keyboard(r, t, KeyboardView::KEYBOARD_Y, &v.keyboard, v.layout);
    draw_button_bar(r, t, labels);
}
