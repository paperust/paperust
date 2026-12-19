# paperust-builtin-fonts

The fonts built into the Paperust firmware, with the identifiers that page caches, settings and
themes use.

A product crate of [Paperust](https://github.com/paperust/paperust): the faces the firmware
ships in flash, parsed with the `.epdfont` reader of
[paperust-fonts](https://github.com/paperust/paperust-fonts). The application, the UI, the
firmware and the simulator draw with them; the renderer's tests measure with them.

## Features

- The 15 faces in `assets/`, embedded with `include_bytes!` and parsed once into six families by
  `families()`, each with its identifier, a `FontId` of paperust-gfx: `READER_XSMALL`,
  `READER_SMALL`, `READER_MEDIUM`, `READER_LARGE`, `UI`, `SMALL`. The numbers are those of the
  C++ firmware, which page caches keep (`FontId::get`).
- Reader text is Roboto with 2 bits per pixel in four sizes (25, 29, 33 and 38 px), each with
  bold and italic (bold stands in for bold-italic); UI text is Ubuntu regular and bold with 1 bit
  per pixel; small UI text is Noto Sans.
- The faces are `.epdfont` version 2, read in place from flash: no copy in RAM. The reader faces
  carry, besides the whole-pixel advances of the files they were converted from, advances in
  sixteenths of a pixel and the kerning classes of Roboto 3.016 (81 to 91 left and 101 to 105
  right classes, from its GPOS `kern` feature), which the reader uses when its typesetting asks
  for them; the UI faces have whole advances and no kerning.

## Limits and security

- The faces are part of the binary and are parsed by the same validating reader as fonts from the
  card; the only `expect` is on these faces, which the tests parse.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`).

## Usage

```rust,ignore
use paperust_builtin_fonts as builtin;
use paperust_fonts::Style;

let (_, family) = builtin::families().iter().find(|(id, _)| *id == builtin::READER_MEDIUM).unwrap();
let width = family.font(Style::Bold).render_width(b"Lorem ipsum");
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check              # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-builtin-fonts   # this crate only
```

The tests parse every face, check that each style has Latin and Cyrillic glyphs, that only the
reader fonts have 2 bits per pixel, that every face is version 2 and that the reader faces kern
`AV`.

## Test data

The faces in `assets/*.epdfont` were exported once from the built-in fonts of
[PapyriX](https://github.com/bigbag/papyrix-reader) (the export program is in the history of
[paperust-fonts](https://github.com/paperust/paperust-fonts)) and are now the project's own
files (architecture review, D2). In December 2026 they were converted to version 2 by the
converter of paperust-fonts (`tools/epdfont`), with the same bitmaps and whole advances: the
reader faces with the outlines of Roboto 3.016 (`--outline Roboto-Regular.ttf`, `Roboto-Bold.ttf`,
`Roboto-Italic.ttf`, the size found by the converter), the UI faces without outlines. They are
data, not goldens: replacing a face changes the layout of every book and the snapshots of the
renderer and the UI.

## Paperust dependencies

In this repository: [paperust-gfx](../paperust-gfx), for `FontId`. Libraries of their own
repositories: [paperust-fonts](https://github.com/paperust/paperust-fonts).

Used by [paperust-app](../paperust-app), [paperust-ui](../paperust-ui), the tests of
[paperust-gfx](../paperust-gfx) and [paperust-runtime](../paperust-runtime), the firmware (`firmware/paperust-fw`) and the simulator
(`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Settings: books and fonts](https://paperust-site.paperust.workers.dev/guides/settings/#books-and-fonts)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE). The font data in `assets/` is converted from Roboto, Ubuntu and Noto
Sans, which keep their own licenses.
