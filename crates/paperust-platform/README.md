# paperust-platform

Board facts and hardware logic shared by the simulator and the firmware: boards, input, touch, battery, clock time, front light and the firmware image check.

The hardware-independent layer of [Paperust](https://github.com/paperust/paperust), the firmware
for Xteink e-paper readers: the boards described as data, the types the application needs from a
board, and the hardware logic that can run without ESP-IDF (what the boards make of their chips,
button and touch recognition, board selection, firmware image checks), so that it is tested on a
PC. The ESP-IDF firmware and the PC simulator feed it pin levels, chip readings and the time;
paperust-gfx, paperust-ui and paperust-app use its types. The drivers of the GT911, BQ27220, CW2017, BM8563 and
DS3231 are in [paperust-drivers](https://github.com/paperust/paperust-drivers); the hardware
traits the application uses (`Clock`, the refresh mode) are in [paperust-hal](../paperust-hal).

## Features

- Boards as data (architecture review P6): `Board` (`X4Pro`, `X4`, `X3`) names a board, and
  `Board::descriptor` gives its `Descriptor`, which holds everything that differs between the
  boards: the name on the command line, the `Chip` (`Esp32S3`, `Esp32C3`), the firmware tag
  (`x4pro`, or `xteink_c3` for the one image of the X3 and X4), the panel size, touch, the front
  light, the real-time clock (`Rtc`), the memory profile, the `Pins` the firmware drives by
  number (the panel probe, the power button, the power rail, the card, the I2C bus, touch, the
  front light, the pulls switched off for sleep) as `Gpio`s, which only the descriptors make, so
  the firmware's calls by pin number reach only pins a board names, and the
  `power::PowerPolicy`. `Board`'s methods
  (`panel_size`, `has_touch`, `profile`, `pins`, `power`...) read it. One firmware image serves
  each chip family: `Chip::boards` lists its boards, and `Chip::only_board`, evaluated in a
  `const`, gives the board of a chip that has one (the S3 image's X4 Pro) and fails the build of
  that image once a second board names the chip. Tests check that the X3 and the X4 share the
  pins their image drives before it knows the board, and freeze the values of before.
- Power policy (`power`): where the battery reading comes from (`BatterySource`: the CW2017, the
  BQ27220 with the design capacity of the cell, 650 mAh on the X3, or the ADC), the board's sign
  of external power (`ExternalSign`), and what the power rail holds through deep sleep
  (`SleepRail`) and whether the panel reset is held. `PowerPolicy::external_power` combines the
  `PowerSigns` (`UsbPolicy` of the C++ firmware: on the X3 the gauge charging, on the X4 the
  detect pin, on the X4 Pro the charge status pin, on all a computer on the USB port);
  `external_power_or_full` adds the X4 Pro's full battery (`FullBattery`: from 99 % to show the
  clock, down to 95 % to keep it), as no pin tells a charger that stopped from none; and
  `rail_high_in_sleep` gives the level of GPIO13 (the X4 battery latch stays on with external
  power and for a timer wake; the X3 card power only for a timer wake).
- `Profile` (`Lite`, `Full`): the memory profile a board gives (D8 of
  `docs/ARCHITECTURE_REVIEW.md`), `Lite` on the ESP32-C3 boards (X3, X4: about 380 KB of heap, no
  PSRAM), `Full` on the X4 Pro and the PC; the firmware and the simulator take it from
  `Board::profile`, so `--board x3` and `--board x4` run `Lite` (except the simulator's remote
  mode, which mirrors as `Full`, as on the X4 Pro, the only device that runs it). The features are the same; the
  profile sets `Limits`, the values of the product that differ between the boards:
  `sleep_image_block`, the free block the conversion of the custom sleep image waits for (112 KiB
  on `Lite`, none on `Full`), and `remote_parked`, the requests of the remote API that may wait
  at once (2 on `Lite`, 4 on `Full`), `zip_entries`, the entries of a zip archive that opens
  (4096 on `Lite`, 10,000 on `Full`), and `glyph_cache`, the budget of the glyph cache of a font
  family read from the card in place (16 KiB on `Lite`, 32 KiB on `Full`), and the hyphenation
  pattern files from the card: `hyphen_files` kept at once (1 on `Lite`, 2 on `Full`),
  `hyphen_file_bytes`, the largest read (32 KiB on `Lite`, 1 MiB on `Full`), and
  `hyphen_reserve`, the free block left beside one (96 KiB on `Lite`, measured with `just heap`;
  no check on `Full`). The libraries of their
  own repositories keep their own limits or take them as parameters.
- `Framebuffer`: one bit per pixel in the panel's native layout, most significant bit first, rows
  padded to whole bytes, a cleared bit black; `set`, `get`, `clear`, `invert` and `to_pgm`.
  A bring-up test card (`testcard::draw`).
- Input: `Button` (Up, Down, Power, Back, Confirm, Left, Right) and `ButtonTracker`, which turns
  sampled button states into `InputEvent`s: press, long press, release, and repeats of a held
  arrow button every `REPEAT_MS` (150 ms). `suppress_until_release` ignores a button held at
  start until it is released.
- Touch (X4 Pro): `RawTouch::from_gt911` takes a poll of the GT911 driver of paperust-drivers (a
  failed poll is a controller that did not answer), `TouchConfig::X4PRO` maps its coordinates to
  the panel, and `TouchTracker` turns readings into `InputEvent::Tap` and `InputEvent::Swipe` and
  the touch key below the screen into a press of Back.
- Battery:
  - `battery::Cw2017Monitor`: the CW2017 gauge of the X4 Pro (the driver of paperust-drivers,
    which sets the gauge up, writes its battery profile only with `allow_configuration` and
    restarts it when it stops), read as the board shows it: charge and voltage each polled at
    most once a second (`CW2017_POLL_MS`), a poll without a value replaced by the last good one.
    `battery::X4PRO_PROFILE` is the battery profile of the X4 Pro.
  - `battery::GaugeMonitor`: the BQ27220 gauge of the X3 (the driver of paperust-drivers, which
    also loads the design capacity of the X3's descriptor), read as the board shows it: each value
    polled at most once a second (`BQ27220_POLL_MS`), a failed or implausible one replaced by the
    last good one, charging from a positive current.
  - `battery_estimate::AdcBattery`: the X4 battery voltage on the ADC (`adc_battery_millivolts`
    undoes the halving divider, `adc_percentage` is the curve of the cell), read at most every
    `ADC_POLL_MS` and smoothed by a `RetainedEstimate` kept across deep sleep.
- Time zones: `tz` evaluates POSIX TZ rules (`CET-1CEST,M3.5.0,M10.5.0/3`) without the C library:
  the offset from UTC of a moment, daylight saving time included.
- Clock time: `rtc::DateTime` with Unix-time conversions (re-exported from the real-time clock
  drivers of paperust-drivers) and `EARLIEST_VALID_UTC`.
- Front light (X4 Pro): `frontlight::duties` maps brightness and warmth (percent) to the duties of
  the cool and warm LED strings (`PWM_HZ` = 10 kHz, `RESOLUTION_BITS` = 10); `Output` fades
  between levels over `FADE_MS` (500 ms).
- The ESP32-C3 boards (`xteink_c3`): the buttons on two ADC resistor ladders and their debounce,
  and the choice between X3 and X4 at start from the stored override and cache, an I2C probe
  (BQ27220, DS3231, QMI8658) and what the panel looks like. The choice is kept in Paperust's NVS
  namespace `paperust_hw`; `read_stored` reads a key missing there once from PapyriX's
  `papyrix_hw` (read-only), so a device keeps the choice it had before the update.
- Firmware updates (`firmware`): `verify_image` checks an ESP-IDF application image read from any
  `Read`: size, magic byte, chip ID, segment layout, checksum, appended SHA-256, the board and
  the signature.
  The image must name its board in one of two ways. A Paperust image names it in its descriptor,
  the standard `esp_app_desc_t` at the start of the first segment: `project_name` is
  `paperust-<tag>` (`paperust-x4pro`, `paperust-xteink_c3`) and `version` is the firmware
  version, which `ImageInfo::firmware` reports. Any other image is checked as PapyriX checks it,
  so that the card can go back to PapyriX: the board tag `PAPYRIX-BOARD-V1:<tag>;`, when present,
  must name this board; an unsigned foreign image needs it (PapyriX releases since October 2026
  carry it). Paperust
  images carry the tag too, only so that the PapyriX updater installs them. `app_name_names_board`
  and `tag_names_board` check both names at build time. `write_update` verifies the image while
  writing the same bytes to an `UpdateSlot` and activates the slot only if all of it passed.
  The remote image keeps the descriptor name and the tag and adds `+remote` to the version, so
  the normal and the remote image install each other. The example `verify_image` checks a built
  image as the updater of a board does:
  `cargo run -p paperust-platform --features dev-key --example verify_image -- x4pro out/fw/paperust-x4pro.bin`.
- Signed images (`firmware::signature`): an Ed25519 signature (`ed25519-compact`) over the image,
  kept in the 72 reserved bytes at the end of `esp_app_desc_t` (magic `PRSG`, a 4-byte key id,
  the signature), so that a signed image keeps the size and layout the PapyriX updater and the
  bootloader check. The message is a domain string and the SHA-256 of the image up to its
  checksum byte with the signature bytes as zeros. A Paperust image must be signed by one of
  the rules' keys (`ImageRules::with_keys`, by default `TRUSTED_KEYS`); any image with a block
  must match it; an image without a Paperust descriptor may come unsigned only under
  `ImageRules::allowing_unsigned_foreign`, the rules of the settings screen, and with this
  board's tag, so that the card can go back to PapyriX (`ImageInfo::signed_by` is `None`: the
  firmware asks for a second confirmation before writing it). `signature::check_image` checks a
  whole image in memory, as the signer does with its output; `sign_image` refuses a descriptor
  whose reserved bytes hold something else. `sign_image` signs an image in place with any signer and writes the
  checksum and the SHA-256 again (the tool `bins/paperust-sign`). The keys are compiled in:
  `RELEASE_KEYS`, and `DEV_KEY` with the feature `dev-key` (its private half is committed in
  `keys/`; never in a release). Keys and releases: `docs/RELEASE.md` of the repository.

## Limits and security

- Firmware images are untrusted input. They are read in 4 KB chunks and hashed by a streaming
  SHA-256 that keeps one 64-byte block, so memory stays bounded for any image size. Sizes run from
  `MIN_IMAGE_SIZE` (64 KiB) to the slot size `APP_SLOT_SIZE` (`0x640000`); every segment length is
  checked against the declared file size, and a reader that yields more or less than that size is
  rejected. Rules are capped at 4 GB, so no offset sum can overflow.
- A `project_name` that starts with `paperust` decides alone: it must name this board and carry
  a version of 1 to 31 printable ASCII bytes, whatever tag the image also carries. Only an image
  without it falls back to the tag rule. Any image with a tag for another board, a malformed or
  unterminated tag, a tag split across segments, or two tags is refused. The descriptor is the first 256 bytes of the first segment, copied while
  that segment streams through. A test flips random bytes of an image 200 times and checks that
  each flip is rejected and that truncated copies do not panic.
- The signature is checked last, over the bytes streamed through, so the check costs a second
  SHA-256 of the image and one Ed25519 verification; an image changed after signing, signed by
  another key, or carrying the id of a trusted key over another key's signature is refused
  (`Unsigned`, `UnknownKey`, `BadSignature`). Verification only: the device never holds a
  private key.
- There is no minimum bootloader rule: Paperust never installs a bootloader (the devices keep
  the PapyriX one, which a card update cannot replace), and nothing reads its version. A later
  descriptor that needs one can use a `project_name` form that today's updater refuses.
- On any failure `write_update` aborts the slot, and the boot slot stays unchanged.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std`; it depends on `embedded-hal`, `ed25519-compact` (verification only, no default
  features) and paperust-drivers.

## Usage

```rust,ignore
use std::fs::File;

use paperust_platform::firmware::{ImageRules, board_tag, verify_image};
use paperust_platform::{Board, Button, ButtonTracker, Color, Framebuffer, InputEvent};

let board = Board::X4;
let (width, height) = board.panel_size();
let mut framebuffer = Framebuffer::new(width, height);
framebuffer.set(10, 20, Color::Black);

// Long press after 500 ms; the caller passes the time.
let mut buttons = ButtonTracker::new(500);
assert_eq!(buttons.update(Button::Confirm, true, 0), Some(InputEvent::Press(Button::Confirm)));
assert_eq!(buttons.update(Button::Confirm, true, 600), Some(InputEvent::LongPress(Button::Confirm)));

// Check an update image before it is written to the spare slot.
let tag = board_tag(board);
let rules = ImageRules::for_board(board, &tag).expect("the tag names the board");
let image = File::open("firmware.bin")?;
let len = image.metadata()?.len();
let info = verify_image(image, len, &rules)?;
println!("{:?}, {} segments, SHA-256 appended: {}", info.firmware, info.segments, info.sha256_appended);
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-platform   # this crate only
```

`fuzz/` is a separate cargo-fuzz workspace with one target, `firmware`: arbitrary bytes as an
update image, or as the parts of one it lays out (header, segments, a Paperust descriptor, the
board tag, the checksum and SHA-256 sealed again, a signature by a key of its own). The check
must give the same verdict for the image read whole and in pieces, the update must write exactly
the bytes checked and activate the slot only on success, an image the target signed must pass
the signature check, and one byte changed after signing must be refused (except by the rules of
the update from the card, which take an image whose descriptor the change broke as an unsigned
foreign one). `just fuzz 120 firmware` at the repository root runs it; `fuzz/seeds.py` writes its
seeds.

The crate depends on paperust-drivers, a sibling repository (see
[Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories)).
The tests read none of the `PAPERUST_*_DIR` test-data directories.

## Test data

The tests are unit tests in `src/`; many follow the C++ unit tests of
[PapyriX](https://github.com/bigbag/papyrix-reader) for the same code (touch transform, battery,
board selection, firmware updater). The tests of the chip drivers, with the frozen
BQ27220 design-capacity writes, moved with them to paperust-drivers.

`firmware::tests::real_images_when_present` also checks real firmware images when they exist:
those in `out/fw` of this repository (`just fw`), and any listed in `PAPERUST_FW_IMAGES`.

## Paperust dependencies

[paperust-drivers](https://github.com/paperust/paperust-drivers).

Used by [paperust-gfx](../paperust-gfx), [paperust-ui](../paperust-ui),
[paperust-app](../paperust-app), [paperust-runtime](../paperust-runtime), the firmware (`firmware/paperust-fw`) and the simulator
(`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Installing: image checks](https://paperust-site.paperust.workers.dev/guides/installing/#image-checks)
- [Clock](https://paperust-site.paperust.workers.dev/guides/clock/)
- [Front light](https://paperust-site.paperust.workers.dev/guides/front-light/)
- [Supported devices](https://paperust-site.paperust.workers.dev/#supported-devices)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE).
