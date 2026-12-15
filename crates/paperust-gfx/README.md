# paperust-gfx

The renderer of the [Paperust] e-reader: orientation, primitives, text and bitmaps on a one-bit
framebuffer, with grayscale planes for text smoothing. Its output matches the C++ `GfxRenderer` of
the [PapyriX] firmware pixel for pixel.

## Features

- Four orientations, lines, rectangles, inverted and clipped drawing, gray LSB/MSB passes.
- Text with the built-in and card fonts, Arabic and Thai shaping, wrapping for the UI elements.
- Bitmaps from paperust-image, also streamed row by row.
- `just fuzz` drives the renderer with BMPs (`bmp`) and font files (`epdfont`) from the card
  (targets in `fuzz/`).

The crate builds on `std` and has no `unsafe` code (`unsafe_code = "forbid"`).

## Dependencies

Other Paperust repositories, as git dependencies (a tag or rev is pinned when they are published):
[paperust-text](https://github.com/paperust/paperust-text),
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-platform](https://github.com/paperust/paperust-platform).

## Checked against PapyriX code

| Golden | Produced by | Compared in |
|---|---|---|
| `testdata/golden/gfx/*` | the text scenarios on the C++ `GfxRenderer` (`tools/oracle/gfx`) | `tests/text.rs` |
| `testdata/golden/images/*.pbm` of paperust-image | the C++ renderer drawing the converted bitmaps (made in paperust-image) | `tests/images.rs`, through `PAPERUST_IMAGE_DIR` |

Goldens are generated, never edited by hand: `just oracle` builds the program in `tools/oracle`
against the C++ sources of [papyrix-reader][PapyriX] (next to this repository, or `PAPYRIX_CPP`) in
a Linux container (`docker/oracle.Dockerfile`) and rewrites them.

## Development

To build against local checkouts, place the Paperust repositories side by side and put the shared
Cargo configuration in their parent directory. Cargo loads every patch, so every library repository
must be checked out:

```text
<root>/.cargo/config.toml   [patch."https://github.com/paperust/<repo>"] -> <root>/<repo>, [env] test-data dirs
<root>/paperust-gfx/        this repository
<root>/paperust-*/          the other library repositories
<root>/papyrix-reader/      the C++ sources, for the oracle
```

The firmware repository ([paperust](https://github.com/paperust/paperust)) keeps that file in
`tools/siblings/config.toml` and installs it with `just siblings`; CI copies it from a checkout of
that repository. Until the repositories are published, `Cargo.lock` must hold the patched packages;
without it Cargo first tries to fetch the GitHub URLs.

```sh
nix develop -c just check    # fmt, clippy -D warnings, tests
nix develop -c just fuzz 60  # fuzz the bmp and epdfont targets for 60 s each
just oracle                  # regenerate testdata/golden/gfx (Docker)
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option. It contains code derived from the PapyriX firmware (MIT, Copyright (c) 2026 Pavel
Liashkov); see [NOTICE](NOTICE).

[PapyriX]: https://github.com/bigbag/papyrix-reader
[Paperust]: https://github.com/paperust/paperust
