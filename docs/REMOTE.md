# Paperust remote: the reader controlled from a browser

Design of a separate "remote" image of the firmware, built with the Cargo feature `remote`, for
two uses: the reader as an external e-ink display, and tests on real hardware. Owner's decisions
of 2026-12-17: a separate image, installed and left like any update; the normal image holds none
of its code and opens none of its ports; the first version has a display mode and a remote (test)
mode. Steps 1 to 10 of the plan (section 9) are built: the crate, the routes of both modes, the
page, the simulator's `--remote` and the firmware images (`just fw-remote`; the C3 image has
display mode only), and the fuzz targets of the uploaded frame and the input script (stage 5).
Not yet: the C3 measurement (step 0), the heap scenario, and any check on a device. Where the build departs from the design, the text below says how it
was built.

## 1. Summary

- **One decorator over `Host`.** `Remote<H: Host>` in a new host-tested crate
  `crates/paperust-remote` wraps the board's `Host` (`host::X4Pro`, `host::XteinkC3`,
  `SimBoard`) and is itself a `Host`: it mirrors every `show`, merges injected input into
  `next_event`, keeps the radio link up and serves its HTTP API from `serve`, `pass` and `rest`.
  The runtime gains one defaulted method (`Host::keeps_awake`) and splits the panel and the
  light of `Host` into a supertrait `Screen`; the app does not change.
- **Display mode needs no reader.** It runs a small loop of its own (`paperust_remote::display`)
  over the same board host, without `Shell` and `Runtime`, so that on the C3 the memory of the
  book is free for the uploaded frame. The mode is chosen at start; switching restarts.
- **Long-poll over the existing HTTP core** of paperust-net, extended only generically (a public
  request reader, so that a request can be parked). No WebSocket, no SSE, no worker thread.
- **Frames on the wire** are the panel's own bytes: raw 1 bpp (48,000 B at 800 × 480, 52,272 B at
  792 × 528), PackBits RLE of them for the browser, and a PNG made with stored deflate blocks
  (no compressor state) for humans and test reports.
- **The image is still `paperust-<board tag>`** in its descriptor; it differs by the version
  suffix `+remote` and the file name `paperust-<board tag>-remote.bin`. Both updaters accept it,
  both ways, without a change of `paperust_platform::firmware`.
- **The X4 Pro gets everything; the C3 gets display mode** and a mirror mode that keeps its copy
  of the frame RLE-compressed and only while someone watches. The C3 mirror is gated on the
  device heap measurement that D8 asks for anyway (architecture review, stage 1, step 6).

## 2. Architecture

### 2.1 Where the code lives

| Place | What |
| --- | --- |
| `crates/paperust-remote` (new, product crate, `std`, no ESP-IDF) | `Remote<H>` decorator, mirror capture, the input script grammar, the HTTP routes, the display loop, RLE and PNG writers, the page `assets/remote.html` gzipped by `build.rs` as in `crates/paperust-web/build.rs` |
| `crates/paperust-runtime` | `Host::keeps_awake(&self) -> bool { false }`; `Runtime::auto_sleep` skips `Step::IdleSleep` while it is true |
| `crates/paperust-web` | the code gate (`Access`, `same_secret`, the cookie, `MAX_WRONG_CODES`) moved to a public module `access`, used by both servers |
| paperust-net (sibling repo) | `http::read_request` made public next to `write_response`; reason phrases 202, 204, 409, 413, 415, 429, 503; `Budgeted` moved from `firmware/paperust-fw/src/net.rs` (already the N2 target). General, so D1 holds |
| `firmware/paperust-fw` | feature `remote = ["dep:paperust-remote"]`; glue in `src/remote.rs` behind `cfg(feature = "remote")`: the link at start, the board facts (heap, MAC), the mode switch, called from `main.rs` and `c3/main.rs`; the version macro of `app_desc.rs`; `net::Radio::hold_link` and `Radio::tend`. As built, `Facts` is a struct, not a trait, with `remote_mode: false` on the C3 |
| `bins/paperust-sim` | `--remote PORT`, `--remote-mode`, `--remote-code`: the same decorator over `SimBoard` on 127.0.0.1 |
| `tools/remote/` | `paperust_remote.py` (standard library only) and `example_test.py` |

paperust-remote depends on runtime, app (types, `WifiStore`, `secrets`), platform (`InputEvent`,
`Board`), gfx and builtin-fonts (the status screen), web (`access`), epd (`FrameRef`) and net
(`http`, `mdns`). Nothing in it is ESP-specific: the board-specific facts come in through a
trait `Facts` (board, image name, version, heap and PSRAM free and largest block, MAC suffix).

