# Paperust: architecture review and improvement plan

Date: 2026-12-15. Scope: every repository of the workspace (about 72 thousand lines of Rust): the
firmware, the simulator, `paperust-migrate`, and the libraries app, ui, gfx, platform, epd,
formats, layout, text, hyphen, fonts, image and net.

The premise of this review: **parity with the C++ firmware is no longer a goal.** Every design is
judged on its own merits, as Rust code for two targets: the ESP32-C3 (about 380 KB of RAM, no
PSRAM) and the ESP32-S3 (8 MB of PSRAM), plus the PC simulator. What the port carried over only to
match the C++ reference output is marked for removal or redesign.

Line references are to the `main` branches as of the date above.

## 1. Verdict in brief

The foundation is sound:
- hostile-input limits everywhere;
- no `unsafe` in the libraries and no production panics;
- streaming decoders with bounded memory;
- sans-IO cores for most network protocols;
- event-driven scenario tests for the app.

The weak points are the structural ones the port inherited:

1. **There is no document model.** Every format parser paginates by itself, so the pagination
   code exists four times.
2. **The reading position is a page index** plus heuristics. It does not survive a relayout.
3. **The app is one god object.** `Shell`, in `shell.rs`, has 5,266 lines, a 14-variant `State`
   enum, integer menu codes and three different screen protocols.
4. **The main loop exists three times:** in the S3 firmware, the C3 firmware and the simulator.
   It is an implicit protocol documented only in doc comments.
5. **Persistence is not crash-safe.** `write_atomically` deletes the old file before the rename.
6. **There is no security model.** The hotspot is open, the web API has no authentication, and
   firmware images are not signed.
7. **There is no runtime power management.** The CPU polls every 10 ms while reading.
8. **The multi-repo layout costs far more than it gives:** 13 repositories, `[patch]` glue, lock
   files kept by hand, and CI behind a personal access token.

## 2. Keep as is

| What | Where |
| --- | --- |
| Limits on hostile input (`MAX_DEPTH`, `EventLimit`, unpacked-size caps, path guards) | formats, net, image |
| `unsafe_code = "forbid"` in libraries; FFI only in the firmware, with SAFETY comments (since stage 4 in one module, `esp_sys_ext`) | all |
| Row-streaming image decoders with bounded memory | image |
| Sans-IO cores: LocalSend, the Calibre session, the IPP service, the mDNS `Responder`; `NetRequest`/`NetEvent` in the app | net, app |
| Cooperative stop of the network workers (`worker.rs`) | net |
| The panel `Bus` abstraction and probing the panel before touching it | epd |
| Firmware image check before writing (verify twice, then write) | platform, fw |
| Scenario tests driven by events | app |
| `Secret` redaction, and the `Text` macro that keeps both languages complete | app |
| Fuzz targets for formats, image and the HTTP parser | formats, image, net |

## 3. Cross-cutting decisions

These are the decisions that the per-layer work depends on. Each one should get an owner's yes or
no before work starts.

### D1. Product crates in one repository, general-purpose crates in their own — REWRITE

Owner's decision (2026-12-15): a crate that is of use only inside Paperust moves into this
repository. A crate that any Rust program could use (a general algorithm, a parser, a converter,
a driver) keeps a repository of its own.

What the current split costs:
- 13 justfiles and 13 `flake.nix` files that differ only in comments;
- 12 identical `rustfmt.toml` files and 9 variants of `check.yaml`;
- about 80 of the 188 lines of the main CI exist only to check out the siblings;
- the lock files are repaired by hand (PLAN 4.8);
- the git dependencies are untagged, so a release cannot be rebuilt from its manifests;
- a refactor across the product layers means N pull requests with no atomic CI.

