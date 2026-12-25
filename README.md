# Paperust

E-reader firmware in Rust for Xteink readers: the application, the ESP-IDF firmware, the PC simulator, the tools and the design notes.

Paperust is an independent, open-source e-reader firmware for [Xteink](https://www.xteink.com)
e-paper readers: the X4 Pro (ESP32-S3) and the X3 and X4 (ESP32-C3). The same application code runs
on the device and in a PC simulator.

**[Install from the browser](https://paperust.com/install/)** ·
[Documentation](https://paperust.com) ·
[Features](https://paperust.com/features/) ·
[Roadmap](https://paperust.com/roadmap/) ·
[Releases](https://github.com/paperust/paperust/releases)

<p>
  <img src="https://paperust.com/screens/home.png" alt="The home screen with the cover, title and author of the current book" width="200">
  <img src="https://paperust.com/screens/reader.png" alt="A book page: justified text with hyphenation, page number and file name" width="200">
  <img src="https://paperust.com/screens/library.png" alt="The library: a list of folders and books" width="200">
</p>

## Status

Early development. Most features are written and tested on a PC; some are verified on a device, and
only on one X4 Pro with a UC8279 panel. **Nothing has run on an X3 or an X4 yet.** Do not use
Paperust as your only firmware: the reader has two firmware slots, so keep your current firmware in
the other one.

What is done, what is verified on a device and what is planned is on the
[Roadmap](https://paperust.com/roadmap/), built from [docs/PLAN.md](docs/PLAN.md) (section 8) and
[docs/TASKS.md](docs/TASKS.md).

## Install

| Way | You need |
| --- | --- |
| [From the browser](https://paperust.com/install/) | Chrome or Edge on a computer and a USB cable. The page shows both slots, saves a backup, installs the latest release and can start your old firmware again |
| [From the command line](https://paperust.com/guides/installing/#from-the-command-line) | `esptool` (`uvx esptool`) and a USB cable |
| [From the SD card](https://paperust.com/guides/installing/#from-the-sd-card) | PapyriX on the reader; for readers with USB flashing locked. Not yet checked on a device |
| [A build of your own](#building-the-firmware) | Nix, Docker and a USB cable |

Later releases install from the reader: Settings → Device → Update over Wi-Fi. How the slots, the
return to the previous firmware and the signatures of the images work is in
[Installing and updating](https://paperust.com/guides/installing/); what is taken over from PapyriX,
in [Switching from PapyriX](https://paperust.com/guides/migrating/).

## Supported devices

| Device | Chip | Panel | Firmware image |
| --- | --- | --- | --- |
| Xteink X4 Pro | ESP32-S3, 16 MB flash, 8 MB PSRAM | 800×480, UC8279 or UC8179 | `paperust-x4pro.bin` |
| Xteink X3 | ESP32-C3, no PSRAM | 792×528, UC8253 or UC8279 | `paperust-xteink-c3.bin` |
| Xteink X4 | ESP32-C3, no PSRAM | 800×480, SSD1677 | `paperust-xteink-c3.bin` |

The X3 and the X4 share one image, which picks the board at startup. The touch screen and the
front light are on the X4 Pro only. Other boards are not supported. Take care with the X4 v2
Classic: it has the chip of the X4 Pro, but the X4 Pro image may damage it.

## Features

The full list, with the limits of each device, is on the
[Features](https://paperust.com/features/) page.

- **Books:** EPUB 2 and 3 with CSS, FB2, HTML, Markdown and plain text, also zipped; pictures in
  EPUB and FB2 (BMP, JPEG, PNG).
- **Text:** hyphenation in seven languages, and in others from pattern files; kerning; Arabic and
  Thai shaping, right-to-left and CJK text; fonts from the card; optional grayscale smoothing.
- **Reading:** table of contents, notes in a sheet over the page, links, search in the book,
  tables, bookmarks, statistics, four orientations, a dark theme.
- **Library:** a home screen with the current book, a library of folders, recent books; an English
  and a Russian interface.
- **Network:** a web file manager, Calibre wireless device, a LocalSend receiver, a driverless
  printer, book catalogs (OPDS), time sync.
- **Power and clock:** a sleep screen with the cover, a clock while charging or in deep sleep,
  auto-sleep, the front light of the X4 Pro.
- **Updates:** from the card, the web file manager or over Wi-Fi, signed with Ed25519, with a return
  to the previous firmware if the new one does not start.
- **Remote image:** a [separate image](https://paperust.com/guides/remote/) that mirrors the reader
  to a browser or shows pictures sent to it.

Paperust keeps its data in `/.config/paperust/`, so it can share an SD card with PapyriX. On the
first start it imports the PapyriX settings and saved Wi-Fi networks once. Where it behaves
differently from the other firmwares on purpose is listed in
[Compared with other firmwares](https://paperust.com/differences/).

## Principles

- **Memory-safe.** No `unsafe` in the library crates (`unsafe_code = "forbid"`); in the firmware
  only in one module, `esp_sys_ext`, behind safe functions, each with its invariant.
- **Safe on hostile input.** Books, images, fonts and network peers are treated as hostile. Every
  buffer that depends on input has a fixed limit; parsers are fuzzed and run against a corpus of
  broken books.
- **Checked against snapshots.** Layout, panel drivers, images and UI scenes are compared with
  committed snapshots: page breaks line by line, panel bus traffic byte by byte, images and UI
  scenes pixel by pixel. The first snapshots were made from the PapyriX sources; they are the
  project's own now.

## Repositories

Paperust lives under [github.com/paperust](https://github.com/paperust). The crates that are of use
only inside Paperust are in this repository (`crates/`); the general-purpose libraries that any
Rust program could use have repositories of their own:

| Repository | Contents |
| --- | --- |
| [paperust](https://github.com/paperust/paperust) | E-reader firmware in Rust for Xteink readers: the application, the ESP-IDF firmware, the PC simulator, the tools and the design notes |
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
[Architecture](https://paperust.com/developers/architecture/#repositories)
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
  git clone https://github.com/paperust/$r.git
done
cd paperust && nix develop -c just siblings
```

`just siblings` installs [tools/siblings/config.toml](tools/siblings/config.toml) as
`.cargo/config.toml` in the parent directory. It redirects every git dependency to the local
checkout with `[patch]` and sets the test-data directories that tests read from other
repositories (`PAPERUST_FORMATS_DIR`, `PAPERUST_HYPHEN_DIR`, `PAPERUST_IMAGE_DIR`). The same file
serves this checkout, any worktree inside it and every library repository; it refuses to
overwrite a different existing file. More in
[Library repositories](https://paperust.com/developers/building/#library-repositories).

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

To write the image to the spare slot `app1`, with the firmware in `app0` left as it is:

```sh
nix develop -c just backup-flash backup.bin   # the whole flash, the first time (ESP32-S3)
nix develop -c just flash-app1 x4pro   # write app1 and select it (ESP32-S3)
nix develop -c just monitor            # USB log
nix develop -c just slot               # which slot boots next
nix develop -c just boot-app0          # boot the firmware in app0 again
```

Set `PAPERUST_PORT=/dev/cu.usbmodem101` if the port is not detected. For the X3 and X4 use the
[commands of the guide](https://paperust.com/guides/installing/#from-the-command-line).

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
repository: [docs/RELEASE.md](docs/RELEASE.md).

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
[Building with Nix and Docker](https://paperust.com/developers/building/).

## Simulator

The PC simulator runs the same application and the same loop (paperust-runtime) as the firmware on
the boards `x4pro`, `x4` and `x3`; its simulated board answers the radio at once. The SD card is
the directory `out/sdcard`, or `--sd DIR`.

```sh
nix develop -c just sim x4pro --script down,power,idle,tap:400:400,power-hold   # frames -> out/sim/*.pgm
nix develop -c just sim-window x4pro   # arrows = Up/Down, P = Power, mouse = finger, Esc = quit
```

Script steps and all screens: [docs/NAVIGATION.md](docs/NAVIGATION.md) and
[Simulator](https://paperust.com/developers/simulator/).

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
  target): here the books of every format opened and laid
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

See [Verification and fuzzing](https://paperust.com/developers/verification/).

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

More on the [Related projects](https://paperust.com/related/) page.

This project is not affiliated with Xteink or with the authors of PapyriX, CrossPoint or CrossInk.

## Contact

Report problems and ideas in the [issues](https://github.com/paperust/paperust/issues), or write to
[contact@paperust.com](mailto:contact@paperust.com).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Paperust contains code derived from [PapyriX](https://github.com/bigbag/papyrix-reader),
Copyright (c) 2026 Pavel Liashkov, licensed under the MIT License (see [NOTICE](NOTICE)). The
PapyriX copyright and permission notice must be kept with copies of Paperust.