### 2.2 The decorator in remote mode

`Remote<H>` holds the inner host, the `Mirror`, the input queue, the server and the link policy.
Every `Host` method of `crates/paperust-runtime/src/lib.rs`:

| Method | In `Remote<H>` |
| --- | --- |
| `now_ms`, `grayscale`, `light`, `power`, `radio_news`, `ota`, `restart`, `pass` | forwarded; `light` and `power` are also recorded for `/api/status`; `pass` then polls the server |
| `show` | forwarded, then the frame is captured (2.4) and the frame sequence number grows; waiters on it are answered |
| `next_event` | the inner host's event first (the physical buttons keep working), then the next injected one; a consumed injected event is recorded for the idle state |
| `rest` | polls the server, marks "idle reached" if the queue is empty, then `inner.rest()` (one button sample on the device) |
| `radio_demand` | forwarded with `wanted = true`, so the C3 never drops its driver (`c3/host.rs:158`) |
| `radio_released` | not forwarded: true, so the book closed for the radio does not wait for the driver kept |
| `radio` | the link policy (2.3), then forwarded for what remains |
| `serve` | `inner.serve(app)` (the file manager on port 80 when the app serves), then the remote server |
| `sleep` | emulated: records "asleep", keeps the radio, does not call `inner.sleep` (it never returns on the device); a wake is `restart`, which on the device is the same new start a deep-sleep wake is. A real sleep only when the battery reads 3 % or less without external power |
| `keeps_awake` | true: no auto-sleep in remote mode |

`Runtime::run` is unchanged: the firmware builds `Runtime::new(Remote::new(board, ...), shell,
renderer)` instead of `Runtime::new(board, ...)` under `cfg(feature = "remote")`.

Idle: the runtime calls `Host::rest` only after a pass with no input and no idle work of the app
(`Runtime::pass`). So "idle" is: the queue is empty, and `rest` was called after the last injected
event was taken. The decorator sees this without looking into the app.

### 2.3 The radio in remote mode

The remote layer needs its link for its whole life; the app drives the same `net::Radio` with
`NetRequest`s and stops it when it leaves a network screen or before sleep. The policy, in
paperust-remote and tested on the PC:

- `Stop`: the app's services stop (web server, Calibre, LocalSend, printer, SNTP), the link stays.
  On the device: `Radio::hold_link(true)` makes `Radio::stop` (`net.rs`) keep `wifi` and `link`.
- `Connect` to the network held: `Connected { ip }` at once; to another network: `Failed`.
- `StartHotspot` while the hotspot is held: `HotspotStarted`; while a station is held:
  `HotspotFailed`.
- `Scan`: the networks heard at start, without a new scan (a scan would drop the station).

So the Wi-Fi screens are not tested on the remote image; the services (file manager, Calibre,
LocalSend, printing, time) are, on the network held.

### 2.4 The mirror

`FrameRef::Mono(bytes)` is copied after the inner `show`. `FrameRef::Gray4 { planes, .. }` is
passed to the inner host wrapped in a `PlaneSource` that copies each plane as the panel asks for
it (`Bw`, `GrayLsb`, `GrayMsb`; `BwWithoutImages` is an intermediate step and is not kept). The
mirror is what the panel was given: a panel without grayscale waveforms asks for `Bw` only, and
the mirror then is mono too. The dark theme is already in the bytes (the runtime inverts before
`show`). The orientation passed to `show` is kept for the PNG and for taps.

Storage of the capture, per board:
- X4 Pro: three plane buffers allocated once at start; blocks of 16 KB and more go to PSRAM
  (`firmware/paperust-fw/src/esp_sys_ext/alloc.rs`), so internal RAM is not touched.
- C3: one `Vec` of PackBits RLE, the `Bw` plane first and the gray planes if they fit, capped at
  one plane's room (51.0 KiB on the X3); a gray part that does not fit is dropped and flagged.
  As built, the copy of the gray planes stops as soon as the running total would pass the cap
  (`rle::encode_at_most`), so there is never more than the cap in flight. Answers send from the
  kept frame itself (`Rc`), without a copy: on the C3 PackBits as kept, or raw decoded piece by
  piece; PNG and PGM need the frame unpacked and get 415 there. The
  buffer exists only while a client watches: from the first authenticated frame request until
  10 minutes after the last one. While nobody watches, the sequence number still grows.

