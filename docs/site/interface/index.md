---
title: Interface design
description: One screen structure for every board, mapped to touch, seven buttons or three buttons.
---

:::caution[Proposal]
This section is a design, not a description of the firmware: nothing in the variant pages is in
the code yet. How the screens work today is on the [screen map](/interface/screen-map/).
:::

Version 2 of the design (2026-12-15), revised against the Xteink documents, Material Design 3 and
the US Army guides (see [research and sources](/interface/research/)).

Paperust runs on boards with very different controls: the X4 Pro has a touch screen, three
buttons and a touch Back key; the X3 and X4 have seven buttons and no touch. The design keeps
**one structure of screens** for every board and maps each board's controls onto the same
**actions**.

| Page                                         | About                                                                   |
| -------------------------------------------- | ----------------------------------------------------------------------- |
| [Screen map](/interface/screen-map/)         | every screen and control as implemented now, and its weak spots         |
| [Research and sources](/interface/research/) | sources, contradictions between them and our documents, decisions taken |
| [Touch screen](/interface/touch/)            | variant A: touch screen, three buttons and the touch Back key (X4 Pro)  |
| [Seven buttons](/interface/buttons/)         | variant B: seven buttons, no touch (X4, X3)                             |
| [Three buttons](/interface/three-buttons/)   | variant C: three buttons only (X4 Pro without touch, or with touch locked) |

## Goals

1. **One screen structure for every board.** Only the input mapping changes.
2. **Every button of the board works**, the way users know it from the stock firmware: Confirm
   selects and opens the menu, Left and Right turn pages, holding Confirm sets a bookmark.
3. **Nothing hidden.** Every command is a visible row or button, or is named in the hint bar;
   every hold is listed in Controls → Buttons guide.
4. **Back always means one step up**, on every screen including the book page, and never starts
   anything.
5. **Reading is one gesture away.** Page, chapter, bookmark, light and font size are at most one
   menu from the page.
6. **Respect e-paper.** Feedback to input within 0.2 s with a fast refresh; no animations; a full
   refresh only when the place changes (book ↔ menu ↔ sleep).

## Actions

Screens speak in **actions**. Each board maps its buttons and gestures onto them; the tables are
on the variant pages.

| Action            | Meaning                                       | Example                                      |
| ----------------- | --------------------------------------------- | -------------------------------------------- |
| Prev / Next       | neighbouring item                             | row of a list, page, key                     |
| PrevBig / NextBig | large step                                    | a screen of a list, a chapter, a row of keys |
| Dec / Inc         | change a value in place, without wrapping     | font size, light, time zone                  |
| Select            | do what has the focus                         | open a book, press a key                     |
| Context           | actions on what has the focus                 | bookmark the page, file details              |
| Menu              | menu of the current place                     | book panel                                   |
| Back              | one step up; close without doing anything     | from the book to the library, from the menu to the page |
| Home              | the home screen                               | from deep in the library or settings         |
| Sleep             | sleep                                         | holding Power, everywhere                    |

Rules:

- Levels: Home → Library → Book → Book panel → a screen of the panel. Back goes up one level.
  From the book page, Back goes to the library (the place is kept, and the book stays first in
  `Recent`); the book panel opens with Menu.
- One function per button on every screen (ATCCS 4.2, WSHCI3 4.2.2.3). The only exceptions are
  holding Power (sleep) and app screens such as 2048.
- Every list screen starts with a `‹ Back` row; the root of the library starts with `‹ Home`.
- After Back, the focus returns to the item that opened the closed screen.
- Context is never the only way to a command (1472H 5.17.3.1.5).

## Target structure

New or changed parts, compared with the current code, are marked.

```
Sleep / clock
└─ Start ──► Book (if there was one) | Home

Home
├─ Continue: card of the book ─► Book
├─ Library, Apps, Settings
└─ status line: battery, clock, Wi-Fi, 🔒 when touch is locked      (changed)

Library ─ path as the title, "2/5" on long lists                    (changed)
├─ ‹ Home (root) / .. , Recent/, folders, archives, books
└─ Context on a book ─► Open / Details / Delete                     (new)

Book (page)
├─ Next / Prev, NextBig / PrevBig (chapter)
├─ Menu ─► Book panel                                               (changed)
├─ Context ─► bookmark on / off, marked in the corner               (new)
└─ Back ─► Library                                                  (changed)

Book panel
├─ top: ‹ Library · title · ⌂ Home
├─ progress: page N / total, %, chapter; "↶ Back to page N" after a jump  (new)
├─ tabs: Contents │ Bookmarks │ Go to │ Info   (variant C: menu rows)
└─ bottom: Aa Text │ ☀ Light │ 🔖 Mark │ Continue

Appearance (Aa): the book page, with an Apply button                (new)
Light (☀): Brightness −/+, Warmth −/+, Timer                        (new)

Settings: groups of at most 10 rows, each with a title              (changed)
├─ Reading        defaults of Appearance
├─ Display        Sleep screen, Language, Front light ›
├─ Clock & power  Clock, Date format, Time zone, Sync time ›, Auto sleep, Clock on battery
├─ Network        Wi-Fi networks ›, Calibre password ›
├─ Library        Books folder
├─ Controls       Page buttons, Swap side buttons, Tap zones, Edge swipes, Touch lock,
│                 Buttons guide ›                                   (new)
└─ System         Firmware update ›, About                          (new)

Apps: 2048, File transfer, Calibre, LocalSend, Printer
```

