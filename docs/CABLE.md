# Paperust over the cable: a device checked from a computer

A separate "test" image of the firmware, built with the Cargo feature `cable`, lets a script on a
computer drive a device over its USB cable: press its buttons, read its frames, put files on its
card, let it sleep and wake, and read its log, all over the one port. The simulator runs the same
image (`--cable`), so the same scenario runs on both and the frames are compared.

State: the ten scenarios pass on an X4 Pro (2026-12-25): the frames are those of the simulator to
the pixel, through restarts and sleeps. Not yet run on an X3 or X4. What the runs found, none of
which the simulator can show:

- The main task had 20 KB of stack and needed 21 KB to open any EPUB for the first time, 25 KB with
  a baseline JPEG in it and 32 KB with a progressive one (25 KB since its tables are built on the
  heap), beside the 8 KB that the frame of `main` kept.
  The device restarted. `main` now leaves the stack before the reader runs, and the stack is 40 KB on
  the X4 Pro and 28 KB on the X3 and X4, where it is not measured.
- Up to one start in ten ended in a panic of the input thread (`LoadProhibited`), and the device
  started again by itself. The Xtensa compiler realigns a stack with an `add` where it needs `movsp`
  ([espressif/llvm-project#140](https://github.com/espressif/llvm-project/issues/140)): an interrupt
  at that moment leaves the caller, here of `mpsc::channel`, with a wrong stack pointer. The build
  lowers the alignment that calls for it and checks the image (`tools/stackalign`).
- The thread that lays books out had 20 KB of stack, and a chapter with PNG pictures left 508 bytes
  of it. It has 28 KB now.
- A chapter of 100 MiB of blanks (`hostile/bomb.epub`) kept the reader without an answer for more
  than 100 seconds. A document of an EPUB past 16 MiB is no longer read.
- `DirEntry::file_type` tells neither files nor folders on the device, so the library showed no
  folder and the fonts of the card were not found. `clippy.toml` forbids it.

Over Wi-Fi, by hand with the same client, an X4 Pro also passed the scan, a saved network, the
hotspot (nothing joined it), the web server (3 MB there and back), LocalSend over HTTP and HTTPS
(sent by `curl`), a printed page, the time from NTP, and Project Gutenberg over HTTPS with two
downloaded books. The release 0.1.0 installed from `/firmware.bin` and from GitHub, and a reset in
the middle of the writing left the running firmware as it was. Not tried: Calibre, printing from
macOS or iOS themselves.

These runs found two more defects:

- The catalog needs all the root certificates of ESP-IDF: the common ones leave out that of Project
  Gutenberg.
- Two of three updates restarted the device in the middle of the writing. The erase of the flash
  held up the I2C bus for longer than its timeout of 10 ms (38 times in one update), and the reset
  of the bus by ESP-IDF can then hang in an interrupt. The timeout is 1 s now (`src/i2c.rs`), and none expired.

## Why not the remote image

The remote image ([REMOTE.md](REMOTE.md)) is driven over Wi-Fi. It holds its link for its whole
life, so the Wi-Fi screens, the memory of the radio and the sleep of the device are not those of the
normal image, and on the X3 and X4 it has no reader at all. The test image leaves all of that to the
application:

| | Remote image | Test image |
| --- | --- | --- |
| Driven over | Wi-Fi, HTTP with a code | the USB cable, no code |
| Wi-Fi of the application | answered by the image | its own |
| Sleep | emulated | real; a timer wakes the device |
| The reader on X3 and X4 | no | yes |
| Card | the whole card | the folder `/paperust-test` alone |
| Memory it takes | the server, the mirror | about 8 KB of buffers and a stack, and the mirror |

Whoever holds the cable can write the flash too, so the test image asks for no code. The normal and
the remote images hold none of it: `just fw` looks for the name of the protocol
(`paperust-cable-protocol`).

## Parts

| Place | What |
| --- | --- |
| `crates/paperust-remote/src/cable.rs` | `Cable<H>`, a `Host` around the board's: the protocol, the files, the input queue; the mirror and the input script are those of the remote image |
| `firmware/paperust-fw/src/cable.rs` | the USB Serial/JTAG driver under the console, the thread that reads lines, the wake-up timer, the folder of the card |
| `bins/paperust-sim/src/cable.rs` | `--cable`: the same on the standard streams |
| `tools/cable/paperust_cable.py` | the client (the standard library only) |
| `tools/cable/check.py` | the scenario `basics` and the comparison of frames |
| `tools/cable/features.py` | the other scenarios, one for each group of features |

The reader of the test image takes `/paperust-test` for its card, and no request leaves it. The
books, the settings and the saved networks on the card stay as they are. The test image is
`paperust-<board tag>` like any other, with the version `<version>+cable`, so an update leaves it.

## Using it

```sh
just cable-check x4pro                             # the scenario on the simulator
just fw-cable x4pro                                # the image -> out/fw/paperust-x4pro-cable.bin
just backup-flash ~/x4pro-flash.bin                # once, before the first write
just flash-app1 x4pro-cable                        # into the spare slot, and boot it
just cable-check x4pro /dev/cu.usbmodem1101        # on the device and the simulator, compared
just boot-app0                                     # back to the firmware in app0
```

`PAPERUST_PORT` names the port for esptool. Only one program can use the port at a time.
`cable-check` leaves the frames in `out/cable/<scenario>/sim` and `out/cable/<scenario>/device`, and
the log of the device beside them in `device.log`. It fails when a step ends on another screen, a
frame differs in one pixel, a file the reader made differs, the log shows a panic or a watchdog, or
less than 2 KB of the stack of the main task or of a thread was left unused.

`--scenario` takes names with commas between them, or `all` (some 10 minutes on a device):
`just cable-check x4pro /dev/cu.usbmodem1101 --scenario search,game`. Without it `basics` runs.

| Scenario | What |
| --- | --- |
| `basics` | settings, the library, an EPUB and a text, a restart and a sleep |
| `formats` | a book of every format |
| `hostile` | damaged and hostile books |
| `archive` | a zip archive opened as a folder |
| `looks` | font sizes, smoothing, the four orientations, the dark theme, a font from the card, Russian |
| `functions` | notes, links and the way back, bookmarks, `Go to`, statistics |
| `search` | a word typed on the keyboard, its matches |
| `sleeps` | the picture and the cover made for the sleep screen |
| `imports` | the settings of PapyriX at the first start |
| `game` | 2048 opens (its tiles are random and are not compared) |

The books and pictures come from the checkouts of `paperust-formats` and `paperust-image` beside this
repository. Every run empties the test card.

## The protocol

A line `@ID VERB ARGUMENTS*CRC` is a request. The answer is any number of `@ID data ...*CRC` lines
and one `@ID ok ...*CRC` or `@ID error WHY*CRC`. The CRC-32 (that of zlib, eight hexadecimal digits)
covers the text between `@` and `*`. Every other line is the log. A request line is at most 2,048
bytes. A damaged line gets no answer: the client asks again under the same id, and a request already
carried out is answered again without being carried out twice. One request at a time.

Paths are absolute on the test card and in base64, as are names and data.

| Request | Answer |
| --- | --- |
| `hello` | `paperust-cable-protocol 1` |
| `status` | JSON: `screen`, and `status` as `/api/status` of the remote image: heap, the least free stack of the main task, battery, light, frame |
| `input SCRIPT` | the events queued; the script of the simulator's `--script` (`down`, `power-hold`, `tap:X:Y`, `swipe-left`) |
| `idle MS` | once the reader took all input and has nothing left to do: the frame number and the screen; `error busy` after `MS` |
| `watch` | the X3 and X4 keep a copy of the frames of the next 10 minutes |
| `frame` | pieces `OFFSET BASE64` of the frame in PackBits, then its number, width, height, gray, length, CRC, refresh, orientation |
| `pretend PERCENT\|none [UTC]`, `pretend no` | the battery and the time the application is told, on battery, so that frames do not depend on them; the end of it |
| `awake 0\|1` | whether the auto-sleep is held off, as it is from a start on |
| `wake SECONDS` | the timer that ends the next sleeps (10 s from a start on); 0: only Power does |
| `restart` | `ok`, then a new start |
| `clear` | `ok`, then a new start with an empty test card: FAT does not delete a file while it is open |
| `list FOLDER` | `f\|d SIZE NAME` for each name, then their number |
| `get PATH OFFSET` | up to 32 pieces `OFFSET BASE64`, then the size of the file |
| `put PATH`, `piece OFFSET BASE64`, `end` | a file, 768 bytes a piece; `end` gives its size |
| `remove PATH` | a file, or a folder with all in it |

Before a sleep the device writes `@- sleep SECONDS CLOCK*CRC`; its USB port then goes until the timer
wakes it. With the timer on, the clock on battery is not kept through the sleep, because its own timer
would put the device back to sleep every minute; `wake 0` leaves the sleep as in the normal image.
After every start `pretend`, `awake` and `wake` are back at their defaults.

## Limits

- The input goes in after the buttons and the touch controller: their drivers, the wake by Power and
  what the panel really shows need a person.
- The frame is the one handed to the panel driver, not a picture of the panel.
- The memory of the X3 and X4 is smaller by the test image's own buffers; the marks of the heap are
  to be read with that in mind.
