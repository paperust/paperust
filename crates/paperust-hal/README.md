# paperust-hal

Hardware traits the application, the firmware and the simulator share: the clock, the card storage and the panel refresh mode.

The hardware abstraction layer of [Paperust](https://github.com/paperust/paperust), an
independent firmware for Xteink e-paper readers: the traits the application and its hosts use for
hardware, so that the same code runs on the ESP-IDF firmware and in the PC simulator. The board
facts, input decoding, the chip protocols and the firmware image rules (with `UpdateSlot`, the
slot an update is written to) stay in [paperust-platform](../paperust-platform); the panel drivers are in
[paperust-epd](https://github.com/paperust/paperust-epd).

## Features

- `RefreshMode` (`Full`, `Half`, `Fast`): the refresh mode of paperust-epd, re-exported, so that
  the application, the simulator and the panel drivers share one type.
- `Clock`: monotonic milliseconds since boot. `std::time::Instant` implements it, counting from
  that instant; the firmware takes one at boot.
- `Rng`: a source of random bytes for secrets and tokens (the hotspot password, the access
  codes), given to `Shell::set_random`. The firmware implements it over `esp_fill_random`
  (`HardwareRng` in its `esp_sys_ext`), `SystemRng` over the operating system's generator
  (`getrandom`) for the simulator and tests, and any closure that fills a slice is one too. The
  hardware generator of the ESP32 family is truly random only while the radio is on (the
  bootloader's entropy source is off once the application runs), so secrets are drawn then.
- `storage::Storage`: the card the application keeps its files on, passed to `Shell::new`.
  Paths are absolute, under the mount point. The operations of a file system (`open`, `create`
  with `WriteFile::sync`, `metadata`, `list`, `create_dir_all`, `rename`, `remove_file`,
  `remove_dir`), and on top of them, the same for every card:
  - `write_durable`: the new content goes to `<name>.tmp`, flushed with fsync; the old file is
    moved to `<name>.bak`, the new one renamed into place, the backup removed. FAT cannot rename
    over a file, so for a moment there is no file under the name: a power loss then leaves the
    complete backup. A failed write leaves the old file and tries to remove the temporary file;
  - `open_durable` and `read_durable_to_string`: the file or, when it is missing, its backup;
  - `remove_durable`: the backup, the temporary file and the file, in that order.

  `open_std` and `create_std` give a `std::fs::File` where the storage has one (`StdStorage`),
  `None` elsewhere: for code the image already holds for `File`, such as the image converter
  of paperust-image, so that it is not built a second time for a boxed file.
- `storage::StdStorage`: `std::fs`, the SD card under the VFS of ESP-IDF on the device, a folder
  of the PC in the simulator.
- `storage::MemoryStorage`: a card in memory for tests, with the rules of FAT that
  `write_durable` meets (a rename does not replace a file, a file needs its folder). It counts
  the operations that change the card and can fail one of them (`fail_after`), cut the power
  before one (`cut_power_after`, `restore_power`: every later operation fails and the files lose
  what was written since their last sync) or fill the card (`set_free_space`).

## Limits and security

- `SystemRng` panics if the system's generator fails, rather than give a guessable secret; no
  supported system has one that can fail.
- `Clock` has no state and allocates nothing. `Clock::now_ms` of an `Instant` saturates at
  `u64::MAX`.
- `Storage::open` and `Storage::create` return a boxed file: one small allocation per file
  opened, none per read or write. `list` gives the entries to a callback, so a folder is not
  collected into memory; `StdStorage` takes the kind of an entry from the folder itself, without
  another look-up on FAT.
- A `Storage` is `Send + Sync`: the reader's layout thread reads pattern files through the one the
  application holds. `MemoryStorage` locks its card for each operation and keeps every file twice (as written and as
  last synced); it is meant for tests.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std`.

## Usage

```rust,ignore
use std::time::Instant;

use paperust_app::{Action, Effect, Step};
use paperust_hal::{Clock, RefreshMode};

let boot = Instant::now();
let effects = shell.step(&mut renderer, Step::Input { event, now_ms: boot.now_ms() });
if effects.contains(&Effect::Show(Action::Refresh(RefreshMode::Full))) {
    // A full refresh clears the ghosting.
}
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-hal  # this crate only
```

The tests read no test data. The storage tests write in a temporary folder (`StdStorage`) and
on a `MemoryStorage` that fails or loses its power at every operation of a durable write in
turn: what reads back is always the old content or the new one, and the next write works.

## Paperust dependencies

[paperust-epd](https://github.com/paperust/paperust-epd), for `RefreshMode`; `getrandom` for
`SystemRng`.

Used by [paperust-app](../paperust-app), [paperust-runtime](../paperust-runtime), the
firmware (`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture review](../../docs/ARCHITECTURE_REVIEW.md), P3, P4 and D7

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option.
