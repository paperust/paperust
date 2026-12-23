# Graph of screens and controls (as is)

The full graph of the firmware's screens and of every way of input on each of them — a snapshot
of the code on 2026-12-15 (branch `images-on-page`), the settings as of 2026-12-22. Source of truth:

| What | Where in the code |
|---|---|
| Screens and the stack of the shell | `crates/paperust-app/src/screens/`: a module per screen, `Screen::event` and the `Transition` it returns; `shell/mod.rs`: `Shell::handle`, `Shell::apply` |
| Screens behind settings rows | `screens/settings/mod.rs`: `SettingsScreen::choose`; `networks.rs`, `calibre_password.rs`, `firmware_update.rs` |
| Network and services | `transfer.rs`: `enum Phase`, `Transfer::handle`, `Transfer::back` |
| Settings rows | `screens/settings/mod.rs`: `Group::rows`, `SettingsAction`; `screens/settings/sheet.rs`: the lists of values and the stepper |
| Buttons and gestures | `crates/paperust-platform/src/input.rs`: `Button`, `InputEvent` |

Detailed transition tables of the main screens are in [`../NAVIGATION.md`](../NAVIGATION.md). Here
is the whole graph in one picture, including the screens that `NAVIGATION.md` does not have yet:
file transfer, Calibre, LocalSend, the printer, time sync, the Calibre password, the firmware
update, the clock instead of sleep, the front light.

## 1. Devices and controls

| | X4 Pro (ESP32-S3) | X4 (ESP32-C3) | X3 (ESP32-C3) |
|---|---|---|---|
| Screen | 4.3″, 480 × 800, 219 ppi | 4.3″, 480 × 800 | 3.7″, 528 × 792, ≈ 257 ppi |
| Buttons | `Up`, `Down`, `Power` | `Up`, `Down`, `Power`, `Back`, `Confirm`, `Left`, `Right` | the same seven |
| Side | `Up` on the left edge; `Power`, and `Down` below it, on the right | right edge, top to bottom: `Power`, `Up`, `Down` | `Up` on the left edge, `Down` on the right, `Power` on the top edge |
| Below the screen | touch `Back` key (Home), part of the GT911 controller | a row, left to right: `Back`, `Confirm`, `Left`, `Right` | the same row |
| Touch screen | yes (`Tap`, `Swipe`) | no | no |
| Front light | yes | no | no |
| Flags in the shell | `has_touch = true`, `has_front_light = true` | both `false` | both `false` |

The positions come from the "Device overview" diagrams in the Xteink guides
([`references/xteink/`](references/xteink/SOURCES.md), summary in [`research.md`](research.md) § 2).
`Up` and `Down` in the table are the buttons Xteink calls Previous Page and Next Page; that the
firmware sees Previous Page as `Up` comes from the names in the original firmware and has not been
checked on a device. `Left` and `Right` in the bottom row are also Previous Page and Next Page. On
the X3/X4 the bottom-row buttons hang on the ADC ladder of GPIO1, `Up`/`Down` on GPIO2, `Power` on
GPIO3 (`firmware/paperust-fw/src/c3/buttons.rs`).

If the X4 Pro finds no touch controller (`touch.is_none()` in `firmware/paperust-fw/src/main.rs`),
it loses both touch and the `Back` key: three buttons remain.

### Input events

| Event | Notation | Buttons |
|---|---|---|
| `Press(b)` | press | all |
| `Release { long: false }` | short (< 0.4 s) | all |
| `LongPress(b)` | hold, `b⏵` | all, once per press |
| `Repeat(b)` | repeat every 150 ms after the hold | only `Up`, `Down`, `Left`, `Right` |
| `Tap { x, y }` | tap | screen |
| `Swipe { from, to }` | swipe | screen |

Globally, on every screen: `Power⏵` → **Sleep**; in clock mode (`standby`) only `Power⏵` works.

## 2. States of the shell

