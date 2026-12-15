# paperust-platform

Contracts shared by the simulator and the firmware: boards, display, input, touch, battery, RTC, front light and the firmware image check.

The hardware-independent layer of [Paperust](https://github.com/paperust/paperust), the firmware
for Xteink e-paper readers: the types and traits the application needs from a board, and the
hardware logic that can run without ESP-IDF (register protocols of the I2C chips, button and
touch recognition, board selection, firmware image checks), so that it is tested on a PC. The
ESP-IDF firmware and the PC simulator implement its traits and feed it pin levels, register
reads and the time; paperust-gfx, paperust-ui and paperust-app use its types.

## Features

- `Board` (`X4Pro`, `X4`, `X3`): panel size, touch and front light, the name on the command line,
  and the firmware tag (`x4pro`, or `xteink_c3` for the one image of the X3 and X4).
- `Framebuffer`: one bit per pixel in the panel's native layout, most significant bit first, rows
  padded to whole bytes, a cleared bit black; `set`, `get`, `clear`, `invert` and `to_pgm`.
  The `Display` trait (a framebuffer and `refresh` with a `RefreshMode`), the `Clock` trait
  (milliseconds since boot) and a bring-up test card (`testcard::draw`).
- Input: `Button` (Up, Down, Power, Back, Confirm, Left, Right) and `ButtonTracker`, which turns
  sampled button states into `InputEvent`s: press, long press, release, and repeats of a held
  arrow button every `REPEAT_MS` (150 ms). `suppress_until_release` ignores a button held at
  start until it is released.
- Touch (X4 Pro): the GT911 controller (`Gt911` over a `RegisterBus`, `decode_gt911_frame`), the
  mapping of its coordinates to the panel (`TouchConfig::X4PRO`), and `TouchTracker`, which turns
  readings into `InputEvent::Tap` and `InputEvent::Swipe` and the touch key below the screen into
  a press of Back.
- Battery:
  - `battery::Cw2017`: the CW2017 gauge of the X4 Pro over a `GaugeBus`; its battery profile is
    written only with `allow_configuration`.
  - `xteink_c3_power::Bq27220`: the BQ27220 gauge of the X3, with the design-capacity load
    (`DesignCapacityLoad`, `X3_DESIGN_CAPACITY_MAH` = 650).
  - `xteink_c3_power::AdcBattery`: the X4 battery voltage on the ADC, smoothed by a
    `RetainedEstimate` kept across deep sleep.
  - `external_power` and `gpio13_high_in_sleep`: the power signs and the sleep pin level of the C3
    boards.
- Real-time clocks: `rtc::DateTime` with Unix-time conversions, the `Rtc` trait, `Bm8563`
  (X4 Pro) and `Ds3231` (X3) over an `RtcBus`.
- Front light (X4 Pro): `frontlight::duties` maps brightness and warmth (percent) to the duties of
  the cool and warm LED strings (`PWM_HZ` = 10 kHz, `RESOLUTION_BITS` = 10); `Output` fades
  between levels over `FADE_MS` (500 ms).
- The ESP32-C3 boards (`xteink_c3`): the buttons on two ADC resistor ladders and their debounce,
  and the choice between X3 and X4 at start from the stored override and cache, an I2C probe
  (BQ27220, DS3231, QMI8658) and what the panel looks like. The NVS namespace and keys are those
  of PapyriX (`papyrix_hw`), so both firmwares keep the same choice.
- Firmware updates (`firmware`): `verify_image` checks an ESP-IDF application image read from any
  `Read`: size, magic byte, chip ID, segment layout, checksum, appended SHA-256 and the board tag
  `PAPYRIX-BOARD-V1:<tag>;`, which PapyriX checks the same way. `write_update` verifies the image
  while writing the same bytes to an `UpdateSlot` and activates the slot only if all of it passed.

## Limits and security

- Firmware images are untrusted input. They are read in 4 KB chunks and hashed by a streaming
  SHA-256 that keeps one 64-byte block, so memory stays bounded for any image size. Sizes run from
  `MIN_IMAGE_SIZE` (64 KiB) to the slot size `APP_SLOT_SIZE` (`0x640000`); every segment length is
  checked against the declared file size, and a reader that yields more or less than that size is
  rejected. Rules are capped at 4 GB, so no offset sum can overflow.
- The board tag is optional, as in PapyriX, but a tag for another board, a malformed or
  unterminated tag, a tag split across segments, or two tags reject the image. A test flips
  random bytes of an image 200 times and checks that each flip is rejected and that truncated
  copies do not panic.
- On any failure `write_update` aborts the slot, and the boot slot stays unchanged.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std` and has no dependencies.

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
println!("{} segments, SHA-256 appended: {}", info.segments, info.sha256_appended);
```

## Building and testing

All tools come from the Nix dev shell (`flake.nix`); the C++ oracle runs in Docker.

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests
nix develop -c just test    # tests only
just oracle                 # BQ27220 writes of the C++ code -> out/oracle/bq27220.txt (Docker)
```

The crate depends on no other Paperust repository and builds on its own, without the sibling
checkouts. If the shared Cargo configuration is installed as `.cargo/config.toml` in the parent
directory, Cargo loads its patches, so the other library checkouts must then be present; see
[Development setup](https://github.com/paperust/paperust#development-setup) and
[Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories).
The tests read none of the `PAPERUST_*_DIR` test-data directories.

CI (`.github/workflows/check.yaml`) runs `nix develop -c just check` on a checkout of this
repository alone, without sibling checkouts.

## Test data and oracles

The tests are unit tests in `src/`; many follow the C++ unit tests of
[PapyriX](https://github.com/bigbag/papyrix-reader) for the same code (touch transform, CW2017,
RTC, battery, board selection, firmware updater).

The BQ27220 design-capacity load is compared with the C++ code. `just oracle` (command `bq27220`)
builds `tools/oracle/bq27220`, which runs the C++ load on the gauge model of its unit test, in a
Linux container (`docker/oracle.Dockerfile`) against a `papyrix-reader` checkout next to this
repository, or the one in `PAPYRIX_CPP`. It writes the register writes of each scenario to
`out/oracle/bq27220.txt`. That file is not committed (`out/` is ignored): its lines are copied
into the `ORACLE_*` constants of the `xteink_c3_power` tests, which compare them with the writes
of `DesignCapacityLoad` on the same model.

`firmware::tests::real_images_when_present` also checks real firmware images when they exist:
those in `out/fw` of a paperust checkout next to this one (`just fw` there), and any listed in
`PAPERUST_FW_IMAGES`.

## Paperust dependencies

None.

Used by [paperust-gfx](https://github.com/paperust/paperust-gfx),
[paperust-ui](https://github.com/paperust/paperust-ui),
[paperust-app](https://github.com/paperust/paperust-app), and in
[paperust](https://github.com/paperust/paperust) by the firmware (`firmware/paperust-fw`) and the
simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Verification: oracles](https://paperust-site.paperust.workers.dev/developers/verification/#oracles)
- [Installing: image checks](https://paperust-site.paperust.workers.dev/guides/installing/#image-checks)
- [Clock](https://paperust-site.paperust.workers.dev/guides/clock/)
- [Front light](https://paperust-site.paperust.workers.dev/guides/front-light/)
- [Supported devices](https://paperust-site.paperust.workers.dev/#supported-devices)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](NOTICE).
