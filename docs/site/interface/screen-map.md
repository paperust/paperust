---
title: Screen map
description: Every screen of Paperust, every control on it and every transition between screens, as the firmware does it now.
---

This page maps every screen of the firmware and what each button and gesture does on it, as
implemented on 2026-12-15. The source of truth is the state machine in
`crates/paperust-app/src/shell.rs` (`enum State`, `Shell::handle`, `Shell::tap`, `Shell::back`,
`Shell::swipe`), the network screens in `transfer.rs` and the settings rows in `settings.rs`.

## Devices and controls

|              | X4 Pro (ESP32-S3)                                          | X4 (ESP32-C3)                               | X3 (ESP32-C3)                                        |
| ------------ | ---------------------------------------------------------- | ------------------------------------------- | ---------------------------------------------------- |
| Screen       | 4.3″, 480 × 800, 219 ppi                                   | 4.3″, 480 × 800                             | 3.7″, 528 × 792, ≈ 257 ppi                           |
| Buttons      | Up, Down, Power                                            | Up, Down, Power, Back, Confirm, Left, Right | the same seven                                       |
| Side         | Up on the left edge; Power, and Down below it, on the right | right edge, top to bottom: Power, Up, Down  | Up on the left edge, Down on the right, Power on top |
| Below screen | touch Back key (Home), part of the GT911 controller        | a row, left to right: Back, Confirm, Left, Right | the same row                                    |
| Touch screen | yes: tap, swipe                                            | no                                          | no                                                   |
| Front light  | yes                                                        | no                                          | no                                                   |