| Node | `State` | What is on the screen |
|---|---|---|
| Home | `Home` | brand, battery, card of the last book, buttons `Read`, `Library`, `Apps`, `Settings` |
| Library | `Browser` | books folder, `Recent/`, `..`, folders, archives, books |
| Book | `Reader` | the page, the status line |
| Book menu | `BookMenu` | `Continue reading`, `Library`, `Settings`, `Go to...`, `Statistics`, [`Brightness`, `Warmth`], `Add/Remove bookmark`, bookmarks, chapters |
| Settings | `Settings` | the groups `Reading`, `Display`, `Clock & time`, `Device`, `Network` with `Back`/`Apply…`; the rows of a group; a list of values or a stepper over them |
| Settings sub-screen | `Page` | `Networks` / `CalibrePassword` / `FirmwareUpdate` |
| Go to | `GoTo` | `0 %` … `100 %` in steps of 5 % |
| Statistics | `Statistics` | progress, time, sessions, pages |
| Apps | `Apps` | `Back`, `2048`, `File transfer`, `Calibre Sync`, `LocalSend`, `Printer`, `Book catalogs` |
| Book catalogs | `Page` | `Back`, the catalogs, `Add`; of a catalog `Open`, `Edit`, `Forget`; keyboards for the address, user and password |
| App | `App` | 2048 |
| Network | `Transfer` | the phases of § 4 |
| Working | `Working` | "Opening book", "Applying settings", "Go to" with a progress bar |
| Error | `Message` | "Cannot read" and the reason |
| Sleep | — | cover or "Sleeping"; on external power — the clock (`standby`) |

## 3. Transition graph

```mermaid
stateDiagram-v2
    direction LR
    [*] --> Sleep
    Sleep --> Start: Power⏵
    Start --> Book: the last book opened
    Start --> Home: otherwise

    Home --> Book: Power, Back, Tap Read / card
    Home --> Library: Down, Tap Library (Power without a book)
    Home --> Settings: Up, Tap Settings
    Home --> Apps: Down⏵, Tap Apps

    Library --> Library: Power/Tap folder, archive, .., Recent; Back goes up
    Library --> Home: Back at the root
    Library --> Working: Power/Tap book

    Working --> Book: opened, laid out
    Working --> GoTo: laid out to the end
    Working --> Error: did not open

    Book --> Book: Up/Down, Tap edges, Swipe ←→, Up⏵/Down⏵ chapter
    Book --> BookMenu: Power, Back, Tap middle

    BookMenu --> Book: Continue, Back, chapter, bookmark, Add/Remove bookmark
    BookMenu --> BookMenu: Brightness, Warmth (X4 Pro)
    BookMenu --> Library: Library
    BookMenu --> Settings: Settings
    BookMenu --> Working: Go to, book not laid out
    BookMenu --> GoTo: Go to, book laid out
    BookMenu --> Statistics: Statistics

    GoTo --> Book: Power/Tap percent
    GoTo --> BookMenu: Back
    Statistics --> BookMenu: Power, Back, Tap

    Settings --> Settings: a group, a value, All settings
    Settings --> Home: Back / Apply (opened from home)
    Settings --> BookMenu: Back without changes
    Settings --> Book: Apply, layout does not change
    Settings --> Working: Apply, new layout needed
    Settings --> WifiNetworks: Wi-Fi networks
    Settings --> CalibrePassword: Calibre password
    Settings --> Update: Firmware update
    Settings --> Network: Sync time
    WifiNetworks --> Settings: Back
    CalibrePassword --> Settings: Back
    Update --> Settings: Back
    Update --> [*]: success, restart

    Apps --> Home: Back, Back row
    Apps --> Game2048: 2048
    Apps --> Network: File transfer, Calibre Sync, LocalSend, Printer
    Apps --> Catalogs: Book catalogs
    Catalogs --> Apps: Back
    Catalogs --> Network: Open
    Game2048 --> Apps: Back from the board
    Network --> Apps: Back (opened from apps)
    Network --> Settings: Back (time sync)
    Network --> Catalogs: Back (from the first page of a catalog)

    Error --> Library: any button, Tap
    Error --> Home: the book was opened from home
```

Besides this, from **any** node: `Power⏵` → Sleep (2048 is saved first; if the write failed — the
question `Retry` / `Cancel` / `Discard changes`, and the device does not go to sleep). Auto sleep
by the inactivity timer goes to the same place. On external power with a known time, instead of
the sleep screen — the **clock** (`standby`); only `Power⏵` wakes from the clock.

