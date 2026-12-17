# paperust-gfx

The renderer: lines, text, images and grayscale planes on the 1-bit frame buffer, in four orientations.

The drawing layer of [Paperust](https://github.com/paperust/paperust), the firmware for Xteink
e-paper readers. `Renderer` draws lines, rectangles, text and bitmaps in logical coordinates (the
screen as the user holds the device) into a `Framebuffer` of paperust-platform, which keeps the
panel's native layout and goes to the panel driver as it is. paperust-ui and paperust-app draw
every screen and page through it; the firmware and the simulator create it for their panel.

## Features

- Four orientations (`Orientation::Portrait`, `LandscapeClockwise`, `PortraitInverted`,
  `LandscapeCounterClockwise`) and the mapping both ways between logical and panel coordinates
  (`to_panel`, `from_panel`, for touch input).
- Three render modes (`RenderMode::Bw`, `GrayscaleLsb`, `GrayscaleMsb`): the black-and-white frame
  and the two planes that the panel drivers use for anti-aliased text and gray image levels.
- Primitives: `draw_pixel`, `draw_line` (Bresenham), `draw_rect`, `fill_rect`, `clear_area`,
  `clear_screen`; drawing outside the screen is clipped. `pixel` and `to_pgm` read the result in
  logical orientation.
- Text with the font families of paperust-fonts, registered under a `FontId` (`insert_font`,
  `remove_font`), the number page caches and settings keep (`FontId::new`, `FontId::get`): `draw_text`, `draw_centered_text`, `text_width`, `line_height`, `ascender`,
  `space_width`; black or white ink, combining marks, Thai clusters and shaped Arabic through
  paperust-text. Text is bytes: invalid UTF-8 is decoded leniently, and a NUL byte is a
  character like any other (drawn as `?` when the font lacks it). Only the UI helpers
  `truncated_text`, `wrap_text_with_hyphenation` and `break_word_with_hyphenation` cut their
  input at a NUL.
- Fitting text into UI elements: `truncated_text` (cut with `...`),
  `wrap_text_with_hyphenation` (at most `max_lines` lines, long words split with `-`, the last
  line cut with `...`) and `break_word_with_hyphenation`.
- Bitmaps read by paperust-image's `BmpReader`, one row at a time: `draw_bitmap` scales down to a
  maximum size by picking source pixels, `draw_bitmap_on_white` puts white ground under the
  image, and `draw_bitmap_streamed` draws a 1-bit BMP unscaled onto white ground, following its
  palette.

## Limits and security

- Text and bitmaps come from the SD card and are treated as hostile. No pixel is written outside
  the frame buffer.
- Arabic and Thai text is shaped anew for each prefix that truncation and word breaking try;
  they try at most `MAX_SCANNED_CODEPOINTS` (512) code points. A test cuts 21 000 Thai code
  points and wraps a word of 1 MiB into three lines, and must finish within 20 s.
- Bitmaps are drawn with row buffers for the panel width: an image wider than the panel, or whose
  raw rows exceed three bytes per panel pixel, is not drawn. `draw_bitmap_streamed` takes rows
  of at most 128 bytes in a fixed buffer and refuses an incomplete file. A row that cannot be read
  ends the drawing.
- Font files and BMPs are fuzzed through the renderer (see [Fuzzing](#fuzzing)).
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std`.

## Usage

```rust
use paperust_builtin_fonts as builtin;
use paperust_fonts::Style;
use paperust_gfx::{Orientation, RenderMode, Renderer};
use paperust_platform::{Color, Framebuffer};

// The X4 panel (800x480), held upright: 480x800 logical pixels.
let mut renderer = Renderer::new(Framebuffer::new(800, 480));
for (id, family) in builtin::families() {
    renderer.insert_font(*id, family.clone());
}
renderer.set_orientation(Orientation::Portrait);
renderer.set_render_mode(RenderMode::Bw);
renderer.clear_screen(Color::White);

let width = renderer.screen_width();
renderer.draw_text(builtin::UI, 20, 20, "Chapter One", true, Style::Bold);
renderer.draw_line(20, 60, width - 20, 60, Color::Black);
let line_height = renderer.line_height(builtin::UI);
let lines = renderer.wrap_text_with_hyphenation(builtin::UI, "A long title on two lines", 300, 2, Style::Regular);
for (row, line) in lines.iter().enumerate() {
    renderer.draw_text(builtin::UI, 20, 80 + row as i32 * line_height, line, true, Style::Regular);
}

// Panel-native bytes for the display driver.
let frame: &[u8] = renderer.framebuffer().as_bytes();
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-gfx   # this crate only
```

`tests/images.rs` reads the test images and the snapshot frames of paperust-image through
`PAPERUST_IMAGE_DIR`, at compile time, so the tests do not build without the shared
configuration; `just bless` in this repository writes the frames drawn here over those
snapshots. The built-in fonts come compiled into paperust-fonts.

## Test data

| Golden | Produced by | Test |
|---|---|---|
| `testdata/golden/gfx/*.pbm`: `portrait`, `landscape_ccw`, `landscape_cw`, `portrait_inverted`, `portrait_clipped`, `portrait_white_on_black`, `portrait_gray_lsb`, `portrait_gray_msb` | the text scenarios on the C++ `GfxRenderer` with the built-in fonts | `tests/text.rs`: whole frames, byte by byte |
| `testdata/golden/gfx/metrics.txt` | the same program: line height, ascender, space and text widths of six fonts in four styles | `tests/text.rs` |
| `testdata/golden/images/images_*.pbm` of paperust-image | first the C++ image program of paperust-image (in its history), now `just bless`: `draw_bitmap`, `draw_bitmap_on_white` and `draw_bitmap_streamed` on its test images and their conversions | `tests/images.rs`, through `PAPERUST_IMAGE_DIR` |

`tests/bitmaps.rs` builds small BMPs in memory and checks row order, scaling, clipping, palettes
of 1-bit images and white ground.

The goldens are frozen: they were made once by a C++ oracle on the code of
[PapyriX](https://github.com/bigbag/papyrix-reader) (its program is in the history of the former
`paperust-gfx` repository) and are now the project's own snapshots, with no generator in
the tree (architecture review, D2). A change that alters the output updates them on purpose.

## Fuzzing

`fuzz/` is a separate cargo-fuzz workspace with two targets that reach the parsers of the other
libraries through the renderer:

- `bmp`: a BMP from the card: `BmpReader` headers, every row in both formats, `convert_bmp` at
  two sizes, `draw_bitmap` and `draw_bitmap_streamed`.
- `epdfont`: a font file from the card: `EpdFont` parsing, glyph lookups, measuring, and
  `draw_text` in several scripts, with combining marks.

`just fuzz [SECONDS] [TARGET...]` runs every target (default) or the named ones for `SECONDS`
(default 300) in parallel, on the stable `rustc` of the dev shell through `RUSTC_BOOTSTRAP=1` and
without a sanitizer (`-s none`), with `-rss_limit_mb=256` and `-timeout=10`. The test images of
paperust-image (`testdata/images`) and the built-in fonts (`crates/paperust-builtin-fonts/assets`) seed every
target; new inputs go to `fuzz/corpus/<target>`, findings to `fuzz/artifacts/<target>` and logs
to `fuzz/logs`.

## Paperust dependencies

In this repository: [paperust-platform](../paperust-platform); the tests also use
[paperust-builtin-fonts](../paperust-builtin-fonts). Libraries of their own
repositories: [paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-text](https://github.com/paperust/paperust-text). The fuzz workspace also uses
paperust-fonts, paperust-image and paperust-platform directly.

Used by [paperust-builtin-fonts](../paperust-builtin-fonts) (for `FontId`),
[paperust-ui](../paperust-ui), [paperust-app](../paperust-app),
[paperust-runtime](../paperust-runtime), the firmware
(`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the reading pipeline](https://paperust-site.paperust.workers.dev/developers/architecture/#the-reading-pipeline)
- [Verification: fuzzing](https://paperust-site.paperust.workers.dev/developers/verification/#fuzzing)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE).