### 2.5 Display mode

`paperust_remote::Display<H: Host>` is the main loop of the display image (`Display::run`, or
`Display::pass` from a loop of the caller). It takes the board's `Host` and uses only what needs
no `Shell` (`show`, `light`, `power`, `next_event`, `rest`, `pass`, `restart`, `sleep`). It owns
one `Renderer` (one framebuffer, the builtin fonts) that draws the status screen and receives
uploads:

- Mono uploads stream through `UploadSink` straight into the framebuffer, then `show(Mono)`.
- Gray uploads are three planes (`Bw`, `GrayLsb`, `GrayMsb`, exactly as the panel takes them). A
  `PlaneStore` keeps them: in memory on the X4 Pro (`MemoryPlanes`), in one file on the card of
  the C3 (`CardPlanes`), read back one at a time into the framebuffer when the panel asks
  (`PlaneSource` may reuse its buffer, `paperust-epd/src/gray.rs`).
- Pictures are not converted on the device in v1 (decided, section 10): the page scales and
  dithers them. Later, a JPEG, PNG or BMP could go through the converter of the sleep picture
  (`paperust_image::convert_image`; peak 57 to 103 KiB at 2048 × 3072 on the X3).
- Power, short press: the status screen (name, URL, code, link, battery) until the next upload
  (on the X4 Pro the frame before comes back after 10 s). Power, long press: switch to remote
  mode (a restart into the reader). Up, long press, on the status screen: a new access code,
  kept in `remote.txt`. Every button is reported to clients (`/api/events`), so a display client
  can use them.
- The new image is confirmed after its first screen as today (`update::Confirmation`): the
  status screen at start is that screen.

### 2.6 The simulator

`paperust-sim --remote PORT [--remote-mode remote|display] [--remote-code CODE]` runs the same
decorator over `SimBoard` (`bins/paperust-sim/src/device.rs`), with the clock following the wall
clock and `Runtime::pass` in a loop, binding 127.0.0.1 only, like `--web` (`web.rs`). `SimBoard`
answers the radio at once on 127.0.0.1, so the link policy is exercised as on the device; a
`restart` rebuilds the shell as the script step `restart` does. `--remote 0` prints the port it
got, for tests. As built, a restart builds the image anew from `remote.txt` (the mode of the
next start) and keeps the server, so clients keep the address. The sim is then a test target without hardware: the Python client and the
integration tests run against it unchanged.

The script grammar of the sim (`Step` and `parse_script` in `bins/paperust-sim/src/main.rs`:
`up`, `power-hold`, `down-repeat:N`, `tap:X:Y` in screen coordinates, `swipe-left`...) moves into
`paperust_remote::script`, with the mapping of screen coordinates to panel coordinates by
orientation (`Device::touch_event`). The sim's `--script` and the API's input body are then one
language, and a test written for one runs on the other.

## 3. Networking

### 3.1 Bring-up

At start, before the first screen, the firmware glue creates the radio (the X4 Pro already does;
the C3 at start instead of on demand) and `hold_link(true)`:

1. Scan once; connect to the first network of `WifiStore` (`crates/paperust-app/src/wifi.rs`,
   the order the user set) that was heard, `CONNECT_TIMEOUT` (15 s) each.
2. None heard or none connected: the hotspot `HOTSPOT_SSID` with the stored hotspot password
   (`Shell::stored_hotspot_password`, else a new one from `secrets::hotspot_password`), WPA2 as
   today (`net.rs` `hotspot`). `remote.txt` may force `hotspot=always` or `never`.
3. mDNS: `paperust_net::mdns` announces `_http._tcp` on port 8080, host
   `paperust-<board tag>-<last 2 MAC bytes in hex>.local`, TXT `board=`, `mode=`, `path=/`. The
   responder is one service per socket (N6); while the app's printer runs its own on 5353, the
   remote one pauses, until N6 gives one responder.
4. The status splash shows the URL, name, code and, on the hotspot, its password, for 5 s or
   until a key (in display mode it stays). The same line goes to the log.

A lost station is retried every `RECONNECT_EVERY` (5 s) without falling back to the hotspot, so
a test rig keeps its address. Parked requests are closed when the link drops.

