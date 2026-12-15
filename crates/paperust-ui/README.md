# paperust-ui

The UI elements and themes of the [Paperust] e-reader: titles, lists, buttons, dialogs, the button
bar, popup menus, wrapped text, the on-screen keyboard, the home screen, clock faces, 2048 and QR
codes. Every scene matches the C++ elements of the [PapyriX] firmware pixel for pixel.

## Features

- The elements of `src/ui/Elements.cpp` of the C++ firmware on paperust-gfx.
- Home and sleep screens with the cover of the last book, the keyboard and its text entry view, the
  clock faces, the 2048 board, QR codes (`qrcodegen`).

The crate builds on `std` and has no `unsafe` code (`unsafe_code = "forbid"`).

## Dependencies

Other Paperust repositories, as git dependencies (a tag or rev is pinned when they are published):
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-gfx](https://github.com/paperust/paperust-gfx),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-platform](https://github.com/paperust/paperust-platform).

## Checked against PapyriX code

| Golden | Produced by | Compared in |
|---|---|---|
| `testdata/golden/ui/*.pbm` | the C++ UI elements on the C++ renderer (`tools/oracle/ui`) | `tests/elements.rs`, `tests/keyboard.rs` |

Goldens are generated, never edited by hand: `just oracle` builds the program in `tools/oracle`
against the C++ sources of [papyrix-reader][PapyriX] (next to this repository, or `PAPYRIX_CPP`) in
a Linux container (`docker/oracle.Dockerfile`) and rewrites them.

The UI oracle is separate from the text oracle of paperust-gfx (both build the C++ renderer), so
each repository regenerates its own goldens.

## Development

To build against local checkouts, place the Paperust repositories side by side and put the shared
Cargo configuration in their parent directory. Cargo loads every patch, so every library repository
must be checked out:

```text
<root>/.cargo/config.toml   [patch."https://github.com/paperust/<repo>"] -> <root>/<repo>, [env] test-data dirs
<root>/paperust-ui/         this repository
<root>/paperust-*/          the other library repositories
<root>/papyrix-reader/      the C++ sources, for the oracle
```

The firmware repository ([paperust](https://github.com/paperust/paperust)) keeps that file in
`tools/siblings/config.toml` and installs it with `just siblings`; CI copies it from a checkout of
that repository. Until the repositories are published, `Cargo.lock` must hold the patched packages;
without it Cargo first tries to fetch the GitHub URLs.

```sh
nix develop -c just check   # fmt, clippy -D warnings, tests
just oracle                 # regenerate testdata/golden/ui (Docker)
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option. It contains code derived from the PapyriX firmware (MIT, Copyright (c) 2026 Pavel
Liashkov); see [NOTICE](NOTICE).

[PapyriX]: https://github.com/bigbag/papyrix-reader
[Paperust]: https://github.com/paperust/paperust
