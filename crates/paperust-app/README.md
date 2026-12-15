# paperust-app

The application: screens, reader, library, settings, apps, network screens and migration logic.

The application of [Paperust](https://github.com/paperust/paperust), an independent firmware for
Xteink e-paper readers, without any platform code. `Shell` is a state machine of screens: the
platform feeds it input events and the current time, and carries out the `Action` it returns (a
refresh of the frame it drew, a grayscale refresh, or sleep). It never touches the hardware: the
radio is reached through `NetRequest` and `NetEvent`, files through `std::fs` under the card's
mount point. The firmware (`firmware/paperust-fw`) and the PC simulator (`bins/paperust-sim`)
of the paperust repository drive the same `Shell`; the PC tool `bins/paperust-migrate` calls
`migrate::migrate`.

## Features

- **Shell** (`Shell`): home, library, reader, book menu, settings, apps and network screens,
  driven by buttons (`InputEvent` of paperust-platform), taps and swipes. Long work (opening a
  book, applying settings, laying out to the end) runs in steps through `Shell::settle`, which
  returns a progress frame now and then; `Shell::idle` lays out more of the open book while
  there is no input, and `Shell::idle_sleep` handles the auto-sleep.
- **Home and sleep**: the card of the last book with its cover, title and author; a sleep screen
  with the cover or text; the clock while on external power (`Shell::set_clock`, `Shell::tick`).
- **Library**: a browser rooted at the books folder of the settings (or the whole card), the
  recent books first; a zip archive named after a book format (`novel.fb2.zip`, `book.fbz`) opens
  as a book when it holds exactly one file of that format, any other archive like a folder.
- **Reader**: pages laid out a few ahead and, while idle, to the end of the book, kept in a page
  cache per book on the card, so a book reopens at once on its page; chapter jumps, the table of
  contents, bookmarks, "Go to" in 5 % steps, reading statistics (time, sessions, progress, pages
  turned), reader fonts from the card. Pages with anti-aliased text come back as
  `Action::RefreshGray`, and the platform asks for each grayscale `Plane` with
  `Shell::draw_plane`.
- **Settings**: font size, alignment, line spacing, indent, hyphenation, margins, text
  smoothing, orientation, language, sleep screen, clock and date format, time zone, auto-sleep,
  clock on battery, books folder, reader fonts, front light (brightness, warmth, timer, fades;
  `Shell::front_light` gives the level to set), Wi-Fi networks, the Calibre password, firmware
  update. Kept in `/.config/paperust/settings.txt`.
- **Strings**: every text of the interface in English and Russian.
- **Apps**: the 2048 game (`apps::game2048`, a `MiniApp`), and the entries File transfer, Calibre
  Sync, LocalSend and Printer.
- **Network screens**: saved Wi-Fi networks (`wifi`, at most eight, in the order they are
  tried), a scan, the hotspot `HOTSPOT_SSID` with its password (`secrets`, made once from
  the random source of `Shell::set_random` and kept in `hotspot.txt`), the web server screen
  with its access code (`Shell::web_access_code`), the Calibre, LocalSend and
  printer screens and time sync. `Shell::take_net_request` and `Shell::net_event` exchange
  requests and events with the platform's radio, and `Shell::service` tells which service of
  paperust-net the platform should run.
- **Firmware update**: the update screen for `/firmware.bin` (`Shell::take_firmware_update`,
  `Shell::firmware_progress`, `Shell::firmware_finished`) and the notices of the update at start
  from `FORCED_FIRMWARE_FILE`; the platform verifies and writes the image.
- **Clock asleep on battery**: `ClockFrame` packs what a timer wake needs into `FRAME_WORDS`
  words with a magic, a version and a checksum; `draw_clock_frame` redraws the clock without the
  card or the settings, and `next_minute_delay` sets the next wake.
- **Migration** (`migrate`): moves the PapyriX data of `/.papyrix` into `/.config/paperust`:
  `settings.bin` (versions 3 to 19) and the clock settings of `apps/clock.txt`, the last book,
  `recent.bin`, `reading-stats.bin` (with the place in each book as a percentage),
  `apps/2048.bin` and `wifi.bin`. It only reads the PapyriX files, keeps a Paperust file that
  already exists, and has a dry run. At start the shell also moves the data folder of earlier
  Paperust versions (`.paperust`) and takes over `wifi.bin` while there is no `wifi.txt`.

## Limits and security

Every file on the card is treated as hostile: it is read up to a fixed size, a damaged or
oversized file counts as absent, and every write goes through a temporary file, so a power loss
leaves the previous version.

- Recent books: `MAX_RECENT` (20), a file of at most 64 KiB; bookmarks: `MAX_BOOKMARKS` (50) per
  book, labels of `MAX_BOOKMARK_LABEL_BYTES` (63), a file of at most 64 KiB; page numbers read
  from these files above 1 000 000 are damaged lines.
- Reading statistics: `MAX_RECORDS` (64) books, paths of at most 1023 bytes, a file of at most
  192 KiB; a pause counts as reading for at most `MAX_IDLE_MS` (90 s).
- Wi-Fi: `MAX_NETWORKS` (8), names of `MAX_SSID_BYTES` (32), passwords of `MAX_PASSWORD_BYTES`
  (64), a file of at most 16 KiB; `MAX_SCANNED` (16) networks after a scan.
- Calibre password: `MAX_PASSWORD_BYTES` (64), a file of at most 1 KiB.
- Reader fonts: at most 64 families, names of `MAX_NAME_BYTES` (31), font files of at most
  4 MiB; a file that is not a font falls back to the built-in font.
- Books folder: at most 255 bytes. 2048 save: at most 1 KiB.
- Migration: PapyriX files of at most 66 242 bytes (the largest `reading-stats.bin`),
  `apps/clock.txt` of at most 4 KiB, the first 10 recent books.
- Wi-Fi and Calibre passwords are kept in base64 (not encryption, as the files say) and never
  go to the log: the `Debug` output of `NetRequest` and `CalibrePassword` leaves them out.
- `unsafe_code = "forbid"` for the whole workspace; there is no `unwrap` or `expect` outside the
  tests.

## Usage

```rust,ignore
use paperust_app::{Action, Shell};
use paperust_fonts::builtin;
use paperust_gfx::Renderer;
use paperust_platform::{Button, Framebuffer, InputEvent};

let mut renderer = Renderer::new(Framebuffer::new(800, 480));
for (id, family) in builtin::families() {
    renderer.insert_font(*id, family.clone());
}
// The card is mounted at /sdcard; the second argument is the footer of the library.
let mut shell = Shell::new("/sdcard", "Paperust");
let mut action = shell.start(&mut renderer, now_ms());
loop {
    show(&renderer, action); // the platform sends the frame to the panel, or sleeps
    // Long work comes back in steps until there is nothing more to show.
    action = shell.settle(&mut renderer);
    if action == Action::None {
        let event = InputEvent::Release { button: Button::Down, long: false };
        action = shell.handle(&mut renderer, event, now_ms());
    }
}
```

## Building and testing

All tools come from the Nix dev shell (`flake.nix`); the C++ oracle runs in Docker.

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests
nix develop -c just test    # tests only
just oracle                 # regenerate testdata/golden/migrate (Docker, see below)
```

The other Paperust libraries are git dependencies on `github.com/paperust/*`. To build this
crate, check out every library repository next to this one (Cargo loads every patch, so all of
them must be present) and run `nix develop -c just siblings` once in the
[paperust](https://github.com/paperust/paperust) checkout. It installs the shared Cargo
configuration as `.cargo/config.toml` in the parent directory, which patches the git
dependencies to the sibling checkouts and sets the test-data directories that tests read from
other repositories. See [Development setup](https://github.com/paperust/paperust#development-setup)
and [Library repositories](https://paperust-site.paperust.workers.dev/developers/building/#library-repositories).

The tests read all three test-data directories: the test books of paperust-formats
(`PAPERUST_FORMATS_DIR`), the built-in fonts of paperust-fonts loaded as fonts from the card
(`PAPERUST_FONTS_DIR`), and the test images of paperust-image (`PAPERUST_IMAGE_DIR`).

CI (`.github/workflows/check.yaml`) checks out every library repository and the `tools/siblings`
folder of the paperust repository next to this one (with `SIBLINGS_TOKEN`), installs the shared
configuration and runs `nix develop -c just check`.

## Test data and oracles

| Golden | Produced by | Compared in |
| --- | --- | --- |
| `testdata/golden/migrate/card/.papyrix/` | the serialization code of PapyriX (`RecentBooksStore`, `ReadingStatsStore`, the settings, `Game2048Store`, the clock settings), built against the mocks of its unit tests (`tools/oracle/migrate/main.cpp`) | the tests of `src/migrate.rs` |
| `testdata/golden/migrate/old-settings/.papyrix/settings.bin` | the same oracle: a version 7 settings file, written field by field | the tests of `src/migrate.rs` |

The migration tests copy the card to a temporary folder, run `migrate::migrate` on it and check
what it wrote. The other tests are unit tests in `src/`; they build their cards in temporary
folders and read the data of the sibling repositories through the directories above.

Goldens are generated, never edited by hand. `just oracle` (command `migrate`) builds the
oracle in a Linux container (`docker/oracle.Dockerfile`, as the CMake files of PapyriX need GNU
ld) against a [papyrix-reader](https://github.com/bigbag/papyrix-reader) checkout next to the
repositories, or `PAPYRIX_CPP`, and rewrites `testdata/golden/migrate`
(`tools/oracle/oracle.sh`). The goldens are committed, so `just check` needs no Docker.

## Paperust dependencies

Normal dependencies:
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-formats](https://github.com/paperust/paperust-formats),
[paperust-gfx](https://github.com/paperust/paperust-gfx),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-layout](https://github.com/paperust/paperust-layout),
[paperust-platform](https://github.com/paperust/paperust-platform),
[paperust-ui](https://github.com/paperust/paperust-ui).
No dev dependencies on other Paperust repositories.

Used by [paperust](https://github.com/paperust/paperust): the firmware
(`firmware/paperust-fw`), the simulator (`bins/paperust-sim`) and the migration tool
(`bins/paperust-migrate`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Architecture: data on the card](https://paperust-site.paperust.workers.dev/developers/architecture/#data-on-the-card)
- [Features](https://paperust-site.paperust.workers.dev/features/)
- [Screen map](https://paperust-site.paperust.workers.dev/interface/screen-map/)
- [Settings](https://paperust-site.paperust.workers.dev/guides/settings/)
- [Migrating from PapyriX](https://paperust-site.paperust.workers.dev/guides/migrating/)
- [Simulator](https://paperust-site.paperust.workers.dev/developers/simulator/)
- [Verification: oracles](https://paperust-site.paperust.workers.dev/developers/verification/#oracles)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](NOTICE).