The positions come from the "Device overview" diagrams in the Xteink guides (summary in
[research and sources](/interface/research/#devices-by-the-xteink-documents)). Up and Down in the
table are the buttons Xteink calls Previous Page and Next Page; that the firmware sees Previous
Page as Up comes from the names in the original firmware and has not been checked on a device.
Left and Right in the bottom row are also Previous Page and Next Page.

If the X4 Pro finds no touch controller, it loses both touch and the Back key: three buttons
remain.

Input events: a press, a short release (under 0.4 s), a long press (`⏵`, once per press), a
repeat every 150 ms while an arrow is held, a tap and a swipe. On every screen, holding **Power**
goes to sleep; on the standby clock only holding Power does anything.

## Screens

| Screen         | What it shows                                                                                                                                  |
| -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Home           | name, battery, card of the last book, buttons Read, Library, Apps, Settings                                                                    |
| Library        | books folder, `Recent/`, `..`, folders, zip archives, books                                                                                    |
| Book           | the page and the status line                                                                                                                   |
| Book menu      | Continue reading, Library, Settings, Go to, Statistics, [Brightness, Warmth], bookmark, bookmarks, chapters                                    |
| Settings       | Back / Apply, 14 cycling settings, Font, Books folder, Time zone, Sync time, Wi-Fi networks, Calibre password, Firmware update, [4 light rows] |
| Settings pages | saved Wi-Fi networks, Calibre password, firmware update                                                                                        |
| Go to          | 0 % to 100 % in steps of 5 %                                                                                                                   |
| Statistics     | progress, time read, sessions, pages turned                                                                                                    |
| Apps           | Back, 2048, File transfer, Calibre Sync, LocalSend, Printer                                                                                    |
| Network        | modes, scan, password keyboard, connecting, save password?, hotspot, then the service screen                                                   |
| Working        | "Opening book", "Applying settings", "Go to" with a progress bar                                                                               |
| Error          | "Cannot read" with the reason                                                                                                                  |
| Sleep          | cover or "Sleeping"; on external power, the clock                                                                                              |

## Transitions

```
Sleep ──hold Power──► Start ─┬─ last book opens ──► Book
                             └─ otherwise ────────► Home

Home
├─ Power, Back, tap Read/card ──► Book          (Power without a book: Library)
├─ Down, tap Library ───────────► Library ──Back at its top──► Home
├─ hold Down, tap Apps ─────────► Apps ─┬─ 2048 ──Back──► Apps
│                                       └─ File transfer, Calibre Sync, LocalSend, Printer
│                                            ──► Network ──Back──► Apps
└─ Up, tap Settings ────────────► Settings ──Back / Apply──► Home

Library ──Power/tap folder, archive, .., Recent──► Library
Library ──Power/tap book──► Working ──► Book | Error ──any button──► Library (Home if opened there)

Book ──Up/Down, tap edge thirds, swipe ←→──► next/previous page
Book ──hold Up/Down──► chapter start
Book ──Power, Back, tap middle third──► Book menu
  Book menu ── Continue, Back, chapter, bookmark, Add/Remove bookmark ──► Book
  Book menu ── Brightness, Warmth (X4 Pro) ──► +10 % in place, wrapping
  Book menu ── Library ──► Library
  Book menu ── Settings ──► Settings ─┬─ Back unchanged ──► Book menu
  │                                   ├─ Apply, same layout ──► Book
  │                                   └─ Apply, new layout ──► Working ──► Book
  Book menu ── Go to ──► [Working: lay out to the end] ──► Go to ──percent──► Book
  │                                                         └─ Back ──► Book menu
  Book menu ── Statistics ──► Statistics ──any button, tap──► Book menu

Settings ── Sync time ──► Network (time) ──Back──► Settings
Settings ── Wi-Fi networks ──► networks ─┬─ Add ──► keyboard: name ──► password
                                         └─ network ──► Edit / Move up / Move down / Forget
Settings ── Calibre password ──► keyboard
Settings ── Firmware update ──► /firmware.bin: Power starts ──► progress ──► result / restart
```

### Settings rows

One flat list of 22 rows, 26 with the front light:

```
Back / Apply and return
Font size · Alignment · Line spacing · First-line indent · Hyphenation · Page margins ·
Text smoothing · Reading orientation · Language · Sleep screen · Clock · Date format ·
Auto sleep · Clock on battery                    (Power or tap: next value, wrapping)
Font · Books folder · Time zone (UTC−12…UTC+14)  (next value, wrapping)
Sync time › · Wi-Fi networks › · Calibre password › · Firmware update ›
Brightness · Warmth · Light timer · Smooth light (X4 Pro)
```

### Network screens

```
Modes ─┬─ Back ──────────────► leave
       ├─ Recent ────────────► Connecting
       ├─ Join Network ──────► Scan list ─┬─ secured ──► Password ──Confirm──► Connecting
       │                                  └─ open ────────────────────────────► Connecting
       └─ Create Hotspot ────► Starting hotspot ──► service screen
Connecting ─┬─ joined, web server, new network ──► Save password? ──► service screen
            ├─ joined ───────────────────────────► service screen
            └─ failed ───────────────────────────► Scan list
Service screen: web server address, Calibre, LocalSend, Printer, time sync ──Back──► leave
```

## Screen and input

`—` means nothing happens.

| Screen     | Up / Down          | hold Up / Down | Power             | Back            | Confirm   | Left / Right | Tap              | Swipe       |
| ---------- | ------------------ | -------------- | ----------------- | --------------- | --------- | ------------ | ---------------- | ----------- |
| Home       | Settings / Library | — / Apps       | Read (or Library) | Read            | —         | —            | button, card     | —           |
| Library    | selection          | repeat         | open              | up; Home at top | —         | —            | row              | ↑↓ a screen |
| Book       | page               | chapter        | book menu         | book menu       | —         | —            | thirds: ← menu → | ←→ page     |
| Book menu  | selection          | repeat         | choose            | Continue        | —         | —            | row              | ↑↓ a screen |
| Settings   | selection          | repeat         | next value / open | Back / Apply    | —         | —            | row              | ↑↓ a screen |
| Go to      | selection          | repeat         | go                | book menu       | —         | —            | row              | ↑↓ a screen |
| Statistics | —                  | —              | book menu         | book menu       | —         | —            | book menu        | —           |
| Apps       | selection          | —              | open              | Home            | open      | —            | row              | —           |
| 2048       | tiles ↑↓           | —              | game menu         | back / leave    | game menu | tiles ←→     | arrows           | tiles       |
| Keyboard   | key ←→             | row ↑↓         | press             | back            | press     | key ←→       | key              | —           |
| Error      | leave              | —              | leave             | leave           | —         | —            | leave            | —           |

## What the map shows

These findings drive the [interface variants](/interface/):

1. **The seven buttons of the X3 and X4 work as three.** Confirm works only in apps, the
   keyboard, the network screens and the update; Left and Right only in 2048, the keyboard and
   the network screens. Books, the library, menus and settings select with Power (on the right
   edge of the X4, on the top of the X3), and Left and Right do not turn pages. The stock firmware
   of the same boards selects with Confirm and turns pages with Left and Right.
2. **Hidden commands.** Apps on three buttons is holding Down on the home screen; chapter jumps
   are holding Up or Down. No screen shows hints.
3. **Back means different things.** On the home screen it opens the book, in the book it opens
   the menu, in the menu it returns to the book; on service screens Power does what Back does and
   stops the service.
4. **Settings are a flat list of 22 to 26 rows** that mixes reading, display, clock, network,
   firmware and light. Values only step forward, wrapping: moving the time zone back by one hour
   takes 26 presses.
5. **Settings opened from a book include the device settings**, and Apply may lay the book out
   again for up to a minute. There is no quick font or light control in a book, apart from the
   two light rows of the book menu, which also only step up, wrapping.
6. **The book menu mixes actions, light, bookmarks and chapters** in one list; in a book with a
   hundred chapters the bookmarks and actions scroll away.
7. **Without touch, the X4 Pro also loses Back** (the key is part of the touch controller): from
   the root of the library there is no way home, since the root has no `..` row and there is no
   Back.
8. **Up or Down closes an error message**, so a stray press while reading it goes to the library.
9. **A tap gives no feedback before the next frame**: the selected row shows only on the new
   frame, and long work (opening a book) starts at once.
10. **Turning the page does not remap the buttons**: in landscape, Up on the left edge ends up at
    the top or the bottom.
11. **Long work cannot be interrupted**: laying a book out again, laying it out to the end for Go
    to, and a network scan all run to the end; input waits in the queue meanwhile.
12. **Repeat starts right after the hold threshold** (0.4 s, then every 0.15 s), with no separate
    delay before the first repeat.
13. **Holds are listed nowhere**: no hints and no help screen.
14. **The list row height** is the UI font's line height plus 6 px (`list.rs`, `ROW_PADDING`); it
    needs measuring on the scene and comparing with the touch targets in
    [research and sources](/interface/research/#what-m3-and-the-army-guides-say).

The check against the Xteink documents, Material Design 3 and the US Army guides is on
[research and sources](/interface/research/).