### Settings subgraph

```
Settings (from home)
├─ Back  /  Apply and return
├─ Reading ›       Font size* · Font* · Line spacing* · Page margins* · First-line indent* · Alignment ·
│                  Hyphenation · Text smoothing · Reading orientation*
├─ Display ›       Theme · Language* · Sleep screen* · [Brightness± · Warmth± · Light timer* · Smooth light]
├─ Clock & time ›  Time zone* · Sync time › · Clock · Date format* · Clock on battery
├─ Device ›        Auto sleep* · Books folder* · Firmware update ›
└─ Network ›       Wi-Fi networks › · Calibre password ›

Settings (from the book menu) = Reading, with  Back / Apply and return to the book  first and  All settings ›  last
```

`*` opens the list of the values, `±` the stepper, the others switch in place; `[…]` on the X4 Pro
only. On the X3 and X4 `Left`/`Right` change a value in place, without wrapping. The time zone list
has the zones of a region, with `‹ All regions` first.

```
Sync time        ──► Network (Service::Time) ──► Settings
Wi-Fi networks   ──► Wi-Fi networks ─┬─ Add ──► keyboard: name ──► password
                                     └─ network ──► Edit / Move up / Move down / Forget (Yes/No)
Calibre password ──► password keyboard
Firmware update  ──► /firmware.bin: Power — start ──► progress ──► result / restart
```

### Book menu subgraph

```
Book menu
├─ Continue reading                       ──► Book
├─ Library                                ──► Library (the book stops being the "last" one)
├─ Settings                               ──► Settings
├─ Go to...                               ──► [layout] ──► Go to 0…100 %
├─ Statistics                             ──► Statistics
├─ Brightness, Warmth (X4 Pro)            step +10 %, wrapping, stays in the menu
├─ Add bookmark / Remove bookmark / Bookmarks are full
├─ * bookmark 1 … N (up to 50)            ──► Book
└─ chapter 1 … N                          ──► Book
```

## 4. Network and services (`Transfer`)

One screen with phases; entered from **Apps** (`File transfer` = web server, `Calibre Sync`,
`LocalSend`, `Printer`), from **Book catalogs** (`Open`) and from **Settings** (`Sync time`).

```mermaid
stateDiagram-v2
    direction LR
    [*] --> Modes
    Modes --> [*]: Back, Back row
    Modes --> Connecting: Recent (saved networks)
    Modes --> Networks: Join Network (scan)
    Modes --> Hotspot: Create Hotspot (Web, LocalSend, Printer)
    Networks --> Modes: Back
    Networks --> Password: secured network
    Networks --> Connecting: open network
    Password --> Networks: Back
    Password --> Connecting: Confirm on the keyboard
    Connecting --> Networks: Back, error (JoinFailed)
    Connecting --> SavePassword: Web, new network
    Connecting --> Service: connected
    SavePassword --> Service: Yes / No / Back
    Hotspot --> Service: started
    Hotspot --> Modes: Back, error
    Service --> [*]: Back
```

`Service` is one of the phases: `Serving` (the web server address), `Calibre` (waiting, receiving
books), `LocalSend` (receiving files), `Printer` (IPP printer, viewing printouts), `Time` (sync),
`Catalog` (the pages of a book catalog; the radio stays on until it is left).

| Phase | `Up`/`Down` (`Left`/`Right`) | `Power` / `Confirm` | `Back` | `Tap` |
|---|---|---|---|---|
| Modes, Networks | selection | choose the row | one step back | row |
| Password | key left/right; hold — row | press the key | to the list of networks | key |
| Save password? | `Up`/`Left` — Yes, `Down`/`Right` — No | answer | No | button |
| Calibre, LocalSend, Time | — | restart after an error, otherwise as `Back` | leave | — |
| Printer | page through printouts | details / restart / as `Back` | from a printout — to the details, otherwise leave | — |
| Catalog: a page, the formats of a book | selection | open, download | the page before; from the first one leave | row |
| Catalog: waiting, a download, a result | — | again after an error, otherwise as `Back` | cancel, back to the list | as `Power` |
| Catalog: search | key left/right; hold — row | press the key | to the page | key |
| Connecting, hotspot | — | as `Back` | cancel | — |

