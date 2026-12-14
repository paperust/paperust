//! The keyboard's moves, keys and touch areas, with the cases of `ServiceViewsTouchTest.cpp`.

use paperust_ui::{CTRL_BACKSPACE, CTRL_CONFIRM, KeyboardHit, KeyboardState, KeyboardView};

#[test]
fn touch_areas_match_cpp() {
    let keyboard = KeyboardView::default();
    // From ServiceViewsTouchTest: the last key and the Confirm edge on an 800 × 480 screen.
    assert_eq!(keyboard.hit_test(760, 410, 800, 480, 20, false), KeyboardHit::Key { row: 9, column: 9 });
    assert_eq!(keyboard.hit_test(590, 128, 800, 480, 20, false), KeyboardHit::Key { row: 0, column: 7 });
    let back = paperust_ui::button_bar_button_rect(0, 800, 480, paperust_ui::BUTTON_HINT_WIDTH);
    assert_eq!(keyboard.hit_test(back.x + 1, back.y + 1, 800, 480, 20, false), KeyboardHit::Back);
    assert_eq!(keyboard.hit_test(back.x + 1, back.y + 1, 800, 480, 20, true), KeyboardHit::MoveLeft);
    assert_eq!(keyboard.hit_test(1, 1, 800, 480, 20, false), KeyboardHit::None);
}

#[test]
fn text_holds_64_bytes() {
    let mut password = KeyboardView::default();
    for _ in 0..70 {
        password.append_char(b'a');
    }
    assert_eq!(password.input().len(), 64, "Wi-Fi keyboard accepts 64-byte passwords");
    password.set_title(b"abc\0def".as_slice());
    assert_eq!(password.title, b"abc");
}

#[test]
fn moves_and_keys_follow_keyboard_state() {
    let mut state = KeyboardState::default();
    assert_eq!(state.key_char(), b'a');
    // Left at the start of a letter row goes to the end of the row above, not into the controls.
    state.move_left();
    assert_eq!(state.key_char(), b'a');
    state.cursor_x = 5;
    state.move_up();
    assert_eq!((state.cursor_x, state.cursor_y), (4, 0), "snapped to Space");
    assert_eq!(state.key_char(), b' ');
    state.move_right();
    assert_eq!(state.key_char(), CTRL_CONFIRM);
    state.move_right();
    assert_eq!(state.cursor_x, 8, "Confirm is the last control");
    state.move_left();
    state.move_left();
    assert_eq!(state.key_char(), CTRL_BACKSPACE);
    for _ in 0..20 {
        state.move_down();
    }
    assert_eq!(state.cursor_y, 9);
    state.cursor_x = 9;
    state.move_right();
    assert_eq!((state.cursor_x, state.cursor_y), (9, 9), "the last key stays");
    assert_eq!(state.key_char(), b'<');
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
