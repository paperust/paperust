# paperust-platform

Hardware-independent platform contracts shared by the simulator and the firmware of the [Paperust]
e-reader: what the application logic needs from a board, without ESP-IDF.

## Features

- Boards (Xteink X4 Pro, X4, X3), the display and the one-bit framebuffer, the test card.
- Buttons with held and repeated presses, the touch screen, the battery gauges (CW2017, BQ27220 of
  the X3), the real-time clock, the front light, the power signs of the C3 boards.
- Checks of firmware images before an update (format, SHA-256, board tag) and their writes to the
  other OTA slot.

The crate builds on `std` and has no `unsafe` code (`unsafe_code = "forbid"`).

## Dependencies

No other Paperust repository.

## Checked against PapyriX code

| Golden | Produced by | Compared in |
|---|---|---|
| `out/oracle/bq27220.txt` | the BQ27220 design-capacity load of the C++ firmware on the gauge model of its unit test (`tools/oracle/bq27220`) | the `xteink_c3_power` tests (expectations written from it) |

Goldens are generated, never edited by hand: `just oracle` builds the program in `tools/oracle`
against the C++ sources of [papyrix-reader][PapyriX] (next to this repository, or `PAPYRIX_CPP`) in
a Linux container (`docker/oracle.Dockerfile`) and rewrites them.

A firmware test checks the images in `out/fw` of the paperust checkout next to this one when they
exist (`just fw` there), and any image listed in `PAPERUST_FW_IMAGES`.

## Development

```sh
nix develop -c just check   # fmt, clippy -D warnings, tests
just oracle                 # BQ27220 writes of the C++ code -> out/oracle/bq27220.txt (Docker)
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT)
at your option. It contains code derived from the PapyriX firmware (MIT, Copyright (c) 2026 Pavel
Liashkov); see [NOTICE](NOTICE).

[PapyriX]: https://github.com/bigbag/papyrix-reader
[Paperust]: https://github.com/paperust/paperust
