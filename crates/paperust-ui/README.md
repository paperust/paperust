# paperust-ui

UI elements, themes, the on-screen keyboard, the home and clock views, the 2048 board and QR codes.

The interface layer of [Paperust](https://github.com/paperust/paperust), an independent firmware
for Xteink e-paper readers: free functions `draw_*(renderer, theme, ...)` that draw plain view
structures into a `paperust_gfx::Renderer`, and hit tests that use the same geometry. It holds
no state of the application and touches no hardware; texts are parameters (bytes), so the
caller chooses the language. [paperust-app](../paperust-app) builds
every screen from these elements.

## Features

- `Theme`: colours, margins, row sizes and font ids of the interface, `Theme::light()` and
  `Theme::dark()`.
- List and form elements: `draw_title`, `draw_brand_title`, `draw_menu_item`, `draw_toggle`,
  `draw_enum_value`, `draw_two_column_row`, `draw_file_entry` (folders with a trailing `/`),
  `draw_chapter_item` (indented by depth, `>` before the current chapter), `draw_wifi_entry`
  (four signal bars, `*` for a locked network).
- Text: `draw_text_line`, `draw_centered_text`, `draw_text_wrapped`,
  `draw_centered_text_wrapped`, `draw_centered_message`, `draw_overlay_box`.
- Status: `draw_progress`, `draw_battery`, `draw_battery_icon` (in quarters, with a bolt while
  charging), `draw_status_bar`, and `draw_reader_status_bar` from a `ReaderStatus` (battery,
  title, page numbers, a page count that still grows).
- Dialogs and menus: `draw_dialog` with `confirmation_dialog_layout` and
  `confirmation_dialog_bounds`, `draw_popup_menu`, `draw_book_placeholder` for a book without a
  cover, and `centered_rect` to fit a cover into a viewport.
- The button bar: `draw_button_bar`, `button_bar_button_rect` and `semantic_button_bar_index`,
  with the halves swapped for the front button order left, right, back, confirm.
- Home screen: `HomeView` with `draw_home`, `draw_home_battery` (redraws the battery and returns
  the area to refresh), `HomeView::hit_test` and `CardDimensions`; the caller draws the cover
  into `CardDimensions::cover_area` first.
- On-screen keyboard: `KeyboardState` (a 10 × 10 grid of a control row, lower case, upper case,
  digits and symbols), `draw_keyboard`, and the text entry screen `KeyboardView` with
  `draw_keyboard_view` and `KeyboardView::hit_test`.
- Clock: `ClockView`, `draw_clock` (hours above minutes in block digits, 12- or 24-hour, the
  date in four formats, the battery), `local_time`, `format_date`.
- 2048 board: `draw_game2048`, `game2048_layout` and `game2048_arrow_at` for the touch arrows.
- QR codes: `draw_qr_code` draws a version 4, low error correction symbol (`qrcodegen`) with the
  mask chosen by the penalty rules of the ricmoo `QRCode` library that PapyriX uses, so the
  modules come out the same.

Not included yet: the book card with a cover thumbnail of the C++ elements (`bookCard`) and the
logos of the network screens.

## Limits and security

- `unsafe_code = "forbid"` for the whole workspace; there is no `unwrap` or `expect` outside the
  tests.
- Texts are bytes and are cut, never trusted: the home view keeps at most `MAX_TITLE_BYTES` (255)
  of a title and `MAX_AUTHOR_BYTES` (95) of an author with `copy_utf8_safe`, which drops a code
  point cut at the end; a file name shown in a list stops at a NUL and is cut to 131 bytes.
- `KeyboardView` holds at most `KeyboardView::MAX_INPUT_LEN` (64) bytes of input and
  `KeyboardView::MAX_TITLE_LEN` (47) of a title. Its `Debug` output shows only the length of the
  input, so a password never reaches a log.
- `draw_qr_code` draws nothing and returns `false` when the data does not fit a version 4 symbol.
- `draw_progress` saturates its products and draws `0%` for a zero total; the placeholder's
  bookmark triangle uses a checked division.

## Usage

```rust
use paperust_builtin_fonts as builtin;
use paperust_gfx::Renderer;
use paperust_platform::Framebuffer;
use paperust_ui::{Theme, draw_button_bar, draw_menu_item, draw_title};

let mut renderer = Renderer::new(Framebuffer::new(800, 480));
for (id, family) in builtin::families() {
    renderer.insert_font(*id, family.clone());
}
let theme = Theme::light();
renderer.clear_screen(theme.background());
draw_title(&mut renderer, &theme, 20, "Library");
draw_menu_item(&mut renderer, &theme, 100, "Continue reading", true);
draw_button_bar(&mut renderer, &theme, [b"Back", b"Open", b"Up", b"Down"], false);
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
| `testdata/golden/ui/*.pbm` | the C++ UI elements and views of PapyriX on the C++ renderer | `tests/elements.rs` |

`tests/elements.rs` draws each scene on an 800 × 480 frame buffer with the built-in fonts, in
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
