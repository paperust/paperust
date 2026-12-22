# paperust-ui

UI elements and widgets (the list, the dialog, the status line), the theme, the keyboard, the home and clock views, QR codes.

The interface layer of [Paperust](https://github.com/paperust/paperust), an independent firmware
for Xteink e-paper readers: free functions `draw_*(canvas, theme, ...)` that draw plain view
structures on a `paperust_gfx::Canvas` (the frame being drawn), widgets that keep their own
state (the list, the keyboard, the status line of a book), and hit tests that use the same
geometry on a `paperust_gfx::View` (the frame on the panel). It holds no state of the application and
touches no hardware; texts are parameters (`&str`), so the caller chooses the language. [paperust-app](../paperust-app) builds
every screen from these elements.

## Features

- `Theme { ink, paper, metrics }`: the colour of text, frames and selection fills, the colour
  of the background and of selected text, and `Metrics` (margins, row sizes, the UI, small and
  title fonts); `Theme::light()` and `Theme::dark()`. The app keeps one in its context and
  draws in the light theme; its dark theme is the platform's inversion of the frame.
- The list (`list`): `ListState` keeps the selected row and the scroll, and draws a full-screen
  list with a title and a footer from a `RowSource` (`len()` and `row(index, &mut Row)`), asking
  only for the rows on the screen and writing them into one `Row` buffer it keeps; the row under
  a tap, paging by a screenful. Arrays and slices of `&str` are row sources of labels alone. A
  row may end in a `Mark`: a drawn check mark (`draw_check`; the UI font has no `✓`) or a
  chevron `›`. `draw_rows` draws the rows into any area, as the list and the picker do.
- Sheets over a screen (`modal`): `ModalFrame` (a bordered box with a title), `Picker` (a list
  of values over the screen, opened on one, with steps, a sheet of values at a time and the
  value under a tap; it keeps room below its rows for a sample of the value) and `Stepper` (a
  level set with `−` and `+`, a tap on a segment of its bar, and `Done`, its targets at least
  `TARGET` = 80 px). A tap outside a sheet is told apart, to cancel it. Snapshots of the sheets
  on 480 and 528 wide screens, light and dark, are in `testdata/snapshots` (`just bless`).
- Elements the screens of the app draw: `draw_title`, `draw_enum_value` (a label with its value
  on the right), `draw_centered_text` (at most two centred lines), `draw_progress`, and
  `centered_rect` to fit a cover into a viewport.
- Dialogs: a `Dialog` (a title, the question and the words of its two answers) draws itself
  over the screen with one answer marked, and gives its two `buttons` and the `answer_at` a
  point, laid out lower when the question takes two lines.
- The status line of a book: `StatusBar` draws the page of how many (a `+` while pages are
  still laid out) and the battery charge on the left, the name of the book on the right when
  it fits; it keeps the name and the text of the line, so a page turn allocates nothing.
- The button bar: `draw_button_bar`, `button_bar_button_rect` and `button_bar_index`.
- Home screen: `HomeView` with `draw_home`, `HomeView::hit_test` and `CardDimensions`; the
  caller draws the cover into `CardDimensions::cover_area` first. Without a cover the card
  shows a drawn book; the battery is drawn with its percentage.
- On-screen keyboard: `KeyboardState` (a 10 × 10 grid of a control row, lower case, upper case,
  digits and symbols) whose `key()` is a `Key` (a character, Backspace or Confirm), and the
  text entry screen `KeyboardView` with `draw_keyboard_view` and
  `KeyboardView::hit_test`.
- Clock: `ClockView`, `draw_clock` (hours above minutes in block digits, 12- or 24-hour, the
  date in four formats, the battery in quarters), `format_date`.
- 2048 board: `draw_game2048`, `game2048_layout` and `game2048_arrow_at` for the touch arrows.
- QR codes: `draw_qr_code` draws a version 4, low error correction symbol (`qrcodegen`) with the
  mask chosen by the penalty rules of the ricmoo `QRCode` library that PapyriX uses, so the
  modules come out the same.

The elements of the C++ firmware that no screen drew (menu items, toggles, file, chapter and
Wi-Fi rows, the status bars, the popup menu, the overlay box, wrapped text, the centred
message) were removed (architecture review, A8), and so was the swapped button order of the
front buttons left, right, back, confirm, which no board of Paperust has.

## Limits and security

- `unsafe_code = "forbid"` for the whole workspace; there is no `unwrap` or `expect` outside the
  tests.
- Texts are cut, never trusted: the home view keeps at most `MAX_TITLE_BYTES` (255) of a title
  and `MAX_AUTHOR_BYTES` (95) of an author with `copy_utf8_safe`, which stops at a NUL and
  never cuts a character.
- `KeyboardView` holds at most `KeyboardView::MAX_INPUT_LEN` (64) bytes of input (bytes: a
  network name or password need not be UTF-8) and `KeyboardView::MAX_TITLE_LEN` (47) of a
  title. Its `Debug` output shows only the length of the
  input, so a password never reaches a log.
- `draw_qr_code` draws nothing and returns `false` when the data does not fit a version 4 symbol.
- `draw_progress` saturates its products and draws `0%` for a zero total; the bookmark
  triangle of the drawn book uses a checked division.

## Usage

```rust
use paperust_builtin_fonts as builtin;
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::Framebuffer;
use paperust_ui::{Theme, draw_button_bar, draw_enum_value, draw_title};

let mut renderer = Renderer::new(Framebuffer::new(800, 480));
for (id, family) in builtin::families() {
    renderer.insert_font(*id, family.clone());
}
let theme = Theme::light();
let mut canvas = renderer.canvas(Orientation::Portrait);
canvas.clear_screen(theme.paper);
draw_title(&mut canvas, &theme, 20, "Library");
draw_enum_value(&mut canvas, &theme, 100, "Font size", "Medium", true, 30);
draw_button_bar(&mut canvas, &theme, ["Back", "Open", "Up", "Down"]);
// The frame is in renderer.framebuffer(); the platform sends it to the panel.
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-ui   # this crate only
```

The tests read only their own goldens; they use none of the test-data directories
(`PAPERUST_FORMATS_DIR`, `PAPERUST_IMAGE_DIR`).

## Test data

| Golden | Produced by | Compared in |
| --- | --- | --- |
| `testdata/golden/ui/*.pbm` | the C++ UI elements and views of PapyriX on the C++ renderer | `src/tests.rs` |

`src/tests.rs` (a unit test, so that the elements the views share but do not export, such as
the battery and the drawn book, are drawn alone too) draws each scene on an 800 × 480 frame buffer with the built-in fonts, in
the light or dark theme and in portrait or landscape, and compares it with its golden pixel by
pixel; a scene that differs is written to the temporary folder as a PGM. Five keyboard scenes
(`keyboard*.pbm`) are kept that no test compares yet. `tests/keyboard.rs` checks the keyboard's moves,
keys and touch areas with the cases of the C++ `ServiceViewsTouchTest.cpp`.

The goldens are frozen: they were made once by a C++ oracle on the code of
[PapyriX](https://github.com/bigbag/papyrix-reader) (its program is in the history of the former
`paperust-ui` repository) and are now the project's own snapshots, with no generator in
the tree (architecture review, D2). A change that alters the output updates them on purpose.

## Paperust dependencies

In this repository: [paperust-builtin-fonts](../paperust-builtin-fonts),
[paperust-gfx](../paperust-gfx), [paperust-platform](../paperust-platform).
Libraries of their own repositories:
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-image](https://github.com/paperust/paperust-image) (the thumbnail size of the home
card).

Used by [paperust-app](../paperust-app).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Screen map](https://paperust-site.paperust.workers.dev/interface/screen-map/)
- [Interface design](https://paperust-site.paperust.workers.dev/interface/)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE).