| Crate today | Goes to | Notes |
| --- | --- | --- |
| app, ui, gfx | this repository | gfx depends on the product frame buffer; it can later implement the `embedded-graphics` `DrawTarget` |
| platform: traits, boards, power policy, firmware image check | this repository, as `paperust-hal` | the chip drivers leave it (next row) |
| platform: GT911, BQ27220, BM8563, DS3231 | own repository, `paperust-drivers`; epd keeps its own (owner's decision, 2026-12-16) | all on `embedded-hal` |
| epd | own repository | `AnyPanel` and `probe()` move in from the firmware |
| image | own repository | |
| text | own repository | |
| hyphen | own repository | |
| fonts: the `.epdfont` format | own repository | |
| fonts: the built-in faces (`assets/*.epdfont`) | this repository | they are a product choice |
| formats: EPUB, FB2, HTML, Markdown, ZIP, CSS, encodings | own repository, emitting `paperust-doc` events (D4) | since 2026-12-18 it depends only on doc and text and has its own CI without siblings |
| formats: the cover and thumbnail files | this repository (`book::cover` of the app, 2026-12-18) | reader policy (folder names, file markers); the search for the cover image stays in formats (`find_cover`) |
| doc (new, D4) | own repository | the contract between formats and layout |
| layout: line breaking, justification, pagination | own repository, over the `Shaper` and `Hyphenate` traits (D4) | |
| layout: `PageStore`, `RenderConfig` | this repository (`RenderConfig` since 2026-12-18; layout takes `LayoutSettings`) | the cache format is a product detail |
| net: HTTP core, Calibre, LocalSend, IPP, mDNS, SNTP | own repository | the protocol cores are useful anywhere |
| net: the web server routes, `card.rs` | this repository (the routes in `paperust-web`, which uses `FileKind` of formats; `card.rs` still in net) | the reader's file manager; net no longer depends on formats |
| runtime (new, D3) | this repository | |

Rules for the crates in their own repositories:
- They depend only on each other and on crates.io, never on this repository.
- Their versions are tagged and, when ready, published. This repository depends on versions, not
  on untagged git heads.
- Each one has its own CI with no sibling checkouts and no token, and keeps its own tests and
  fuzz targets.
- Paperust-specific limits are not hard-coded: they are configuration (B11, I4).
- `tools/siblings` stays only as an optional local `[patch]` for working on such a crate next to
  this repository. It is not needed to build.

Crates in their own repositories keep the `paperust-` prefix (owner's decision, 2026-12-15).

### D2. No compatibility with PapyriX; drop the C++ oracles — REWRITE

Owner's decision (2026-12-15): Paperust keeps no compatibility with PapyriX, except what is
needed to install it from PapyriX without USB, and a one-time read of the PapyriX settings that
do not conflict with ours.

What stays, for installing without USB (owner's decision, 2026-12-15):
- The partition table, as it is. An update from the card cannot change partitions, and the
  first install has to remain possible from PapyriX through its card updater.
- The board tag `PAPYRIX-BOARD-V1:<board>;` in the image (`platform/src/board.rs:57`), because
  the PapyriX updater checks it. It becomes an install shim only: Paperust's own updater checks
  its own descriptor in `esp_app_desc` (board, version, minimum bootloader; D6), and the tag is
  written next to it. Done (2026-12-16): each image defines `esp_app_desc` with `project_name`
  `paperust-<board tag>` and the firmware version (`firmware/paperust-fw/src/app_desc.rs`);
  `paperust_platform::firmware` judges an image claiming `paperust` by it alone. There is no
  minimum bootloader field: Paperust never installs a bootloader and nothing reads its version.
  Other images are checked as PapyriX checks them (a tag, if present, must name this board), so
  the card can go back to PapyriX (owner's decision, 2026-12-16); since stage 5 step 2 an
  unsigned one needs the tag and a second confirmation (docs/RELEASE.md).

What goes away:
- The NVS namespace `papyrix_hw` and the C++ keys (`dev_ovr`, `dev_det`, `epd_ovr`, …). They are
  replaced by Paperust's own namespace.
- `paperust-migrate`, and most of `app/src/migrate.rs` (764 lines): recent books, statistics,
  progress, bookmarks and the 2048 save are no longer carried over.
- The shared files of PLAN 3.1 (`/config/themes`, `/config/calibre.ini`, `/.papyrix/locale.txt`).
- The C++ oracles: the Docker images that build `papyrix-reader` in every library, 2.1 MB of epd
  bus traces, and `tools/oracle`.
- The modes that exist only for parity:
  - `WidthMode::AdvanceSum` (`layout/src/measure.rs:20`);
  - `plain_text_hyphenation` (`layout/src/config.rs:19`);
  - the truncated gray LUTs (`image/src/dither.rs:4-7`);
  - `Codepoints` stopping at NUL;
  - the tests of C++ quirks, such as `a_job_of_several_pages_keeps_the_first_as_cpp_does`.

The one-time import runs on the device:
- On the first start, if `/.config/paperust/` does not exist and `/.papyrix/settings.bin` does, it
  reads the fields that have a direct equivalent: font size, line spacing, alignment,
  hyphenation, text smoothing, orientation, auto-sleep, front light timer and smoothing, and
  sleep screen. Startup behaviour is not read: Paperust has no such setting.
- It writes Paperust's own settings. Writing them creates `/.config/paperust/`, and the existence
  of that folder is the mark that the import ran, so it never runs again.
- It never writes to `/.papyrix/`, except the erase described below.
- It does not import the last or pending book, recent books, statistics, progress, bookmarks or
  game saves.
- It takes about 150 lines (`parse_settings` and the mapping) instead of 764.

Extended by the owner on 2026-12-16: the same one-time import also reads the saved Wi-Fi
networks of PapyriX (`/.papyrix/wifi.bin`) into Paperust's `wifi.txt`, networks Paperust already
has winning. When anything was imported, the reader then asks once, on the device, whether to
erase the PapyriX files that were read (the settings file and the Wi-Fi file actually imported,
never the rest of `/.papyrix/`). A small list in `/.config/paperust/papyrix-import.txt` keeps the
question pending until it is answered; "No" leaves `/.papyrix/` untouched. Erasing on "Yes" is
the only write Paperust ever makes to `/.papyrix/`.

What replaces the oracle tests:
- Today's goldens are frozen as snapshots the project owns, regenerated from Rust with `--bless`,
  or through `insta`.
- epd and the chip drivers get transaction tests on `embedded-hal-mock`.
- Layout: property tests replace the golden pages. No line is wider than the viewport, the
  multiset of words is preserved, `SourcePos` grows monotonically, and the batch size does not
  change the result.

### D3. One runtime loop over a `Host` trait — REWRITE

`firmware/paperust-fw/src/main.rs` (587 lines), `src/c3/main.rs` (524) and
`bins/paperust-sim/src/device.rs` (713) each re-implement the same loop:
- handle the input;
- call `settle` until it returns `None`;
- call `idle`, then `idle_sleep`;
- call `take_net_request`, then `front_light`;
- map `Action` to the panel, including the gray path and the sleep sequence;
- run the update from the settings.

Target:
- a `paperust-runtime` crate (or a module of the app) with `run<H: Host>(app)`;
- the app returns `Vec<Effect>` from each step instead of the `take_*` getters;
- `Host` has these methods: `show(frame, refresh)`, `next_event(deadline)`, `radio(req)`,
  `light(level)`, `sleep(kind) -> !`, `now_ms()`, `ota()`;
- the firmware and the simulator shrink to board adapters;
- the loop becomes testable on a PC.

### D4. A document IR between the parsers and layout — REWRITE

The page-filling code exists four times:
- `formats/src/html/chapter.rs:716-860`;
- `formats/src/fb2.rs:265-356, 650-690`;
- `formats/src/markdown/mod.rs:197-277`;
- `layout/src/plain_text.rs:61-90`.

Each copy has its own `next_y`, image placement and `pending_*` state. As a result, widows and
orphans, larger headings, footnotes or tables would each have to be built four times.

Target:
- a new crate, `paperust-doc`, with no dependencies. It defines a resumable stream of events:
  `BlockStart{style, role}`, `Run{text, InlineStyle}`, `Image{handle, w, h}`, `Anchor{id}`,
  `PageBreak` and `BlockEnd`, each tagged with a `SourcePos`;
- the parsers only turn markup into events, so they can be fuzzed without fonts;
- one `Paginator` in layout;
- dependency direction:
  - formats depends on doc and on an `ImageSink` trait;
  - layout depends on doc and on the `Shaper` and `Hyphenate` traits;
  - the app wires in fonts, hyphen and image;
- `plain_text.rs` and the encoding detection move to formats.

### D5. A stable reading position, `SourcePos` — REWRITE

Today the position is a page index, plus chapter and permille, plus a fuzzy word search
(`app/src/reader.rs:47, 100, 155, 261`). `TextLine.source_first/last` count words inside one
`ParsedText` only. Bookmarks do not survive a change of font or margins.

Target:
- `SourcePos { spine: u16, byte: u32 }`: an offset in the decompressed chapter, at the start of a
  word;
- every page record stores its first `SourcePos`, and a page is found again after a relayout by
  binary search;
- table-of-contents entries, anchors and bookmarks are stored as `SourcePos`.

This is also the base for search, highlights and footnotes.

Done 2026-12-18 (stage 3, step 2; [DOC_IR.md](DOC_IR.md), "The position, stored"): every word
has the position of its run plus its offset, `Page::start` is that of the page's first word or
picture, and the word indexes of `TextLine` are gone. The page record of `pages.bin` (format 2)
holds the start, six bytes read alone for a binary search; the place is `pos=spine:byte`, and the
bookmarks keep positions. Chapters, anchors and part starts stay pages: nothing reads a position
of theirs yet (the table of contents goes by the pages of the current layout), and one would cost
8 bytes per chapter held. A relayout lays the book out until the page that holds the saved
position. The places of the form before are converted once, the place on opening and the
bookmarks when the menu first lists them; the fuzzy word search is kept only for that
conversion. Saved positions do not store `PARSER_VERSION`: a place without `parser=` is of
version 1.

### D6. Security model — IMPROVE, a product priority

Today:
- the hotspot is open (`fw/src/net.rs:372`, `AuthMethod::None`);
- the web API has no authentication. The `Origin`/`Host` checks (`net/src/server.rs:404-409`)
  pass when the header is missing;
- `/api/firmware` (`server.rs:448`) stages an image that is checked only for integrity, not
  signed;
- LocalSend and IPP accept any sender;
- tokens come from `RandomState` (`net/src/lib.rs:22`).

Target:
- a WPA2 hotspot with a random passphrase, shown on screen as text and as a QR code;
- a session PIN or token shown on the screen, required for every POST;
- the user confirms on the device before an update is written;
- images signed with Ed25519 (`ed25519-compact`);
- a `Rng` trait over `esp_fill_random` and `getrandom`.

Status: the hotspot passphrase, the access code and the confirmation were done in stage 0; the
signatures and `Rng` in stage 5, step 2 (2026-12-20), with the signature kept in the
descriptor rather than appended, so that the PapyriX updater still installs Paperust.

### D7. Crash-safe storage behind a trait — IMPROVE

`library::write_atomically` (`app/src/library.rs:25`) and `Settings::save` write the temporary
file, then `remove_file(path)`, then `rename`. A power cut between the remove and the rename
leaves no file, and there is no `sync_all`. Three other modules (wifi, calibre_password,
game2048) each do it differently, and better. About 15 modules call `std::fs` directly. The text
formats have no version.

Target:
- `trait Storage` (read, `write_durable`, list, metadata), passed in through the context;
- a std implementation for the firmware's VFS and for the simulator, and an in-memory one for
  tests and fault injection (power cut, full card);
- `write_durable` writes the temporary file and calls fsync, renames the old file to `.bak`, then
  renames the new one;
- `read_durable` falls back to `.bak`;
- a `v=` line in every format.

### D8. One code base for the C3 and the S3, with a memory profile — IMPROVE

Owner's decision (2026-12-15).

The numbers this is based on are heap measurements in the simulator (PLAN, section 8), with the
frame buffer (about 51 KB) and the font table included:
- opening and laying out a text book takes about 160 KB of the C3's 380 KB;
- an EPUB with PNG pictures takes about 196 KB.

The network part (the Wi-Fi driver, lwIP, thread stacks of 16 to 24 KB) has not been measured on
a device. A font from the card is read whole into RAM today, about 220 KB, so it does not fit on
the C3.

The rules:
- **One code base, a runtime profile.** The board gives a `Profile` (`Lite` on the C3, `Full` on
  the S3 and the PC). Features are the same; the profile sets limits and quality: `Limits` (B11),
  `MemoryBudget` (I4), the glyph cache size, the layout window and page pre-rendering. A
  feature is absent on `Lite` only where it physically does not fit. The simulator runs `Lite`
  with `--board x3` or `--board x4`.
- **Exclusive memory modes on the C3.** While the radio is on, the open book is unloaded: layout
  state, glyph cache, images. When the radio goes off, the book is reopened at the same
  `SourcePos` (D5), without a reboot. Only one network service runs at a time. Built in stage 4,
  step 3 (`Limits::book_with_radio`).
- **Compile-time features only for TLS.** mbedTLS and everything built on it (book catalogs and
  update download over HTTPS, LocalSend over HTTPS) is built only into the S3 image. Catalogs and
  updates over plain HTTP are in both.

| | Both | Reduced on the C3 | S3 only |
| --- | --- | --- | --- |
| Books | all formats, CSS, hyphenation, widow and orphan control, `SourcePos`, footnotes | greedy line breaking, a glyph cache of 8 to 16 KB, smaller image limits, no page pre-rendering | Knuth-Plass, layout on a background thread, page pre-rendering in PSRAM |
| Fonts | `.epdfont` v2, read from the card on demand | small glyph cache | a whole font held in RAM |
| Network | web server, Calibre, LocalSend over HTTP, IPP, mDNS, signed updates, OPDS over HTTP | one service at a time, the book unloaded | TLS: OPDS, LocalSend and the update over HTTPS |

The first step is to measure on an X3 or an X4 how much heap is free once the radio is up (the
`heap …` lines of the device log, stage 1 step 6). That number sets the `Lite` limits for the
network.

## 4. Findings by layer

Severity: H high, M medium, L low.

### 4.1 App, UI, gfx

| # | Sev | Verdict | Problem | Target |
| --- | --- | --- | --- | --- |
| A1 | H | REWRITE | `Shell` (`shell.rs:327`, about 40 fields). `Box<Reader>` sits in 7 `State` variants, and the same 7-arm `match` is repeated. 12 transitions use `mem::replace(&mut self.state, State::Browser)`, so an early return silently drops into Browser | `App { session: Option<OpenBook>, settings, stores, power, nav: Vec<Box<dyn Screen>> }`. `Screen::event(ev, &mut Ctx) -> Transition` (Stay, Redraw, Push, Pop, Replace) and `Screen::draw`. One module per screen |
| A2 | M | REWRITE | Three screen protocols: `MiniApp`, `networks::Outcome` (also used by the Calibre and firmware pages) and `transfer::Outcome`, each with its own `after_*` glue | One `Screen` trait (generalise `MiniApp`) |
| A3 | H | REWRITE | Menus are integer codes (`MENU_*`, `shell.rs:47-58`, arithmetic with the light row offset). `Settings.chosen: [usize; 14]` is a set of indexes into `CHOICES` | `MenuItem { label, value, action: MenuAction }`. A typed `Settings` (`FontSize`, `Language`, `Orientation`…) with a declarative key=value codec and a version |
| A4 | M | IMPROVE | `Result<_, String>` everywhere (reader.rs, fonts.rs) | `enum AppError { Io, Layout, BookGone, CacheCorrupt, … }`, translated on the message screen. Recovery policy, for example a relayout on `CacheCorrupt` |
| A5 | M | IMPROVE | Every key press rebuilds all menu rows with `format!`; the settings screen reads `wifi.txt` from the card on every cursor move (`shell.rs:596-655`) | A list widget over `RowSource { len(), row(i, &mut buf) }` that draws only the visible rows. Cached counters |
| A6 | M | IMPROVE | A gray refresh reads the page from the card and decodes its images 3 or 4 times (`reader.rs:657-684`) | Load a `PageView` once, then `draw(page, plane)` |
| A7 | M | IMPROVE | Power is loose flags (`worked`, `light_timed_out`, `sleeping`, `standby`, …) plus "return home" flags in three places | `enum Power { Awake{…}, Standby{…}, Asleep }`. The return target comes from the navigation stack |
| A8 | M | REWRITE (shrink) | About 25 public `draw_*` functions in paperust-ui are never called. `Theme` is a bag of bools and a `u8` color. Text is `AsRef<[u8]>`. The keyboard control codes are `u8`, and a board quirk (`front_lrbc`) lives in the UI | Move the list, dialogs, keyboard and status bar into ui as widgets that keep state. `&str`. `Theme { ink, paper, metrics }` in `Ctx`. Delete the dead ports |
| A9 | L/M | IMPROVE | gfx: the orientation and the render mode are sticky renderer state (touch depends on "the orientation drawn last"). `fill_rect` maps every pixel through the rotation. `draw_text` clones the `FontFamily` on every call | A `Canvas { fb, orientation, mode }` per frame that collects dirty rectangles. Fills by byte spans. A `FontId` newtype |
| A10 | L | REWRITE (shrink) | `migrate.rs` (764 lines) carries over C++ data | Only the one-time settings import of D2 (about 150 lines); `paperust-migrate` is removed |
| A11 | L | IMPROVE | Device capabilities are ad hoc setters (`set_touch_screen`, `set_front_light`) | `Capabilities` given to the constructor |

### 4.2 The book pipeline: formats, layout, text, hyphen, fonts

| # | Sev | Verdict | Problem | Target |
| --- | --- | --- | --- | --- |
| B1 | H | REWRITE | No IR; four paginators | D4 |
| B2 | H | REWRITE | Fragile position | D5 |
| B3 | H | IMPROVE | Suspension lives only in memory: after a restart a book is parsed again from the start (`app/src/reader.rs:300-308`). About 10 `pending_*` fields (`chapter.rs:353-425`) | Layout per spine item with checkpoints at block boundaries (spine, byte, stack of open styles). One page file per chapter, so a relayout starts at the current chapter |
| B4 | M | IMPROVE | `pages.bin` has no magic and no version. The key is `fnv(format!("{config:?}"))` (`app/src/library.rs:76`), which breaks when fields change order and does not change when the algorithm does. `open()` seeks once per page. Every `LineWord` owns a `Vec<u8>` | A header `{magic, fmt, algo_ver, config_hash over explicit fields, source_fingerprint}`, an offset index at the end, and a page as one byte arena plus spans |
| B5 | M | IMPROVE | Greedy line breaking. The pixels left over when justifying are dropped (`parsed_text.rs:467`). No widows or orphans, no keep-with-next. One line height for the whole book. The indent is em-spaces inside the word. A soft hyphen in the content marks the pieces of a split word | Spread the leftover pixels. Widow and orphan control and keep-with-next in the shared paginator. Font key `{family, size_step, style}`. The indent becomes a box property. A `hyphen_after` flag. Knuth-Plass over the 512-word window, on the S3 only |
| B6 | M | IMPROVE | CSS: only `tag`, `.class` and `tag.class`; no specificity; two `format!` calls per class per element (`css.rs:338-366`). No `font-size`, `text-indent`, `line-height`, `break-*`, `white-space` or `display: inline` | Selectors compiled to `(tag_id, class_hash, specificity, order)`. One descendant combinator over the stack of open elements. The missing properties, with sizes as 5 to 7 steps |
| B7 | M | REWRITE | Shaping is bolted on. Latin is measured by its ink box, Arabic and Thai by the sum of advances (`epdfont.rs:283-310`). RTL only flips the alignment, with no bidi. CJK has no kinsoku | A `Shaper` trait: `shape(run, font) -> [GlyphPos]`, used by layout and by the renderer. Advances everywhere. Minimal UAX #9 and UAX #14 |
| B8 | H on C3 | IMPROVE | `.epdfont` v1: advances are integer `u8`, there is no kerning and no glyph IDs, and every measurement does a binary search with no cache. A font from the card is read whole into RAM (about 220 KB per face) | `.epdfont` v2: a directory of sections, metrics read from the file in place, an LRU glyph cache of 16 to 32 KB, kerning pairs, advances in 1/16 px, string IDs |
| B9 | M | IMPROVE | ZIP: the central directory becomes `Vec<ZipEntry{name: String}>` with limits of 10k entries and 4 MB. The archive is opened again for every chapter and every image (`source.rs:157`, `images.rs:256`) | Open once and keep a compact index (name hash, offset, sizes) behind `Rc`. Limits per target |
| B10 | L | IMPROVE | Text is `Vec<u8>`. There are two UTF-8 decoders with different error handling. `detect_language` maps all Latin text to `en` | Validate once at the source, then `&str`. One decoder. Trigrams for the 7 languages |
| B11 | L | IMPROVE | About 40 scattered limit constants | `Limits` per target (C3, S3, PC) |
| B12 | L | IMPROVE | No fuzzing of `PageStore`, `EpdFont::parse`, the hyphenation tries or shaping | Add targets |

### 4.3 Images

| # | Sev | Verdict | Problem | Target |
| --- | --- | --- | --- | --- |
| I1 | M | REWRITE (delete) | Two inflate implementations in the firmware: `miniz_oxide` in formats and a tinfl port in `image/src/inflate.rs` (879 lines) | `miniz_oxide::InflateState` everywhere. Done (stage 5, step 4): `inflate.rs` deleted, PNG inflates with `miniz_oxide` |
| I2 | M | REWRITE | No common decoder interface. PNG calls back once per pixel. The scale → tone → dither → encode glue is repeated four times in `convert.rs` | `trait RowSource { info(); next_row(&mut [u8]) }` and one `Pipeline<S>`. Done (stage 5, step 4): `next_row` lends the row from the decoder; PNG gives whole scanlines |
| I3 | M | IMPROVE | Only Atkinson dithering, which drops 1/4 of the error and crushes the shadows. Contrast is fixed at 1.35. Scaling averages in gamma space | `Dither { Atkinson, FloydSteinberg (serpentine), Ordered/BlueNoise }`, a tone LUT, averaging in linear light, levels measured on the panel. Done (stage 5, step 4) in paperust-image, Bayer for ordered; the reader keeps Atkinson and 1.35 until the levels are measured on the panel |
| I4 | L/M | IMPROVE | Uneven memory limits: PNG scanlines up to 64 KB, BMP width at most 2048, JPEG up to 16384². Progressive JPEG refuses files over 512 KB, so real covers silently fail | A `MemoryBudget` per board in `ConvertConfig`. Done (stage 5, step 4): `Limits::image_memory` and `image_max_size` |

### 4.4 Network

| # | Sev | Verdict | Problem | Target |
| --- | --- | --- | --- | --- |
| N1 | H | IMPROVE | No authentication | D6 |
| N2 | M | REWRITE | Four HTTP or framing stacks and three transport traits: `http.rs`, `localsend/http.rs` and `net.rs`, `ipp/http.rs` and `transport.rs`, and Calibre's `Wire`. They differ in limits, keep-alive and chunked encoding | One `http_core`: the head parser (`httparse` or the LocalSend `HeaderParser`), one body decoder (`ChunkDecoder`), and one buffered `Conn` with a deadline budget (`Budgeted` moves from the firmware) |
| N3 | M | IMPROVE | The web server runs on the main loop, one connection at a time, for up to 30 s plus the data budget (`fw/src/net.rs:517-526`). The UI freezes | A worker thread on the same pattern as `worker.rs`. Later, one network thread for all the sans-IO services |
| N4 | M | IMPROVE | Uploads are processed byte by byte: `Instant::now()` per byte, and a `Vec` per partial match of the boundary (`http.rs:264, 609-650`) | `memchr::memmem` over the buffer, and whole slices to `UploadSink` |
| N5 | M | IMPROVE | Only HTTP is fuzzed. IPP attributes, raster RLE, mDNS (compression pointers), chunked and the JSON scanners are not | One fuzz target each, run in CI with a short time budget. Done (stage 5, step 3): a target for every network parser, the firmware image check and the remote API; `just fuzz-all` |
| N6 | L/M | IMPROVE | mDNS is one service per socket with no probing. The web server is not advertised | One responder on port 5353 with a registry of services: `paperust.local`, `_http._tcp`, IPP |
| N7 | L | IMPROVE | IPP has its own BMP writer and scaler; there are two JSON scanners and their own SHA-1 and SHA-256 in different crates | Reuse image (`RowEncoder`, `RowScaler`) and one crypto module (or `sha1_smol`, `sha2`). Done (stage 5, step 3): one `json` module, the BMP header from image; the scaler and the hashes stay, measured |

### 4.5 Platform, panels, firmware

| # | Sev | Verdict | Problem | Target |
| --- | --- | --- | --- | --- |
| P1 | H | IMPROVE | No runtime power management: no `CONFIG_PM_ENABLE` or tickless idle; `FREERTOS_HZ=1000`. The main loop and the input thread poll every 10 ms | DFS and automatic light sleep. Buttons and the GT911 INT pin as GPIO interrupts. `next_event(deadline)` with the deadline taken from the app |
| P2 | H | REWRITE | Two firmware `main`s with copied code | D3 |
| P3 | M | REWRITE | platform is at the wrong level. `Display` and `Clock` have no implementations. `RefreshMode` is defined twice (`platform/src/display.rs:6`, `epd/src/lib.rs:24`). Every chip has its own bus trait (`RegisterBus`, `RtcBus`, `Bq27220Bus`) | `paperust-hal`: the traits the app uses, with one `RefreshMode`. `paperust-drivers`: GT911, BQ27220, the RTCs and epd, all over `embedded-hal` `I2c` and `SpiDevice` |
| P4 | M | IMPROVE | `Panel` returns `bool` (`epd/src/lib.rs:44`). A gray frame takes 4 ordered calls. `X4ProDriver` lives in epd, but `C3Panel` lives in the firmware | `Result<_, PanelError>`, `show(FrameRef::{Mono, Gray4}, mode)`, `probe() -> AnyPanel` in epd. A refresh scheduler (partial-refresh counter, forced full refresh, ghosting) in the runtime |
| P5 | M | IMPROVE | OTA is confirmed on the first screen and before *any* deep sleep (`main.rs:187-191, 391`). A crash after the first screen is already permanent | Confirm after N seconds of uptime, one successful read from the card and a quiet idle, never on the way to sleep. A counter of unconfirmed boots. A signature (D6) |
| P6 | L/M | IMPROVE | The S3 picks its board through a feature and a `const BOARD`; the C3 detects it at runtime | One bin per chip family, the board found at runtime, boards described as data (pins, panel, capabilities) |
| P7 | L | IMPROVE | About 80 `unsafe` sites spread over the firmware (`heap.rs` 11, `c3/power.rs` 10…) | One safe module `esp_sys_ext` |
| P8 | M | IMPROVE | CI builds only the X4 Pro image; the C3 image is never compiled | A `{x4pro, xteink-c3}` matrix with a size report and heap regression checks (`just heap`) |
| P9 | L | IMPROVE | `xteink_c3_power.rs` (1,275 lines) mixes the ADC curve, the BQ27220 driver and the board's power policy | Split into the driver, the battery estimate and the policy in the board descriptor |
| P10 | L | IMPROVE | The toolchain is `channel = "esp"` with no version; `sdkconfig` is split over three files and is not checked | Pin the toolchain version. Commit an sdkconfig lock or a diff check |
| P11 | L | IMPROVE | `lut.rs` has 18 lines: no temperature compensation, no fast A2-type mode | Waveform management per panel, with temperature input |

## 5. Plan

The order follows the dependencies. Sizes: S up to 2 days, M up to a week, L 1 to 3 weeks. Each
step ends, as now, with a green `just check`. From step 1 on, it also needs the firmware build of
both images.

### Stage 0. Urgent fixes (S, independent of each other)

1. `write_durable` and `read_durable` (D7, without the trait for now) in place of
   `write_atomically` and `Settings::save`; fsync.
2. OTA confirmation policy (P5).
3. A WPA2 hotspot with a random password and a session PIN for POST requests (part of D6).
4. CI builds the C3 image (P8).
5. A header with magic and version for `pages.bin`; a config hash over explicit fields (part of
   B4).

### Stage 1. Foundation (L)

1. Repository layout (D1). Move the product crates into this repository first: the product
   refactors below cross them. The general-purpose crates get their own CI without siblings and
   tagged versions as each one becomes independent (formats, layout and doc only after stage 3).
   Done in December 2026: app, ui, gfx and platform in `crates/`; the built-in faces in
   `paperust-builtin-fonts`; `PageStore` in paperust-app; the web routes and page in
   `paperust-web`. The cover and thumbnail files of formats and `RenderConfig` of layout moved
   with D4 (stage 3, 2026-12-18), and formats got its own CI without siblings. Left for later
   steps: the paths of the reader's data
   folder in `card.rs` of net become configuration with the `Storage` trait (step 5).
2. Leave PapyriX behind (D2): freeze the goldens as the project's own snapshots, delete the
   Docker oracles and the parity modes, replace `migrate.rs` and `paperust-migrate` with the
   one-time settings import, and use Paperust's own board descriptor and NVS namespace.
   Done in December 2026: the one-time settings import (`app/src/import.rs`) replaced
   `migrate.rs` and `paperust-migrate`; the percent of a book carried over from PapyriX went
   with them. The Wi-Fi networks of PapyriX came back into the one-time import on 2026-12-16,
   with the question whether to erase the imported PapyriX files. The web file manager's Fonts
   tab uploads to the reader's own `/.config/paperust/fonts` (2026-12-16). Its Locale tab writes
   `/.config/paperust/locale.txt`, which the reader does not read: it waits for language files
   (G13, A3). Nothing reads `/config/calibre.ini` or `/.papyrix/locale.txt`.
   Done 2026-12-16 (owner's decisions of the day): the Sleep tab uploads one picture (JPEG, PNG
   or BMP by its first bytes, at most 4 MiB; the page scales larger pictures to 1056 × 1600 and
   sends a JPEG) to `/.config/paperust/sleep/image`, shows and deletes it (`/api/sleep`,
   `/api/sleep-image`, `/api/sleep-delete`); the reader's "Sleep screen" has a third value,
   "Custom image". The picture is converted at a sleep, not on upload: the reader knows its
   screen, the web crate needs no decoder (it checks the three signatures paperust-image
   reads, copied), and nothing decodes while the radio holds its memory: not the sleep that
   leaves the file transfer screen, nor one where the C3's largest free block is under 112 KiB.
   The conversion is that of the covers (1 bit, dithered, scaled to fit the portrait screen of
   the board) into `sleep/frame.bmp`; `sleep/frame.src` records the picture's length and
   modification time and the screen size it was made for, or that the picture failed, so that
   a new picture or another board makes the frame again and a bad picture is not tried at every
   sleep. The web server removes both with every new picture; a missing or undecodable picture
   falls back to the cover, then the text. PapyriX's custom sleep screen imports as "Custom
   image"; its `/sleep` BMP files are not used. The page re-encodes every JPEG through the
   browser (EXIF orientation, CMYK). Peak heap of the conversion at
   2048 × 3072 on the X3 (`just heap`, above the frame and the font table): baseline JPEG 57
   KiB, RGBA PNG 77 KiB, progressive JPEG 103 KiB. The Themes tab is gone, and so is the
   `.theme` upload: a "Theme" setting (Light, Dark) on the reader's settings screen, where the
   other display settings are and which owns `settings.txt` (the web server never writes it).
   Dark inverts the frame in the runtime on its way to the panel and back after it (two passes
   over some 50 KB), so drawing, snapshots and partial refreshes are unchanged; anti-aliased
   pages go black and white then, as the gray waveforms only lighten black; the sleep screen and
   the clock asleep are not inverted (a cover is no negative, and the timer wake of the clock
   draws on the sleep frame); a switch of the theme is a full refresh.
3. `paperust-hal` and `paperust-drivers` (P3, P4): one `RefreshMode`, `Result` from the panel,
   `AnyPanel` in epd.
   Done in part, date 2026-12-16: epd's `Panel` has one `show(bus, FrameRef, mode, turn_off)`
   (`FrameRef::Mono`, or `FrameRef::Gray4` with its planes drawn on demand by a `PlaneSource`)
   and `deep_sleep`, both returning `Result<(), PanelError>`; the drivers keep the steps of
   their C++ counterparts as methods for the snapshot tests, whose traces did not change.
   `AnyPanel` in epd replaced `X4ProDriver` and the firmware's `C3Panel`, with the bus timing
   of each controller; the firmware only decides the X3 controller (`x3_controller`) and sets
   up the pins. The new `paperust-hal` re-exports epd's `RefreshMode` as the one refresh mode
   of the app, the simulator and the panels, and holds `Clock` (implemented for the boot
   `Instant`, used by the firmware). `UpdateSlot` stays in `platform::firmware` next to
   `write_update`: it belongs to the firmware image rules, and platform depends on neither hal
   nor epd. The
   `Display` trait of platform had no implementation and no user and was removed: the panel
   output of the app becomes `Host::show` of step 4. No traits for the front light, input or
   battery were added; the app has none today, and `Host` (D3) defines them.
   Drivers done 2026-12-16: the GT911, BQ27220, BM8563 and DS3231 drivers moved from platform
   to the new repository `paperust-drivers` (owner's decision: a repository of its own, epd
   stays apart), one `no_std` crate with a module per chip over `embedded-hal` 1.0 `I2c` (and
   `DelayNs` with a millisecond `Clock` for the BQ27220 load), with transaction tests on
   `embedded-hal-mock`. `RegisterBus`, `RtcBus` and `Bq27220Bus` are gone; the firmware gives
   every driver one `SharedI2c` over the shared `I2cDriver`, with the transfer timeouts of
   before (the `embedded-hal` methods of `I2cDriver` would wait forever). Platform keeps what
   the boards make of the chips: touch gestures, `GaugeMonitor` (the polled and filtered gauge
   reading, P9), the ADC battery and the power policy of the C3 boards, and `rtc::DateTime`,
   re-exported. The CW2017 gauge of the X4 Pro followed the same day: `cw2017::Cw2017` in
   paperust-drivers sets the gauge up and restarts it as before, and platform's
   `battery::Cw2017Monitor` polls it once a second and keeps the last good value; `GaugeBus` is
   gone, and the firmware gives the gauge a `SharedI2c` with its 10 ms timeout.
4. `paperust-runtime` with `Host` (D3): one loop for the S3, the C3 and the simulator, and
   `Effect`s instead of `take_*`.
   Done 2026-12-16: `Shell::step(Step) -> Vec<Effect>` (`Radio`, `Show`, `Update`) is the
   app's only output to the platform; `take_net_request` and `take_firmware_update` are
   internal. `crates/paperust-runtime` holds the loop in the firmware's order (`Runtime::run`,
   one `Runtime::pass` after another) and `Host`, which lives there and not in hal because it
   speaks the app's types: `show(FrameRef, mode, orientation)`, `grayscale`, `light`,
   `sleep(clock)` (diverging on the device, returning in the simulator), `next_event`,
   `rest`, `power`, `radio`, `radio_news`, `serve`, `radio_demand`, `ota`, `restart`, `pass`,
   and hal's `Clock` for `now_ms`. The X4 Pro (`host::X4Pro`), the C3 (`host::XteinkC3`) and
   the simulator are boards under it; the loop's tests run on a scripted host. Kept in the
   adapters behind `Host` methods: the sleep sequence of each board, the C3 radio driver
   started on demand (`radio_demand`, D8), the OTA write and the update at start from
   `force_update.bin` (`update::forced_at_start`, outside the loop, before the first screen).
   `next_event` does not wait yet: the loop polls as before, and a deadline comes with light
   sleep (P1). The simulator now shows the frames of a radio that answers at once as the
   device does: the answer's frame first, then the event's frame.
   Known issues, older than the runtime and kept as they were, for a follow-up:
   - the front light goes off (or starts its fade) before the sleep screen is drawn, not after:
     the shell is asleep when the radio's pass of the same step gives the light its level;
   - when the radio answers in the same pass (the hotspot, or any request without a radio),
     the answer's screen is drawn into the frame buffer before the event's frame is shown, so
     the panel refreshes twice with the answer and the event's own screen ("Scanning...",
     "Connecting...") never shows.
5. `Storage` as a trait with an in-memory implementation (D7, all of it).
   Done 2026-12-16: `paperust_hal::storage::Storage` (hal, as the card is hardware the app, the
   firmware and the simulator share, and the trait speaks only `std::io` and paths) has the
   operations of a file system (`open`, `create` with `WriteFile::sync`, `metadata`, `list`,
   `create_dir_all`, `rename`, `remove_file`, `remove_dir`) and, on top of them, `write_durable`,
   `open_durable`, `read_durable_to_string` and `remove_durable`, the algorithm of step 0.1 moved
   from `app/src/store.rs` without a change: the same paths, the same order (temporary file, fsync,
   old file to `.bak`, rename, backup removed), the same errors. `StdStorage` is `std::fs` (FAT
   under the VFS on the device, a folder in the simulator); `MemoryStorage` is a card in memory with
   the rules of FAT (no rename over a file), which fails any one operation, cuts the power before
   any one (unsynced data is lost) or fills up. `Shell::new(storage, sd_root, footer)` takes an
   `Rc<dyn Storage>` (an `Arc` since G10); the objects that keep a file (last and recent books, statistics, `BookFiles`,
   Wi-Fi, the update and password screens, the browser) hold a clone, functions take `&dyn Storage`,
   and `apps::Context` carries it. Everything the app reads and writes itself goes through it:
   settings, the place, bookmarks, chapters and cache state of a book, the last and recent books,
   statistics, Wi-Fi, the Calibre and hotspot passwords, the 2048 save, the import and its list, the
   move of the old data folder, the sleep picture, frame and record, font families and files,
   listings, thumbnails, page pictures and the firmware file. Kept on `std::fs`: `PageStore`
   (`pages.bin`, read and written in place, a cache rebuilt when lost; since page cache v2 one
   file appended to and kept open, synced, cut at a torn tail, as `Storage` has neither append
   nor long-lived handles) and the removal of the book's `images/`; what paperust-formats reads and writes itself
   (books, the archive entries it unpacks, the copies of a cover image it finds; the covers,
   thumbnails and pictures are the app's since D4, still on `std::fs`); paperust-web, which
   serves any file of the card on the server thread through the upload helpers of paperust-net;
   and paperust-net, whose `card.rs` keeps
   its data-folder paths: a library of its own repository cannot depend on hal (D1), so the
   configuration of those paths waits for a trait in a crate below both. `src/storage_tests.rs` of
   the app writes every durable file on a `MemoryStorage` that fails or loses its power at each
   operation in turn. They found that the sleep frame of another screen, or one whose record a power
   loss cut off, was never replaced on FAT (the rename onto it failed, and the picture was marked
   failed); the old frame is now removed first. They also showed that a power loss during the
   one-time import after the data folder was made skipped the import at the next start (the folder
   is its mark): the import now writes to `/.config/paperust.import` and renames it to the data
   folder last, and a failed write, too, leaves no data folder. Not done: the `v=` line in every
   format, a change of the files. The sleep picture is converted between `File`s
   (`Storage::open_std`, `create_std`), for which paperust-formats builds the converter of
   paperust-image already: through the boxed files it was built a second time, 27.6 KB; the tests
   convert on the card in memory through those. The image grows by about 7 KB (x4pro 4,646,752 B,
   C3 4,676,096 B).
6. `Profile` (`Lite`, `Full`) given by the board, and a device measurement of the free heap with
   the radio up on an X3 or an X4 (D8).
   Done 2026-12-17, except the measurement itself, which waits for the owner's device:
   `paperust_platform::Profile` lives next to `Board`, which gives it (`Board::profile`: `Lite`
   on the X3 and the X4, `Full` on the X4 Pro), so the firmware of both chips and the simulator
   (`--board x3|x4` `Lite`, `x4pro` `Full`) take it from one place with no new crate edge (hal
   holds traits; a board fact is platform's). The shell gets it through `Shell::set_profile`,
   like the other board facts until `Capabilities` (A11), `Full` by default (the PC, the tests);
   the remote images derive it from the board. `Profile::limits` gives `Limits`, which so far
   holds the values that already differed between the boards, unchanged and pinned by a test:
   `sleep_image_block`, the free block the custom sleep image waits for (112 KiB on `Lite`, the
   former `SLEEP_IMAGE_BLOCK` of the shell; none on `Full`), and `remote_parked`, the requests
   of the remote API that may wait (2 on `Lite`, 4 on `Full`; the simulator keeps 8). The mirror
   of paperust-remote took its own `Profile` with the same two values; it takes the board's now,
   and the simulator's remote image on the X3 and the X4 mirrors as `Lite` in display mode, as
   the C3 does (remote mode stays `Full`: no device runs it on `Lite`). No other behaviour
   changed. Left where they are, as they are the same on every board today or belong to
   libraries of their own repositories that take no product profile (D1): the image
   limits of paperust-image (2048 × 3072, a progressive JPEG up to 512 KiB, a PNG scanline up to
   64 KiB) and the `progressive_jpeg: true` of every conversion (the sleep image here; covers and
   page pictures in paperust-formats); the ZIP limits of formats (B9); the upload chunk (1436 B)
   and Calibre's chunk (4 KiB) of paperust-net and the upload caps of paperust-web (4 MiB for a
   font or a sleep picture); the layout steps of the reader (`BATCH_PAGES`, `LOOKAHEAD_PAGES`),
   which become the layout window of stage 3; the PSRAM thresholds of the X4 Pro's allocator,
   the stacks of the threads and the remote image's place for gray planes (memory or the card),
   which are the firmware of one chip. They join `Limits` when a stage makes them differ (B11 and
   B9 in stage 3, I4 in stage 5, page pre-rendering; the glyph cache joined with B8). The C3 image
   logs `heap <point>: free N B, lowest N B, largest block N B` (free heap now, the lowest it
   has been since start, the largest free block, all over `MALLOC_CAP_8BIT`) at start, with
   the panel and the card, with the shell, with the first screen, every 30 s (`alive …`), and
   now also `with a book open` and `with the book closed`, `connected` (the station has its
   address), `with the hotspot` and `serving` (the web server listens), besides `before the
   radio`, `with the radio` (the driver up) and `without the radio` (the driver dropped). How
   the owner takes the measurement and what to send back: the site's
   [Verification](https://paperust-site.paperust.workers.dev/developers/verification/#the-c3-memory-measurement)
   page.

### Stage 2. The app (L)

1. The `Screen` trait and the navigation stack; `Shell` taken apart into screen modules (A1, A2).
   Done 2026-12-17. One trait, `Screen` (`screens/mod.rs`): `event(Event, &Renderer, &mut Ctx)
   -> Transition` and `draw(&mut Renderer, &mut Ctx) -> Result<Drawn, String>`, with defaults
   for the rest (`kind`, `orientation`, `resume` when the screen is on top again,
   `prepare_sleep`, `service`, `web_access_code`, `keeps_awake`). `Event` is a button, Back, a
   tap, a swipe, news from the radio or the update; `Transition` is `Stay`, `Redraw(mode)`,
   `Push(screen, mode)`, `Pop`, `PopToRoot` and the moves the shell does itself: `Turned` (the
   count of turns between clean refreshes), `Home`, `Library`, `OpenBook`, `Error`, `Work`,
   `Sleep`, `Start`. `MiniApp`/`AppAction`, `networks::Outcome` (which the Calibre password and
   update pages also used) and `transfer::Outcome` are gone, and so is their glue: the 2048 game
   and the pages implement `Screen` like the screens of the shell. The `apps` module, public
   only for `MiniApp`, is private now: no other crate used it. A screen module each in `screens/`:
   home, library, reading, book menu, "Go to", statistics, settings, apps, the message and the
   long-work screen, the import question. What the screens share is `Ctx` (`ctx.rs`: storage,
   settings and the settings being edited, the stores, the browser, the reading session, the
   board facts, the requests to the platform). The open book is `Ctx::book`, outside the stack
   (`Nav`, never empty), so a menu over it never moves it and the reader is allocated once; a
   navigation allocates one small `Box<dyn Screen>`, a page turn nothing new. `Shell` keeps the
   stack and what is not a screen's: long work and opening a book (`shell/opening.rs`), sleep,
   the clock and the light (`shell/power.rs`, whose loose flags are A7), the refresh count and
   the gray planes. `Replace` was not needed: the screens that replace all others (a message,
   long work, the page of a book just opened) are put alone on the stack by the shell. The menu
   rows stay integer codes until A3. `shell.rs` was 5,815 lines; `shell/mod.rs` is 597 lines,
   with 225 in `opening.rs`, 273 in `power.rs` and the tests in `shell/tests.rs`. No behaviour
   changed: every snapshot and test passes as it was, and the simulator's frames, refreshes and
   radio requests over 465 scripted and random sessions on the three boards are the same as
   before. An error message still draws nothing when redrawn (it is drawn once, as it comes), so
   a redraw over it, such as the one at a wake, shows whatever the framebuffer holds; that is
   as before, left for A4. The images stay the size they were (x4pro 4,648,224 B, 240 B less;
   C3 4,680,624 B, 2.2 KB more): `Screen` has no `Debug` supertrait, which put the formatting
   code of every screen into the vtables. The heap peaks of `just heap` are the same at home,
   reading and sleep; the shell's own allocations are the same with a book opening.
2. Typed `Settings` and `MenuItem` (A3); `AppError` (A4); `Power` (A7).
   Done 2026-12-17: `Settings` has a typed field per setting (`FontSize`, `Alignment`,
   `LineSpacing`, `Indent`, `Margins`, `Orientation`, `Language`, `SleepScreen`, `ClockHours`,
   `DateFormat`, `AutoSleep`, `BatteryClock`, `Theme`, `LightTimer`, on and off as `bool`); a
   value has its name in the file and its text (`Choice`), and one table of keys (`Key::ALL`)
   gives the order of `settings.txt` and how each key is read and written. The file starts with
   `v=1` (D7); the release before ignores it, as any key it does not know, and the samples in
   `app/testdata/settings` (as written, from the first release, hand-edited with garbage, not
   UTF-8) and the PapyriX import load with the values that release (dd92e4a) wrote back for them
   (`unversioned/`); that release, given the new files, read them as its own. The rows of the
   book menu and of the settings are typed actions (`BookAction`, `SettingsAction`) that one
   function finds from the row; a row is drawn from its action. `MenuItem` was not needed: an
   item holding its action would format every row, and read `wifi.txt`, on every key press to
   find one action, which A5's `RowSource` makes the same function. `AppError` (`BookGone`,
   `Archive`, `Unreadable`, `EmptyBook`, `Layout`, `CacheCorrupt`, `Io` of a working file,
   `Font`, `NoBook`) replaces `Result<_, String>` in the reader, the fonts, the library and
   `Screen::draw`; the message screen keeps it and words it in the language of the interface. The
   technical reasons (`cache: …`, `cannot open: …`) stay as they were, in English, as the test of
   the strings table wants them; no recovery was added (a page cache that does not open is laid
   out again when the book opens, as before; a page record that does not read back while
   reading is shown, and the cache is used again at the next opening). `Power` is
   `Awake { light_off }`, `Standby { minute }` or `Asleep { clock }`, with `Activity` (the clocks
   of the auto-sleep and of the light timer, and the work since the auto-sleep looked) kept in
   every state; where an error returns is read from the stack when a book is chosen (`Return`),
   in place of the shell's `home_opening`, the transition's `from_home` and the message's
   `home`. Fixed: an error message is drawn again whenever the shell draws, so a wake over it
   shows it again rather than the sleep screen. Nothing else changed: every snapshot and test
   passes as it was, and the 465 scripted and random simulator sessions on the three boards give
   the same frames, refreshes and radio requests as before; two sessions made for the fix (an
   error, sleep, wake) differ at the wake frame only. The images: x4pro 4,647,904 B (320 B less),
   C3 4,681,760 B (1,136 B more), remote 4,726,640 B and 4,761,920 B (496 B less, 608 B more).
   The heap peaks of `just heap` are the same as before within its noise.
3. ui: list, dialog and status bar widgets; dead code removed (A5, A8).
   Done 2026-12-17. The list is a widget of paperust-ui (`list.rs`, from the app): `ListState`
   keeps the selection, the scroll and one `Row` buffer (label and note), and draws from a
   `&dyn RowSource` (`len`, `row(index, &mut Row)`), asking only for the rows on the screen.
   Each list of the app is a small row source (the apps, the library with its recent book, the
   book menu, the settings, "Go to", the statistics, the saved and the scanned networks); a
   slice of `&str` is one too. The settings page counts the saved networks when it opens or
   comes back on top, not at each row it draws, so a key press no longer reads `wifi.txt`. A
   key press in a list now allocates about once instead of tens of times (allocations and bytes
   per Down press, measured over `Shell::step` with a counting allocator in the simulator: the
   settings 61 and 4,424 B before, 1 and 212 B after; the apps 10 and 881 B, 1 and 208 B; a
   library of 61 books 67 and 3,942 B, 5 and 286 B; the book menu 12 and 909 B, 3 and 264 B).
   A dialog is a `Dialog` (title, question, the two answers) that draws itself with one answer
   marked and gives the answer under a tap, for the four questions of the app; the status line
   under a page is `StatusBar`, which keeps the book's name and the line's text (two
   allocations less per page turn; the rest, about 119, is the page read from the cache, A6).
   The keyboard stays the `KeyboardView` the app keeps; its keys are an enum (`Key::Char`,
   `Backspace`, `Confirm`) in place of control bytes. `Theme` is `{ ink, paper, metrics }`,
   in the screens' context; the app draws in the light one, as the platform inverts the frame
   for the dark theme. Text is `&str` in every element (the keyboard's input stays bytes, as a
   password may be). Removed: 15 elements no screen drew (`draw_menu_item`, `draw_toggle`,
   `draw_file_entry`, the status bars, popups, overlays and the others) with their 23 golden
   scenes, and the board quirk of the front buttons, which no board of Paperust has; the UI
   crate is 2,046 lines of Rust, 226 less, with the list moved in. No frame changed: the UI
   goldens and every test pass as they were, and the 465 simulator sessions give the same
   frames, refreshes and radio requests. The images: x4pro 4,647,584 B (320 B less), C3
   4,680,960 B (800 B less), remote 4,725,952 B and 4,761,072 B (688 B and 848 B less).
4. gfx: `Canvas` with dirty rectangles (A9). Partial refresh of a region in the panel
   (growth G2).
   Done 2026-12-17, except the partial refresh, which stays G2. The `Renderer` holds the
   framebuffer and the `Fonts`, and no orientation or render mode any more. A frame is drawn on
   a `Canvas { framebuffer, orientation, mode }` made for it (`Renderer::canvas(orientation)`,
   `Canvas::with_mode` for a gray plane); a `View` is the same screen without drawing, to
   measure text, map touch points and hit-test. `Screen::draw` gets a canvas in the screen's
   orientation, `Screen::event` the view of the frame on the panel. The shell keeps the
   orientation of the frame it drew last (`Shell::shown_orientation`): taps and swipes are
   mapped with it, the gray planes of a page are drawn in it, and the runtime shows the frame
   with it, where all of them read the renderer's state before; the ten places that switched to
   portrait in the middle of drawing (the radio pages, the message, the sleep screens, the
   clock) are gone, and the message, the radio pages and the clock assert portrait in debug
   builds. A canvas
   notes the rectangles of the panel it writes (`Canvas::dirty`): at most eight, in a fixed
   array, glyphs, bitmaps and lines by their boxes, rectangles closer than 8 pixels merged, so a
   line or a page of text is one rectangle and the status line under a page makes three (its page
   number, charge and name). Tests check that they cover every pixel that changed, over random
   primitives in the four orientations and over the text and image scenes of the goldens;
   nothing sends them to the panel yet, as every screen still starts with `clear_screen`.
   `fill_rect` writes each panel row as whole bytes with masks at the ends, and a glyph or a
   row of a bitmap is mapped once at its corner and then by steps. Fonts are named by a
   `FontId` newtype (the built-in identifiers too; the layout keeps the number, so page caches
   are the same), and `draw_text` borrows the family instead of cloning it. On the host
   (`examples/bench.rs`, release build, medians of three runs, before and after): a fill of the
   whole screen 670 µs and 1.1 µs, a list row of 440 × 40 31 µs and 0.2 µs (landscape) to
   1.1 µs (portrait), a page of 28 lines 610 to 635 µs and 520 to 545 µs, a thousand texts of
   one letter 175 µs and 125 µs, 240 µs and 155 µs with a font from the card. On the C3 it is
   an estimate, not measured: at some 50 to 100 cycles at 160 MHz for a pixel through the old
   mapping, a fill of the screen took 120 to 240 ms and takes under a millisecond now, a row of
   a list 5 to 10 ms and some 50 µs.
   Allocations per page turn are the same, 119 (8,137 B) on the X4 Pro and 154 (9,939 B) on the
   X3: the clone of a family never allocated (built-in fonts borrow their bytes, a card font
   shares them through an `Arc`); they are the page read from the cache (A6). No frame changed:
   the goldens of gfx and ui, the image snapshots and every test pass as they were, and the 465
   simulator sessions give the same frames, refreshes and radio requests. Left as it was: the
   simulator maps a scripted tap (`Step::Tap`) in portrait window coordinates whatever the frame
   shows, while a scripted swipe follows the frame's orientation; a click in the window, which
   shows the panel in portrait, reaches the same panel point as a touch there on the device.
   The images, against main: x4pro 4,649,024 B (2,096 B more), C3 4,682,240 B (1,888 B more),
   remote 4,727,648 B and 4,762,768 B (2,336 B and 2,304 B more).

### Stage 3. The book pipeline (L, the largest)

1. `paperust-doc` and one `Paginator` (D4); the parsers moved to events, one by one: TXT,
   Markdown, FB2, HTML/EPUB.
   Done in part 2026-12-18: the design is [DOC_IR.md](DOC_IR.md). `paperust-doc` holds the
   events, `SourcePos` and `EventSource`; the `Paginator` of paperust-layout lays them out.
   Plain text and its encodings moved to paperust-formats as `TextSource`, with the same pages
   as before (a differential test over the test books, digests kept, snapshots and the golden
   trace unchanged). Markdown followed as `MarkdownSource`, with two paginator options
   (`LongBlocks::KeepLastLine` at the new `SoftBreak` event, chapters from the new `Chapter`
   event) and the same pages, except where the old filler's pages depended on the batch size
   (DOC_IR.md, page-cache compatibility); a Markdown book not laid out to its end is laid out
   again rather than continued. FB2 followed as `Fb2Source`, with sections as `ChapterStart` and
   `PageBreak`, titles that name them (`TitleStart`, `TitleEnd`), `EmptyLine`, placeholders as
   `Marker`, pictures converted through the new `ImageSink` and placed by the paginator, and the
   option `LongBlocks::MovingMark`; its pages are the same with the same exception, and its
   partial caches of the old filler are laid out again too; caches that the events made are
   marked in `cache.txt` and continued. HTML/EPUB followed as `HtmlSource` (with `HtmlBook` for
   the chapters of the table of contents), with block `Insets` and `SpaceBelow`, `<br>` as
   `LineBreak`, the placeholders and `[Table omitted]` as `Marker`, pictures through the image
   sink, `Anchor` for the ids the table of contents points at, bound to pages by `(spine, id)`,
   and each spine document a part ending in a `PageBreak`; the paginator's HTML rules
   (`with_html_blocks`, `LongBlocks::MarkAtSoftBreak`) keep the pages the same, with the same
   exception, and its old partial caches are laid out again. The old fillers are all gone. The
   dependency direction followed on 2026-12-18, with the same pages (digests and snapshots moved
   unchanged, golden trace unchanged): `open` of formats returns the events and the rules of the
   format, and paperust-app wires the paginator, the `PageImages` sink, the chapters of the
   table of contents (`book::open`), `RenderConfig` and the cover files; formats depends only on
   doc and text, keeps the events of its test books as digests without fonts and is checked on
   its own in CI. What is left of D4: layout still depends on fonts and hyphen until the `Shaper`
   and `Hyphenate` traits (B7).
2. `SourcePos` in the page records, bookmarks and the table of contents (D5); migration of the
   saved positions.
   Done 2026-12-18: the pages are the same (the page digests with the starts left out are those
   of `main`), the page record has the start of the page (`pages.bin` format 2; `LAYOUT_VERSION`
   stays 2), the place and the bookmarks are positions, and the saved places of the form before
   are converted once. Every format reopens on the page with the saved word after a change of
   the font or the margins, a restart or a lost page file. The golden trace differs only where
   the reader no longer lays out to the end of a chapter (after a settings change and when a
   bookmark is added: fewer progress frames and fewer pages known at first), where the place
   after a settings change is now the page with the saved word rather than the same fraction of
   the chapter, and where the old page cache is laid out again once (to the place only: the old
   bookmarks wait for the menu). Peak heap from 4.4 KiB below to 0.9 KiB above `main` in every
   scenario. The C3 image is 4.1 KiB smaller than `main`: the positions add 5.9 KiB (the app
   5.3: opening at a position, the conversion, the page starts and their search; layout 0.5),
   and the conversion no longer sorts (the old bookmarks are put in order as positions, the
   pages near a guess are tried nearest first), which drops two stable-sort instantiations of
   9.0 KiB.
3. Page cache v2: per chapter, checkpoints, an index (B3, B4).
   Done in part 2026-12-18 ([DOC_IR.md](DOC_IR.md), "Page cache v2"): B4 entirely, B3 at the
   start of each EPUB document (spine item). The cache is one append-only file, `pages.bin`,
   format 4, of parts (one for a plain book, one per EPUB document): a 1024-byte header with the
   magic, the format, the book format, the layout and parser versions, a key of the settings and
   the font over explicit fields, a fingerprint of the book file, and two 16-byte commit slots in
   512-byte sectors of their own, so that a torn sector loses one at most;
   a record per page with a hash, the words as 4-byte spans and one arena of their texts, read
   with one allocation; and, once a part is laid out to its end, a part end with its index of
   records and page starts, the anchors of the table of contents and the offset of the part end
   before it. A part end is synced, then the slot not in use is written with a later sequence
   number and synced; opening follows the chain of part ends back from the valid slot with the
   later sequence (from the other slot when those part ends do not read), walks the pages after
   them counting them as it goes, and cuts off a torn tail and the part ends no slot commits;
   only damage stops the walk, other errors of the card are returned. Nothing is renamed, so
   a power loss cannot leave a rename half done in the FAT, and opening lists no folder. A first
   version kept a file per part (format 3, never released), dropped for those reasons and for a
   cluster per chapter (1.3 MB for a 40-chapter book of 0.2 MB of pages on 32 KiB clusters). A
   test cuts the file at every length while pages are appended and a part ends, tears the rest
   of the last 512-byte sector, tears the slot at every byte and its whole sector: the pages
   synced before stay, and the layout goes on to the same pages. Records longer than the limits
   (32 KiB a page, a dozen times the longest page of the test books) are damage and never
   allocated, and a page buffer is reserved with `try_reserve_exact`; hashes are taken in
   256-byte pieces. Whether the book is laid out to its end is in the slot, committed with its
   last part, and `complete` in `cache.txt` follows it. Opening the book that is open closes
   its reader first, so the page file is never open twice. After a restart the layout of an EPUB book goes
   on at the document after the last part that ended (`EventSource::seek_part` of paperust-doc,
   implemented by `HtmlSource`; `book::open_at` with the first pages of the parts before it and
   the anchors of those with any, for the chapters) and lays out again only the pages after
   them. A cache of format 2 is not converted: the book is laid out again, once. The pages are
   the same: the page digests of every format did not change, and `tests/epub_parts.rs` resumes
   every EPUB book of the corpus at its documents (every one of a short book, a sample of a long
   one) in three layouts (426 resumed layouts) with the pages and chapters of the whole layout.
   The golden trace (`tools/golden`, against 1366c99 of `main` built with the libraries of its
   time; 949 cases, 24 new ones with a 40-chapter EPUB book, restarts in the middle of the
   layout and settings changes) differs only in 13 of the new restart cases, each where a
   restart now resumes at the chapter: the first batch after it counts from the start of the
   chapter, not of the book, so a few pages fewer or more are known at first (the status line
   shows "13+" for "15+", and the book menu lists one chapter more or fewer while they are laid
   out). Allocations per page turn, measured over `Shell::handle` with a counting allocator in
   the simulator (generated EPUB and TXT novels laid out to their end, and a 300-document EPUB
   book): 136 to 168 (56 to 62 KB) on `main`, 12 to 14 (49 to 55 KB) now, on the X4 Pro and the
   X3. Peak heap (`just heap`, and once a 300-document EPUB book on the X3) is 6 to 14 KiB lower
   when a book is laid out cold (2.1 KiB for the 300 documents) and 21 to 22 KiB lower when it
   opens warm (8.6 KiB); a plain-text book of about 2000 pages cut in half as by a power loss
   opens with 118.1 KiB on the X3 against 132.0 on `main`, the walk keeping four bytes a page and
   no copy of the tail; it is 0.1 to 0.3 KiB higher in five scenarios of small books (the
   reference FB2, the books with pictures), where the peak falls on another word of the layout,
   while the store keeps 16 bytes a part and the offsets of the part being laid out, against the
   offsets of every page `main` kept (8 bytes a page). The part table grows by a quarter and
   `sections.txt` is written from a buffer of its size, so that a book of hundreds of chapters
   stays below `main`. The C3 image is 12.9 KiB larger than `main` (4,703,744 bytes against
   4,690,512, one build with the same libraries): the store, its commit and recovery, the
   resume and the chapters over parts that ended. On the card a book takes one file, 5 to 6 %
   smaller than `main`'s (the reference books 40.4 to 40.7 KB for 42.4 to 42.6 KB, a 1.9 MB
   novel 1.78 MB, the 40-document book 203 KB for 215 KB, the 300-document book 760 KB for 801
   KB). What is left of B3, with the plan in DOC_IR.md: laying out the chapter of the place
   first after a settings change, with the page numbers of the chapters before it unknown until
   idle time lays them out (the UI then shows the page in the chapter and percents; the part
   ends hold their first pages, so parts can be appended in any order), and checkpoints at
   block starts inside a file, so that a restart resumes in the middle of a long chapter or of a
   plain-text or FB2 book.
   Known issues, older than page cache v2 and kept as they were, for a follow-up:
   - the cache key of a book file is its size and modification time (`BookFiles::new`), not its
     contents: a book replaced by another of the same size and time keeps the old pages;
   - the cache folders of deleted books are never removed (`/.config/paperust/cache/<hash>/`),
     so the card keeps their pages, covers and pictures.
4. Layout: leftover pixels, widows and orphans, keep-with-next, headings by size steps (B5); CSS
   cascade and properties (B6).
   Done in part 2026-12-19 ([DOC_IR.md](DOC_IR.md), "Typesetting rules (B5)"): layout version 3
   (`LAYOUT_VERSION` bumped once; old caches are laid out again) with five rules, each a switch
   of `Typesetting` so that a test can lay a book out with one rule alone and with none (the
   pages of version 2, whose digests stay as they were): a `hyphen_after` flag instead of the
   soft hyphen in a split word, the leftover pixels of a justified line spread over its gaps,
   the first-line indent as space before the first word, widow and orphan control, and headings
   kept with the block after them, in the shared `Paginator`, with chapters and anchors going
   along with their lines. Over every book of the corpus in two layouts, the text is the same for
   every rule; the spread moves words by less than a pixel per gap; widows, orphans and headings
   move only page breaks (plain text 2548 pages for 2499, Markdown 13773 for 13697, FB2 10222
   for 10123, HTML and EPUB 40713 for 39970); the places saved in version 2 open on their word.
   The digests were re-blessed once per rule, the page snapshots once (widows and orphans). The
   golden trace against `da61a90` differs in 665 of 949 cases, with the same status lines: 643
   in page images only, 22 also in the number of frames, where the progress and refresh
   frames follow the changed page counts (sample: page 3 of the reference FB2 no longer starts
   with a widow). Allocations per page turn are the same (13), the peak heap from 1.0 KiB below
   to 2.0 KiB above `main`, the C3 image 3.7 KiB larger. What is left of B5, with the plans in
   DOC_IR.md: headings by size steps (the font key `{family, size_step, style}`; the built-in
   faces have four sizes, a card font falls back to its one size), which needs a line height per
   line in the `Paginator`, the step in the page record and in the renderer; and Knuth-Plass over
   the 512-word window on the S3.
   B6 done 2026-12-19 ([DOC_IR.md](DOC_IR.md), "Style sheets (B6)"): parser version 2
   (`PARSER_VERSION` bumped; old caches are laid out again, positions unchanged). The style
   sheets compile once per book into selectors of hashes (tag or `*`, up to two classes, an id),
   with specificity and order, one ancestor compound through a descendant or child combinator
   over the stack of open elements, `!important`; other selectors are dropped. New properties:
   `text-indent` (`Block::indent`, in the indent box of B5), `break-before`, `break-after` and
   `page-break-*` (`Block::break_before`, a page break that never ends a part), `white-space`
   (`pre`, `pre-wrap`, `pre-line`, `nowrap`) and `display: block` and `inline`. Each is a switch
   of `CssRules`; `VERSION_1` gives the events and pages of `main` exactly (event and page
   digests unchanged). Over the corpus the test books keep every page, and the golden trace
   against `ff3ee0b` is unchanged in all 949 cases; the generated books with a CSS indent and a
   new book that uses every part change, the text of every book stays (but the markers of inline
   list items), and every saved place opens on its word. Styling an element allocates nothing
   (5,542 allocations against 123,164 for a CSS-heavy EPUB), a book's sheets take at most 38 KiB,
   the peak heap per frame is from 0.7 KiB below to 1.6 KiB above `main` (the peak falls at
   another moment of the layout: FB2, which reads no CSS, moves most), and the C3 image is 7.8 KiB
   larger. Left of B6: `font-size` and `line-height`, as size steps with the headings of B5
   (done with G6 on 2026-12-20, section 6).
5. ZIP index opened once (B9); `Limits` (B11).
   Done 2026-12-19 ([DOC_IR.md](DOC_IR.md), "Zip archives: one index per book (B9)" and "Limits
   (B11)"). An archive is opened once per book into an index of 8 bytes an entry (the FNV-1a
   hash of the name and the offset of its record); a lookup reads the record and compares the
   name, the directory is read through 2 KiB and never kept, and no file stays open (each lookup
   and read opens it, as an open file costs FatFs 512 bytes on the device). The EPUB source
   keeps the archive from the package to the end of the book and opens it again if the file
   changed (`is_current`). The cover search opens its own: it runs after the reader drops its
   parser, so the `Rc` of the target would have had no second owner. A book of 2000 files is
   laid out with 2 indexes built instead of 202, 347 KB of directory read instead of 41 MB, and
   378.9 KiB of peak heap on the X3 instead of 509.3; the other cases of `just heap` are those
   of `main` within 0.1 KiB, but the EPUB novel on the X3, 0.5 KiB above (its index kept), and
   the EPUBs with pictures, 0.8 KiB below. `ZipLimits` (entries, directory bytes) are the
   caller's, 10,000 and 4 MiB by default. `Limits` gets `zip_entries`, 4096 on `Lite` (a 32 KiB
   index) and 10,000 on `Full`: on the C3 an archive of more than 4096 entries does not open,
   which no book of the corpus or the golden trace comes near (the trace against `3a003d6`: 949
   cases, 0 differ). The inventory of the limits (356 named constants across the repositories)
   is in DOC_IR.md, each kept constant with its reason; the image limits, the package read
   whole, a card font read whole, the threads' stacks and the layout window are the candidates
   for `Limits` when a measurement asks. `just heap` now finds the peak among 1000 snapshots and
   charges the simulator's copies of a shown frame to the simulator. The C3 image is 4.7 KB
   larger, the X4 Pro image 3.6 KB (the index, its bounded lookups and their errors).
6. `.epdfont` v2 with a glyph cache (B8), and then the `Shaper` and bidi (B7).
   B8 done 2026-12-19 ([DOC_IR.md](DOC_IR.md), "Fonts: .epdfont version 2 and a glyph cache
   (B8)"). Version 2 is a directory of tagged sections (metrics, code points, glyphs with their
   identifier, the whole advance of version 1 and one in sixteenths of a pixel, class kerning,
   names, bitmaps) that later writers extend without a new version; version 1 is still read.
   A font is read from memory or from a file in place through a `GlyphCache` that the faces of
   a family share (LRU glyph slots, a ring of bitmaps, kerning cells), of
   `Limits::glyph_cache`: 16 KiB on the C3 (227 glyph slots), 32 KiB on the X4 Pro, held only
   while a book is open. The converter (`tools/epdfont` of paperust-fonts) writes version 2;
   the built-in faces are version 2 with the same bitmaps and whole advances, the reader faces
   with Roboto's fractional advances but no kerning yet, converted from pinned inputs (`just
   fonts`, `just fonts-check`), their licenses in NOTICE. The novel in a family from the card
   peaks at 169.6 KiB on the X3 instead of 432.0 (no whole read; the cache takes 16.3 KiB, with
   99.8 % glyph and 98.1 % bitmap hits over a book of Cyrillic and Latin in two faces, and page
   turns read nothing); every other case of `just heap` is that of `main`. A family whose file
   stops reading gives way to the built-in font, the book opened again at its place. Fractional
   advances and kerning are switches of `Typesetting`, off: with them on the text and the saved
   places of version 3 stay and a third of the pages of the corpus change; they are to be
   turned on with B7, in one new layout version, with kerned faces. Pages, the golden trace
   (949 cases against `69298d6`, 0 differ) and the heap are unchanged with them off; the C3
   image is 68.6 KB larger (54.7 KB of font data).
   B7 done 2026-12-19 ([DOC_IR.md](DOC_IR.md), "Shaping, bidi and CJK line breaks: layout
   version 4 (B7)"). A `Shaper` trait in paperust-fonts places the glyphs of a run of one
   direction (`shape(run, font, ...)` hands out `GlyphPos` in drawing order and returns the
   `Extent`); the layout measures with it (`FontMeasure::with_shaper`) and the renderer draws
   with it (`Canvas::draw_run`), the reader with `Typesetting::shaper()`, the screens with
   `TextShaper::VERSION_3`, the shaping of before. Refactored first with the pages and frames
   unchanged (golden trace against `6a67295`: 949 cases, 0 differ). paperust-text got a minimal
   UAX #9 (paragraph level from the `Direction` event or the first strong character, weak and
   neutral types, implicit levels, L1, reordering of lines, mirroring; no explicit embeddings or
   bracket pairs), a minimal UAX #14 for CJK with kinsoku, and Arabic joining in logical order.
   Layout version 4 turns on, as switches of `Typesetting`, the fractional advances and kerning
   of B8, advance widths, bidi (words resolved with the context of the words around them, a word
   of two directions drawn in pieces, `LineWord::rtl`, each line reordered) and the CJK breaks
   (glued pieces); the reader faces were converted again with kerning (30.5 KB as sparse rows,
   `KERN` format 1). Version 3 is the
   baseline: `Typesetting::VERSION_2`, `CssRules::VERSION_1` and their digest tables went. Over
   the corpus every rule keeps the text and the places saved in version 3; bidi changes only
   books with right-to-left text, the CJK breaks only books with CJK text; all together change
   39,655 of 67,498 pages. The golden trace differs in 675 of 949 cases (662 in page images
   only). Allocations per page turn are the same (13 or 14); the peak heap is that of `main`
   within 1.0 KiB but the cold EPUB novel on the X4 (+3.0 KiB, a later moment of the layout;
   +0.4 with the rules of version 3); the C3 image is 50.8 KB larger (30.5 KB of kerning). A
   review then made an explicit `dir="ltr"` hold (`Direction::Auto`), drew harakat and Hebrew
   points as marks and letters without presentation forms unjoined, joined Persian and Urdu
   letters, kept glued gaps and fullwidth numbers in place, and resolved X9, W1 and L1 fully.
   With B7, stage 3 is done. Left: Knuth-Plass (B5; the headings by size steps of B5 and
   `font-size` and `line-height` of B6 came with G6, section 6), checkpoints inside a file (B3), explicit bidi embeddings and bracket
   pairs, Thai word breaking, and layout's dependency on fonts and hyphen (D4).

### Stage 4. Power and panels (M)

1. Light sleep, interrupts, `next_event(deadline)` (P1). Measure the current draw before and after.
2. Refresh scheduler, waveforms with temperature (P4, P11).
3. Exclusive reading and network modes on the C3: unload the book while the radio is on, then
   reopen it at its `SourcePos` (D8; needs D5).
   Done 2026-12-19. `Limits::book_with_radio` decides: false on `Lite`, true on `Full`, where
   nothing changed (the book stays loaded and the return to it is at once, as before). On
   `Lite` the step of the shell that first asks for the radio (any request but `Stop`) closes
   the open book after the screen's transition: the place is saved as a `SourcePos`, the
   reading progress noted, and the reader goes with its pages, pictures, the archive and parser
   of a layout under way and, as no book is open then, the family from the card with its glyph
   cache. The runtime starts the radio driver of the C3 only after that step. The screens over
   the book stay on the stack. When the last network screen leaves it, the shell shows "Opening
   the book / Wi-Fi is off: back to your page" and opens the book again as long work
   (`Work::Resume`) under those screens, on its place, with their row kept. The runtime settles
   that work only once the radio is off and the host reports its driver gone
   (`Host::radio_released`): the C3 drops the driver when no receiver thread runs, waiting up to
   5 s for one, and while a thread still runs the runtime retries on later passes and reads no
   input. So the book and the radio driver are never in memory together, except in the remote
   image, whose held link keeps the driver up for the browser that drives it (tests of the
   runtime check the order on a scripted host, also with a receiver that outlives the radio).
   With page cache v2 the book reopens from its cached pages and no page is
   laid out again; a layout left unfinished goes on in idle time after the return, and none is
   done while the radio is on. Sleep with the radio on saves the place and shows the book's
   cover if one was made before (no picture of the book is decoded with the radio up); the wake opens it again under the screens (the C3 wakes from deep sleep as a new start,
   on the page itself). A book deleted through the web server or a card changed meanwhile ends
   at its error message, which returns to the library; the place and the recent entry stay, and
   settings being edited over the book are kept as when they are left without one; a family
   from the card that stops reading while the book opens again or draws its page gives way to
   the built-in font, the settings left first in the same way. Today only
   "Sync time" in the settings of an open book turns the radio on with a book open: the file
   transfer, Calibre, LocalSend and the printer start from the applications on the home screen,
   where no book is open on any board (a test runs each of them). One network service at a
   time: the shell runs the service of the screen on top, and a network screen pushed while
   another is on the stack shows "One network service at a time / Leave the one running first"
   over it instead (no screen can do that today; the shell keeps the rule for new ones); the
   screen under the notice keeps its service, its access code and the news of the radio, and
   sleep over the notice turns the radio off and leaves both.
   Measured with `just heap` and its new scenarios (the novel's time synced from the book's
   settings, then the simulator's web server sent the novel, the reader kept as the script left
   it; the heap at the end is what is held while the radio is on): with the novel laid out only
   to its first pages, X3 140.8 KiB before and 61.3 after, X4 131.5 and 57.1; laid out to its
   end, 64.9 and 61.6, 60.7 and 57.4; the web server alone at home holds 58.4. The peaks of
   every scenario are those of before, as the peak of a run is the opening of its book. With a
   counting allocator over each step of the simulator (not kept), the radio coming on frees
   79.5 KiB on the X3 (74.3 on the X4), 93.9 (96.3) with a family from the card; laying the
   rest of the novel out in idle time with the radio on, as before, peaked 97.1 KiB above what
   is held now with the book closed; the step of the return makes 94 allocations against 10
   (127 with a family from the card, which loads again) and takes about 1 ms on the PC, with the
   same pages known as before the radio. The golden trace has 24
   new cases (the sync from a book on each board, in every setting, left with Back, by sleep and
   a wake on battery and on external power, and by a restart): against `5c89553`, 973 cases, 14
   differ, those of the X4 and the X3 left with Back, sleep or the clock, each by one frame
   inserted (the check prints `frames 42 -> 43 (+1)`, 43 -> 44 for sleep), the message of the
   book opening again, and none other; the X4 Pro and the restarts are the same. The C3 image
   grows by 4,480 B (4,844,416 B), its remote image by 4,176 B (4,924,096 B). Left for a device:
   the `heap` lines with the book closed
   before `before the radio`, and the return with `heap without the radio` before `with a book
   open`.
4. Boards as data, one bin per chip family (P6); `esp_sys_ext` (P7); split `xteink_c3_power`
   (P9).
   Done 2026-12-19. Boards as data: `paperust_platform::board::Descriptor`, one per board, holds
   the name, the `Chip` (`Esp32S3`, `Esp32C3`), the firmware tag, the panel size, touch, the
   front light, the real-time clock, the memory profile (and with it the `Limits`), the `Pins`
   the firmware drives by number (panel probe, power button, power rail, card, I2C, touch, front
   light, the pulls switched off for sleep) and the `power::PowerPolicy` (battery source with the
   X3's design capacity, sign of external power, what the power rail holds in sleep, the panel
   reset held in sleep). `Board`'s methods read it, so the app, the simulator and the remote
   crate did not change. The Cargo features name the chip family (`esp32s3`, `esp32c3`; `just fw
   x4pro` and `just fw xteink-c3` keep their names). The X4 Pro is the only S3 board and none is
   planned, so the S3 image detects nothing at start: it takes `Chip::Esp32S3.only_board()` in a
   `const`, which fails its build the day a second S3 board is described, the point where it
   needs the choice at start the C3 image has. The firmware takes its numbered pins from the
   descriptors (the C3 image the pins X3 and X4 share, which a test checks), and the sleep of
   both images follows the policy, as does the X4 Pro's full battery counted as external power
   (`FullBattery`); const assertions tie the S3 sleep sequence to it. The pins given to drivers
   as typed peripherals stay in each `main`, where const assertions tie them to the
   descriptors; the pins driven by number are `Gpio`s, which only the descriptors make.
   `esp_sys_ext`: the firmware had 76 `unsafe` sites in 20 files (`heap.rs` 11, `c3/power.rs`
   10, `probe_io.rs` 7, `power.rs` 7, `update.rs` 6...); it has 62, all in `esp_sys_ext` (GPIO,
   deep sleep, system queries, heap statistics, partitions, LEDC, the C3 panel's shared SPI bus,
   RTC memory, the image descriptor and tag, the S3 allocator, the ADC calibration check),
   behind safe functions that mirror
   the ESP-IDF calls with their invariants; both crate roots `deny(unsafe_code)` and allow it for
   that module only. The SPI window of the C3 panel now owns the device whose handle it uses, and
   the board probe gets an I2C driver built and dropped inside `esp_sys_ext`, the C3 battery
   channel is built once after a check of the ADC calibration, and the modem goes to one radio
   driver at a time behind an atomic flag cleared when that radio drops: no safe function rests
   on a condition its caller must keep. `xteink_c3_power` is gone: the BQ27220 driver was already in paperust-drivers
   (which gained tests of the register reads at their edges and of refused reads), the X3 gauge
   as the board reads it (`GaugeMonitor`) joined the CW2017 one in `battery`, the ADC curve and
   the estimate kept across sleep went to `battery_estimate`, and the power policy into the
   descriptors. No behaviour changed: the golden trace against `2c4f059` has 973 cases, 0 differ;
   `just remote-smoke` passes; `verify_image` accepts every image and each holds one descriptor
   and one board tag. Image sizes against `2c4f059`: X4 Pro 4,818,592 B (−16), its remote image
   4,897,584 B (+368), C3 4,844,800 B (+384), its remote image 4,924,320 B (+224). Left for a
   device, as the GPIO sequences are meant to be the same but were not run: on each board a cold
   start, a power-button wake and a short touch that sleeps again, a deep sleep on battery and on
   USB (X4: the latch off on battery, kept with USB; X3: the card power), the clock's timer wake
   (X3, X4 Pro), the board choice of the C3 image with an empty NVS (the I2C probe), the X3 gauge
   and the X4 ADC battery (calibrated, and the warning on a chip without calibration), a file sent while reading on the C3 (the panel and the card on the
   shared SPI bus), the C3 radio started and stopped twice (the modem lent again), the front
   light fades and the touch screen of the X4 Pro, and an update from the card.

### Stage 5. Network and images (M, can run in parallel with stages 3 and 4)

1. `http_core`, the web server on a worker thread, slice-based multipart (N2–N4).
   Done 2026-12-19. paperust-net has one HTTP/1.1 layer, `http_core`: `Transport` (the byte
   stream of one peer with bounded waits; `TcpStream`, and `Socket`, which sees a service's stop
   flag within 100 ms), `Conn` (a buffer of 4 KiB that grows to 8 KiB for a head, a stall limit
   per read, a wait per write, the deadline budget that was the firmware's `Budgeted`, a cap on
   the bytes read), `Conn::read_head` and `parse_head` (RFC 9112 framing: one `Content-Length`,
   or `Transfer-Encoding: chunked` alone; two lengths, a length with chunked, any other coding
   are 400) and `Body` (identity or chunked, the `ChunkDecoder` of LocalSend made general and
   decoding in place in the connection's buffer). The web server, LocalSend, the printer and the
   Calibre session (not HTTP, over a `Conn` on a `Socket`) all run on it; the web server's
   `Connection`, LocalSend's request-line and header parsers and its chunk decoder, the
   printer's `transport.rs` and Calibre's `Wire` are gone (paperust-net `src/`: 2007 lines out,
   2164 in, the new module's documentation and the server thread included). Hand-written
   parsing stays in place of `httparse`: the head is checked as a whole in 250 lines, and no
   dependency came in but `memchr`, which the firmware already had. The limits of a head are
   the same for every service: 8 KiB, a target of 4096 bytes, 64 fields, 5 s for the whole head
   and 5 s for a stalled read (LocalSend and the printer had 2.5 s, LocalSend heads 320 bytes);
   body sizes, connection budgets and keep-alive stay each service's own (web: one request,
   30 s + 1 s per 4 KiB; LocalSend: one request, 120 s; IPP: 64 requests or 120 s), listed in
   the paperust-net README. A bad head is now answered (400, 408, 414, 431) where the web
   server dropped some silently; a head cut by its client is 400 (it was 408); form part
   headers and field values must come within 5 s (`MAX_PART_WAIT`), which
   `WebServerSmoke.py` found missing once the per-line wait was gone.
   Uploads are scanned with `memchr::memmem` over whole slices of the buffer, keeping only a
   tail that may hold a boundary split across reads, and each slice goes whole to
   `UploadSink`. A 32 MiB upload in 1460-byte reads through an in-memory transport took 1.31
   million allocations (5.9 MB) at 25 MB/s and takes 27 (5 KB) at 22.7 GB/s on the PC; a 20 MB
   upload to the simulator over the loopback took 23.5 MB/s and takes 329 MB/s.
   The web server runs on `http::server::Link`, a thread on the pattern of `worker.rs`: one
   connection at a time, its news (the paths it deleted) through the bounded queue, stopped
   with a join of at most 2 s when the shell leaves the screen, the link drops, the code
   changes or the radio stops (sleep included), and counted by `workers_running` so the card
   is not unmounted under it; the interface no longer waits for a web client. The simulator's
   `--web` runs the same thread. Its stack is 16 KiB (`paperust_web::SERVER_STACK`, as
   Calibre's session thread): a test serves every kind of route through a thread of that size
   in a debug build on a 64-bit PC, which needs more stack than the 32-bit release image; on
   the device it is heap while the server runs, on top of what `just heap` sees. The remote
   server stays on the main loop with its 2 s budget.
   Checks: the conformance tests of `tests/http_core.rs` (pipelined requests split at every
   byte, chunked edge cases, oversized and slow heads, truncated bodies) and `tests/http.rs` (a
   boundary split at every offset with reads of 1, 3 and 4096 bytes, a truncated upload, a
   trickled form, the server thread stopped while a client hangs); the fuzz targets `head` and
   `chunked` are new, and `head`, `chunked`, `http` of paperust-net and `http` of paperust-web
   ran 60 s each without a finding; `WebServerSmoke.py --upload-check` passes against the
   simulator; the golden trace against `c6f93cf` has 973 cases, 0 differ; `just remote-smoke`
   passes. `just heap` against `c6f93cf`: every reader scenario the same (web 109.7 KiB, X3
   with the book and the radio 153.5 and 172.2 cold), the upload session of paperust-web
   13.4 KiB against 9.4 (the connection's 4 KiB buffer, where the old reader had 1 KiB and a
   1.4 KiB chunk), LocalSend 5.0 against 4.8; Calibre stays at 8.7 with a 64-byte connection
   buffer (its reads go straight into its own buffers). Image sizes against `c6f93cf`: X4 Pro
   4,832,128 B (+13,536), its remote image 4,915,728 B (+18,144), C3 4,856,928 B (+12,128),
   its remote image 4,942,016 B (+17,696); about 2.3 KB of that is the server thread, the rest
   the stricter head parser, `memmem` and `Conn` and `Body` built for each transport. Left for a
   device: an upload and a download of a book of a few MB with the reader's interface used
   meanwhile (C3 and S3), the file transfer screen left during an upload and sleep during one
   (the thread stops within 2 s, the card stays mounted until it has), the heap lines
   `serving` and `alive` during an upload on the C3, and Calibre, LocalSend and printing once
   each.
   After a review the same day: FatFs locks open files (`CONFIG_FATFS_FS_LOCK=16`, the 8 files
   of the mount and as many directories; 0.7 KB of code, 256 B of .bss), and the web server
   refuses to delete, rename or overwrite the open book or a folder above it (409; the shell
   tells it through `Host::open_book`); the service threads run at the main task's priority
   (`esp_pthread_set_cfg`; ESP-IDF's default 5 was above the main loop's 1); the firmware logs
   `web: <peer> served in N ms` again and, as the web thread ends, its stack high-water mark;
   after each answer the thread sends its FIN and reads for up to 200 ms what the client still
   sends, so the answer is not lost to a reset; a stopping service writes nothing more of a
   buffered upload; a connection that sent no byte is closed without a 408; the boundary is
   found by its parameter name, and form fields past 32 are ignored instead of dropping the
   request; downloads read into the response buffer, not a 4 KiB stack array; the remote
   server reads through a `Socket`, so its image holds one copy of the HTTP code. The strict
   chunk-extension parser stays: a byte check would save at most a few hundred bytes of the
   1.7 KB of `feed_in_place`, and the ported LocalSend cases check it. Image sizes against
   `c6f93cf` now: X4 Pro 4,836,560 B (+17,968), its remote image 4,915,744 B (+18,160), C3
   4,862,848 B (+18,048), its remote image 4,942,272 B (+17,952); of the review's part, about
   4.3 KB on the C3 is the logs, the priority, the linger and the events, 1.7 KB the open-book
   guard and the lock. The lock rules run on the PC too (`tools/fatlock`, preloaded into the
   tests, the simulator and the golden trace; `EACCES`, as the FAT VFS of ESP-IDF 5.5 maps
   `FR_LOCKED`). They found two double opens that would fail on the device: a page file
   without pages was made again while still open, so such a book no longer opened; and the
   remote image's C3 slot files were reopened for the third gray frame while the first
   frame's handle was still open. The rest were tests and the simulator's restart keeping the
   old reader alive. Left for a device besides the above: the reader with the lock once (open,
   close and reopen a book, a relayout after a settings change, the sleep frame, an update
   from the card); and the stack line after an upload.
2. One mDNS responder with `paperust.local` (N6); `Rng`; signed images (D6, the rest).
   Done 2026-12-20. Of D6, stage 0 had already done the WPA2 hotspot with a random passphrase
   (on the screen as text and QR code), the access code shown on the screen and required for
   every web request, and the confirmation on the device before an update is written; this step
   did the rest.
   - mDNS (N6): paperust-net has one sans-IO `mdns::Responder` (RFC 6762/6763) and a packet
     codec, `mdns::wire`: names in uncompressed wire form, compression pointers followed only
     backwards, at most 16 jumps and 255 bytes, 16 questions and 48 records per packet; a new
     fuzz target `mdns` (60 s, 2.4 M runs, no finding). The responder owns the host name
     (`paperust.local`, A and NSEC) and up to four services, one per type (SRV, TXT, NSEC, the
     PTRs of the type, its subtypes and `_services._dns-sd._udp`): three probes 250 ms apart
     after a random 0-250 ms (QU, with the proposed records in the authority section), the
     simultaneous-probe tiebreak of 8.2 (a loss waits 1 s and probes again), a conflict
     renames to `paperust-2.local` or `Paperust (2)._ipp._tcp`, also after the announcement (9:
     probe again, then rename), at most 15 conflicts in 10 s before a 5 s pause; two
     announcements 1 s apart; goodbyes (TTL 0) for a removed service and for everything on
     stop; known-answer suppression (7.1, TTL at least half); shared records delayed 20-120 ms,
     unique ones and QU questions answered at once; legacy unicast queries (source port not
     5353) answered with the id and question echoed, TTL at most 10, no cache-flush bit, at most
     512 bytes; negative answers by NSEC (AAAA, which the reader has not); only senders on the
     link's subnet. `mdns::Advertiser` is the socket glue (multicast join, at most 8 reads per
     poll, goodbye on drop). The old one-service-per-socket printer advertiser is gone; IPP
     gives its `Service` (`ipp::net::advertisement`, the TXT as before). LocalSend has its own
     multicast discovery (224.0.0.167:53317) and stays out of mDNS. The firmware runs one
     responder per link (a joined network or the hotspot) on the main loop
     (`net::Radio::advertise`, every pass) while a service is wanted: `paperust.local` with it,
     `_http._tcp` while the web server runs, `_ipp._tcp` while the printer runs, the
     remote image's held service (its own host name, as before); the web server answers the
     host it owns (`Host` and `Origin` checks follow a rename). The simulator runs it with
     `--web PORT --mdns PORT` on a loopback port (unicast `dig` works). Tests (`tests/mdns.rs`,
     14): probe and announce timing, nothing answered while probing, host and instance renames,
     the tiebreak both ways and the own probe looped back, a conflict after the announcement,
     goodbyes, browse, subtype, `_services`, QU, AAAA by NSEC, known answers, legacy queries,
     odd and foreign packets, the packet limit, the Advertiser over loopback, and queries
     modelled on macOS (A and AAAA with an OPT owner option, compressed), Windows (QM and
     legacy), Android and an Avahi probe. They are written from the RFCs and the documented
     behaviour of those resolvers, not from captures of real devices, which this step had none
     of.
   - `Rng` (paperust-hal): `trait Rng { fn fill(&mut self, out: &mut [u8]) }`, any
     `FnMut(&mut [u8])` is one; `SystemRng` (getrandom) on the PC, `HardwareRng`
     (`esp_fill_random`, in `esp_sys_ext`) on the device. The access code, the hotspot password,
     the remote image's code, the mDNS probe delays (the firmware hands the responder
     `esp_fill_random`) and the signing keys come from it. paperust-net, which does not depend
     on paperust-hal, draws its own values (the SNTP nonce, the LocalSend fingerprint, the
     Calibre and printer uuids, backup names) from `getrandom` (`paperust_net::fill_random`),
     whose ESP-IDF backend is the same `esp_fill_random`. `RandomState` is gone. The ESP32 generator is truly random only with the RF
     on or `bootloader_random_enable`, which the bootloader turns off before the application.
     The secrets are drawn after Wi-Fi started (the hotspot password after `wifi.start`, the
     access code once a link is up), so with the RF on; the firmware does not enable the
     bootloader source again, as it takes the SAR ADC the X4 reads its battery with. The
     multipart boundary is the browser's; the server makes none.
   - Signed images: Ed25519 (`ed25519-compact` 2.6, verification only, `opt_size`). The block
     (magic `PRSG`, a key id of 4 bytes, the signature) is not appended but kept in the 72
     reserved bytes at the end of `esp_app_desc_t`: the PapyriX updater refuses a file whose
     size differs from the image's layout, so an appended block would break the first install
     from PapyriX and decision 6. The message is a domain string and the SHA-256 of the image
     up to its checksum byte with the signature as zeros; `sign_image` writes the checksum and
     the appended SHA-256 again (esptool reads a signed image as valid). `verify_image` checks
     it last, on every path: the settings screen, `/force_update.bin`, the remote image, and a
     web upload, which the device now checks when it is complete (`Host::check_firmware` of
     paperust-web) and deletes if refused, keeping an earlier `/firmware.bin`. A Paperust image
     must be signed by a trusted key; an image with a block must match it; an unsigned image
     without a Paperust descriptor (PapyriX) passes only on the settings screen
     (`ImageRules::allowing_unsigned_foreign`), after the user's confirmation, so the card goes
     back to PapyriX as before (checked with the 1.33.0 X4 Pro image: unsigned, it passes there
     and is refused by the strict rules; signed, it passes everywhere). New results on the
     screen: `Firmware is not signed`, `Firmware signature is not valid`. Keys: `RELEASE_KEYS`
     (empty until the owner makes one with `just keygen` outside the repository), and the
     development key, trusted with the feature `dev-key` (local `just fw`, the simulator, the
     tests), whose private half is committed as `crates/paperust-platform/keys/paperust-development-signing-key.pem`.
     `just fw` signs with it; `PAPERUST_RELEASE=1 PAPERUST_SIGNING_KEY=<path> just fw` builds
     without it and signs with the release key, and does not compile while `RELEASE_KEYS` is
     empty. `bins/paperust-sign` (sign, keygen, public, check) and `docs/RELEASE.md`. The
     verification buffer moved to the heap (4 KiB), and the check of a web upload runs on a
     thread of its own at the web thread's priority (12 KiB of stack, heap only during the
     check, its unused stack logged): the simulator's debug build overflowed the server
     thread's 16 KiB in the Ed25519 verification.
     Tests: sign and verify (good, changed after signing, truncated, unknown key, a trusted id
     over another key's signature, unsigned, unsigned foreign allowed and refused, a block
     without its magic, any read split, the writer aborting an unsigned image), the simulator's
     every update path with the development key, the web upload refused and kept.
   Image sizes against `cfc7f9e` (the sizes of 5.1): X4 Pro 4,896,672 B (+60,112), its remote
   image 4,974,672 B (+58,928), C3 4,918,368 B (+55,520), its remote image 4,998,592 B
   (+56,320); on the C3 about 24 KB is the responder and `Rng`, 31.5 KB the signature check,
   the upload check and its thread (Ed25519 with SHA-512 about 17 KB; without `opt_size` its
   verification inlined into one function of 620 KB on the C3). `just heap` against `cfc7f9e`: every
   scenario the same (web 109.7 KiB, X3 with the book and the radio 153.5 and 172.2 cold, IPP
   35.1, the upload session 13.4); new, the mDNS advertiser with the host and one service
   peaks at 5.6 KiB (`tools/heap/run.sh` runs its socket test).
   The golden trace against `cfc7f9e` has 973 cases, 0 differ (no script reaches an update with
   an image); `just remote-smoke` passes; `verify_image` accepts the four signed images for
   their boards with the development key and refuses them with the release keys alone.
   After a security review (2026-12-20): the responder multicasts a record at most once a
   second (RFC 6762 section 6) and drops only the removed service's queued answers, goodbyes
   outside the queue cap; an unsigned foreign image needs this board's PapyriX tag and, after
   the check, Power held 3 s on the device ("Not signed and not Paperust"), and the remote
   image takes none; a refused update erases the first 4 KiB of the spare slot once written;
   the firmware asserts at build time that `reserv2` of the ESP-IDF `esp_app_desc_t` is the
   signature block (a host test pins the 5.5 layout). `just fw` refuses a non-development key
   without `PAPERUST_RELEASE` and the development key with it, checks that the development
   key's name (`paperust-development-signing-key`, now also the file's) is in a local image
   and in no release image, and runs `verify_image` on the signed file with the keys of its
   kind; `paperust-sign sign` checks its own output. A release build with a throwaway key
   (never committed) built, signed, verified without `dev-key` and held no marker. Sizes:
   X4 Pro 4,902,912 B (+6,240 over the step above), remote 4,980,432 (+5,760), C3 4,924,928
   (+6,560), remote 5,005,088 (+6,496). ESP-IDF's mbedtls SHA-256 and SHA-512 (both linked
   already, for TLS) were not used: the platform's own SHA-256 is about 1 KB on the C3 and
   would need a hash hook through the platform crate; the SHA-512 inside `ed25519-compact`
   (about 1.5 KB) has no hook without a fork. About 2.5 KB at most.
   Left for a device: `paperust.local` resolved from macOS, Windows and Android (station mode,
   web server screen), `paperust-2.local` with two readers on one network, the printer found
   by macOS and iOS, the goodbye seen when the screen is left (`dns-sd -B _http._tcp`), an
   update from the card with a signed image and the refusal of an unsigned one, a web upload
   refused with its message, and the return to PapyriX from the card with an unsigned tagged
   release after holding Power 3 s (and the refusal of an untagged one).
3. Fuzzing every network parser (N5), and reuse in place of duplicates (N7).
   Done 2026-12-20. Every parser of bytes from the network has a fuzz target. paperust-net,
   besides `head`, `chunked`, `http` (which reaches the multipart forms) and `mdns`: `ipp` (the
   printer end to end over `HttpConnection`: attributes, then URF or PWG raster through the
   scaler; every row lands in the letterbox, every page ends, every IPP response parses again),
   `ipp_attributes` (the request parser; requests the response writer encodes parse back to
   their fields), `raster` (the decoder; every page begins and ends once, no row past the
   height; a gray page the target encodes as URF decodes to its rows), `localsend_json` (a cap
   keeps a prefix of the entries; the entries written back as JSON read the same),
   `localsend_query`, `calibre` (a session over an in-memory card: replies well formed, every
   file closed and inside the books folder, a book told arrived whole), `calibre_json` (the key
   search, deletions, error texts, metadata, the discovery answer), `sntp` and `names`. This
   repository: `firmware` in `crates/paperust-platform/fuzz` (`verify_image`, `write_update` and
   `check_image` on arbitrary bytes and on images the target lays out and signs with a key of
   its own: the verdict read whole and in pieces agrees, the slot gets exactly the bytes checked
   and is activated only on success, a signed image passes, a byte changed after signing is
   refused by the strict rules), and `remote_rle` and `remote_script` in
   `crates/paperust-remote/fuzz` (the PackBits decoder of an uploaded frame fed in pieces and
   stopped at a frame's size, with round trips; the step limit of the input script). Most
   targets read their input in pieces of a size its first byte picks. Seeds come from the test
   vectors through a `fuzz/seeds.py` per fuzz directory (written to `fuzz/seeds/`, not
   committed). `just fuzz-all SECONDS` runs every target of a repository (paperust,
   paperust-net, paperust-formats, paperust-image), the recipe the CI is to run with a short
   budget once Actions run.
   Runs of 120 s each, every target of the four repositories: no finding in the code. paperust-net
   on the final code: `http` 10.8 million inputs, `head` 11.7 M, `chunked` 9.8 M, `mdns` 2.1 M,
   `ipp` 6.1 M, `ipp_attributes` 7.4 M, `raster` 2.9 M, `localsend_json` 14.7 M,
   `localsend_query` 5.8 M, `calibre` 3.2 M, `calibre_json` 5.3 M, `sntp` 20.0 M, `names` 16.3 M;
   this repository: `firmware` 49,793 (two SHA-256 and an Ed25519 signature and check per image
   of 64 KiB), `remote_rle` 5.5 M, `remote_script` 5.6 M, `http` 8.8 M, and the targets of before
   (`bmp`, `epdfont`, `shape`, the books) as many as their inputs allow (662 to 383,466);
   paperust-formats ran its 11 and paperust-image its 2 (`epub` 339 to `opf` 256,107). The one failure was the first `firmware`
   harness: it expected the rules of the update from the card to refuse a signed image whose
   descriptor magic the changed byte had broken, which they take, by design, as an unsigned
   foreign image with this board's tag.
   N7. The two JSON scanners moved into paperust-net's `json`: `json::Scanner`, the validating
   scanner of LocalSend, now public, and `json::lenient`, the key search of the Calibre C
   client; both decode `\u` escapes and surrogate pairs through the same helpers. They stay two
   because their contracts differ: the Calibre search finds a key anywhere and never fails, as
   the C client did, while LocalSend refuses a body that is not JSON; one over the other would
   change what the services accept. A differential target held the old scanners verbatim and
   compared them with the new ones, 6.6 million inputs in 120 s without a difference, then went.
   The printer writes its BMP header with `paperust_image::write_header` (rows top-down instead
   of bottom-up, the same pixels; paperust-net depends on paperust-image now), and
   `write_header` builds the bytes in a non-generic function so that every writer shares them.
   The printer's scaler stays: `RowScaler` only shrinks, without the letterbox or the upscaling
   of a small page, and `RowEncoder` dithers gray with Atkinson where the printer dithers with
   Floyd-Steinberg before its rows are 1-bit. The hashes stay in-house: `sha1_smol` for Calibre's
   SHA-1 and `sha2` for the platform's SHA-256 made the C3 image 5,712 B larger; they are one
   implementation each of two algorithms, in the two crates that use them.
   Image sizes against main (`59db33e` with the libraries' main, built in the same container):
   X4 Pro 4,904,512 B (+80), its remote image 4,982,048 B (+272), C3 4,926,304 B (+288), its
   remote image 5,006,256 B (+144). On the C3 the JSON move alone is -352 B; the BMP header
   through paperust-image +640 B, of which about 100 B are the header's own code and the rest a
   different inlining in paperust-net. The golden trace against `59db33e` has 973 cases, 0
   differ; `just remote-smoke` passes; `just heap` against main: every scenario the same (web 109.7 KiB, X3 with the book and the
   radio 153.5 and 172.2 cold, IPP 35.1, the upload session 13.4, LocalSend 4.8, Calibre 8.7,
   mDNS 6.3).
4. image: `RowSource`, `Pipeline`, `miniz_oxide` in place of its own inflate (I1, I2); dithering
   and tone options (I3); `MemoryBudget` (I4).
   Done 2026-12-20; stage 5 is complete. I1: the tinfl port (`inflate.rs`, 879 lines) is gone;
   PNG inflates with `miniz_oxide::inflate::stream::InflateState`, the inflater the zip archives
   already used. The PNG decoder (`png.rs`, derived from pngle 1.0.2, replacing `pngle.rs`) is
   pulled a row at a time: it keeps pngle's chunk rules and its 1 KiB read buffer, so damaged
   files fail where they failed, unfilters each scanline into the row above as its bytes are
   inflated (one scanline and a row of gray instead of a call per pixel), and refuses interlaced
   files. A zlib stream with an invalid code that tinfl let through is now refused, as zlib
   refuses it; for some other damaged files the error kind changed (they all still fail).
   I2: `RowSource { info, next_row, finish }`, where `next_row` lends the row from the decoder's
   own buffers (the review's `next_row(&mut [u8])` cost a copy of every row and its buffer,
   2 KiB on the heap at 2048 pixels), with `BmpRows`, `JpegRows`, `ProgressiveDecoder` and
   `PngRows` as the four sources, and one `Pipeline<S: RowSource>` (scale, tone, dither,
   encode, the abort latch) behind every `convert_*`. `convert.rs` lost the four copies of the
   glue (over `src/`, 2212 lines out and 2011 in, the new PNG decoder included). I3: `Dither { Atkinson,
   FloydSteinberg, Ordered }` (serpentine Floyd-Steinberg, an 8 x 8 Bayer matrix; blue noise
   was left out, it needs a stored mask), `Tone { contrast, gamma }` as a table of 256, and
   `linear_light` averaging through sRGB's curve, all in `ConvertConfig`. The defaults are
   today's: Atkinson, contrast 1.35, no gamma, averaging gray values. Side by side on the panel's
   four levels (`out/image-dither/`, not committed), Floyd-Steinberg keeps dark grays that
   Atkinson crushes to black and ordered dithering is regular but coarse; which looks better
   depends on the panel, so the reader keeps the default until its levels are measured, and no
   setting was added (a change would also have to invalidate the converted pictures).
   I4: `MemoryBudget { bytes, max_width, max_height }` in `ConvertConfig`; each decoder
   estimates its memory from the header (the progressive decoder's tables and band, the
   baseline decoder's MCU row, the PNG inflater and scanline, the BMP row) and adds the
   pipeline's rows, and refuses a larger image as `TooLarge` before it allocates. It replaces
   `MAX_JPEG_*`, `MAX_PNG_*`, `MAX_MCU_ROW_BYTES`, `MAX_SCANLINE_BYTES`, the 2048 x 3072 cap of
   the progressive decoder and its 512 KiB file limit, which never bounded memory: the decoder
   reads through a 512-byte window. `Limits::image_memory` and `image_max_size` give 120 KiB and
   2048 x 3072 on `Lite`, what the converters took on the C3 (`MemoryBudget::DEFAULT`, a test
   holds it), and 1 MiB and 8192 x 8192 on `Full`; the pictures of books (`BookLimits` through
   the reader and `open_at`), the covers and the custom sleep image convert within it. A
   picture over it shows the placeholder, as a damaged one does.
   Checks. A differential harness ran main's paperust-image and each commit over 1542 inputs
   (the test images, 412 generated ones of every PNG kind, bit depth and filter, JPEG sampling
   and BMP depth, both fuzz corpora, large covers) in 10 output configurations: 15,420
   conversions, the same output after I1, I2 and I4 but for the stream above and the three
   progressive covers over 512 KiB (1200 x 1800, 1400 x 2100 and 1600 x 2400, 1 to 1.7 MB) that
   main refused and that now convert; after I3, 0 differ (the defaults are kept). The snapshots
   of `testdata/golden/images` did not change. The golden trace against `71dd04f`: 973 cases,
   0 differ. Converting to 480 x 800 on the PC, with peaks counted by a counting allocator: a
   baseline JPEG of 2048 x 3072 39.1 KiB as on main (10 allocations, main 13), a progressive one
   101.3 KiB (main 101.4; 13, main 16), an RGBA PNG 59.4 KiB (main 59.8; 12, main 17); PNG
   decoding takes half the time (all PNG conversions of the harness 4.9 s, now 2.6 s), JPEG and
   BMP the same. Covers on `Full`: a progressive JPEG of 2560 x 3840 (2 MB) converts with a
   126.7 KiB peak, a baseline one of the same size 51.5 KiB, a PNG of 3000 x 4000 72.8 KiB; on
   `Lite` the three are `TooLarge`. `just heap` against main measured again (the books with
   pictures and the sleep image now on the X4 Pro too): X3 EPUB with pictures 193.7 KiB (193.2),
   FB2 with pictures 149.1 (148.4), the sleep image 114.5, 176.7 and 134.8 (114.5, 176.8,
   135.2); X4 and X4 Pro alike. The analyzer samples 1000 snapshots, and two scenarios without
   pictures moved as much (the X3 font from the card +2.1 KiB, the X4 book with the radio
   +3.4), now that the zip inflater is no longer inlined into `ZipArchive::read`; the
   conversions themselves peak at or below main's. Fuzz targets `bmp` (rows and conversion
   with every dithering, within two budgets) and `pipeline` (synthetic rows, any size, every
   option, a complete BMP of the size announced) joined `jpeg` and `png`; 120 s each found
   nothing. Image sizes against main (`71dd04f` with the libraries' main, the same
   container): X4 Pro 4,910,880 B (+6,592), its remote image 4,987,360 B (+5,616), C3
   4,932,112 B (+5,824), its remote image 5,011,168 B (+4,848): the second inflater is gone,
   but the pipeline, the two new ditherers, the tone and linear tables and the per-source
   instances of the pipeline cost more.
   Follow-up after review. Every public decoder entry point (`JpegRows::new`, `BmpRows::new`,
   `ProgressiveDecoder::new`, `progressive::decode`) now takes the budget and checks it before
   it allocates; `decode_jpeg_rows` is gone, PNG creates its inflater after the IHDR check, a
   padded width over 65535 is refused (the stride would alias), the large buffers are reserved
   with `try_reserve_exact` (`OutOfMemory`, the 10 KiB of tables excepted: no fallible `Box` on
   stable without `unsafe`), and a row asked for past the height is `InvalidData`; tests feed
   hostile headers (65535 wide, `u32::MAX`) to each entry point and the fuzz targets convert
   within the `Lite` and `Full` budgets. Floyd-Steinberg gives the last share the remainder.
   Floyd-Steinberg, ordered dithering, gamma and linear light sit behind `extra-dither`
   (default on in paperust-image, off in the firmware and paperust-net), and the `convert_*`
   functions share one `Pipeline<&mut dyn RowSource>`. Reads: the progressive decoder skips
   the seek when the next window follows the last, and the reader converts through a 512-byte
   `BufReader`: a 2 MB progressive cover of 2560 x 3840 was read 70.1 MB (33.5 times over)
   behind 8 KiB, is read 13.9 MB behind 8 KiB with the seek skipped and 4.4 MB (2.1 times)
   behind 512 bytes; baseline JPEG and PNG are read once. No file-size cap on `Lite`: the
   reads stay near twice the file, the results are cached, and the home-screen thumbnail now
   yields to input (`Host::input_waiting`); the sleep cover does not, the board is going to
   sleep. Failure markers of page pictures hold `toolarge <bytes> <w>x<h>` or `failed`; a
   larger budget or a marker without a cause (older firmware) tries again, an out-of-memory
   heap leaves none; covers leave no marker when memory was the cause and old cover markers are
   retried once; `RenderConfig::cache_key` hashes `PICTURE_RULES` 1 for books with pictures, so
   their pages are laid out once more; the sleep record holds the budget. Checks: the
   differential harness again 15,420 conversions, 0 differ; the golden trace against `71dd04f`
   973 cases, 0 differ (the trace compares pages, not cache keys, and its books' pictures
   convert on both sides); fuzzing 120 s per target found nothing; `just heap`: every picture
   and sleep-image scenario 7 to 8.6 KiB lower (X3 EPUB with pictures 186.2 KiB, FB2 141.6,
   sleep images 109.6, 169.2 and 127.3), from the smaller read buffer. Image sizes against
   main: X4 Pro 4,907,536 B (+3,248), its remote image 4,984,608 B (+2,864), C3 4,930,400 B
   (+4,112), its remote image 5,008,912 B (+2,592); the feature gate and the one pipeline
   instance took about 6 KiB off, the markers, the retry rules and the input check put about
   3 to 5 KiB back.

## 6. Growth areas (after the stages that make them possible)

| # | What | Depends on |
| --- | --- | --- |
| G1 | Footnotes (EPUB `noteref`, FB2 `type="note"`) in a popup or at the bottom of the page (done 2026-12-20 in a popup, also Markdown `[^1]`; the bottom of the page left out, see below) | D4, D5 |
| G2 | Partial refresh of a region: menu cursor, clock, progress bar | A9, P4 |
| G3 | Internal links and a map of link rectangles per page (done 2026-12-21: followed by a tap and from the book menu, with a way back; see below) | D4, D5 |
| G4 | Search in the book and highlights (done 2026-12-21: the whole text, without case or diacritics, matches underlined on their page; see below) | D5 |
| G5 | Simple tables in place of `[Table omitted]` (`html/source.rs` of paperust-formats) (done 2026-12-21: EPUB, HTML and FB2 as rows of framed cells or a list, Markdown pipe tables not; see below) | D4 |
| G6 | Typographic scale: heading sizes, drop caps, small caps (done 2026-12-20 but drop caps, with the `font-size` and `line-height` of B6; see below) | B5, B6, B8 |
| G7 | Kerning (done with B7) and better justification (Knuth-Plass on the S3) | B5, B8 |
| G8 | Correct RTL and mixed text (bidi), kinsoku for CJK (done with B7, minimal: no explicit embeddings or bracket pairs) | B7 |
| G9 | Hyphenation patterns from the card (pl, cs, nl, pt…) (done 2026-12-21: pattern files of paperust-hyphen in `/.config/paperust/hyphen`, a converter from hyph-utf8, seven languages shipped; see below) | — |
| G10 | Layout on a background thread on the S3 (cooperative on the C3) (done 2026-12-22; see below) | A1, D3 |
| G11 | Firmware update over Wi-Fi, signed (done 2026-12-22; see below) | D6, N2 |
| G12 | An OPDS client (done 2026-12-23; see below); LocalSend over HTTPS (mbedTLS, S3 only) (done 2026-12-24; see below) | N2 |
| G13 | Language files from the card, more interface languages | A3 |
| G14 | New formats as IR producers: DOCX, Mobi/AZW3, RTF | D4 |
| G15 | A heap high-water mark per screen on the C3 (done 2026-12-22: in the log, by the name of the screen; see below; the numbers wait for a device) | D3 |
| G16 | New boards as a descriptor plus a panel driver | P3, P6 |
| G17 | A `no_std` build (esp-hal) for the C3, once the app depends only on HAL traits | P3, D7 |

G6 was done on 2026-12-20 ([DOC_IR.md](DOC_IR.md), "Typographic scale: layout version 5
(G6)"), but drop caps. The events got sizes in percent (`Block::size`, `Block::line_height`,
`InlineStyle::size`, `small_caps` and `baseline`, additive in paperust-doc); the layout lays a
size out as a step of the font (`TextMeasure::size_step`, `FontMeasure::with_sizes`: the four
sizes of the built-in reader face; a card font has one), headings of levels 1 and 2 up to two
and one steps up, limited by the largest face (`Typesetting::heading_sizes`), and joins a
glued run to the word before it (`Typesetting::joined_runs`), so a word cut by markup stays
one word; CSS `font-size`, `line-height` and `font-variant: small-caps` and the glue of a word
cut by markup are read by parser version 3 (`CssRules::font_size`, `line_height`,
`small_caps`, `glue`); each word keeps its step and baseline in the page store (format 5) and
is drawn with the face of its size on the line's baseline, `sup` raised and `sub` lowered. `LAYOUT_VERSION` 5 and `PARSER_VERSION` 3; the digests of
version 4 stay as the proof that the old pages are kept with the switches off (the golden
trace: 0 differ before the turn-on). Every book keeps its text and its saved places; the
heading sizes change exactly the books with a heading of level 1 or 2 (35 of 70 Markdown, 58 of
94 FB2, 88 of 167 HTML and EPUB books of the corpus), the CSS sizes the seven with `sup` or a
style sheet of sizes, the joined runs the 47 with a word cut by markup. Allocations per page turn and the peak heap are those of `main` (within
3.1 KiB below and 3.1 KiB above); the C3 image is 13.3 KB larger, the X4 Pro image 14.2 KB.
Drop caps were left out: they need lines of two widths beside a float the paginator does not
have.

G1 was done on 2026-12-20 in a popup ([DOC_IR.md](DOC_IR.md), "Notes: parser version 4 (G1)";
[NAVIGATION.md](NAVIGATION.md) 4.3.1). The events got `NoteRef { spine, id }` after the word of
a reference and `NoteStart`/`NoteEnd` around a note body (additive in paperust-doc), and
`EventSource::select_note`, which reads one note alone; parser version 4 (`CssRules::notes`)
finds EPUB `noteref` links and links of raised note marks, FB2 `type="note"` links and
Markdown `[^1]`, and leaves EPUB `footnote` bodies and Markdown definitions out of the flow
(EPUB end notes stay in it; FB2 never showed its notes body). The paginator marks the word,
keeps the references of a page in one list and the positions of the bodies; the page store
(format 6) keeps the references of a page, `notes.bin` the positions of an FB2 book's note
bodies as a hint (the only format that reads a note from a position; bounded at 16,384 records
on the card, never in memory). A note opens in a sheet over the page, laid out by the
same paginator at the reader's style, up to eight pages: by a tap on the X4 Pro, from "Notes on
this page" in the book menu on every board; Back returns to the page as it was, and the remote
image mirrors it as any frame. `PARSER_VERSION` 4, `LAYOUT_VERSION` stays 5. Only books with
note bodies or references change (9 of the corpus, the generated ones among them); every place
of version 3 opens on its words. On the C3 the layout stops while a note opens (a message
first; a notice without a free block of 48 KiB), so the heap with a popup open stays at or below
the book's own peak, also for a large EPUB book opened cold with a note; page turns allocate as
on `main`; the C3 image is 28.5 KB larger, the X4 Pro image 26.8 KB. The golden
trace differs in 45 of 973 cases, all the book menu of `long.epub`, whose raised letters are
references now. Notes at the bottom of the page were left out: the paginator would have to
reserve room at the foot of a page for bodies it has not read yet, and every page of a book
with notes would change.

G3 was done on 2026-12-21 ([DOC_IR.md](DOC_IR.md), "Links: parser version 5 (G3)";
[NAVIGATION.md](NAVIGATION.md) 4.3.2). The events got `LinkStart(Link)`/`LinkEnd` around the
words of a link and `Target(id)` where an id stands (additive in paperust-doc); parser version 5
(`CssRules::links`) reads EPUB and HTML links to an id, a document or an id in it, FB2 links
that are not notes and Markdown links to a heading, and marks links out of the book. The
paginator keeps the links of a page as runs of words with their targets (a link over two lines
is two runs), the page store (format 7) after the references to notes; the rectangles are
measured when the page is drawn, which also draws a thin line under each link (dotted for one
out of the book). A target is found by a scan of the events of its file from a second source,
the last 16 kept: the scan costs at most about 6 % of the layout of the book (19.8 ms for the
whole of a 1248-page EPUB novel on the host, against 129.5 ms of layout), and a target past the
pages laid out needs the layout anyway, so no index on the card (26 KB per book). A tap on the
X4 Pro or "Links on this page" in the book menu follows a link. A target found before shows at
once; otherwise, in a book of one file on every board and in any book on the C3 (with the layout
stopped first, and a notice without a free block of 48 KiB), a message shows while the search
reads the file in steps that stop for input; a far target lays the book out to it behind the
work screen. Back on the X4 Pro and the menu row "Return" go back, up to four pages, kept in
memory only; a jump saves the place. A page keeps each of its URLs once, within 4 KiB, so a list
of references stays within a record. Links out of the book show their
address. `PARSER_VERSION` 5, `LAYOUT_VERSION` stays 5. No text, line or page start moves in any
book of the corpus (one page of two adjacent links differs by a pixel), so every saved place
stays. The heap of a cold jump deep into a large EPUB book on the C3 is the book's own layout
peak (154.4 KiB on the X3 as EPUB, against 154.2 for the book opened cold); page turns and a cold open allocate as on `main`; the C3 image is
36.3 KB larger, the X4 Pro image 38.4 KB. The golden trace differs in 95 of 998 cases, all
on the one page of `features.md` with a link out of the book (now underlined with dots), three of
them walking the book menu by rows, which now has "Links on this page"; 23 cases are appended.

G4 was done on 2026-12-21 ([DOC_IR.md](DOC_IR.md), "Search in the book (G4)";
[NAVIGATION.md](NAVIGATION.md) 4.3.3). The matcher is general-purpose and lives in
paperust-text (`search`): a fold that compares Latin, Greek and Cyrillic without case or
diacritics (`ё` is `е`, `ß` is `ss`, ligatures spelled out), ignores soft hyphens, zero-width
characters and combining marks and takes any run of white space as one space, and a shift-and
over a query of up to 64 units that takes a code point at a time with the caller's positions,
allocation-free after `new`. paperust-app feeds it the events of the book from a second source,
as the layout reads them: a glued run joins its word, every other event of the flow is a space,
note bodies and markers are left out, so a query matches across lines, pages and hyphenation.
A match keeps its `SourcePos` (its page in any layout), a percent and a piece of text of at most
448 bytes; up to 100 matches on the C3 and 500 on the S3 are kept, within 128 bytes of text a
match, both bounds reserved with the first match of a batch (15,200 bytes on the C3, 76,000 on
the S3) and given back at its end, and "Next matches" goes on from where the search stopped
with the same source. The search runs as long work in steps that stop for input, with its
progress; on the C3 the layout stops first and only one parser is open (a notice without a free
block of 48 KiB), the second source kept only while the screen of the search is on top. A whole search costs 15 to 21 % of
the layout of the book (33 ms for a 1245-page EPUB novel on the host, against 152 ms of
layout), so about one to one and a half seconds on the C3 by the factor of G3, and no index is
kept. A match chosen moves the place there (a far one laid out to behind the work screen) with
"Return" to the page left; the page draws a 3 px bar under the letters of every match on it,
found again in the words drawn and made once for every plane, until the page changes (a match
in the first piece of a word cut at a page end shows on the page before); the book menu gets "Search in the book",
and while a search is kept "Search results", "Next match" and "Previous match". The queries
are typed on the keyboard of paperust-ui in a new search layout (Latin and Cyrillic, by buttons
or taps); the last five are kept in memory. No event, page record, `PARSER_VERSION` or
`LAYOUT_VERSION` changed, so every page and saved place stays. A search of a large book opened
cold on the C3, its match laid out to, peaks near the book's own layout peak (160.1 KiB on the
X3 as EPUB, against 154.2 for the book opened cold), and 165.0 KiB with the 100 matches kept
beside the layout to the last of them; page turns and a cold open allocate as on `main`; the C3
image is 25.3 KB larger, the X4 Pro image 26.4 KB (22.8 KB of symbols: 16.4 the application, 3.6
paperust-text). The golden trace differs in 686 of 1021 cases, all from the new menu row (a
build without it differs in none), 46 of them also from list rows hidden to the screen edge
behind their page numbers; 18 cases are appended.

**G5, tables (2026-12-21; `docs/DOC_IR.md`, "Tables: parser and layout version 6 (G5)").**
paperust-doc gains the events `TableStart`, `RowStart`, `CellStart(Cell)` (`colspan`, `rowspan`,
header), `CellEnd`, `RowEnd` and `TableEnd`. paperust-formats reads the tables of EPUB and HTML
(`th` and `thead` headers, spans, a caption as a centred block before them) and of FB2 2.1, a
paragraph of a cell a line break, a table inside a cell lines and words of it, a picture in a
cell its placeholder (HTML) or nothing (FB2), behind `CssRules::tables`; Markdown pipe tables
stay text (they need a look ahead of a line). paperust-layout keeps the cells of a table, each
word with its face and position, measures them with the Shaper and lays them out behind
`Typesetting::tables`: columns from the narrowest and widest widths of their cells (with
hyphenation the narrowest by the widest piece of a word; the widest if they fit, else the
narrowest and a share of the rest, else squeezed when the narrowest pass the page by at most
three quarters, a word wider than its column cut once, at a letter if no break fits), text
wrapped and hyphenated within its column, a row as tall as its tallest cell, moved whole to the
next page unless taller than a page (then cut between lines, the next page starting after
it), up to three header rows kept with the first row and drawn again on every page; a table
whose narrowest columns pass the page by more than three quarters, or narrower than a line and
a half each, is a list of "header: value" rows (one header row as the labels of the first).
`rowspan` is degraded (the words in the first row, empty boxes without rules below);
right-to-left text is set from the right of its cell, the columns left to right. Memory is
bounded for the C3: 64 columns, 256 cells, 512 words, 6 KiB of text and 768 marks kept in 23
KiB reserved once, with the targets of links that have words (4 KiB of addresses) and the
notes, about 37 KiB at worst; past them the complete rows go out and the rest follows in their
columns, and a first row past them makes the table paragraphs. The page store (format 8) keeps the boxes of a page's cells
(nine bytes each) and its repeated lines, drawn as 1 px frames and left out of bookmarks and the
bars of the search; places, notes, links and search work inside cells by their positions.
`PARSER_VERSION` 6, `LAYOUT_VERSION` 6: every book is laid out again once, places kept. No test
book of `testdata/books` has a table; the generated ones go from 1 page to 32 (FB2 `tables`),
218 (`huge table`) and 35 (`table notes.epub`), the 58 random documents from 1636 pages to 1645.
The golden trace differs in 63 of 1039 cases, all from the one-cell table of the EPUB card's
filler book (a build with both switches off differs in none). Page turns allocate as on `main`.
The generated novel with tables, whose 200 tables now stay grids of 106-pixel columns at about
18 pages each, has 5158 pages on the X4 as FB2 (1258 before); it peaks 20.2 to 21.1 KiB higher
on the X3 as EPUB (174.1 KiB laid out to its end) and 45.3 as FB2 (146.4), 23 KiB of it the
buffers of the table and the rest the index of its pages; books without tables move within the
sampling of the peak. The C3 image is 37.1 KB larger, the X4 Pro image 35.0 KB. Fuzzing found
that the end of a table inside a heading started two blocks in one step, fixed.

**G9, hyphenation patterns from the card (2026-12-21; `docs/DOC_IR.md`, "Hyphenation patterns
from the card (G9)").** paperust-hyphen reads pattern files (`.hyph`, format version 1: a
56-byte header with the tag, the minimum letters, the length and an FNV-1a checksum, the
letters, the trie of the built-in patterns' format and the exceptions), checked whole once and
then used in place (`PatternFile`, `Hyphenator::with_patterns`); `normalize_language` and
`pattern_tags` map a book's tag to file names (`pt-BR` → `pt`, ISO 639-2 codes, `nb`/`nn`/`no`).
Its host tool `hyph-convert` makes the files from the TeX patterns of hyph-utf8 (`CTAN-2024.12.31`,
commit `29e003e`); they break as TeX's Liang does on word lists, the exceptions and 3000 random
words in three cases for seven languages, and on every one of 21 languages of hyph-utf8 with
the ignored test. Shipped, with their sources, are the files whose licences allow it: pl, nl,
pt, da, et, lt, sl (MIT, BSD-3-Clause, or LPPL with an MIT option); cs, sk, hu, lv, ca, hr, sv,
tr, nb, nn, fi and ro convert but are not shipped (GPL, LGPL/MPL, LPPL only, a notice to carry,
or no clear licence). paperust-layout asks a closure for the file of a language that is not
built in (`with_pattern_files`). The app looks in `/.config/paperust/hyphen/<language>.hyph`
after the built-in patterns; the X4 Pro keeps the last two files read (1 MiB each at most), the C3
one (32 KiB at most: pl, cs, et and the smaller files, not nl), only while its book is open and
only beside a free block of 96 KiB more, what the layout took after the file in `just heap`
with room to spare (`Limits::hyphen_files`, `hyphen_file_bytes`, `hyphen_reserve`); a load is
marked on the card until its layout has finished a batch, so that a restart after the memory ran
out does not load the file again until it changes. Only tags of 2 to 8 ASCII letters name a file
or reach `cache.txt`; a word of the exceptions is never broken by the fallback. The language is known only once
the source names it, after the key of the page cache is made, so the files are not in that key
and `LAYOUT_VERSION` stays 6: `cache.txt` records in a `hyphen=` line the file each language
asked for found (name, size, time, a hash of the whole file but its checksum field) and whether
it was used, and a book whose files were added, changed or removed is laid out again at open or
after the transfer screens (a file of another size or time hashed through a 512-byte buffer); a
file that cannot be used is recorded so, and its book is not laid out again at each open. A missing or invalid file gives no hyphenation and a log line. Books in
built-in languages never ask: no book of the corpus of paperust-formats finds a file (only
Thai asks), the page digests are unchanged and the golden trace against `0a71457` differs in
none of 1039 cases. Generated Polish, Dutch and Portuguese books keep their words and end 160 to
320 lines with a hyphenated piece (none without the files), in 22 pages against 25 (pl), 21
against 22 (nl, pt). Page turns allocate as on `main`, 13 (one 14) per turn on the X4 Pro and the
X3, EPUB and FB2, with and without the file; a turn of the Dutch novel with its file takes about
150 B more, its pages having more words. Peak heap (`just heap`): with the first limits (96 KiB,
48 KiB beside) the Dutch novel peaked on the X3 at 213.9 KiB cold as EPUB with `nl.hyph` against
145.0 without; with 32 KiB and 96 KiB beside, `nl.hyph` is not read on the C3 and the Polish
novel peaks at 165.9 KiB cold as EPUB with `pl.hyph` (16.1 KiB) against 145.4 without, 172.2
against 151.9 laid out to its end, 120.4 against 98.5 as FB2, under the 187.4 of `images.epub`;
the X4 alike; the other books move within the sampling of the peak (-3.4 to +2.6 KiB). The C3
image is 23.3 KB larger (5,094,176 B), the X4 Pro image 23.4 KB (5,071,792 B). The fuzz target
`pattern_file` of paperust-hyphen ran 60 s (643,431 runs), the book targets of paperust-app 60 s
each, with the shipped files on the card at the limits of the C3 and books in their languages
among the seeds: nothing found. Not done: an upload of pattern files through the web file
manager (the hidden `.config` folder is refused; a card reader is needed), the hyphenation source
in the book information, plain text and Markdown in languages other than en, ru and uk (their
detection names only those).

**The settings in groups (2026-12-22; owner's decisions of the redesign).** The 22 to 26 rows of
one list became five groups, Reading, Display, Clock & time, Device and Network, with the rows
inside; the book menu opens Reading, whose last row leads to the groups. A setting of two values
but the language switches in place, any other opens a list of its values (with a sample paragraph for the layout),
brightness and warmth a stepper with targets for a finger; Left and Right of the X3 and X4 change
a value in place without wrapping, Confirm acts as Power. Edits apply on leaving, Back cancels a
sheet.

The offsets from UTC became the 434 zones of tzdata 2026f with their POSIX TZ rules
(`tools/tz/generate.py`), chosen as a region and a city; `utc_offset` is read once as the
`Etc/GMT` zone of the same offset (`settings.txt` `v=2`). paperust-platform (`tz`) evaluates the
rules for the screens, the clock asleep on battery and the time stamps of files; the tests compare
them with Python's zoneinfo. The C library of ESP-IDF stays in UTC and the system clock keeps the
local time: with the zone in `TZ`, `mktime` moves the time read back for an untouched file, and
the page caches kept by it are lost. A TLS client that checks certificates (G11) must account for
a system clock that is not in UTC. A city far down the longest region takes 12 presses at most
with the list paged by holding a button, against 72 step by step.

Golden trace against `465ad0f`: 904 scripts in common, 763 the same; the other 141 first differ
in the frame that opens the settings (10 distinct frames, looked at one by one). 135 scripts that
walked the old list were rewritten or removed and 161 added. Fuzz target `settings`: 1,189,650
runs in 60 s, nothing found. Images: C3 5,137,504 B (+43.3 KB), X4 Pro 5,115,520 B (+43.7 KB), the
zone table and its names the larger part. Peak heap (`just heap`,
`main` measured beside): the exact peak of the process is the same in every scenario of a book,
and 1 KiB lower in those that sync the time from the settings of a book.

**G15, a heap mark per screen on the C3 (2026-12-22).** ESP-IDF counts the least free heap since
start; `heap_caps_monitor_local_minimum_free_size_start` starts the count anew, and may be called
again without a stop. The C3 image reads and restarts it each time the loop tells it the screen on
top (`Host::screen`: after the first screen, the radio's part of a pass, every input event and
every pass). `HeapMarks` of paperust-runtime, tested on the PC, keeps two numbers of a screen, of
the visit and of all visits: the least free heap while it was open, and the least while it was
opened. The second counts from the memory of the screen it replaced (a book is dropped only after
home is read), so it is a peak of the change and not of the screen alone. The log has `heap screen
<name>: …` as a screen is left, the same `so far` every 30 s for the screen on top, and `heap mark
<name>: …` for every screen before the sleep (the sleep screen among them) or the restart after an
update. The remote image, display only on the C3, logs none. `lowest` of the other heap lines is
now the least of the sums taken at each look, no longer the sum of the least of each heap region,
so it can be higher than in logs of earlier images. The C3 image is 3.1 KB larger (5,140,608 B), the X4 Pro image 0.9 KB (5,116,448 B).
Left for a device: the marks themselves, with the C3 memory measurement of the site's
Verification page.

G10 was done on 2026-12-22. In idle time the X4 Pro lays a book out on a thread
(`reader/worker.rs`, `Shell::set_layout_thread`), at the main task's priority; the main task
is pinned to the first core and the thread to none, so the second core is free for it. The rule is the one of the C++ firmware
([PLAN.md](PLAN.md) 2), ownership transfer: a batch of two pages gives the thread the parser, and gives it
back with the pages; the main thread puts them into the page file and writes the notes, the
chapters and the state, by the same code as for a batch of its own. One batch is out at a time.
What needs pages at once (a turn past the pages laid out, a jump, a search's place) waits for that
batch and goes on by itself; a note opens beside it. After a batch that failed the reader tries by
itself until one succeeds, so a failing card or book does not keep the device awake.
`Shell::idle` waits for the batch for up to one sample of the buttons, in place of the rest of the
loop. Sleep, a firmware update, closing the book and new settings stop the batch (`should_abort`) and wait for the thread;
the layout then goes on after the last part that ended, as after a restart. The thread ends with
the layout, so its 20 KiB of internal stack (that of the main task, which did this work before)
are taken only meanwhile, and the card is mounted for 12 open files, not 8; without memory for it the reader lays out as on the C3. Before, a
press waited for the batch, a converted picture included.

For it the parser is `Send`: `ImageSink` (paperust-doc), `BookEvents` (paperust-formats) and the
callbacks of the paginator (paperust-layout) require it, `Storage` is `Send + Sync` and shared by
`Arc`, and the pattern files of hyphenation are behind a lock. The C3 image is built without the
feature `layout-thread` of paperust-app: 0.9 KB larger, 5,141,536 B (30 KB with the thread); the X4 Pro image is 28.2 KB larger, 5,144,688 B. The tests compare every file both
ways leave on the card for five books, pictures and notes included. The simulator lays out on the
thread with `--layout-thread`, in the window and in the remote image; a script without it stays
the same in every run. Not checked on a device: the stack left (the log line `layout: thread
ends`), the watchdog of the second core during a long picture, and reading and writing the card
from both cores.

G11 was done on 2026-12-22. Settings → Device → Update over Wi-Fi joins a network, reads the
signed manifest of the latest release and, after a press, downloads the image into the data
folder; the update from the card installs it with all its checks and the image is deleted
([RELEASE.md](RELEASE.md)). Nothing is looked for without that press. `paperust-update` does the
work on a thread that ends with it, `paperust_net::fetch` is the HTTP client (redirects, a size limit, a floor
for the speed), and TLS is a transport the board gives it. The X4 Pro reads GitHub over TLS and falls back to
the mirror; the C3 reads the mirror over HTTP (D8). The certificate is checked against the host
and the roots of ESP-IDF; ESP-IDF does not check its dates, so the system clock, local or
unset, does not matter. The manifest needs a release key even on a local build. The runtime now
starts an update the news of the radio asked for in the same pass, with the radio off; before,
one waited for the next input. Not checked on a device: the handshake with GitHub, the stack left
(the log line `update: thread ends`), the heap of the C3 during the download, and the whole way
from the button to the restart.

The OPDS client of G12 was done on 2026-12-23. Apps → Book catalogs keeps up to 16 catalogs in
`catalogs.txt` of the data folder, joins a network and shows the feeds as lists, with the search
of the catalog and the formats of a book, which goes to the books folder. The screen
(`catalog.rs`) holds one window of a feed (20 entries on the C3, 50 on the X4 Pro) and gives the
platform one numbered request at a time; `paperust_net::opds::net::Driver` does it on a thread
that ends with it. A feed goes to a temporary file and is read from there, its texts and names
cut before the XML parser, so that a hostile one costs the parser about 20 KB. TLS is the
transport of G11, so catalogs over `https` are for the X4 Pro only; the C3 says so. A proxy for the
C3 could later be one more `Connect`. Not done: OPDS 2.0, facets, covers, loans. Not checked on a
device: the stack left (the log line `catalog: thread ends`) and the heap of the C3 with a page
(`with a catalog page`).

LocalSend over HTTPS, the rest of G12, was done on 2026-12-24, on the X4 Pro only (D8). LocalSend
encrypts unless told not to, and then finds a plain receiver only by its announce. The receiver
takes an optional `localsend::net::Tls` from the platform: the announce names `https` and the
fingerprint of the certificate, and port 53317 takes TLS and plain HTTP, told apart by the first
byte. `paperust-identity` makes the certificate, self-signed, from a P-256 key alone, so the same
key always gives the same fingerprint; the key is random and kept in `localsend.txt` of the data
folder. Without a key the receiver falls back to HTTP. Trust is that of LocalSend: a sender holds
the certificate against the announce, which nothing signs, so this hides files from listeners, not
from one who forges announces.

Measured on the X4 Pro at 160 MHz: a handshake takes 330 ms (510 ms before the curve tables went to
flash and X25519 out of the build; a sender gives its first request 500 ms), 19 KB of the 24 KB
stack stay unused, and a file goes at 320 to 340 KB/s against 470 KB/s over HTTP, 185 against 330
KB/s in the chunks LocalSend sends. `localsend-cli` 1.19.2 took the certificate and sent 8 files (32
MB) to the same receiver on a computer, with rustls as its TLS. Not checked: the LocalSend app
itself against the device.

## 7. Owner's decisions and open questions

Decided on 2026-12-15:
1. Repositories: product crates in this repository, general-purpose crates in their own (D1).
2. PapyriX: no compatibility, only a one-time import of the settings that do not conflict (D2);
   on 2026-12-16 extended to the saved Wi-Fi networks, followed by a one-time question whether
   to erase the PapyriX files read.
3. Rewrite in place, layer by layer. New crates (`paperust-doc`, `paperust-runtime`) appear only
   where there is no current crate to grow from.

4. C3 budget: one code base with a runtime memory profile, exclusive reading and network modes
   on the C3, and TLS built only into the S3 image (D8).

5. Crates in their own repositories keep the `paperust-` prefix.
6. The partition table stays as it is; installing without USB (an update from the card under
   PapyriX) must remain possible.