As built (`firmware/paperust-fw/src/remote.rs`, `net.rs`): the update at start from
`/force_update.bin` runs first, on the wrapped board, so the image can be left even when no
network comes up; only then is the radio driver created (`remote::prepare` gets a closure with the
modem), so the update never competes with Wi-Fi for memory on the C3. Then the status screen
without a code ("No network yet"), then the bring-up. Steps 1 and 2 repeat every 5 s until a
link is up (with `hotspot=always` the saved networks are not tried; with `hotspot=never` the
saved networks not heard are tried too, after the heard ones, for hidden networks). A hotspot
password that cannot be kept (no card, a failed write) is made for this start only
(two access codes, 16 characters) and shown. The buttons are read during the bring-up
(scans and joins stop for them): in remote mode a button, or 12 rounds without a network, gives
up and starts the reader without the API (its radio as on the normal image, the image confirmed
as usual, so Settings can install another one); in display mode a button shows the status
screen with the reason (`State::notice`, such as "No network yet: no card, so no saved
networks, hotspot=never (try 3)"). Until the first real screen the image is not confirmed: on
its first start after an update, a restart while it waits goes back to the previous image.

Not built, on purpose: with `hotspot=auto` the image does not look for its saved networks again
while on the hotspot. On the ESP32 a scan from an access point needs the station interface as
well and moves the radio across channels, which drops or stalls the hotspot's clients, and the
image promises a stable address to a test rig; a restart tries the saved networks again. Hidden
networks are tried only with `hotspot=never`: with `auto` they would delay the hotspot by up to
15 s each (eight saved networks: two minutes) whenever the device is away from them.

The address follows DHCP: `Radio::tend` publishes the address of the held link
(`net::held_address`, `Facts::address`), and `Remote::poll` and `Display::poll` move
`State::link` and the names the server accepts (`Server::set_hosts`) to a new one. `remote.txt` is opened only once
the radio is on, so that a new code comes from a truly random hardware generator; its mode and
hotspot are read before. Then `Radio::hold_link(follow, service)`: `Radio::stop` keeps `wifi`
and `link` and stops only the services; `Radio::tend`, called from the board's `Host::pass`,
follows the link in display mode (where no shell polls the radio) and runs the mDNS responder
while the link is up and the printer is not wanted, restarting it on a new address. The host
name is `APP_NAME` with `_` as `-` plus the MAC suffix (`paperust-x4pro-1a2b`,
`paperust-xteink-c3-1a2b`); the API accepts `Host` as the IP or that name, with or without
`:8080`. In remote mode the status screen with the code stays 5 s or until a button, then the
reader starts; display mode starts on its own status screen. A missing card or `remote.txt`
that cannot be written leaves a code made for this start only.

### 3.2 HTTP: our core, a second port

The API listens on **port 8080** (`REMOTE_PORT`), so the app's file manager keeps port 80 and its
own access code, and is testable on the remote image. Routes live in paperust-remote; paperust-net
gets only general changes (2.1). The server runs on the main loop, as the web server does today
(N3 moves both to a worker later):

- Non-blocking accept from `serve`, `pass` and `rest`; one request read at a time through
  `Budgeted` (since stage 5, `http_core::Conn::with_budget`) with a 2 s budget plus a second per 64 KiB (a slow client cannot stall the reader
  for 30 s). As built, after a review: the address and the code are checked as soon as the
  headers are in (`Handler::accepts` of paperust-net), so a client without them sends no body;
  a request is at most 64 KiB (display mode: plus the three planes of a frame in PackBits at
  their worst); a spent budget ends the connection at once instead of letting the reader retry
  until its own 5 to 10 s timeouts; answers, direct and parked, are written within a budget of
  2 s plus a second per 64 KiB (`Connection::write_within`), so a client that reads slowly is
  dropped too. The loop is held by one client for at most its budget.
- A wait request (`after=`, `/api/idle`) is parked: socket, deadline and condition. At most 4 on
  the X4 Pro, 2 on the C3 (`Limits::remote_parked` of the board's profile; 8 in the simulator);
  one more gets 503. Each poll answers the parked ones whose condition
  holds or whose deadline passed (204).

### 3.3 Transport choice

| | Long-poll | Server-sent events | WebSocket |
| --- | --- | --- | --- |
| New code | parking only (3.2) | parking plus timed writes into an open chunked body | handshake (SHA-1, base64), framing, masking, ping, close |
| Memory per client | socket buffers while parked | the same, for ever | the same, for ever, plus frame state |
| Binary frames | yes, a normal body | no: base64 (+33 %) or a notice and a second request | yes |
| curl and plain Python | yes | awkward | needs a library |
| Fits `Connection: close` of the core | yes | no | no |

E-ink refreshes take 0.3 to 2 s, so a request per frame costs nothing that matters. Long-poll is
chosen; SSE could come later as a notice channel if the page needs one.

### 3.4 Frame encoding

- `raw`: the panel's bytes in the framebuffer's layout (`paperust-platform/src/framebuffer.rs`),
  1 bpp, a cleared bit black; gray frames are the three planes one after the other. Headers
  `X-Paperust-Seq`, `-Width`, `-Height`, `-Gray`, `-Refresh`, `-Orientation`. Exact, for tests.
- `rle`: PackBits of `raw` (a run byte and data, 20 lines of JS to decode). The page's default.
  The typical size of a text page is measured in step 4 of the plan, not guessed here.
- `png`: grayscale, 1 bit or 2 bits per pixel, in the reader's orientation (as the sim's PGM),
  with stored deflate blocks: CRC-32 and Adler-32 only, streamed row by row as a `BodyStream`
  with a known length. Some 48 KB for a mono frame; no deflate compressor on the device (its
  state alone is larger than the C3 can spare).
- Upload: multipart (`UploadSink` streams 1436-byte chunks, `paperust-net/src/http.rs`), file
  field `frame`, `raw` or `rle` by the query. The page dithers and splits gray in the browser.

## 4. Security

The remote image is a tool for a trusted LAN or its own hotspot; the normal image does not
contain it (a CI check, 7.4).

- **Code gate.** Every route but `GET /` and the sign-in `POST /` (form field `code`) needs the
  code: the cookie the page sets, or `X-Paperust-Code` (the gate of paperust-web, moved to
  `paperust_web::access`). As built, sign-in is a POST, not `GET /?code=`: a page of another
  origin could load `/?code=WRONG` as a picture ten times and lock the gate, but a form it posts
  carries its `Origin`, which is refused before the code counts; the code also stays out of the
  browser's history. The web file manager signs in the same way since; the QR code on its
  screen carries the code after `#`, which its page posts by itself. The code
  is random at the first start (`secrets::access_code`), kept in `/.config/paperust/remote.txt`
  so that a test rig keeps it across restarts, and may be set there. After `MAX_WRONG_CODES`
  wrong codes the server refuses all until a restart or a Power press on the device.
- **Rebinding and CSRF.** `Host` must be the IP, the mDNS name, or those with `:8080`; `Origin`,
  when present, must be the same. POST needs the header or the `SameSite=Strict` cookie.
- **No file and no firmware routes** in the remote API. Files and updates go through the app's
  file manager (port 80, its own code from the screen) and Settings, as on the normal image.
- **What an attacker on the LAN can do.** Without the code: see the login page and the mDNS
  record, and lock the API out by wrong codes (a denial of service, cleared on the device). With
  the code (it travels in clear HTTP, so anyone on an open network can read it): press buttons
  and tap, which is everything a person holding the reader can do, including deleting books in
  the library and starting an update from a `/firmware.bin` already on the card; read the screen;
  show pictures; restart. Not: read or write files, or flash an image, through this API.
- Hotspot: WPA2 with the stored random password, as today.

## 5. Power and lifecycle

- **No auto-sleep** (`keeps_awake`). Holding Power in remote mode makes the app draw its sleep
  screen as usual; the decorator then emulates sleep with the radio up (2.2), turns the front
  light off as a real sleep does, and a long press of Power (a short one does nothing, as on a
  sleeping device) or `POST /api/wake` restarts the device. So sleep screens are testable and the device stays
  reachable. A real sleep only at a critical battery.
- **Buttons.** Remote mode: all physical buttons go to the app, before injected events. Display
  mode: 2.5.
- **Mode switch.** `POST /api/mode` or the Power long press in display mode writes `mode=` to
  `remote.txt` and restarts; the main of the remote image reads it before building anything.
- **Leaving the remote image.** As any update: the normal `paperust-<tag>.bin` as `/firmware.bin`
  through Settings (remote mode; the file arrives through the file manager or the card), as
  `/force_update.bin` at start (both modes), or over USB (`just flash-app1`). Display mode has no
  Settings: Power long press goes to remote mode first.
- **Wi-Fi drops.** The app goes on; physical buttons work; the mirror keeps counting; reconnect
  every 5 s (3.1).
- **Frame buffer ownership.** Remote mode: the app's `Renderer` owns the framebuffer as today; the
  decorator owns the mirror copy (2.4), never a borrow of the app's. Display mode: the display
  loop owns the one framebuffer; no `Shell` exists.

### 5.1 Installing both ways

`paperust_platform::firmware::verify_image` refuses a Paperust descriptor whose `project_name` is
not exactly `paperust-<name>` for the board (`name.strip_prefix(b"paperust-") != Some(rules.name)`),
and `app_name_names_board` asserts the same at build time. A descriptor `paperust-x4pro-remote`
would make the remote image uninstallable by Paperust. So:
- `project_name` stays `paperust-<board tag>` (`APP_NAME` in `main.rs`, `c3/main.rs`), the PapyriX
  board tag stays, `ImageRules` stay: the normal image installs the remote one and back, and so
  does PapyriX by its tag.
- The version is `<CARGO_PKG_VERSION>+remote` (`app_desc.rs` takes a `const` version, which
  `AppVersion::parse` accepts: printable ASCII), the footer of the shell and `/api/status` show
  it, and the file is `paperust-<board tag>-remote.bin`.
- There is no version comparison in the updater, so neither direction is a "downgrade".

## 6. Memory budget

Numbers from `just heap` (PLAN, section 8; architecture review D8): frame X3 51.0 KiB, X4 and
X4 Pro 46.9 KiB; font table 4.6; peak above the frame: home about 3 on FAT (35.1 in the sim, 32 of
it glibc's `opendir`), a novel opened cold 104.3 (X3) to 111.6 (X4), warm 24.8 to 32.5, an EPUB
with PNG pictures 140.5; web server 4.1 to 5.4; on the device the main stack 20 and the button
thread 4. Wi-Fi and lwIP are not measured on a C3 (D8, stage 1, step 6). Remote adds: server and
queue under 4, parked sockets about 6 each (lwIP send buffers, 2 on the C3), the mirror.

| X3, KiB, without Wi-Fi and lwIP | Home | Novel, cold | EPUB with pictures |
| --- | --- | --- | --- |
| Normal image, radio off | 83 | 192 | 220 |
| Remote mode, mirror off (nobody watches) | 99 | 208 | 236 |
| Remote mode, mirror at its cap (one frame) | 150 | 259 | 287 |
| Display mode (one framebuffer; gray planes on the card) | 96 | n/a | n/a |
| Display mode converting a picture on the device | 199 | n/a | n/a |

(Rows: frame 51 + fonts 4.6 + stacks 24 + the app's peak; remote adds server 4 and two sockets
12; the mirror up to 51.)

On the X4 Pro all frame-sized blocks are in PSRAM; nothing above is a constraint there.

Proposal:
- **X4 Pro:** both modes, the full mirror with gray planes.
- **C3:** display mode in full (it needs less than the normal reader with a book open); as
  built, display mode only (section 10, decision 3), the radio started at start and kept. Remote
  mode with the RLE mirror, shipped only after the device measurement (plan, step 0): if the
  free heap with the radio up cannot hold the last column of the third row, remote mode on the C3
  is for text books only (the D8 rule "the book is unloaded while the radio is on" cannot apply:
  in remote mode the radio is always on).

## 7. HTTP API (port 8080)

JSON bodies; errors are `text/plain`. All routes but the first two need the code (4).

| Method, path | Query or body | Answer |
| --- | --- | --- |
| `GET /` | | the page (gzip, `ETag`, 304), as paperust-web serves `app.html` |
| `POST /` | form `code=CODE` (the page's sign-in; `Origin`, when sent, must be the device) | 303 to `/` with the cookie, or to `/?wrong`; 403 from another origin. `GET /?code=` only serves the page |
| `GET /api/status` | | 200 `{api: "paperust-remote-api", board, image, version, mode, modes: ["remote", "display"] (["display"] on the C3), uptime_s, heap: {free, largest, psram_free, stack_unused}, battery: {percent, external}, link: {kind, ssid, ip}, frame: {seq, width, height, panel, gray, gray_dropped, refresh, orientation, kept}, idle, asleep, light: {brightness, warmth}, touch, buttons, queued}` |
| `GET /api/frame` | `format=png\|raw\|rle\|pgm` (png; raw or rle only on the C3, 415 otherwise), `after=SEQ`, `wait=MS` (≤ 30000) | 200 the frame with `X-Paperust-Seq`, `-Width`, `-Height` (the panel), `-Gray`, `-Refresh`, `-Orientation` and `ETag: "<seq>"`; with `after`, parked until `seq > SEQ`; 204 on timeout; 304 for `If-None-Match: "<seq>"`; 404 before the first frame; 410 when the C3 dropped it (not watched; the request starts the watch, and the client of `tools/remote` then waits once for the next frame) |
| `POST /api/input` | form `events=up,down-hold,tap:240:400` (2.6 grammar, input steps only; 64 events wait at most, a repeat is at most 1000 and parsing stops at the room left) | 202 `{queued, seq}`; 400 bad step; 409 in display mode, asleep, or a tap without touch; 429 queue full |
| `GET /api/idle` | `wait=MS` | 200 `{idle: true, seq}` once idle (2.2); 204 on timeout; 409 in display mode |
| `GET /api/events` | `after=N`, `wait=MS` | display mode: 200 `{next, events: ["press:power", "release:power", "long:up", ...]}` since the `N`th; 204 on timeout; 409 in remote mode |
| `POST /api/display` | multipart field `frame`; `format=raw\|rle` (raw), `gray=0\|1`, `refresh=full\|half\|fast` (full), `orientation=portrait\|landscape` (portrait, for the mirror) | 200 `{seq}` after the refresh; 400 no frame or a bad parameter; 409 in remote mode; 413 wrong size; 415 unknown format; without the code 401 before any of the upload is read. A gray frame replaces the stored one only once complete and checked |
| `POST /api/wake` | | 202 `{restarting}`, then a restart if asleep; 409 if awake |
| `POST /api/mode` | form `mode=display\|remote` | 202, then a restart; 200 if already in it; 409 for `remote` on an image with display mode only (the C3); 503 without `remote.txt` |
| `POST /api/restart` | | 202, then a restart once the answer is sent |

Every answer has `Cache-Control: no-store` and `Connection: close`; 405 for a known path with
another method; 404 for an unknown one.

"Reset to home" is a restart (decided, section 10); a route that opens the home screen directly
would need the app's help and is left out.

**The page** (`crates/paperust-remote/assets/remote.html`, one file, gzipped at build time, the
look and the code prompt of `crates/paperust-web/assets/app.html`): a canvas with the frame
(long-poll `format=rle`), the board's buttons (from `/api/status`), click as tap and drag as
swipe, arrows and Enter as keys; a Display tab (remote mode hides it) with a file picker, the
picture scaled to the panel in its orientation, threshold or Floyd-Steinberg to mono or four
grays split into planes in JS, the refresh mode, Upload; a status line. As built, the Display
tab stays visible in remote mode with a hint, and display mode lists the buttons pressed on the
device; long presses are a held click or Shift.

## 8. Tests and CI

- **Host tests in paperust-remote** with a `FakeHost` that records calls (as the runtime's
  `src/tests.rs` scripted host): a frame forwarded and captured; gray planes captured in the order
  the fake panel asks; physical events before injected ones; idle only after `rest`; emulated
  sleep and wake; the link policy for each `NetRequest`; C3 mirror cap and the watch lease. As
  built, the routes are tested over real sockets on 127.0.0.1 (`src/api_tests.rs`,
  `src/display_tests.rs`), since the server owns its listener: the code gate, rebinding, parking
  and timeouts, 409, 413 and 429, the page and its ETag; RLE and PNG round trips (the PNG
  inflated back by miniz_oxide, not pngle). The fuzz targets `remote_rle` and `remote_script`
  (`crates/paperust-remote/fuzz`) came with stage 5 of the architecture review.
- **Runtime:** `keeps_awake` stops the auto-sleep.
- **Sim integration test** (`bins/paperust-sim/tests/remote.rs`): starts the sim with
  `--remote 0 --remote-code TEST`, injects `down` and `down,confirm` (a restart between), waits
  for idle, fetches `pgm`, and compares it with the PGM the headless `--script` writes for the
  same steps; display mode: uploads a frame, reads it back, switches to remote mode. Runs in
  `just check`.
- **Python client** (`tools/remote/paperust_remote.py`, standard library only, like
  `tools/web/WebServerSmoke.py`; Pillow for pictures): `Device(url, code)` with `status`,
  `input(script)`, `wait_idle`, `press`, `frame(after, wait_ms)`, `frame_bytes(fmt)`,
  `frame_image`, `show(frame, gray, refresh, orientation, packed)`, `show_image`, `events`,
  `set_mode`, `wake`, `restart`. `example_test.py` drives the library, checks a long poll and a
  refused step, then shows a picture in display mode and checks its orientation; `just
  remote-smoke` runs it against the sim; the same file runs against a device by URL.
- **Heap:** a `tools/heap/run.sh` scenario of the sim in remote mode on the X3 profile with the
  mirror watched, to replace the estimates of section 6 with measurements. Not written yet.
- **CI:** the firmware matrix (`.github/workflows/check.yaml`, `just fw`) becomes
  `{x4pro, xteink-c3} × {normal, remote}` through `PAPERUST_FW_FEATURES=remote` and a new
  `just fw-remote BOARD` that names the file `paperust-<board>-remote.bin`; each image is checked
  by `verify_image` with the board's rules (a small example binary of paperust-platform), and the
  normal image must not contain the marker string the remote crate embeds (`paperust-remote-api`).
  As built: `just fw-remote` passes the feature through a private recipe `_fw` that `just fw`
  shares; the marker is `paperust_remote::API`, the `api` field of `/api/status`, and `_fw`
  greps for it (absent from a normal image, present in a remote one), locally and in CI. The
  install rules are tested on the host (`the_remote_image_and_the_normal_one_install_each_other`
  in paperust-platform); the example `verify_image` checks a built image by hand, not in CI (the
  firmware job has no host toolchain).

## 9. Plan

Each step a reviewable commit or PR; `just check` green after each. Steps 1 to 8 are done
(paperust-net and this repository, branch `remote-firmware`), without the heap scenario of step 8;
its fuzz targets came with stage 5 of the architecture review.

0. Measure the C3 heap with the radio up (D8, stage 1, step 6). Sets the C3 decision of section 6.
1. paperust-net: public `read_request`, the reason phrases, `Budgeted` moved; tests there.
2. paperust-web: the code gate as `paperust_web::access`, no change of behaviour.
3. runtime: `Host::keeps_awake`, with a test.
4. paperust-remote: the crate, the script grammar moved from the sim (the sim uses it), RLE, PNG,
   `Mirror`, `Remote<H>` with the link policy; host tests; RLE sizes of the sim's frames recorded.
5. paperust-remote: the server, parking and the routes of remote mode; host tests.
6. paperust-remote: display mode (`Screen`, `PlaneStore`, the status screen, `/api/display`).
7. The page.
8. Sim `--remote`, the integration test, `tools/remote`, `just remote-smoke`, the heap scenario.
9. Firmware, X4 Pro: feature `remote`, the version suffix, `net::Radio::hold_link`, bring-up and
   mDNS, `just fw-remote`, the CI matrix and the marker check. Checked on the device. (Built;
   not yet checked on a device.)
10. Firmware, C3: display mode; remote mode if step 0 allows. (Built with display mode only: the
   image starts in display mode whatever `remote.txt` says, `POST /api/mode mode=remote` answers
   409 and holding Power shows the status screen. Not yet checked on a device.)

**Docs, in the same change sets:** this file (kept as the design, then the reference);
`README.md` (features, the remote image, `just fw-remote`, `just remote-smoke`, the crate in the
repository map); `crates/paperust-remote/README.md`; `crates/paperust-runtime/README.md`
(`keeps_awake`); paperust-net and paperust-web READMEs for their changes; `docs/PLAN.md` and
`docs/TASKS.md`. Site: a new guide `guides/remote.md` (installing, both modes, the page, the API,
security, leaving), `developers/architecture.md` (the decorator over `Host`, the crate),
`developers/simulator.md` (`--remote`), `developers/verification.md` (hardware tests through the
API), `developers/building.md` (the remote images), `features.md`, `guides/installing.md` (the
`+remote` version).

## 10. Decided 2026-12-17 (defaults, the owner may change)

1. The API is on port 8080; the file manager keeps port 80 on the remote image.
2. No firmware upload in the remote API in v1; after the signed images of D6.
3. The C3 ships display mode only until step 0's measurement; then remote mode with the RLE
   mirror if the heap allows.
4. The access code is kept in `remote.txt` across restarts, like the kept hotspot password;
   holding Up on the status screen of display mode makes a new one.
5. "Reset to home" is a restart (`POST /api/restart`).
6. Display mode v1 takes raw and RLE frames only; the page converts pictures.
7. The image keeps its descriptor name `paperust-<board tag>`; the version has the suffix
   `+remote`.
8. Station link: the image keeps retrying the network, with no fallback to the hotspot by
   default; `hotspot=always` in `remote.txt` makes it a hotspot.
9. Sleep is emulated with the radio on; the device sleeps for real only at a critical battery
   (3 % or less, on battery).
