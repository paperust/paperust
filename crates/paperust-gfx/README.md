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
- Text with the font families of paperust-fonts, registered by id (`insert_font`,
  `remove_font`): `draw_text`, `draw_centered_text`, `text_width`, `line_height`, `ascender`,
  `space_width`; black or white ink, combining marks, Thai clusters and shaped Arabic through
  paperust-text. Text is bytes, as in PapyriX: invalid UTF-8 is decoded leniently and a NUL byte
  ends it.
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
use paperust_fonts::{Style, builtin};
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

All tools come from the Nix dev shell (`flake.nix`); the C++ oracle runs in Docker.

```sh
nix develop -c just check     # cargo fmt --check, clippy -D warnings, tests
nix develop -c just test      # tests only
nix develop -c just fuzz 60   # fuzz the bmp and epdfont targets for 60 s each, in parallel
just oracle                   # regenerate testdata/golden/gfx from the C++ renderer (Docker)
```

The other Paperust libraries are git dependencies on `github.com/paperust/*`. To build this
crate, check out every library repository next to this one (Cargo loads every patch, so all of
them must be present) and run `nix develop -c just siblings` once in the
[paperust](https://github.com/paperust/paperust) checkout. It installs the shared Cargo
configuration as `.cargo/config.toml` in the parent directory, which patches the git
dependencies to the sibling checkouts and sets the test-data directories that tests read from
other repositories. See [Development setup](https://github.com/paperust/paperust#development-setup)
and [Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories).

`tests/images.rs` reads the test images and the C++ frames of paperust-image through
`PAPERUST_IMAGE_DIR`, at compile time, so the tests do not build without the shared
configuration. The built-in fonts come compiled into paperust-fonts.

CI (`.github/workflows/check.yaml`) checks out every library repository and the `tools/siblings`
directory of paperust next to this one with `SIBLINGS_TOKEN`, installs `tools/siblings/config.toml`
as `.cargo/config.toml` above them, and runs `nix develop -c just check`.

## Test data and oracles

| Golden | Produced by | Test |
|---|---|---|
| `testdata/golden/gfx/*.pbm`: `portrait`, `landscape_ccw`, `landscape_cw`, `portrait_inverted`, `portrait_clipped`, `portrait_white_on_black`, `portrait_gray_lsb`, `portrait_gray_msb` | the text scenarios on the C++ `GfxRenderer` with the built-in fonts (`tools/oracle/gfx`) | `tests/text.rs`: whole frames, byte by byte |
| `testdata/golden/gfx/metrics.txt` | the same program: line height, ascender, space and text widths of six fonts in four styles | `tests/text.rs` |
| `testdata/golden/images/images_*.pbm` of paperust-image | `tools/oracle/image` of paperust-image: `drawBitmap`, `drawBitmapOnWhite` and `drawBitmapStreamed` on its test images and their C++ conversions | `tests/images.rs`, through `PAPERUST_IMAGE_DIR` |

`tests/bitmaps.rs` builds small BMPs in memory and checks row order, scaling, clipping, palettes
of 1-bit images and white ground.

The goldens are generated, never edited by hand. `just oracle` (command `gfx`) builds
`tools/oracle/gfx` against a `papyrix-reader` checkout next to this repository (or under
`PAPERUST_SIBLINGS`), or the one in `PAPYRIX_CPP`, in a Linux container
(`docker/oracle.Dockerfile`), and rewrites `testdata/golden/gfx`. The image frames are
regenerated in paperust-image with its own `just oracle`.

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
paperust-image (`testdata/images`) and the built-in fonts of paperust-fonts (`assets`) seed every
target; new inputs go to `fuzz/corpus/<target>`, findings to `fuzz/artifacts/<target>` and logs
to `fuzz/logs`.

## Paperust dependencies

Git dependencies:
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-platform](https://github.com/paperust/paperust-platform),
[paperust-text](https://github.com/paperust/paperust-text). The fuzz workspace also uses
paperust-fonts, paperust-image and paperust-platform directly.

Used by [paperust-ui](https://github.com/paperust/paperust-ui),
[paperust-app](https://github.com/paperust/paperust-app), and in
[paperust](https://github.com/paperust/paperust) by the firmware (`firmware/paperust-fw`) and the
simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the reading pipeline](https://paperust-site.paperust.workers.dev/developers/architecture/#the-reading-pipeline)
- [Verification: oracles](https://paperust-site.paperust.workers.dev/developers/verification/#oracles)
- [Verification: fuzzing](https://paperust-site.paperust.workers.dev/developers/verification/#fuzzing)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](NOTICE).
