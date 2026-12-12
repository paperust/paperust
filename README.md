# Paperust

Rust port of the [PapyriX](https://github.com/bigbag/papyrix-reader) e-paper reader firmware.
Targets: Xteink X4 Pro (ESP32-S3), then Xteink X3/X4 (ESP32-C3). The same application code runs in
a PC simulator and on the device.

Status: phase 0 of [the plan](docs/PLAN.md) is complete; phase 1 (X4 Pro hardware) is in progress.

## Tooling

Nothing is installed system-wide. You need Nix (with flakes) and Docker.

| Task | Where it runs |
| --- | --- |
| Host build, tests, simulator | Nix dev shell (`flake.nix`) |
| Firmware build | Docker, `espressif/idf-rust` pinned by digest in `justfile` |
| C++ oracles from `papyrix-reader` | Docker, `docker/oracle.Dockerfile` (their CMake files need GNU ld) |
| Flashing and USB log | Host, `esptool` and `espflash` from the Nix shell |

```sh
nix develop            # enter the environment
just check             # fmt, clippy, tests
just sim x4pro --script up,power-hold   # simulator, headless: frames -> out/sim/*.pgm
just sim-window x4pro                  # simulator in a window: arrows, P = Power, Esc
just fw x4pro          # firmware image -> out/fw/paperust-x4pro.bin
```

## Layout

```text
crates/paperust-platform   contracts shared by simulator and firmware: boards, framebuffer, display
crates/paperust-epd        panel bus, panel probe and the UC8279 X4 Pro driver
crates/paperust-text       UTF-8 decoding as in the C++ firmware
crates/paperust-hyphen     hyphenation: explicit hyphens and Liang patterns (assets/hyphenation)
crates/paperust-layout     line breaking, pagination, plain-text parser
crates/paperust-formats    book formats: FB2 (also zipped), Markdown; zip reader
crates/paperust-fonts      .epdfont format and the built-in fonts (assets/fonts)
crates/paperust-gfx        renderer: orientation, text, grayscale planes
crates/paperust-app        the application shared by simulator and firmware: file browser, text reader
bins/paperust-sim          PC simulator
firmware/paperust-fw       ESP-IDF firmware (separate Cargo workspace, built in Docker)
tools/oracle              builds and runs the C++ reference tools
tools/gen_books.py        deterministic reference books -> testdata/books
tools/otadata.py          builds and decodes the OTA boot-slot selector
testdata/golden/pages     page layout produced by the C++ firmware code for testdata/books
docs/                     plan and the firmware update procedure
```

## C++ oracles

The C++ firmware is the reference for layout and UI. Clone `papyrix-reader` next to this
repository, or set `PAPYRIX_CPP`.

```sh
just oracle build                 # reader-test and papyrix-screens
just oracle screens               # 43 UI scenes x 3 profiles -> out/oracle/screens/<profile>/*.pgm
just oracle pages path/to/book    # page dump of one book -> out/oracle/pages/
just oracle golden                # regenerate testdata/golden/pages from testdata/books
just oracle epd-trace             # panel driver and probe traces -> testdata/golden/epd
just oracle gfx                   # built-in fonts -> assets/fonts, reference frames -> testdata/golden/gfx
just oracle hyphen                # hyphenation tries -> assets/hyphenation, reference breaks
just oracle text                  # reference NFC results
just oracle cpp-tests             # the C++ unit tests
```

## Running on a device without replacing the C++ firmware

The Rust image keeps the partition table and the board tag of the C++ firmware. During development
it goes into the spare slot `app1`; the C++ firmware stays in `app0`.

```sh
just fw x4pro
just flash-app1 x4pro    # write to 0x650000 and select app1
just monitor             # USB log
just boot-app0           # back to the C++ firmware
just slot                # show which slot boots next
```

Set `PAPERUST_PORT=/dev/cu.usbmodem101` if the port is not detected.

Экраны и навигация: [docs/NAVIGATION.md](docs/NAVIGATION.md), интерактивная схема — [docs/navigation.html](docs/navigation.html).

Детальный план работ по задачам, пригодный для передачи исполнителям: [docs/TASKS.md](docs/TASKS.md).
