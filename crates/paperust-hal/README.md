# paperust-hal

Hardware traits the application, the firmware and the simulator share: the clock, the update slot and the panel refresh mode.

The hardware abstraction layer of [Paperust](https://github.com/paperust/paperust), an
independent firmware for Xteink e-paper readers: the traits the application and its hosts use for
hardware, so that the same code runs on the ESP-IDF firmware and in the PC simulator. The board
facts, input decoding, the chip protocols and the firmware image rules stay in
[paperust-platform](../paperust-platform); the panel drivers are in
[paperust-epd](https://github.com/paperust/paperust-epd).

## Features

- `RefreshMode` (`Full`, `Half`, `Fast`): the refresh mode of paperust-epd, re-exported, so that
  the application, the simulator and the panel drivers share one type.
- `Clock`: monotonic milliseconds since boot. `std::time::Instant` implements it, counting from
  that instant; the firmware takes one at boot.
- `UpdateSlot`: the spare application slot an update is written to (`write`, `activate`,
  `abort`). The firmware implements it on the ESP-IDF OTA update; `write_update` of
  paperust-platform writes a verified image into it.

## Limits and security

- No state and no allocation. `Clock::now_ms` of an `Instant` saturates at `u64::MAX`.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std`.

## Usage

```rust,ignore
use std::time::Instant;

use paperust_hal::{Clock, RefreshMode};

let boot = Instant::now();
let action = shell.handle(&mut renderer, event, boot.now_ms());
if let Action::Refresh(RefreshMode::Full) = action {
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

The tests read no test data.

## Paperust dependencies

[paperust-epd](https://github.com/paperust/paperust-epd), for `RefreshMode`.

Used by [paperust-platform](../paperust-platform), [paperust-app](../paperust-app), the firmware
(`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture review](../../docs/ARCHITECTURE_REVIEW.md), P3 and P4

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option.
