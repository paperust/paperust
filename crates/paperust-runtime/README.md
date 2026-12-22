# paperust-runtime

The loop of the reader over a `Host` trait: one loop for the firmware of both chips and the simulator.

The runtime of [Paperust](https://github.com/paperust/paperust), an independent firmware for
Xteink e-paper readers. Pass after pass, it gives the application (`Shell` of
[paperust-app](../paperust-app)) the input, the time and the news of the radio, and carries out
the `Effect`s it returns on a `Host`: the panel, the front light, the radio, the firmware update
and sleep. The firmware of the X4 Pro (ESP32-S3), the firmware of the X3 and X4 (ESP32-C3) and
the PC simulator implement `Host`; the order of the panel calls, the sleep sequence and the
radio rules are written once, here, and tested on the PC.

## Features

- `Runtime::run`: the loop of the firmware, which never returns. Each pass (`Runtime::pass`):
  the host's own work (`Host::pass`), the radio, the battery and the clock (`Host::power`, with
  the clock tick while the clock shows), every input event that waits (`Host::next_event`), the
  auto-sleep, and a rest (`Host::rest`) when there was no input and no work in idle time.
  `Host::keeps_awake` turns the auto-sleep off (the remote image, driven over the network);
  holding Power still sleeps.
- An input event (`Runtime::handle`): the application's request to the radio goes first, then
  the screens the radio's news drew (once, with the strongest refresh any of them asked for),
  then the event's own frame, then the long work it announced with its progress, then a
  firmware update it asked for (`Host::ota`, with the progress on the screen, and
  `Host::restart` after a written image).
- The host hears the local time of the zone of the settings after each look at the clock
  (`Host::local_time`, for the time stamps of its files) and the screen on top after the first
  screen, every input event and every pass (`Host::screen`). `HeapMarks` keeps the least free
  heap of each screen for a host that measures it (the ESP32-C3).
- Frames: the front light gets `Shell::front_light` before every frame but the sleep screen
  (`Screen::light`); a page with anti-aliased text goes to a panel with grayscale waveforms as
  `FrameRef::Gray4` of paperust-epd, its planes drawn by the application when the panel asks
  for them, to any other panel as `FrameRef::Mono` (`Screen::grayscale`, `Screen::show`). The light
  goes off (or starts its fade to off) when the shell falls asleep, before the sleep screen is
  drawn. After the sleep screen, `Host::sleep`, with the clock for a timer wake only when the
  screen was shown.
- The dark theme (`Shell::inverted`): the frame is inverted in the framebuffer on its way to
  the panel and inverted back after it, so the application keeps drawing black on white and
  every host gets the same frame; a page with anti-aliased text then goes black and white,
  since the grayscale waveforms only lighten black. The sleep screen is never inverted.
- The radio: every request of the application, then at most `MAX_NET_EVENTS` (8) pieces of news
  a pass (`Host::radio`, `Host::radio_news`), then the web server (`Host::serve`).
  `Host::radio_demand` before and after lets a host start its radio driver only when it is
  needed (the ESP32-C3). The book the application closed for the radio
  (`Shell::resume_pending`) opens again only once `Host::radio_released` reports the driver
  gone; until then `Runtime::pass` retries each pass and reads no input.
- `Runtime::into_parts` gives the host, the application and the renderer back: the remote image
  takes them apart after the update at start, to bring its link up or to run display mode.
- The simulator, which a script drives instead of time, calls the parts of a pass itself:
  `Runtime::start`, `Runtime::handle`, `Runtime::drive_radio`, `Runtime::clock`,
  `Runtime::auto_sleep`.

`Screen` is the part of `Host` a frame needs (the panel and the front light): every host is
one, and the progress of an update is drawn on the `Screen` that `Host::ota` hands back, so that a
host that decorates another (the remote image) can stand in front of the panel during the update
too. A host hands back `&mut &mut *self` (`Screen` is implemented for `&mut S`): the
`dyn Screen` is then made for a reference, and the drop glue of a board the firmware never drops
stays out of the image.

`Host` is here rather than in [paperust-hal](../paperust-hal): it speaks the application's
types (`NetRequest`, `NetEvent`, `Light`, `ClockFrame`, `FirmwareResult`), and hal sits below the
application. Its clock is hal's `Clock`.

## Limits and security

- The loop takes no time of its own: it polls the input (`Host::next_event` does not wait) and
  rests through the host. Waiting for an event with a deadline, for light sleep, is step 1 of
  stage 4 of the architecture review (P1).
- Radio news is bounded per pass; requests of the application are not, as each one replaces the
  one before.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`). The crate builds on
  `std` and logs through `log` (the auto-sleep).

## Usage

```rust,ignore
use paperust_runtime::Runtime;

// The board: the panel, the light, the input thread's channel, the radio, sleep.
let board = host::X4Pro { panel, bus, front_light, events /* ... */ };
let mut runtime = Runtime::new(board, shell, renderer);
runtime.start();
runtime.run()
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check       # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-runtime  # this crate only
```

The tests run the loop on a scripted host (events and news go in, the calls on the host are
recorded) with a shell on a card in a temporary folder: a page turn, the grayscale path, the
dark theme, the front light, the auto-sleep (and none on a host that keeps the device awake)
and the sleep with the clock, the clock on external power, a request
to the radio and the bound on news, and an update from the settings.

## Paperust dependencies

In this repository: [paperust-app](../paperust-app), [paperust-gfx](../paperust-gfx),
[paperust-hal](../paperust-hal), [paperust-platform](../paperust-platform) (`InputEvent`);
[paperust-builtin-fonts](../paperust-builtin-fonts) for the tests. Library of its own
repository: [paperust-epd](https://github.com/paperust/paperust-epd) (`FrameRef`, `PanelError`,
the planes of a grayscale frame).

Used by the firmware (`firmware/paperust-fw`) and the simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture review](../../docs/ARCHITECTURE_REVIEW.md), D3

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option.
