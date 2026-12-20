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
  reader fonts, the custom sleep image, and the upload and removal of a translation file
  (`LOCALE_PATH`) and of `/firmware.bin`.
- Reader fonts go where the reader reads them, `FONTS_PATH` (`/.config/paperust/fonts`), a
  folder per family with `regular.epdfont` and an optional `bold.epdfont` (`FONT_FILES`):
  `GET /api/fonts` lists the families the reader offers, counted as it counts them (a folder
  with a name it takes and a `regular.epdfont`, by name ignoring case, the first
  `MAX_FONT_FAMILIES`), as `[{"name":"Serif","regular":123456,"bold":0}]` with 0 for no bold
  face; `POST /api/fonts?family=<name>&face=regular|bold` takes an `.epdfont` upload;
  `POST /api/font-delete?family=<name>[&face=bold]` removes the bold face or the family. Every
  listed family can take faces and be deleted. The general routes still refuse the hidden data
  folder.
- The custom sleep image goes where the reader reads it, `SLEEP_IMAGE_PATH`
  (`/.config/paperust/sleep/image`): `GET /api/sleep` answers
  `{"exists":true,"size":123456,"format":"jpeg"}` or `{"exists":false}`; `GET /api/sleep-image`
  sends the picture for the page to show; `POST /api/sleep` takes a picture of any name and
  replaces the one before; `POST /api/sleep-delete` removes it. A new picture or its removal also
  removes `SLEEP_FRAME_PATH`, the frame the reader converted from the old one, and
  `SLEEP_STAMP_PATH`, its record of what the frame was made from; the reader makes the frame
  again at a later sleep with "Sleep screen" on "Custom image" and the radio off. The BMP files
  of PapyriX's `/sleep` folder are not used.
- The page (`assets/app.html`) is gzipped into the binary at build time (`build.rs`) and served
  with an `ETag`.
- Uploads go to a temporary file in the data folder and are renamed into place when complete;
  deleted paths are reported by `Server::take_deleted`.
- The book the reader has open (`Host::open_book`, on a board that keeps a book open with the
  radio on) is neither deleted, renamed nor overwritten, nor is a folder above it: those
  requests get 409 "The book is open on the reader".
- `Server::restrict_origins` and `Server::restrict_hosts` refuse requests from pages of other
  origins and DNS rebinding. `Server::require_code` answers only requests that carry an access
  code (the `paperust_code` cookie, or the `X-Paperust-Code` header); the page itself loads
  without it and asks for the code, which it posts as the form field `code` to `/` (a code in
  the address is ignored, so a page of another origin cannot count wrong codes until the gate
  locks; the reader's QR code carries it after `#`, which the page posts by itself). The gate is the public
  module `access` (`Gate`), which the remote API of the remote image uses with a cookie of its
  own.
- `Host` is the device side: `/api/status` reports its `Status`.
- The page's Sleep tab shows the sleep image and uploads a new one. A JPEG, PNG (not
  interlaced) or BMP file of at most 512 KiB within 1056 × 1600 pixels goes as it is; any other
  picture the browser can show, every JPEG included, is drawn as the browser shows it (turned by
  its EXIF orientation, CMYK and arithmetic coding read), scaled to fit 1056 × 1600 and sent as
  a baseline JPEG, so that a phone photo (larger than the 2048 × 3072 the reader converts)
  works and the reader converts it quickly. The light or dark theme is a setting on the reader, not a file: the page has no
  Themes tab.
- Not used by the reader yet: the page's Locale tab uploads a translation to `LOCALE_PATH`; the
  reader has only its built-in English and Russian texts.

## Limits and security

- Access code: compared in constant time; after `MAX_WRONG_CODES` (10) wrong codes a server
  refuses every request until a new one starts. Requests without a code do not count.
- Every path goes through `paperust_net::names`; `Server` maps any path that is not plain names
  to one on which every `std::fs` call fails. Hidden names (`is_hidden_name`) are neither listed
  nor touched, and no upload, rename or new folder takes one: `firmware.bin` and the translation
  file are written only by their own routes.
- Uploads take only books, images, fonts and firmware images; the limits of the connection are
  those of `paperust_net::http`.
- A firmware upload is checked by the device (`Host::check_firmware`, which the firmware and
  the simulator implement with the image check of an update, signature included) once it is
  complete and before it replaces `/firmware.bin`: a refused image is deleted, an earlier
  `/firmware.bin` stays, and the browser gets the reason with status 400.
- Fonts: a new family needs a browser name (`paperust_net::names`, stored in NFC) of at most
  `MAX_FONT_NAME_BYTES` (31) bytes, without leading or trailing spaces or a trailing dot, and
  not a hidden name; it is refused when `MAX_FONT_FAMILIES` (64) families exist, and its regular
  face comes first, so that every family made here is listed. A font file has the `.epdfont` extension, starts with the magic `EPDF` and version 1 or 2, and is
  at most `MAX_FONT_BYTES` (4 MiB): the limits of the reader. The rest of the file is checked
  when the reader loads it (a broken font falls back to the built-in one). A family folder made
  for a refused upload is removed; a family folder that holds other files is not deleted.
- Sleep image: it starts as a JPEG, PNG or BMP file (the signatures by which the reader's
  converter, paperust-image, tells them; copied, so that the web crate has no decoder) and is at most `MAX_SLEEP_IMAGE_BYTES` (4 MiB); anything else is refused as
  it arrives and the picture before stays. The reader's memory does not depend on the file size:
  it converts row by row and refuses pictures over 2048 × 3072 pixels or that it cannot decode,
  showing the default sleep screen instead.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The routes are fuzzed
  (see [Fuzzing](#fuzzing)).

## Usage

```rust,ignore
use std::net::TcpListener;

use paperust_net::http::server::Link;
use paperust_web::{Host, Server, Status, thread_options};

struct Device;

impl Host for Device {
    fn status(&self) -> Status {
        Status { version: "0.1.0".into(), ip: "192.168.1.20".into(), ..Status::default() }
    }

    // Called once a firmware upload is complete: refuse what the device would not install.
    fn check_firmware(&self, path: &std::path::Path) -> Result<(), String> {
        my_device::verify_image_file(path).map_err(|error| error.to_string())
    }
}

// The server answers on a thread of its own (16 KiB of stack, `SERVER_STACK`), one client at a
// time within 30 s plus a second per 4 KiB moved; the main loop takes the paths it deleted.
let server = Server::new("/sdcard", Device);
let mut link = Link::start(TcpListener::bind("0.0.0.0:8080")?, server, thread_options())?;
loop {
    while let Some(deleted) = link.poll() {
        println!("deleted {deleted}");
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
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
card, keeps the cases of the C++ `UploadStateTest.cpp` that need no failing card, and serves
every kind of route through the server's thread with its stack of `SERVER_STACK`. The tests
read none of the test-data directories.

## Fuzzing

`fuzz/` is a separate Cargo workspace for `cargo fuzz`, with one target:

- `http`: arbitrary bytes as a request to `paperust_net::http::serve` (over an
  `http_core::Conn`) with a `Server` over a scratch card in the temporary folder.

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
