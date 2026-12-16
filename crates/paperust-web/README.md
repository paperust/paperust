# paperust-web

The web file manager of the Paperust reader: the routes of its web server and the page a browser
shows.

A product crate of [Paperust](https://github.com/paperust/paperust). It runs on the HTTP core,
the name checks and the card helpers of
[paperust-net](https://github.com/paperust/paperust-net) and holds the reader's policy: which
files are listed, uploaded, hidden or protected, and where uploads go. The firmware
(`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`) serve it when
[paperust-app](../paperust-app) starts file transfer.

## Features

- `Server`, an `http::Handler` over the card mounted at a directory: the page itself,
  `/api/status`, `/api/files`, `/download`, `/upload`, `/mkdir`, `/delete`, `/rename`, the
  reader fonts, and the upload and removal of a translation file (`LOCALE_PATH`) and of
  `/firmware.bin`.
- Reader fonts go where the reader reads them, `FONTS_PATH` (`/.config/paperust/fonts`), a
  folder per family with `regular.epdfont` and an optional `bold.epdfont` (`FONT_FILES`):
  `GET /api/fonts` lists the families the reader offers, counted as it counts them (a folder
  with a name it takes and a `regular.epdfont`, by name ignoring case, the first
  `MAX_FONT_FAMILIES`), as `[{"name":"Serif","regular":123456,"bold":0}]` with 0 for no bold
  face; `POST /api/fonts?family=<name>&face=regular|bold` takes an `.epdfont` upload;
  `POST /api/font-delete?family=<name>[&face=bold]` removes the bold face or the family. Every
  listed family can take faces and be deleted. The general routes still refuse the hidden data
  folder.
- The page (`assets/app.html`) is gzipped into the binary at build time (`build.rs`) and served
  with an `ETag`.
- Uploads go to a temporary file in the data folder and are renamed into place when complete;
  deleted paths are reported by `Server::take_deleted`.
- `Server::restrict_origins` and `Server::restrict_hosts` refuse requests from pages of other
  origins and DNS rebinding. `Server::require_code` answers only requests that carry an access
  code (the `paperust_code` cookie the page sets after `/?code=`, or the `X-Paperust-Code`
  header); the page itself loads without it and asks for the code.
- `Host` is the device side: `/api/status` reports its `Status`.
- Not used by the reader yet: the page's Themes tab uploads `.theme` files to `/config/themes`
  and its Locale tab a translation to `LOCALE_PATH`; the reader has no themes to choose and
  only its built-in English and Russian texts.

## Limits and security

- Access code: compared in constant time; after `MAX_WRONG_CODES` (10) wrong codes a server
  refuses every request until a new one starts. Requests without a code do not count.
- Every path goes through `paperust_net::names`; `Server` maps any path that is not plain names
  to one on which every `std::fs` call fails. Hidden names (`is_hidden_name`) are neither listed
  nor touched, and no upload, rename or new folder takes one: `firmware.bin` and the translation
  file are written only by their own routes.
- Uploads take only books, images, fonts, firmware images and themes; the limits of the
  connection are those of `paperust_net::http`.
- Fonts: a new family needs a browser name (`paperust_net::names`, stored in NFC) of at most
  `MAX_FONT_NAME_BYTES` (31) bytes, without leading or trailing spaces or a trailing dot, and
  not a hidden name; it is refused when `MAX_FONT_FAMILIES` (64) families exist, and its regular
  face comes first, so that every family made here is listed. A font file has the `.epdfont` extension, starts with the magic `EPDF` and version 1, and is
  at most `MAX_FONT_BYTES` (4 MiB): the limits of the reader. The rest of the file is checked
  when the reader loads it (a broken font falls back to the built-in one). A family folder made
  for a refused upload is removed; a family folder that holds other files is not deleted.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The routes are fuzzed
  (see [Fuzzing](#fuzzing)).

## Usage

```rust,ignore
use std::net::TcpListener;

use paperust_net::http::serve;
use paperust_web::{Host, Server, Status};

struct Device;

impl Host for Device {
    fn status(&self) -> Status {
        Status { version: "0.1.0".into(), ip: "192.168.1.20".into(), ..Status::default() }
    }
}

let mut server = Server::new("/sdcard", Device);
let listener = TcpListener::bind("0.0.0.0:8080")?;
for stream in listener.incoming() {
    serve(&mut stream?, &mut server);
}
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check        # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-web       # this crate only
nix develop -c just fuzz 60 http # the fuzz target of this crate for 60 s
```

`tests/server.rs` drives the routes and limits over scripted connections, tries to leave the
card, and keeps the cases of the C++ `UploadStateTest.cpp` that need no failing card. The tests
read none of the test-data directories.

## Fuzzing

`fuzz/` is a separate Cargo workspace for `cargo fuzz`, with one target:

- `http`: arbitrary bytes as a request to `paperust_net::http::serve` with a `Server` over a
  scratch card in the temporary folder.

`just fuzz` at the repository root runs it with the renderer targets of
[paperust-gfx](../paperust-gfx).

## Paperust dependencies

Libraries of their own repositories:
[paperust-net](https://github.com/paperust/paperust-net) (the HTTP core, names and the card),
[paperust-formats](https://github.com/paperust/paperust-formats) (which files count as books).

Used by the firmware (`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Wi-Fi and file transfer](https://paperust-site.paperust.workers.dev/guides/wifi-file-transfer/)
- [Verification: fuzzing](https://paperust-site.paperust.workers.dev/developers/verification/#fuzzing)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE).