## 5. "Screen × input" matrix

`—` means nothing. In brackets — what the same input does on another board.

| Screen | `Up` / `Down` | `Up⏵` / `Down⏵` | `Power` | `Back` | `Confirm` | `Left` / `Right` | `Tap` | `Swipe` |
|---|---|---|---|---|---|---|---|---|
| Home | Settings / Library | — / Apps | Read (or Library) | Read | — | — | button, card | — |
| Library | selection | repeat | open | up / Home | — | — | row | ↑↓ a page of the list |
| Book | page | chapter | Book menu | Book menu | — | — | thirds: ← menu → | ←→ page |
| Book menu | selection | repeat | choose | Continue | — | — | row | ↑↓ page |
| Settings | selection | repeat | choose | a level up; Back / Apply | choose | value ∓ | row | ↑↓ page |
| Settings: list of values | selection | a page | set | cancel | set | a page | value; outside: cancel | ↑↓ page |
| Settings: stepper | ±10 % | repeat | done | cancel | done | ∓10 % | − + bar, `Done`; outside: cancel | — |
| Go to | selection | repeat | go | Book menu | — | — | row | ↑↓ page |
| Statistics | — | — | Book menu | Book menu | — | — | Book menu | — |
| Apps | selection | — | open | Home | open | — | row | — |
| 2048 | tiles ↑↓ | — | game menu | back / leave | game menu | tiles ←→ | arrows | tiles |
| Keyboard | key ←→ | row ↑↓ | press | back | press | key ←→ | key | — |
| Error | leave | — | leave | leave | — | — | leave | — |
| Clock (sleep) | — | — | — | — | — | — | — | — |

## 6. What the graph shows

Findings that the interface variants rest on ([`README.md`](README.md)):

1. **The seven buttons of the X3/X4 are used as three.** `Confirm` works only in apps, the
   keyboard, the network and the update; `Left`/`Right` only in 2048, the keyboard and the
   network, and in the settings. In the book, the library and menus the selection is made with `Power` (on
   the X4 it is on the right edge, on the X3 on the top edge), and `Left`/`Right` do not turn
   pages. The stock firmware of the same boards selects with `Confirm` and turns pages with
   `Left`/`Right`.
2. **Hidden commands.** `Apps` with three buttons is holding `Down` on the home screen; chapter
   jumps are holding `Up`/`Down` in the book. There are no hints on the screen.
3. **`Back` means different things.** On the home screen `Back` opens the book, in the book — the
   menu, in the menu it returns to the book; on service screens `Power` duplicates `Back` and
   stops the service.
4. **The settings were a flat list of 22–26 rows** with values that changed only forward,
   wrapping; since 2026-12-22 they are in groups, with lists of values.
5. **Changed settings may start a minute-long re-layout** when the book's are left; there is no
   separate "quick" font/light from the book (apart from the two light rows in the book menu,
   which only grow, wrapping).
6. **The book menu mixes actions, light, bookmarks and the contents** in one list; in a book
   with a hundred chapters the bookmarks and actions scroll off the screen.
7. **Without touch the X4 Pro also loses `Back`** (the key is part of the touch controller). Then
   there is no way from the library to the home screen: the root has no `..` row, and there is
   no `Back`.
8. **`Up`/`Down` closes an error** — a stray press while reading the message leads to the
   library.
9. **Taps give no feedback before the redraw**: the selected row shows only on the new frame,
   and long work (opening a book) starts at once.
10. **Rotating the page does not remap the buttons**: in landscape orientation `Up` on the left
    edge ends up at the top or the bottom.
11. **Long work cannot be interrupted**: re-layout, layout to the end for `Go to`, a network scan
    run to the end; input waits in the queue meanwhile.
12. **Repeat starts right after the hold threshold** (0.4 s, then every 0.15 s), with no
    separate first-repeat delay.
13. **Holds are listed nowhere**: no hints, no help screen.
14. **The list row size** is the UI font's line height plus 6 px (`list.rs`, `ROW_PADDING`);
    it needs measuring on the scene and comparing with the touch targets in
    [`research.md`](research.md) § 4.

The check against the Xteink documents, Material Design 3 and the US Army guides is in
[`research.md`](research.md).
