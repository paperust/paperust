# paperust-app

The application logic of the [Paperust] e-reader, shared by the simulator and the firmware: the
shell and its screens, the library, the reader, settings, strings, mini-applications, the network
screens and the migration of the data of the C++ [PapyriX] firmware.

## Features

- The shell state machine, the library and recent books, the reader with bookmarks, Go to, reading
  settings and statistics, fonts from the card.
- Home and sleep screens, the file transfer screen (web server, Calibre, LocalSend, IPP printing,
  NTP), Wi-Fi networks, firmware updates.
- `migrate`: moves recent books, statistics, saves, settings and the last book of the C++ firmware's
  `/.papyrix` folder to Paperust (used by `paperust-migrate` and at start).

The crate builds on `std` and has no `unsafe` code (`unsafe_code = "forbid"`).

## Dependencies

Other Paperust repositories, as git dependencies (a tag or rev is pinned when they are published):
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-formats](https://github.com/paperust/paperust-formats),
[paperust-gfx](https://github.com/paperust/paperust-gfx),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-layout](https://github.com/paperust/paperust-layout),
[paperust-platform](https://github.com/paperust/paperust-platform),
[paperust-ui](https://github.com/paperust/paperust-ui).

The tests open the reference books of paperust-formats (`PAPERUST_FORMATS_DIR`), load the built-in
fonts of paperust-fonts as card fonts (`PAPERUST_FONTS_DIR`) and show the test images of
paperust-image (`PAPERUST_IMAGE_DIR`); the shared Cargo configuration sets the three to the sibling
checkouts.

## Checked against PapyriX code

| Golden | Produced by | Compared in |
|---|---|---|
| `testdata/golden/migrate/` | the `/.papyrix` files the C++ firmware's own serializers write (`tools/oracle/migrate`) | the tests of `src/migrate.rs` |

Goldens are generated, never edited by hand: `just oracle` builds the program in `tools/oracle`
against the C++ sources of [papyrix-reader][PapyriX] (next to this repository, or `PAPYRIX_CPP`) in
a Linux container (`docker/oracle.Dockerfile`) and rewrites them.

## Development

To build against local checkouts, place the Paperust repositories side by side and put the shared
Cargo configuration in their parent directory. Cargo loads every patch, so every library repository
must be checked out:

```text
<root>/.cargo/config.toml   [patch."https://github.com/paperust/<repo>"] -> <root>/<repo>, [env] test-data dirs
<root>/paperust-app/        this repository
<root>/paperust-*/          the other library repositories
<root>/papyrix-reader/      the C++ sources, for the oracle
```

The firmware repository ([paperust](https://github.com/paperust/paperust)) keeps that file in
`tools/siblings/config.toml` and installs it with `just siblings`; CI copies it from a checkout of
that repository. Until the repositories are published, `Cargo.lock` must hold the patched packages;
without it Cargo first tries to fetch the GitHub URLs.

```sh
nix develop -c just check   # fmt, clippy -D warnings, tests
just oracle                 # regenerate testdata/golden/migrate (Docker)
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option. It contains code derived from the PapyriX firmware (MIT, Copyright (c) 2026 Pavel
Liashkov); see [NOTICE](NOTICE).

[PapyriX]: https://github.com/bigbag/papyrix-reader
[Paperust]: https://github.com/paperust/paperust
