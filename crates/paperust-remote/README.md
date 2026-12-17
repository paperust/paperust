# paperust-remote

The remote image of the reader: the device driven and mirrored from a browser or a test.

A product crate of [Paperust](https://github.com/paperust/paperust). The remote image is the
same firmware built with the Cargo feature `remote` (design: [docs/REMOTE.md](../../docs/REMOTE.md));
this crate holds everything of it that is not specific to a chip, so that it is tested on the PC
and runs in the simulator as on the device.

## Features

- `Remote`, a `paperust_runtime::Host` that wraps the board's in remote mode: every frame goes
  to the board and to the `Mirror`; input from the network (`State::inject`) is given to the
  application after the board's own; the application is idle once the board was asked to rest
  after the last injected event; there is no auto-sleep (`Host::keeps_awake`), and the sleep of
  the application is emulated, the radio on, until a long press of Power restarts the device
  (a real sleep only at a critical battery, 3 % or less on battery). The progress of a firmware
  update goes through the mirror too.
- The link of the image is held: joining its network or its hotspot succeeds at once, any other
  fails, a scan gives the networks heard when the link came up, and `Stop` goes to the board,
  which stops the services and keeps the link.
- `Mirror`: the frames numbered, the last one kept as the panel was given it, with the grayscale
  planes it asked for. `Profile::Full` keeps them as they are; `Profile::Lite` (the ESP32-C3)
  keeps them in PackBits, at most the room of one plane, and only while a client watches.
- `script`: the language of input of the simulator's `--script`, moved here so that the remote
  API takes the same steps: the seven buttons (`up`, `power-hold`, `down-repeat:3`), taps in
  portrait screen coordinates and swipes.
- `encode`: a kept frame as raw planes, PackBits (`rle`), PNG or PGM, the last two as the reader
  holds the screen, streamed row by row; the PNG is made of stored deflate blocks, so no
  compressor runs on the device.

## Limits and security

- At most `MAX_QUEUED` (64) input events wait; a script with steps that are not input of the
  device (`idle`, `wait`, `restart`) is refused, and so are taps and swipes on a board without a
  touch screen.
- No `unsafe` code (`unsafe_code = "forbid"` in `[workspace.lints.rust]`).

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check       # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-remote   # this crate only
```

The tests run the real loop of paperust-runtime over the remote layer on a fake board with a
shell on a card in a temporary folder: frames reach the board and the mirror, the board's input
goes first, idle, refused input, emulated and real sleep, the link held, the progress of an
update. The PNG is read back with its CRCs checked and its zlib stream inflated by
`miniz_oxide`.

## Paperust dependencies

In this repository: [paperust-app](../paperust-app), [paperust-runtime](../paperust-runtime),
[paperust-gfx](../paperust-gfx), [paperust-hal](../paperust-hal),
[paperust-platform](../paperust-platform); [paperust-builtin-fonts](../paperust-builtin-fonts)
for the tests. Libraries of their own repositories:
[paperust-epd](https://github.com/paperust/paperust-epd) (`FrameRef`, the planes of a grayscale
frame), [paperust-net](https://github.com/paperust/paperust-net) (`BodyStream`).

Used by the simulator (`bins/paperust-sim`) and, with the feature `remote`, the firmware.

## Documentation

- [Design of the remote image](../../docs/REMOTE.md)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option.
