# paperust-ui

UI elements, themes, the on-screen keyboard, the home and clock views, the 2048 board and QR codes.

The interface layer of [Paperust](https://github.com/paperust/paperust), an independent firmware
for Xteink e-paper readers: free functions `draw_*(renderer, theme, ...)` that draw plain view
structures into a `paperust_gfx::Renderer`, and hit tests that use the same geometry. It holds
no state of the application and touches no hardware; texts are parameters (bytes), so the
caller chooses the language. [paperust-app](https://github.com/paperust/paperust-app) builds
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
use paperust_fonts::builtin;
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

All tools come from the Nix dev shell (`flake.nix`); the C++ oracle runs in Docker.

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests
nix develop -c just test    # tests only
just oracle                 # regenerate testdata/golden/ui (Docker, see below)
```

The other Paperust libraries are git dependencies on `github.com/paperust/*`. To build this
crate, check out every library repository next to this one (Cargo loads every patch, so all of
them must be present) and run `nix develop -c just siblings` once in the
[paperust](https://github.com/paperust/paperust) checkout. It installs the shared Cargo
configuration as `.cargo/config.toml` in the parent directory, which patches the git
dependencies to the sibling checkouts and sets the test-data directories that tests read from
other repositories. See [Development setup](https://github.com/paperust/paperust#development-setup)
and [Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories).

The tests of this crate read only their own goldens; they use none of the test-data directories
(`PAPERUST_FORMATS_DIR`, `PAPERUST_FONTS_DIR`, `PAPERUST_IMAGE_DIR`).

CI (`.github/workflows/check.yaml`) checks out every library repository and the `tools/siblings`
folder of the paperust repository next to this one (with `SIBLINGS_TOKEN`), installs the shared
configuration and runs `nix develop -c just check`.

## Test data and oracles

| Golden | Produced by | Compared in |
| --- | --- | --- |
| `testdata/golden/ui/*.pbm` | the C++ UI elements and views of PapyriX on the C++ renderer (`tools/oracle/ui/ui.cpp`) | `tests/elements.rs` |

`tests/elements.rs` draws each scene on an 800 × 480 frame buffer with the built-in fonts, in
the light or dark theme and in portrait or landscape, and compares it with its golden pixel by
pixel; a scene that differs is written to the temporary folder as a PGM. The scenes are repeated
in `ui.cpp` and must be kept in step. The oracle also writes five keyboard scenes
(`keyboard*.pbm`) that no test compares yet. `tests/keyboard.rs` checks the keyboard's moves,
keys and touch areas with the cases of the C++ `ServiceViewsTouchTest.cpp`.

Goldens are generated, never edited by hand. `just oracle` (command `ui`) builds the oracle in a
Linux container (`docker/oracle.Dockerfile`, as the CMake files of PapyriX need GNU ld) against a
[papyrix-reader](https://github.com/bigbag/papyrix-reader) checkout next to the repositories, or
`PAPYRIX_CPP`, and rewrites `testdata/golden/ui` (`tools/oracle/oracle.sh`). The goldens are
committed, so `just check` needs no Docker.

## Paperust dependencies

Normal dependencies:
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-gfx](https://github.com/paperust/paperust-gfx),
[paperust-image](https://github.com/paperust/paperust-image) (the thumbnail size of the home
card),
[paperust-platform](https://github.com/paperust/paperust-platform).
No dev dependencies on other Paperust repositories.

Used by [paperust-app](https://github.com/paperust/paperust-app).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Screen map](https://paperust-site.paperust.workers.dev/interface/screen-map/)
- [Interface design](https://paperust-site.paperust.workers.dev/interface/)
- [Verification: oracles](https://paperust-site.paperust.workers.dev/developers/verification/#oracles)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](NOTICE).
