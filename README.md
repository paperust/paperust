# Paperust

Open-source e-reader firmware for the [Xteink](https://www.xteink.com) X4 Pro (ESP32-S3) and
X3 / X4 (ESP32-C3), written in Rust. The same application code runs on the device and in a PC
simulator.

Paperust is an independent project, written with an eye on the existing firmwares for these
devices: [PapyriX](https://github.com/bigbag/papyrix-reader),
[CrossPoint](https://github.com/crosspoint-reader/crosspoint-reader) and its fork
[CrossInk](https://github.com/uxjulia/CrossInk). It shares the SD card, the partition layout and
the board tag with PapyriX, so both can be installed side by side, and it contains code derived
from PapyriX (see [License](#license)).

Documentation, guides and the roadmap: https://paperust-site.paperust.workers.dev (source in
[paperust-site](https://github.com/paperust/paperust-site)).

Goals:

- **Memory-safe.** No `unsafe` in the library crates (`unsafe_code = "forbid"`); in the firmware
  only calls into ESP-IDF, each with a `SAFETY` comment.
- **Safe on hostile input.** Books, images, fonts and network peers are treated as hostile. Every
  buffer that depends on input has a fixed limit; parsers are fuzzed and run against a corpus of
  broken books.
- **Checked against reference output.** Layout, panel drivers, images and UI scenes are compared
  with the output of PapyriX code built on a PC ("oracles"): page breaks line by line, panel bus
  traffic byte by byte, images and UI scenes pixel by pixel.

This project is not affiliated with Xteink or with the authors of PapyriX, CrossPoint or
CrossInk.

## Status

Early development. Most features are written and tested on a PC; only some are verified on a
device, and only on one X4 Pro with a UC8279 panel. Nothing has run on an X3 or an X4 yet. Do not
use Paperust as your only firmware: install it in the spare slot (see
[Flashing](#flashing-safely)) and keep your current firmware next to it.

What is done, what is verified on a device and what is planned: the
[roadmap](https://paperust-site.paperust.workers.dev/roadmap/) on the site, built from
[docs/PLAN.md](docs/PLAN.md) (section 8) and [docs/TASKS.md](docs/TASKS.md).

## Features

Reading

- Formats: EPUB 2/3 with CSS, FB2, FB2 in zip (`.fb2.zip`, `.fbz`), HTML, Markdown, plain text.
  A zip with exactly one book inside opens as the book; any other zip opens as a folder.
- Text encodings: UTF-8, Windows-1251, KOI8-R, Windows-1252.
- Layout: justified or left-aligned text, line spacing, first-line indent, page margins, four
  font sizes, four orientations. Pages are cached on the card and laid out in the background.
- Hyphenation: explicit hyphens and Liang patterns for en, fr, de, ru, es, it, uk. TXT and
  Markdown pick the language from the text.
- Fonts: 15 built-in faces; `.epdfont` families from the SD card per font size; Thai clusters
  and Arabic shaping; optional grayscale text smoothing.
- Images in EPUB and FB2: BMP, baseline and progressive JPEG, PNG; dithered to the panel's gray
  levels. Book covers for the home screen and the sleep screen.
- Table of contents, chapter jumps, bookmarks, "Go to" by percent, reading statistics.

Library and device

- Home screen with the current book, library rooted at a books folder, recent books.
- Sleep screen with the book cover or text.
- Clock: shown instead of sleep while on external power; optional deep-sleep clock on battery
  that wakes every minute.
- Front light on the X4 Pro: brightness, warmth, timer, smooth fades.
- Auto-sleep after 5 to 30 minutes, or never.
- English and Russian UI. On-screen keyboard. 2048.

Network

- Wi-Fi: saved networks, scan and join, or an open hotspot `Paperust`.
- Web server for file transfer (the PapyriX web UI and its 14 routes), with a QR code on screen.
- Calibre wireless device, LocalSend receiver, IPP printer with an mDNS announcement.
- Time sync over NTP.

Maintenance

- Firmware update from `/firmware.bin` (settings) or `/force_update.bin` (at boot), with image
  check before writing and rollback if the new image never confirms itself.
- Migration from PapyriX: `paperust-migrate --sd DIR [--dry-run]` copies settings, recent books,
  reading statistics and position, Wi-Fi networks and the 2048 game. Wi-Fi networks are also
  taken over automatically at first start.
- PC simulator: headless with a button script (frames written as PGM) or in a window.

## Compared with PapyriX

Paperust shares the SD card and the partition layout with PapyriX and keeps its behaviour, quirks
included, where page numbers depend on it. The list below is the deliberate differences recorded
in [docs/PLAN.md](docs/PLAN.md); the site has them in more detail
([Compared with other firmwares](https://paperust-site.paperust.workers.dev/differences/)).

### Added

- **Clock during sleep on external power.** Holding Power while plugged in shows the clock
  instead of sleeping. On the X4 Pro a full battery (99 %, held down to 95 %) also counts as
  external power, because the board has no VBUS pin. Day names and hints are translated.
- **Deep-sleep clock on battery** ("Power saving") is a setting of the sleep screen, not of a
  Clock app. A short Power tap keeps the clock running; PapyriX wakes on it.
- **Calibre password.** PapyriX declares it but never uses it. Paperust sends it as
  `hex(sha1(password + challenge))`, which Calibre expects (the C code sent it in plain text).
  A wrong password shows a message instead of a generic error.
- **Stable Calibre device uuid**, stored on the card. PapyriX makes a new one per session, so
  Calibre saw a new device every time.
- **mDNS responder** of its own (`_ipp._tcp` with the `_universal` subtype), the same code on the
  device, in the simulator and in tests. It answers only its own subnet, at most 512 bytes per
  reply, and limits parsing of hostile packets.
- **Page margins** setting (Narrow, Normal, Wide).
- **Images in FB2** books (PapyriX skips them).
- **Zip CRC-32 check**: a corrupt entry is a read error, not garbage on the page.
- **Boot confirmation and rollback.** The running image is marked valid after the first screen.
  PapyriX does not do this.
- **Page-turn counter** in reading statistics.
- Hyphenation language detection for TXT and Markdown (PapyriX uses whatever language the
  previous book set).

### Removed or deferred

- Boards: only X4 Pro, X3 and X4. Classic, Sticky and Murphy M4 are not supported.
- Apps: only 2048. Lights Out, Sokoban and Go are deferred. There is no interactive Clock app,
  no other clock faces, no scheduled NTP sync and no NTP server list in settings.
- Formats: XTC / XTCH are not supported yet. Knuth-Plass line breaking is not implemented (no
  PapyriX parser calls it).
- Sleep screens: only Cover and Text, out of five PapyriX modes.
- Join Network: no intermediate "Connected" screen with Done, no Retry after a failure (pick the
  network again), signal shown as a percentage, Power also cancels a scan.
- LocalSend and Printer: no `Files` button.
- Firmware update: no cancel during the write; the slot is switched with
  `esp_ota_set_boot_partition` instead of the PapyriX `otadata` writer.
- No CPU frequency reduction when idle; no "sunlight fading fix" setting.
- Hotspot and web server have no password, as in PapyriX; a password is in the backlog.

### Changed behaviour

- **Data.** Paperust keeps its data in `/.config/paperust/` in its own text formats and does not
  touch `/.papyrix/`, so both firmwares can share one card. Use `paperust-migrate` to carry data
  over. Exact positions and bookmarks of PapyriX are not migrated; position comes over as a
  percentage.
- **Books folder.** The library starts at `/books` (configurable; the whole card if the folder
  is missing). Calibre writes books there, not to `/Calibre`.
- **Hidden and unsafe paths.** The web server rejects non-UTF-8 paths and empty path components
  (in PapyriX a trailing `//` bypassed the hidden-name check). Calibre and LocalSend write only
  to plain visible paths (no `..`, hidden, empty components, `\`, `:` or control bytes) and
  never into `/.config/paperust`. Calibre deletes only book files inside the books folder.
- **Atomic writes.** Received books, files and printouts go to a temporary file and are renamed
  into place. An interrupted Calibre re-send keeps the old book; an interrupted LocalSend file
  never appears in `/received`.
- **Timeouts and budgets.**
  - Web server: one connection may take 30 s plus 1 s per 4 KiB, so a slow client cannot hold
    the reader. Requests must target the device IP (`Host`) and come from its pages (`Origin`).
  - Calibre: gives up discovery after 12 s ("Calibre not found"; PapyriX waits forever); a
    timeout in the middle of a message, or 5 minutes without a message, ends the session; Back
    stops the session in any state.
  - IPP: the 120 s connection limit is also enforced on the socket, not only between requests.
  - LocalSend and IPP check free space (16 MiB reserve) before accepting a file or page.
  - XML parsers keep at most 10 000 open elements (64 KiB of names); PapyriX has no limit.
- **Images.** Interlaced PNG is refused as unsupported (PapyriX decodes it into garbage). The
  PNG decoder is a Rust version of pngle 1.0.2 and its tinfl, streaming with memory independent
  of image height, on both boards; there is no largest-free-block check before conversion. JPEG
  4:4:0 decodes correctly (PapyriX draws the bottom 8 rows of each MCU row black). Covers are
  always 1-bit.
- **Text formats.** Long HTML paragraphs are laid out in full (PapyriX cuts at 750 words);
  nesting deeper than 100 is read as text; FB2 is one stream with continuous page numbers;
  Markdown reads long lines whole and a line break separates words. EPUB `href` also matches
  `%XX`-decoded names; the first `dc:title` wins.
- **Recent books**: 20 entries in a text file (PapyriX: 10 in `recent.bin`). Books deleted over
  Wi-Fi leave the list, including the last opened book.
- **Names.** The device calls itself `Paperust` on the home screen, the hotspot, Calibre,
  LocalSend, the printer and mDNS. The board tag in the image stays `PAPYRIX-BOARD-V1:<board>;`,
  so each firmware's updater accepts the other's images.

## Repository layout

Paperust is split into one repository per layer under
[github.com/paperust](https://github.com/paperust):

| Repository | Contents |
| --- | --- |
| [paperust](https://github.com/paperust/paperust) | this repository: the ESP-IDF firmware, the PC simulator, the PapyriX data migration tool, the oracle and heap tools, the plan and design notes |
| [paperust-app](https://github.com/paperust/paperust-app) | the application: screens, reader, library, settings, apps, network screens, migration logic |
| [paperust-ui](https://github.com/paperust/paperust-ui) | UI elements, themes, keyboard, home and clock views |
| [paperust-gfx](https://github.com/paperust/paperust-gfx) | renderer: orientations, text, images, grayscale planes |
| [paperust-platform](https://github.com/paperust/paperust-platform) | contracts shared by simulator and firmware: boards, display, input, touch, battery, RTC, front light, firmware image check |
| [paperust-formats](https://github.com/paperust/paperust-formats) | EPUB 2/3 with CSS, FB2, HTML, Markdown, TXT, ZIP, covers |
| [paperust-layout](https://github.com/paperust/paperust-layout) | line breaking, justification, pagination, encodings |
| [paperust-hyphen](https://github.com/paperust/paperust-hyphen) | hyphenation by Liang patterns for seven languages |
| [paperust-fonts](https://github.com/paperust/paperust-fonts) | the `.epdfont` format, font families, built-in fonts |
| [paperust-text](https://github.com/paperust/paperust-text) | UTF-8 of untrusted text, NFC, Thai and Arabic shaping |
| [paperust-epd](https://github.com/paperust/paperust-epd) | panel bus, panel probe, drivers UC8279 / UC8179 (X4 Pro), UC8279 / UC8253 (X3), SSD1677 (X4) |
| [paperust-image](https://github.com/paperust/paperust-image) | BMP, JPEG (baseline and progressive), PNG; dithering and scaling |
| [paperust-net](https://github.com/paperust/paperust-net) | web server, Calibre, LocalSend, IPP, mDNS, SNTP |
| [paperust-site](https://github.com/paperust/paperust-site) | the documentation site |

The split is in progress. Until it is done, `paperust-app`, `paperust-ui`, `paperust-gfx` and
`paperust-platform` are crates in `crates/` of this repository, and `paperust-text`,
`paperust-fonts`, `paperust-hyphen`, `paperust-layout` and `paperust-formats` are crates of the
[paperust-book](https://github.com/paperust/paperust-book) repository, which goes away
afterwards.

In this repository:

```text
firmware/paperust-fw       ESP-IDF firmware (separate Cargo workspace, built in Docker)
bins/paperust-sim          PC simulator
bins/paperust-migrate      PapyriX data migration
crates/                    paperust-platform, -gfx, -ui, -app until they move to their repositories
fuzz/                      cargo-fuzz targets through the renderer (bmp, epdfont)
tools/oracle               builds and runs the C++ reference tools
tools/heap                 heap measurements under valgrind
tools/otadata.py           builds and decodes the OTA boot-slot selector
tools/siblings             the shared Cargo [patch] configuration for side-by-side checkouts
testdata/golden            golden outputs of the renderer, UI scenes and migration
docs/                      plan, task list, navigation, firmware update notes, interface design
```

The library repositories are git dependencies. To build against local checkouts, put them next
to this one and run `nix develop -c just siblings`: it installs `tools/siblings/config.toml` as
`.cargo/config.toml` in the parent directory, which redirects every git dependency to the local
copy with `[patch]`.

## Building

All tools come from Nix (with flakes) or Docker. Nothing is installed system-wide.

| Task | Where it runs |
| --- | --- |
| Host build, tests, simulator, fuzzing | Nix dev shell (`flake.nix`) |
| Firmware build | Docker, `espressif/idf-rust` pinned by digest in the `justfile` |
| C++ oracles | Docker, `docker/oracle.Dockerfile` |
| Flashing and USB log | host, `esptool` and `espflash` from the Nix shell |

```sh
nix develop -c just check            # fmt, clippy -D warnings, all tests
nix develop -c just fw x4pro         # X4 Pro image -> out/fw/paperust-x4pro.bin
nix develop -c just fw xteink-c3     # X3 + X4 image -> out/fw/paperust-xteink-c3.bin
```

The first firmware build takes several minutes; build caches live in named Docker volumes.

Simulator (boards `x4pro`, `x4`, `x3`; the SD card is the directory `out/sdcard`, or `--sd DIR`):

```sh
nix develop -c just sim x4pro --script down,power,idle,tap:400:400,power-hold   # frames -> out/sim/*.pgm
nix develop -c just sim-window x4pro   # arrows = Up/Down, P = Power, mouse = finger, Esc = quit
```

Script steps and all screens: [docs/NAVIGATION.md](docs/NAVIGATION.md).

## Flashing safely

Paperust keeps the PapyriX partition table and board tag. During development it goes into the
spare slot `app1` (`0x650000`) and PapyriX stays in `app0`. Use a USB cable with data and a
device whose USB flashing is not locked.

```sh
nix develop -c just fw x4pro
nix develop -c just flash-app1 x4pro   # write app1 and select it
nix develop -c just monitor            # USB log
nix develop -c just slot               # which slot boots next
nix develop -c just boot-app0          # back to PapyriX in app0
```

Set `PAPERUST_PORT=/dev/cu.usbmodem101` if the port is not detected. `flash-app1` is written for
the ESP32-S3; for the C3 image use the `esptool --chip esp32c3` command in
[docs/PLAN.md](docs/PLAN.md) (section 8, "PNG as a stream").

Before you flash:

- **Returning to PapyriX** is one command (`just boot-app0`) only while `app0` still holds it.
- **A firmware update always writes the other slot.** An update started from Paperust in `app1`
  (settings or `/force_update.bin`) overwrites PapyriX in `app0`. A failed write that got past
  the first sector leaves `app0` erased too. After that, `just boot-app0` is no longer a way
  back; reflash PapyriX instead. Check `just slot` before and after.
- **Rollback.** Rollback is enabled in the application config and in the bootloader on these
  devices. A new image boots as pending and must reach its first screen (or sleep) to confirm
  itself; otherwise the next boot returns to the previous slot. While an image is unconfirmed,
  `/force_update.bin` waits for the next boot.
- Image checks before writing: size, magic, chip ID, segments, checksum, SHA-256 and board tag.
  A wrong board or chip is refused with "Wrong firmware".

The update procedure for PapyriX itself: [docs/FIRMWARE_UPDATE.md](docs/FIRMWARE_UPDATE.md).

## Contributing and verification

Work is split into tasks in [docs/TASKS.md](docs/TASKS.md); design notes are in
[docs/PLAN.md](docs/PLAN.md). The exit criterion for every change is `nix develop -c just check`.

Rules that matter most:

- Match the oracle first. Change behaviour only after the oracle matches, and record the
  difference in `docs/PLAN.md`. Layout must not be "improved": page numbers depend on pixel
  widths.
- No platform calls in library crates: time, files and restarts come in as parameters or traits.
- Every buffer that depends on input has a documented limit. No `unwrap` or unchecked index on
  file data.

### C++ oracles

PapyriX code built on a PC is the reference. Clone `papyrix-reader` next to this repository, or
set `PAPYRIX_CPP`. The oracles build in a Linux container (their CMake files need GNU ld).

```sh
nix develop -c just oracle build       # reader-test and papyrix-screens
nix develop -c just oracle screens     # UI scenes for each profile
nix develop -c just oracle pages BOOK  # page dump of one book
nix develop -c just oracle gfx         # text scenarios and UI element scenes -> testdata/golden
nix develop -c just oracle migrate     # PapyriX data files for the migration tests
nix develop -c just oracle bq27220     # the BQ27220 design-capacity writes
nix develop -c just oracle cpp-tests   # the C++ unit tests
```

The goldens of the libraries (page layout, fonts, hyphenation, text helpers, panel traces, image
conversions) are made in their repositories with `just oracle` there. Goldens are committed;
tests compare against them, so `just check` does not need Docker.

### Fuzzing

```sh
nix develop -c just fuzz               # every target for 300 s in parallel
nix develop -c just fuzz 60 bmp        # named targets for 60 s
```

Targets here: `bmp` and `epdfont`, through the renderer. The parsers are fuzzed in their
repositories: zip, fb2, markdown, txt, html_normalizer, html_chapter, opf, toc, css and epub in
`paperust-book`, jpeg and png in `paperust-image`, http in `paperust-net`. Findings land in
`fuzz/artifacts/<target>`. Memory is capped at 256 MB and each input at 10 s.

### Heap

`nix develop -c just heap` measures peak heap of the simulator and network sessions under
valgrind massif in a container; the table goes to `out/heap/heap.txt`.

## License

Licensed under either of

- Apache License, Version 2.0
- MIT license

at your option.

Paperust contains code derived from [PapyriX](https://github.com/bigbag/papyrix-reader),
Copyright (c) 2026 Pavel Liashkov, licensed under the MIT License (see [NOTICE](NOTICE)). The
PapyriX copyright and permission notice must be kept with copies of Paperust.