### Setting values

| Kind              | Example                          | Shown as                                   | Changed with                                              |
| ----------------- | -------------------------------- | ------------------------------------------ | --------------------------------------------------------- |
| on / off          | Hyphenation, Smoothing           | an On / Off switch or ✓                    | Select toggles in place                                   |
| two choices       | 24h/12h, Alignment               | segments, both choices visible             | Dec / Inc or Select                                       |
| up to 5 values    | Font size, Line spacing, Margins | segments on their own line under the label | Dec / Inc; without Left and Right, the value picker       |
| a long list       | Font, Books folder, Date format  | the value on the right, `›`                | the value picker, open on the current value               |
| a number          | Time zone, Brightness            | the value and `−` / `+`                    | Dec / Inc, repeating while held, without wrapping         |

Device settings apply at once. Only Appearance has Apply, because it may lay the book out again.

## Rules for every screen

### Sizes

X4 Pro, 219 ppi: 1 mm ≈ 8.6 px, 1 dp ≈ 1.37 px.

| What                                         | At least       | Basis                                                                    |
| -------------------------------------------- | -------------- | ------------------------------------------------------------------------ |
| list row                                     | 64 px (7.4 mm) | M3: 7–10 mm; WSHCI3 6.2.1.1 allows less than 20 mm when the touch acts on lift-off |
| button, tab, panel row                       | 80 px (9.3 mm) | M3: 48 dp ≈ 9 mm                                                         |
| main single button (Continue, Apply, Stop)   | 96 × 80 px     | as close to the 15 mm of 1472H as the 56 mm width allows                 |
| gap between separate targets                 | 12 px          | M3: 8 dp; 1472H: 3 mm for large targets                                  |
| screen margins                               | 22 px          | M3: 16 dp                                                                |
| UI text / list rows                          | 19 px / 22 px  | M3 Body M / Body L; WSHCI3 5.1.8                                         |

Without touch (X4, X3), row heights are not bound by touch targets, but UI text is the same
19–22 px (on the X3, adjusted for 257 ppi).

### States

- **Focus**: an inverted row (or a 3 px frame on buttons). One focus per screen.
- **Selected**: ✓ or a filled icon. Focus and selection together: inverted with a white ✓.
- **Unavailable**: grey or dotted; the focus skips such a row.
- **Pressed**: an instant inversion with a fast refresh instead of a ripple.

### Feedback and long work

| Duration          | What shows                                         | Basis                          |
| ----------------- | -------------------------------------------------- | ------------------------------ |
| up to 0.2 s       | the row or hint cell inverts                       | WSHCI3 10.3.2.4; 1472H table V |
| over 1 s          | a label: "Opening…", "Laying out…"                 | 1472H 5.1.2.1.6                |
| over 5 s          | a bar with a percentage, redrawn in 10 % steps     | M3 progress; 1472H             |
| any long work     | Cancel (layout, network scan, transfer)            | 1472H 5.17.9.7; WSHCI3 10.3.2.2 |

Input that does nothing (for example, Back on the home screen) briefly inverts the hint cell or
the title, so no press goes unanswered (1472H 5.1.2.1.6.3).

### Questions and errors

- A question is specific and uses verbs, with at most two buttons; the confirming one on the
  right: "Apply new layout?" `[Discard] [Apply]`. Back stays, doing nothing.
- Losing data: a warning, with the focus on the safe answer: "Delete Solaris.epub? It cannot be
  restored" `[Cancel] [Delete]`. A dangerous item in a menu comes last.
- An error names the cause in the user's words and what to do; buttons Library (Back) and Retry
  (Select). Prev and Next do not close it.
- Before a firmware update: a warning that it cannot be interrupted, and a battery check.

### Buttons

- Hold threshold 0.4 s; the first repeat at 0.6 s, then every 0.15 s (1472H 5.1.3.1.8).
- Holding Back on the keyboard deletes characters and does not turn into "leave".
- The layout can be changed (Controls), as in the stock firmware: Swap side buttons, the order of
  the bottom row, Swap buttons in landscape.

### Device state

The battery is always visible: in the book's status line and in list titles; a warning when it
is low. Touch lock shows a 🔒 icon. Network screens show the network name and signal strength.

## Order of work

1. Map buttons to actions in one place of the shell; Confirm, Left and Right of the X4 and X3
   work on every screen ([seven buttons](/interface/buttons/#input-mapping)).
2. `‹ Home` at the root of the library; Back on the page goes to the library.
3. A first-repeat delay of 0.6 s; the hint bar on boards without touch.
4. Dec / Inc and the value picker; settings in groups.
5. The book panel, Appearance, Light, "back to where you were".
6. Bookmark by Context; file details with Delete.
7. Cancel for long work; questions and errors by the rules above.
8. The Controls group: button layout, tap zones, touch lock, Buttons guide.
