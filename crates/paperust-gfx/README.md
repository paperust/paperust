# paperust-gfx

The renderer: lines, text, images and grayscale planes on the 1-bit frame buffer, in four orientations.

The drawing layer of [Paperust](https://github.com/paperust/paperust), the firmware for Xteink
e-paper readers. `Renderer` owns a `Framebuffer` of paperust-platform, which keeps the panel's
native layout and goes to the panel driver as it is, and the fonts; it keeps no orientation and
no render mode. Each frame is drawn on a `Canvas` made for it (`Renderer::canvas`), in one
orientation and one render mode: lines, rectangles, text and bitmaps in logical coordinates (the
screen as the user holds the device). A `View` (`Renderer::view`) is the same screen without
drawing, to measure text and map touch points. paperust-ui and paperust-app draw every screen
and page on a canvas; the firmware and the simulator create the renderer for their panel.

## Features

- Four orientations (`Orientation::Portrait`, `LandscapeClockwise`, `PortraitInverted`,
  `LandscapeCounterClockwise`), given to each frame, and the mapping both ways between logical
  and panel coordinates on a `View` (`to_panel`, `from_panel`, for touch input, and
  `panel_rect`). The caller keeps the orientation of the frame on the panel: touch points are
  mapped with the view of that orientation, not with whatever was drawn last.
- Three render modes (`RenderMode::Bw`, `GrayscaleLsb`, `GrayscaleMsb`), given to a canvas
  (`Canvas::with_mode`): the black-and-white frame and the two planes that the panel drivers use
  for anti-aliased text and gray image levels.
- Primitives: `draw_pixel`, `draw_line` (Bresenham), `draw_rect`, `fill_rect`, `clear_area`,
  `clear_screen`; drawing outside the screen is clipped. `fill_rect` writes each panel row as
  whole bytes with a mask at both ends, not pixel by pixel; a glyph and a row of a bitmap are
  mapped to the panel once, at their corner, and then by steps. `pixel` and `to_pgm` read the result
  in logical orientation.
- Dirty rectangles: a canvas notes the rectangles of the panel it writes to (`Canvas::dirty`, in
  panel coordinates), at most eight, kept without allocating; together they cover every pixel
  written. Glyphs, bitmaps and lines are noted by their boxes, and rectangles closer than 8
  pixels merge, so a line or a page of text is one rectangle and the rows of a list far apart
  stay apart. Nothing sends them to the panel yet: a partial refresh of a region is growth G2
  of the architecture review.
- Text with the font families of paperust-fonts, registered under a `FontId` (`insert_font`,
  `remove_font`), the number page caches and settings keep (`FontId::new`, `FontId::get`). The
  families are `Fonts`, borrowed by a canvas apart from the framebuffer, so drawing text clones
  nothing; measuring needs no orientation (`Renderer::fonts`, or a view or canvas): `draw_text`, `draw_centered_text`, `text_width`, `line_height`, `ascender`,
  `space_width`; black or white ink. Text is drawn by a `Shaper` of paperust-fonts
  (`draw_run`, a run of one direction with any shaper), so it is drawn as the layout measured
  it: the reader draws the words of a page with the shaper of its typesetting (fractional
  advances, kerning, right-to-left runs, joined Arabic), the screens with
  `TextShaper::VERSION_3` (`draw_text`: combining marks, Thai clusters and Arabic shaped through
  paperust-text, whole advances). `draw_text_spaced` and `text_width_spaced` take a `Spacing`
  of paperust-fonts, in the shaping of version 3. Glyph bitmaps come through
  `EpdFont::with_bitmap`, so a font read from the card in place draws from its glyph cache. Text is bytes: invalid UTF-8 is decoded leniently, and a NUL byte is a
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
let mut canvas = renderer.canvas(Orientation::Portrait);
canvas.clear_screen(Color::White);

let width = canvas.screen_width();
canvas.draw_text(builtin::UI, 20, 20, "Chapter One", true, Style::Bold);
canvas.draw_line(20, 60, width - 20, 60, Color::Black);
let line_height = canvas.line_height(builtin::UI);
let lines = canvas.wrap_text_with_hyphenation(builtin::UI, "A long title on two lines", 300, 2, Style::Regular);
for (row, line) in lines.iter().enumerate() {
    canvas.draw_text(builtin::UI, 20, 80 + row as i32 * line_height, line, true, Style::Regular);
}
// What the frame wrote, in panel coordinates: the whole panel, after `clear_screen`.
let written = canvas.dirty().to_vec();

// A gray plane of the same page is another frame, in its own mode.
let mut plane = renderer.canvas(Orientation::Portrait).with_mode(RenderMode::GrayscaleMsb);
plane.clear_screen(Color::Black);

// A tap at panel point (700, 40) lands where the portrait frame shows it.
let tapped = renderer.view(Orientation::Portrait).from_panel(700, 40);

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

`cargo run --release -p paperust-gfx --example bench` times rectangle fills, a page of text and
short texts on the host, with the built-in fonts and with a font from the card.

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

`fuzz/` is a separate cargo-fuzz workspace with three targets that reach the parsers of the
other libraries through the renderer:

- `bmp`: a BMP from the card: `BmpReader` headers, every row in both formats, `convert_bmp` at
  two sizes, `draw_bitmap` and `draw_bitmap_streamed`.
- `epdfont`: a font file from the card, `.epdfont` version 1 or 2: `EpdFont` parsing in memory
  and in place through a glyph cache of 4 KiB, glyph lookups, kerning, measuring, and
  `draw_text` and `draw_text_spaced` in several scripts, with combining marks.
- `shape`: hostile text through the bidi and line breaking of paperust-text and the shaper of
  paperust-fonts, as the layout measures and the reader draws it: a line resolved and
  reordered, its words resolved with their context, break opportunities, and every word shaped,
  measured and drawn in both directions with the built-in reader face. The test books of
  paperust-formats seed it.

`just fuzz [SECONDS] [TARGET...]` runs every target (default) or the named ones for `SECONDS`
(default 300) in parallel, on the stable `rustc` of the dev shell through `RUSTC_BOOTSTRAP=1` and
without a sanitizer (`-s none`), with `-rss_limit_mb=256` and `-timeout=10`. The test images of
paperust-image (`testdata/images`) and the built-in fonts (`crates/paperust-builtin-fonts/assets`) seed `bmp`
and `epdfont`; new inputs go to `fuzz/corpus/<target>`, findings to `fuzz/artifacts/<target>` and logs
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
