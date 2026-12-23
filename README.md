# Paperust

The product: the application, runtime loop, UI, renderer, hardware traits, platform, built-in font, web file manager and remote crates, the ESP-IDF firmware, the PC simulator, the heap, OTA boot-slot, firmware signing, web server and remote API tools, and the design notes.

Paperust is an independent, open-source e-reader firmware in Rust for [Xteink](https://www.xteink.com)
e-paper readers: the X4 Pro (ESP32-S3) and the X3 / X4 (ESP32-C3). It was written with an eye on
the existing firmwares for these devices,
[CrossPoint](https://github.com/crosspoint-reader/crosspoint-reader),
[CrossInk](https://github.com/uxjulia/CrossInk) and
[PapyriX](https://github.com/bigbag/papyrix-reader). The same application code runs on the device
and in a PC simulator. This repository holds the firmware binary and the host tools; the
application and its libraries live in sibling repositories (see [Repositories](#repositories)).

Documentation, guides and the roadmap: https://paperust-site.paperust.workers.dev (source in
[paperust-site](https://github.com/paperust/paperust-site)).

Goals:

- **Memory-safe.** No `unsafe` in the library crates (`unsafe_code = "forbid"`); in the firmware
  only in one module, `esp_sys_ext`, behind safe functions, each with its invariant (the crate
  roots deny `unsafe_code` everywhere else).
- **Safe on hostile input.** Books, images, fonts and network peers are treated as hostile. Every
  buffer that depends on input has a fixed limit; parsers are fuzzed and run against a corpus of
  broken books.
- **Checked against snapshots.** Layout, panel drivers, images and UI scenes are compared with
  committed snapshots: page breaks line by line, panel bus traffic byte by byte, images and UI
  scenes pixel by pixel. The first snapshots were made from the PapyriX sources; they are the
  project's own now.

This project is not affiliated with Xteink or with the authors of PapyriX, CrossPoint or
CrossInk.

## Status

Early development. Most features are written and tested on a PC; only some are verified on a
device, and only on one X4 Pro with a UC8279 panel. Nothing has run on an X3 or an X4 yet. Do not
use Paperust as your only firmware: install it in the spare slot (see
[Installing and flashing](#installing-and-flashing)) and keep your current firmware next to it.

What is done, what is verified on a device and what is planned: the
[Roadmap](https://paperust-site.paperust.workers.dev/roadmap/), built from
[docs/PLAN.md](docs/PLAN.md) (section 8) and [docs/TASKS.md](docs/TASKS.md).

## Supported devices

| Device | Chip | Panel | Firmware image |
| --- | --- | --- | --- |
| Xteink X4 Pro | ESP32-S3, 16 MB flash, 8 MB PSRAM | 800×480, UC8279 or UC8179 | `paperust-x4pro.bin` |
| Xteink X3 | ESP32-C3, no PSRAM | 792×528, UC8253 or UC8279 | `paperust-xteink-c3.bin` |
| Xteink X4 | ESP32-C3, no PSRAM | 800×480, SSD1677 | `paperust-xteink-c3.bin` |

The X3 and the X4 share one image, which picks the board at startup. The touch screen and the
front light are on the X4 Pro only. Other boards (X4 v2 Classic, Seeed reTerminal Sticky,
Murphy M4) are not supported. See
[Supported devices](https://paperust-site.paperust.workers.dev/#supported-devices).

## Features

A summary; the full list is on the [Features](https://paperust-site.paperust.workers.dev/features/)
page.

- **Books:** EPUB 2/3 with CSS, FB2 (also `.fb2.zip` and `.fbz`), HTML, Markdown and plain text in
  UTF-8, Windows-1251, KOI8-R or Windows-1252; a zip with exactly one book inside opens as the
  book. An archive (an EPUB too) opens with up to 4096 files on the X3 and X4 and up to 10,000
  on the X4 Pro. Images in EPUB and FB2 (BMP, baseline and progressive JPEG, PNG), dithered to the panel,
  up to 2048 x 3072 pixels on the X3 and X4 and up to 8192 x 8192 on the X4 Pro, each within the
  board's memory budget for pictures; a larger one shows the placeholder.
  The book's CSS gives alignment, bold and italic, margins, first-line indents, page breaks,
  kept spaces and line breaks, what is shown as a block, inline or not at all, font sizes, line
  heights and small capitals.
- **Layout and text:** justified or left-aligned text, line spacing, first-line indent, page
  margins, four font sizes, four orientations, a light or dark theme; justified lines end
  exactly at the margin; page breaks avoid widows and orphans and keep a heading with the text
  after it; headings of the first two levels (and FB2 titles and Markdown headers) are set up
  to two sizes up, limited by the largest face, and the font sizes of CSS at the nearest size of
  the built-in reader face (a family from the card has one size), with superscripts raised and
  subscripts lowered; a word cut by markup (`note<sup>12</sup>`, bold inside a word) stays one
  word; hyphenation for en, fr, de, ru, es, it and uk, and for other languages (pl, nl, pt…)
  from pattern files on the card (`/.config/paperust/hyphen/<language>.hyph`); 15 built-in faces and `.epdfont`
  families from the card, version 1 or 2 (`/.config/paperust/fonts/<family>/`, uploaded from
  the web file manager's Fonts tab), read in place through a glyph cache of 16 KiB (32 KiB on
  the X4 Pro); fractional advances and kerning of the built-in reader faces; Thai clusters,
  Arabic shaping, and right-to-left and mixed text by bidi; CJK text broken by kinsoku;
  optional grayscale text smoothing. Pages are cached on the card and laid out in the background;
  the cache commits each chapter of an EPUB book, so after a restart the layout goes on in the
  chapter it stopped in.
- **Reading:** table of contents, chapter jumps, bookmarks, "Go to" by percent, reading
  statistics. Notes (EPUB `noteref` links and raised note numbers, FB2 `type="note"` links,
  Markdown `[^1]`) open in a sheet over the page: a tap on the reference on the X4 Pro, "Notes
  on this page" in the book menu on every board; footnote bodies are left out of the reading
  flow (not placed at the bottom of the page), end notes stay in it. Links in the book (EPUB,
  HTML, FB2, Markdown) are underlined and followed: a tap on the X4 Pro, "Links on this page" in
  the book menu on every board, with Back or "Return" to the page of the link; a link out of
  the book shows its address. Search in the book ("Search in the book" in the book menu, the
  query typed on a keyboard of Latin and Cyrillic letters or one of the last five): the whole
  text in reading order without regard to case or diacritics (`ёлка` finds `Ёлка`, `cafe`
  `CAFÉ`), across lines, pages and hyphenation, not in note bodies; the matches listed with
  their text and page as the search goes, which a key stops; a match shown on its page with its
  words underlined, "Next match", "Previous match" and "Return". Tables (EPUB, HTML, FB2) are
  laid out as rows of framed cells, with column widths from their content, spans, the header row
  again on every page, and a list of "header: value" lines when the columns do not fit the
  page. The place and the bookmarks are positions in the book's text, so they stay on the
  same words when the font, the margins or the orientation change.
- **Library:** home screen with the current book and its cover, a library rooted at a books
  folder, recent books, the 2048 game, English and Russian interface, on-screen keyboard.
- **Network:** Wi-Fi (saved networks, scan, WPA2 hotspot `Paperust` with a random password), a
  web server for file transfer with a QR code and an access code on the screen, also reachable as
  `http://paperust.local`, Calibre wireless device, LocalSend receiver, a driverless
  IPP printer, book catalogs (OPDS, over HTTPS on the X4 Pro only) with search and download to the
  books folder, time sync over NTP; while the web server or the printer runs, one mDNS responder
  announces the reader's name and them; one network service at a time. On the X3 and X4 the open book
  is closed while Wi-Fi is on (time sync from its settings) and reopens at the same place
  after it, so that the book and the radio never share the memory.
- **Power and clock:** sleep screen with the cover, text or your own picture (uploaded from the
  web file manager's Sleep tab), a clock while on external power, an optional deep-sleep clock
  on battery, auto-sleep, front light on the X4 Pro.
- **System:** firmware update from `/firmware.bin` or `/force_update.bin` with image checks, an
  Ed25519 signature check and rollback, a one-time import of the PapyriX settings and Wi-Fi networks on the first start, the PC
  simulator.
- **Remote image:** a separate image (`paperust-<board>-remote.bin`, version `+remote`) that
  serves an API and a page on port 8080: in remote mode the reader runs, mirrored to a browser and
  driven by its buttons or a test script; in display mode the device shows pictures a browser or
  a script sends. The X3 and X4 image has display mode only. The normal images hold none of it.
  See [Remote image](https://paperust-site.paperust.workers.dev/guides/remote/).

Paperust keeps its data in `/.config/paperust/`, so it can share an SD card with PapyriX. It keeps
no compatibility with PapyriX data: on the first start it imports the PapyriX settings and saved
Wi-Fi networks once, and nothing else, then asks once whether to erase the PapyriX files it read;
that erase, if you agree, is the only write it ever makes to `/.papyrix/`. Where it behaves differently from the other firmwares on purpose is
listed in [Compared with other firmwares](https://paperust-site.paperust.workers.dev/differences/)
and recorded in [docs/PLAN.md](docs/PLAN.md).

## Installing and flashing

The images of the [releases](https://github.com/paperust/paperust/releases) go to `out/fw/`
in place of a build of your own; the image for the X3 and X4 has never run on one.

Paperust keeps the PapyriX partition table, and its images carry the PapyriX board tag
`PAPYRIX-BOARD-V1:<board>;` only so that the PapyriX updater installs them. During development it goes into the
spare slot `app1` (`0x650000`) and the firmware in `app0` stays intact. Use a USB cable with data
and a device whose USB flashing is not locked.

```sh
nix develop -c just fw x4pro           # build the image, see Building the firmware
nix develop -c just flash-app1 x4pro   # write app1 and select it (ESP32-S3)
nix develop -c just monitor            # USB log
nix develop -c just slot               # which slot boots next
nix develop -c just boot-app0          # boot the firmware in app0 again
```

Set `PAPERUST_PORT=/dev/cu.usbmodem101` if the port is not detected. `flash-app1` is written for
the ESP32-S3; the X3 / X4 steps are in the guide.

Before you flash, read [Installing](https://paperust-site.paperust.workers.dev/guides/installing/):
a firmware update always writes the other slot, so an update started from Paperust in `app1`
overwrites `app0`; a new image boots as pending and confirms itself 30 seconds after its first
screen (or before an earlier sleep or update, once that screen is shown), and if it crashes or
restarts before that, the next boot returns to the previous slot; images are checked (size, magic, chip ID,
segments, checksum, SHA-256, board) before anything is written. The updater accepts a Paperust
image whose descriptor (`project_name` `paperust-x4pro` or `paperust-xteink_c3` in the standard
`esp_app_desc_t`) names this board, and checks any other image as PapyriX does (the board tag, if
present, must name this board), so going back to PapyriX from the card stays possible; a Paperust
image for another board is refused. Every Paperust image must carry an Ed25519 signature by a
key the running firmware trusts (in the reserved words of its descriptor, so that the PapyriX
updater still installs it); an unsigned or badly signed image is refused with a message on the
screen, on every path: the card's `/firmware.bin` and `/force_update.bin`, an upload from the web
file manager, the remote image. Only the update from the settings screen, which you confirm on the
device, takes an unsigned PapyriX image, so going back to PapyriX from the card stays possible; a
web upload must be signed. Signing keys and releases:
[docs/FIRMWARE_UPDATE.md](docs/RELEASE.md). What is taken over from PapyriX:
[Switching from PapyriX](https://paperust-site.paperust.workers.dev/guides/migrating/). The update
procedure of PapyriX itself: [docs/FIRMWARE_UPDATE.md](docs/FIRMWARE_UPDATE.md).

## Repositories

Paperust lives under [github.com/paperust](https://github.com/paperust). The crates that are of use
only inside Paperust are in this repository (`crates/`); the general-purpose libraries that any
Rust program could use have repositories of their own:

| Repository | Contents |
| --- | --- |
| [paperust](https://github.com/paperust/paperust) | The product: the application, runtime loop, UI, renderer, hardware traits, platform, built-in font, web file manager and remote crates, the ESP-IDF firmware, the PC simulator, the heap, OTA boot-slot, firmware signing, web server and remote API tools, and the design notes |
| [paperust-formats](https://github.com/paperust/paperust-formats) | Book formats: EPUB 2/3 with CSS, FB2, HTML, Markdown, plain text with its encodings, ZIP, pictures, covers and metadata |
| [paperust-doc](https://github.com/paperust/paperust-doc) | A resumable stream of document events between book parsers and page layout |
| [paperust-layout](https://github.com/paperust/paperust-layout) | Line breaking, justification, pagination of document events, and the `ContentParser` trait |
| [paperust-hyphen](https://github.com/paperust/paperust-hyphen) | Hyphenation at explicit hyphens and by Liang patterns, built in for seven languages and from pattern files for others |
| [paperust-fonts](https://github.com/paperust/paperust-fonts) | The `.epdfont` font format, font families and a shaper |
| [paperust-text](https://github.com/paperust/paperust-text) | UTF-8 decoding of untrusted text, NFC composition, Thai and Arabic shaping, bidi and line breaking, search without case or diacritics, and language detection for hyphenation |
| [paperust-epd](https://github.com/paperust/paperust-epd) | E-paper panel bus, panel probe and drivers: UC8279 and UC8179 (X4 Pro), UC8279 and UC8253 (X3), SSD1677 (X4) |
| [paperust-drivers](https://github.com/paperust/paperust-drivers) | Drivers for the I2C chips of Xteink readers: GT911 touch, BQ27220 and CW2017 fuel gauges, BM8563 and DS3231 real-time clocks |
| [paperust-image](https://github.com/paperust/paperust-image) | BMP, baseline and progressive JPEG and PNG decoding, with dithering and scaling row by row |
| [paperust-net](https://github.com/paperust/paperust-net) | Network services: HTTP server core, Calibre wireless device, LocalSend receiver, IPP printer, OPDS catalogs, mDNS and SNTP |
| [paperust-site](https://github.com/paperust/paperust-site) | The documentation site, built with Astro and Starlight |

The same descriptions open each repository's README and the
[Architecture](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
page; `just check-sync` in paperust-site checks that they agree.

In this repository:

```text
crates/paperust-app            the application: screens, reader, library, settings, apps, network screens (fuzz/: fuzz targets)
crates/paperust-runtime        the loop of the reader over the Host trait, for both chips and the simulator
crates/paperust-ui             UI elements and widgets (the list, the dialog, the status line), the theme, the keyboard, the home and clock views, QR codes
crates/paperust-gfx            the renderer on the 1-bit frame buffer, in four orientations (fuzz/: fuzz targets)
crates/paperust-hal            hardware traits: Clock, Storage (the card), and RefreshMode of paperust-epd
crates/paperust-identity       the certificate a device shows to LocalSend senders
crates/paperust-platform       boards as data (pins, panel, power policy, memory profile), input, touch, battery, clock time, front light, firmware image check (fuzz/: fuzz target)
crates/paperust-builtin-fonts  the fonts built into the firmware
crates/paperust-update         the firmware update over Wi-Fi: the signed manifest and the download
crates/paperust-web            the web file manager: the routes of the web server and its page (fuzz/: fuzz target)
crates/paperust-remote         the remote image and the test image: the board wrapped for a browser or a test, the mirror of the frames (fuzz/: fuzz targets)
firmware/paperust-fw           ESP-IDF firmware: the boards under the runtime (separate Cargo workspace, built in Docker)
bins/paperust-sim              PC simulator: a simulated board under the runtime
bins/paperust-sign             signs firmware images and makes signing keys (`just sign`, `just keygen`)
tools/fatlock                  the file locking of FatFs on the PC, under the tests, the simulator and the golden trace
tools/golden                   the golden trace: every screen of 1065 simulator scripts against a commit of main
tools/heap                     heap measurements under valgrind
tools/otadata.py               builds and decodes the OTA boot-slot selector
tools/tz                       generates the time zone table from a pinned tzdata release
tools/web                      HTTP limit and load checks of the web server on a reader
tools/remote                   a Python client of the remote API and an example test
tools/cable                    a Python client of the test image over USB and the device check
tools/siblings                 the shared Cargo [patch] and [env] configuration for side-by-side checkouts
docs/                          plan, task list, navigation, firmware update notes, interface design
```

## Development setup

All tools come from Nix (with flakes) or Docker; nothing is installed system-wide.

| Task | Where it runs |
| --- | --- |
| Host build, tests, simulator | Nix dev shell (`flake.nix`) |
| Firmware build | Docker, `espressif/idf-rust` pinned by digest in the `justfile` |
| Heap measurements | Docker, valgrind massif (`tools/heap`) |
| Flashing and USB log | host, `esptool` and `espflash` from the Nix shell |

The libraries are git dependencies on `github.com/paperust/*`. To build anything, clone every
repository side by side (Cargo loads every patch, so all library repositories must be present):

```sh
mkdir paperust-src && cd paperust-src
for r in paperust paperust-formats paperust-doc \
         paperust-layout paperust-hyphen paperust-fonts paperust-text paperust-epd \
         paperust-drivers paperust-image paperust-net paperust-site; do
  git clone git@github.com:paperust/$r.git
done
cd paperust && nix develop -c just siblings
```

`just siblings` installs [tools/siblings/config.toml](tools/siblings/config.toml) as
`.cargo/config.toml` in the parent directory. It redirects every git dependency to the local
checkout with `[patch]` and sets the test-data directories that tests read from other
repositories (`PAPERUST_FORMATS_DIR`, `PAPERUST_HYPHEN_DIR`, `PAPERUST_IMAGE_DIR`). The same file
serves this checkout, any worktree inside it and every library repository; it refuses to
overwrite a different existing file. Until the repositories are published, `Cargo.lock` must
already hold the patched packages. More in
[Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories).

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings (also with the simulator window), all tests
nix develop -c just test    # tests only (both with the FatFs file locking of tools/fatlock)
nix develop -c just bless   # rewrite the snapshots that support it (pages, the image frames of paperust-image)
```

`just check` is the exit criterion for every change, here and in every library repository.

## Building the firmware

```sh
nix develop -c just fw x4pro              # X4 Pro (ESP32-S3) -> out/fw/paperust-x4pro.bin
nix develop -c just fw xteink-c3          # X3 + X4 (ESP32-C3) -> out/fw/paperust-xteink-c3.bin
nix develop -c just fw-remote x4pro       # the remote image -> out/fw/paperust-x4pro-remote.bin
nix develop -c just fw-remote xteink-c3   # display mode only -> out/fw/paperust-xteink-c3-remote.bin
nix develop -c just fw-cable x4pro        # the test image -> out/fw/paperust-x4pro-cable.bin
```

The remote image ([docs/REMOTE.md](docs/REMOTE.md)) is the same firmware with the Cargo feature
`remote`: the same descriptor name and board tag, the version `<version>+remote`, so either
image installs the other like any update. `just fw` fails if a normal image contains the name of
the remote API (`paperust-remote-api`), and `just fw-remote` if the remote image does not. To
check a built image as the updater of a board does:
`cargo run -p paperust-platform --features dev-key --example verify_image -- x4pro out/fw/paperust-x4pro-remote.bin`.

The test image ([docs/CABLE.md](docs/CABLE.md)), Cargo feature `cable`, version `<version>+cable`, is
the same firmware driven from a computer over the USB cable, on the folder `/paperust-test` of the
card. `just cable-check` runs one scenario on the simulator and, given a port, on a device, and
compares their frames.

`just fw`, `just fw-remote` and `just fw-cable` sign the image they build: a local build trusts the development
key, whose private half is in the repository (`crates/paperust-platform/keys`), and is signed
with it, so it installs on a device running another local build. `just sign IMAGE [KEY]` signs
any image. A release build (`PAPERUST_RELEASE=1 PAPERUST_SIGNING_KEY=<path> just fw x4pro`)
trusts only the release keys and is signed with the release key, which never enters the
repository: [docs/FIRMWARE_UPDATE.md](docs/RELEASE.md).

One image serves each chip family: the Cargo feature `esp32s3` builds the X4 Pro image,
`esp32c3` the image of the X3 and the X4, which tells them apart at start. The boards themselves
are data, descriptors in paperust-platform (pins, panel, capabilities, power policy, memory
profile); the S3 image takes its one board from them when it is built. Every `unsafe` of the
firmware is in its module `esp_sys_ext`.

The firmware is a separate Cargo workspace (`firmware/paperust-fw`) on Rust `std` over ESP-IDF
(`esp-idf-svc`), built in the `espressif/idf-rust` Docker image with the library checkouts mounted
read-only and the shared configuration at `/.cargo/config.toml`. `espflash save-image` writes the
application image with the PapyriX partition table. The first build takes several minutes; build
caches live in named Docker volumes. Details:
[Building with Nix and Docker](https://paperust-site.paperust.workers.dev/developers/building/).

## Simulator

The PC simulator runs the same application and the same loop (paperust-runtime) as the firmware on
the boards `x4pro`, `x4` and `x3`; its simulated board answers the radio at once. The SD card is
the directory `out/sdcard`, or `--sd DIR`.

```sh
nix develop -c just sim x4pro --script down,power,idle,tap:400:400,power-hold   # frames -> out/sim/*.pgm
nix develop -c just sim-window x4pro   # arrows = Up/Down, P = Power, mouse = finger, Esc = quit
```

Script steps and all screens: [docs/NAVIGATION.md](docs/NAVIGATION.md) and
[Simulator](https://paperust-site.paperust.workers.dev/developers/simulator/).

The simulator also runs the remote image (crates/paperust-remote,
[docs/REMOTE.md](docs/REMOTE.md)): the reader, or display mode, driven over HTTP from a browser
or a test, on real time, as the firmware's remote image does on a device.

```sh
nix develop -c just sim-remote 8080 x4pro   # the page and the API on http://127.0.0.1:8080/
nix develop -c just remote-smoke            # tools/remote/example_test.py against it
nix develop -c just cable-check x4pro       # the device check against the simulator's test image
```

## Verification

- **Snapshots.** The goldens of every repository are committed snapshots that the tests compare
  with; there is no C++ oracle any more (architecture review, D2). The first ones were made from
  the PapyriX sources; a change that alters the output updates them on purpose.
- **Fuzzing.** The parsers, the paginator, the renderer, the web file manager and every parser
  of bytes from the network are fuzzed with `just fuzz` (`just fuzz-all SECONDS` runs every
  target, as the CI is to with a short budget): here the books of every format opened and laid
  out to their end and searched as the reader does, FB2 and EPUB also with their pictures, the
  page cache read from damaged files, and the folded search against a plain one
  (`crates/paperust-app/fuzz`), the renderer (`crates/paperust-gfx/fuzz`),
  the web file manager (`crates/paperust-web/fuzz`), the check of an update image and its
  signature (`crates/paperust-platform/fuzz`), and a frame uploaded in display mode and the input
  script of the remote API (`crates/paperust-remote/fuzz`); the events of the parsers, the HTTP
  core and the network services in their repositories (paperust-formats, paperust-image,
  paperust-net).
- **Heap.** `nix develop -c just heap` measures the peak heap of the simulator on the X3 and X4
  profiles (books of every format, an EPUB of 2000 files among them, a book with the radio on)
  and of the network sessions
  under valgrind massif, at the exact peak among 1000 snapshots; the simulator's own copies of
  the shown frame do not count. The table goes to `out/heap/heap.txt`. The app's peak is the
  largest app share among the snapshots, so it is sampled, not exact: compare `main` and a
  change measured with the same tool, and do not cite an `out/heap/heap.txt` of an older run.
- **Golden trace.** `tools/golden` runs 1065 scripts in the simulator and records every frame,
  for a build of `main` and for the checkout, and lists the screens that differ
  ([tools/golden/README.md](tools/golden/README.md)).
- **File locking.** The firmware builds FatFs with `CONFIG_FATFS_FS_LOCK`: a file open for
  writing is not opened again, an open file is not opened for writing, and an open file or
  folder is not deleted or renamed (`EACCES`, as the FAT VFS of ESP-IDF maps `FR_LOCKED`).
  `tools/fatlock` holds the same rules for the PC: a library preloaded into the test binaries
  (`just test`, `just check`, `just bless`), the simulator (`just sim`, `just sim-window`,
  `just sim-remote`, `just remote-smoke`) and the simulator under the golden trace, which
  reports every refusal on stderr; `PAPERUST_FATLOCK=0` turns it off. The limit on files open
  at once is not emulated.

See [Verification and fuzzing](https://paperust-site.paperust.workers.dev/developers/verification/).

Rules that matter most: a change that alters a snapshot updates it on purpose and says why (page
numbers depend on pixel widths); no
platform calls in library crates; every buffer that depends on input has a documented limit, and
there is no `unwrap` or unchecked index on file data. Work is split into tasks in
[docs/TASKS.md](docs/TASKS.md). Contributor rules for keeping the READMEs and the site in sync:
[AGENTS.md](AGENTS.md).

## CI

[.github/workflows/check.yaml](.github/workflows/check.yaml) runs on every push to `main` and on
pull requests. Both jobs check the library repositories out next to this one:

- `host`: `nix develop -c sh -c 'just siblings && just check && just cable-check'`;
- `firmware`: `just fw`, `just fw-remote` and `just fw-cable` for `x4pro` and `xteink-c3` in Docker, each image
  uploaded as an artifact (`paperust-x4pro`, `paperust-xteink-c3`, `paperust-x4pro-remote`,
  `paperust-xteink-c3-remote`, `paperust-x4pro-cable`, `paperust-xteink-c3-cable`) with its share of the application slot in the job summary; an image
  larger than the slot, a normal image with the remote or the test code, or one of those images without its own, fails
  the job.

The CI of each library repository that depends on other Paperust libraries through the shared
configuration checks out the other libraries and the `tools/siblings` folder of this repository
and installs it. paperust-doc, paperust-text, paperust-image, paperust-epd and paperust-drivers
depend on none, and paperust-formats only on paperust-doc and paperust-text, which Cargo fetches
from their main branches: their CI checks out the repository alone.

## Related projects

- [Xteink](https://www.xteink.com): the maker of the X4 Pro, X4 and X3 readers.
- [CrossPoint](https://github.com/crosspoint-reader/crosspoint-reader): open-source C++ firmware
  for Xteink readers.
- [CrossInk](https://github.com/uxjulia/CrossInk): a fork of CrossPoint.
- [PapyriX](https://github.com/bigbag/papyrix-reader): C++ firmware for Xteink readers and other
  ESP32 e-paper boards. Paperust shares its partition layout and SD card, writes its board tag
  so that its updater installs Paperust, imports its settings and Wi-Fi networks once; the first
  snapshots of the tests were made from its sources.

More on the [Related projects](https://paperust-site.paperust.workers.dev/related/) page.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Paperust contains code derived from [PapyriX](https://github.com/bigbag/papyrix-reader),
Copyright (c) 2026 Pavel Liashkov, licensed under the MIT License (see [NOTICE](NOTICE)). The
PapyriX copyright and permission notice must be kept with copies of Paperust.
