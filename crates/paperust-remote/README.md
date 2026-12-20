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
  planes it asked for. The board's memory profile (`Profile` of paperust-platform) decides:
  `Profile::Full` keeps them as they are; `Profile::Lite` (the ESP32-C3, and display mode of the
  simulator's X3 and X4; remote mode in the simulator is always `Full`, as no device runs it on
  `Lite`) keeps them in PackBits, at most the room of one plane (the copy of the grayscale planes
  stops as soon as they would not fit), and only while a client watches.
- `script`: the language of input of the simulator's `--script`, moved here so that the remote
  API takes the same steps: the seven buttons (`up`, `power-hold`, `down-repeat:3`), taps in
  portrait screen coordinates and swipes.
- `encode`: a kept frame as raw planes, PackBits (`rle`), PNG or PGM, the last two as the reader
  holds the screen, streamed row by row; the PNG is made of stored deflate blocks, so no
  compressor runs on the device. Every format is sent from the kept frame itself, without a
  copy; a frame kept in PackBits goes out as it is or raw (decoded as it is sent), and PNG or
  PGM of it are refused (415).
- Input scripts are bounded: a repeat is at most `script::MAX_REPEAT` (1000), and the remote
  API parses at most the room left in its queue.

- `Server`, the remote API on port `REMOTE_PORT` (8080; the web file manager keeps port 80),
  polled from the loop (`Host::pass`, `Host::serve`, `Host::rest`): `GET /api/status`,
  `GET /api/frame?format=png|raw|rle|pgm&after=N&wait=MS`, `POST /api/input` (`events=` in the
  script language), `GET /api/idle?wait=MS`, `POST /api/wake`, `POST /api/mode`,
  `POST /api/restart` (docs/REMOTE.md, section 7, has the answers). A request that waits for the
  next frame or for idle is parked and answered when it comes, or with 204 when its time is up.
- `Display`, the loop of display mode over the board's `Host`, without the application: the
  status screen first (the address, the access code, the link, the hotspot password), then the
  frames clients send with `POST /api/display` (the multipart file field `frame`, raw or
  PackBits, mono or the three planes of four grays; `refresh=full|half|fast`). A mono frame
  goes straight into the one framebuffer as it arrives; the planes of a gray frame wait in a
  `PlaneStore` (`MemoryPlanes`, or `CardPlanes`, two files on the card of the C3 taking turns)
  and are read back one by one as the panel asks; a frame replaces the one shown only once it
  is complete and checked. Power shows the status screen (on the X4 Pro the frame
  comes back after 10 s), holding Power starts the reader (remote mode, after a restart),
  holding Up on the status screen makes a new access code; `GET /api/events?after=N&wait=MS`
  tells clients every button. At a critical battery it sleeps. An image with display mode only
  (`Facts::remote_mode` false, the C3) refuses `POST /api/mode mode=remote` with 409 and shows
  the status screen when Power is held; `/api/status` lists the `modes` it has.
- `display::draw_status`, the status screen, also drawn by the firmware while its link comes up
  (with `State::notice`, why there is no network yet) and, in remote mode, before the reader
  starts.
- A new address of the link (`Facts::address`, a new DHCP lease on the device) moves the link
  of the status and the names the server accepts (`Server::set_hosts`) to it.
- `API` (`paperust-remote-api`), the `api` field of `/api/status`: `just fw` checks that no normal
  image contains it.
- The page at `/` (`assets/remote.html`, gzipped by `build.rs` and named by a hash for
  `If-None-Match`): it asks for the access code, mirrors the screen (long polls of the PackBits
  frame), sends buttons (a click, a long press when held or with Shift, the keyboard), taps and
  swipes on the screen, switches the mode and restarts. In display mode it scales and dithers a
  picture (black and white or four grays, Floyd-Steinberg or a threshold), packs it into the
  panel's planes and sends it, and lists the buttons pressed on the device.
- `config::ConfigFile`, `remote.txt` in the data folder: the mode of the next start, the access
  code (random at the first start, then kept; `new_code` makes another) and the hotspot rule
  (`auto`, `always`, `never`).

## Limits and security

- At most `MAX_QUEUED` (64) input events wait; a script with steps that are not input of the
  device (`idle`, `wait`, `restart`) is refused, and so are taps and swipes on a board without a
  touch screen.
- The API answers only requests with the access code (`paperust_web::access::Gate`, cookie
  `paperust_remote_code` or the `X-Paperust-Code` header), addressed to the device's own names
  (`Host`) and not sent from pages of other origins (`Origin`); after 10 wrong codes it refuses
  everything until a press of Power on the device or a restart. The address and the code are
  checked as soon as the headers are in, so a client without them sends no body. The page signs
  in with a form posted to `/` (a code in the address is ignored), so a page of another origin
  cannot count wrong codes until the gate locks. It has no file and no firmware routes. A
  client gets 2 s to send its request and 2 s to take its answer, plus a second per 64 KiB
  (`paperust_net::http_core::Conn::with_budget`), and a request is at most `READ_CAP` (64 KiB; in display mode the three planes
  of a frame more); at most 4 clients are accepted a poll; a request waits at most `MAX_WAIT`
  (30 s), and only as many as the server was given (503 beyond).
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
update. `src/api_tests.rs` drives every route over real sockets on 127.0.0.1: the code, the
address and the lock, the status, every frame format and the ETag, a wait for the next frame and
for idle, refused input, sleep and wake, the mode kept in `remote.txt`, the C3 mirror.
`src/display_tests.rs` does the same for display mode: the status screen, mono frames raw and
packed, refused frames, gray frames from memory and from a file, the buttons and the events, a
new code and the switch to remote mode, an image with display mode only, and a new address. The PNG
is read back with its CRCs checked and its zlib stream inflated by
`miniz_oxide`.

`fuzz/` is a separate cargo-fuzz workspace with two targets, run by `just fuzz` at the repository
root: `remote_rle`, arbitrary bytes as the PackBits code of an uploaded frame, fed whole and in
pieces (the same bytes), stopped by the size of a frame, and encoded and decoded back; and
`remote_script`, arbitrary bytes as the input script of `POST /api/input`, within a step limit and
without one. The routes themselves parse their requests with the HTTP core of paperust-net,
fuzzed there.

## Paperust dependencies

In this repository: [paperust-app](../paperust-app), [paperust-runtime](../paperust-runtime),
[paperust-builtin-fonts](../paperust-builtin-fonts) (the status screen),
[paperust-gfx](../paperust-gfx), [paperust-hal](../paperust-hal),
[paperust-platform](../paperust-platform). Libraries of their own repositories:
[paperust-epd](https://github.com/paperust/paperust-epd) (`FrameRef`, the planes of a grayscale
frame), [paperust-fonts](https://github.com/paperust/paperust-fonts) (`Style`),
[paperust-net](https://github.com/paperust/paperust-net) (the HTTP core);
[paperust-web](../paperust-web) (the access code gate).

Used by the simulator (`bins/paperust-sim`, `--remote PORT`; `just sim-remote`, and `just
remote-smoke` with the client in `tools/remote`) and by the firmware's remote images (the
feature `remote` of `firmware/paperust-fw`, `just fw-remote`), which add the board, the link at
start and the mDNS name.

## Documentation

- [Design of the remote image](../../docs/REMOTE.md)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option.
