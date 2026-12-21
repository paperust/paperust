//! The keyboard's moves, keys and touch areas, with the cases of `ServiceViewsTouchTest.cpp`.

use paperust_ui::{Key, KeyboardHit, KeyboardLayout, KeyboardState, KeyboardView};

#[test]
fn touch_areas_match_cpp() {
    let keyboard = KeyboardView::default();
    // From ServiceViewsTouchTest: the last key and the Confirm edge on an 800 × 480 screen.
    assert_eq!(keyboard.hit_test(760, 410, 800, 480, 20), KeyboardHit::Key { row: 9, column: 9 });
    assert_eq!(keyboard.hit_test(590, 128, 800, 480, 20), KeyboardHit::Key { row: 0, column: 7 });
    let back = paperust_ui::button_bar_button_rect(0, 800, 480, paperust_ui::BUTTON_HINT_WIDTH);
    assert_eq!(keyboard.hit_test(back.x + 1, back.y + 1, 800, 480, 20), KeyboardHit::Back);
    assert_eq!(keyboard.hit_test(1, 1, 800, 480, 20), KeyboardHit::None);
}

#[test]
fn text_holds_64_bytes() {
    let mut password = KeyboardView::default();
    for _ in 0..70 {
        password.append_char(b'a');
    }
    assert_eq!(password.input().len(), 64, "Wi-Fi keyboard accepts 64-byte passwords");
    password.set_title("abc\0def");
    assert_eq!(password.title, "abc");
}

#[test]
fn moves_and_keys_follow_keyboard_state() {
    let mut state = KeyboardState::default();
    assert_eq!(state.key(), Some(Key::Char(b'a')));
    // Left at the start of a letter row goes to the end of the row above, not into the controls.
    state.move_left();
    assert_eq!(state.key(), Some(Key::Char(b'a')));
    state.cursor_x = 5;
    state.move_up();
    assert_eq!((state.cursor_x, state.cursor_y), (4, 0), "snapped to Space");
    assert_eq!(state.key(), Some(Key::Char(b' ')));
    state.move_right();
    assert_eq!(state.key(), Some(Key::Confirm));
    state.move_right();
    assert_eq!(state.cursor_x, 8, "Confirm is the last control");
    state.move_left();
    state.move_left();
    assert_eq!(state.key(), Some(Key::Backspace));
    for _ in 0..20 {
        state.move_down();
    }
    assert_eq!(state.cursor_y, 9);
    state.cursor_x = 9;
    state.move_right();
    assert_eq!((state.cursor_x, state.cursor_y), (9, 9), "the last key stays");
    assert_eq!(state.key(), Some(Key::Char(b'<')));
    state.move_up();
    state.cursor_x = 0;
    state.move_left();
    assert_eq!((state.cursor_x, state.cursor_y), (9, 7));

    // Typing: Backspace deletes, Confirm ends.
    let mut view = KeyboardView::default();
    assert!(!view.confirm_key());
    assert_eq!(view.input(), b"a");
    view.keyboard = KeyboardState { cursor_x: 1, cursor_y: 0 };
    assert!(!view.confirm_key());
    assert!(view.input().is_empty());
    view.keyboard = KeyboardState { cursor_x: 9, cursor_y: 0 };
    assert!(view.confirm_key());
}

#[test]
fn debug_never_shows_the_text() {
    let mut view = KeyboardView::default();
    view.set_title("Password");
    for byte in *b"zebra42" {
        view.append_char(byte);
    }
    let shown = format!("{view:?} {view:#?}");
    assert!(!shown.contains("zebra42") && !shown.contains("122, 101"), "{shown}");
    assert!(shown.contains("input_len: 7"), "{shown}");
}

#[test]
fn the_search_layout_types_cyrillic_and_deletes_whole_characters() {
    let mut view = KeyboardView::default();
    view.layout = KeyboardLayout::Search;
    assert_eq!(view.keyboard.key_in(KeyboardLayout::Search), Some(Key::Char(b'a')));
    // The first Cyrillic row, its first key: а.
    view.keyboard = KeyboardState { cursor_x: 0, cursor_y: 4 };
    assert_eq!(view.keyboard.key_in(KeyboardLayout::Search), Some(Key::Letter('а')));
    assert!(!view.confirm_key());
    view.keyboard = KeyboardState { cursor_x: 2, cursor_y: 7 };
    assert_eq!(view.keyboard.key_in(KeyboardLayout::Search), Some(Key::Letter('ё')));
    assert!(!view.confirm_key());
    view.keyboard = KeyboardState { cursor_x: 0, cursor_y: 1 };
    assert!(!view.confirm_key());
    assert_eq!(view.input(), "аёa".as_bytes());
    view.backspace();
    view.backspace();
    assert_eq!(view.input(), "а".as_bytes(), "a two-byte letter goes at once");
    view.backspace();
    assert!(view.input().is_empty());
    assert_eq!(KeyboardLayout::Search.position('ё'), Some((7, 2)));
    assert_eq!(KeyboardLayout::Search.position(' '), Some((0, 4)));
    assert_eq!(KeyboardLayout::Latin.position('ё'), None);
    assert_eq!(KeyboardLayout::Latin.position('Z'), Some((6, 5)));
    // Every key of the layout is a character; the Latin layout is as it was.
    for row in 1..10 {
        for column in 0..10 {
            let state = KeyboardState { cursor_x: column, cursor_y: row };
            assert!(matches!(state.key_in(KeyboardLayout::Search), Some(Key::Char(_) | Key::Letter(_))));
            assert!(matches!(state.key(), Some(Key::Char(_))));
        }
    }
    // A letter that does not fit is not typed in part.
    let mut full = KeyboardView::default();
    full.layout = KeyboardLayout::Search;
    for _ in 0..63 {
        full.append_char(b'a');
    }
    full.keyboard = KeyboardState { cursor_x: 0, cursor_y: 4 };
    full.confirm_key();
    assert_eq!(full.input().len(), 63);
}

#[test]
fn a_broken_byte_at_the_end_goes_alone() {
    let mut view = KeyboardView::default();
    for byte in [b'a', 0xD0, 0xB1, 0xD0] {
        view.append_char(byte);
    }
    view.backspace();
    assert_eq!(view.input(), b"a\xD0\xB1");
    view.backspace();
    assert_eq!(view.input(), b"a");
}
