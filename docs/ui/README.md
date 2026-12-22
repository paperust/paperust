# Paperust interface: screen graph and control variants

Interface design, version 2 (2026-12-15): revised against the Xteink documents, Material Design 3
and the US Army guides ([`research.md`](research.md)). Status — **proposal**: of the
"Variants" documents only the settings are in the code (groups, lists of values, the stepper,
`Left`/`Right` on a value; [`../NAVIGATION.md`](../NAVIGATION.md), 4.4, says how they differ from § 3). How it works today is in [`screen-graph.md`](screen-graph.md)
and [`../NAVIGATION.md`](../NAVIGATION.md).

| Document | About |
|---|---|
| [`screen-graph.md`](screen-graph.md) | graph of every screen and control as in the code now, and its weak spots |
| [`research.md`](research.md) | reference documents (Xteink, M3, US Army), contradictions between the Xteink documents, design rules taken from them |
| [`touch.md`](touch.md) | variant A: touch screen + 3 buttons + the `Back` key (X4 Pro) |
| [`buttons.md`](buttons.md) | variant B: 7 buttons, no touch (X4, X3) |
| [`three-buttons.md`](three-buttons.md) | variant C: 3 buttons only (X4 Pro without touch, or with touch locked) |
| [`references/`](references/) | copies of the sources: Xteink, M3, US Army |

The same sections are on the documentation site (`paperust-site`, section **Interface**).

## 1. Goals

1. **One screen structure for every board.** Only the input mapping changes.
2. **Every button of the board works**, the way users know it from the stock firmware:
   `Confirm` selects and opens the menu, `Left`/`Right` turn pages, holding `Confirm` sets a bookmark.
3. **Nothing hidden.** Every command is a visible row or button, or is named in the hint bar;
   every hold is listed in `Controls → Buttons guide`.
4. **`Back` always means "one level up"**, on every screen including the book page, and
   never starts an action.
5. **Reading is one gesture away.** Page turn, chapter, bookmark, light and font size are at most
   one menu from the page.
6. **Respect e-ink.** Feedback to input within 0.2 s with a fast refresh; no animations; a full
   refresh only when the place changes (book ↔ menu ↔ sleep).

## 2. Action model

Screens speak in **actions**. Each board maps its buttons and gestures onto actions;
the tables are in the variant documents.

| Action | Meaning | Example |
|---|---|---|
| `Prev` / `Next` | neighbouring item | row of a list, page, key |
| `PrevBig` / `NextBig` | large step | a screen of a list, a chapter of a book, a row of the keyboard |
| `Dec` / `Inc` | a value in place, without wrapping | font size, light |
| `Select` | do what has the focus | open a book, press a key |
| `Context` | actions on what has the focus | bookmark on the page, file details |
| `Menu` | menu of the current place | book panel |
| `Back` | one level up; close without doing anything | from the book to the library, from the menu to the page |
| `Home` | the home screen | from deep in the library or settings |
| `Sleep` | sleep | holding `Power`, everywhere |

Rules:

- Levels: Home → Library → Book → Book panel → a screen of the panel. `Back` goes up one
  level. From the book page, `Back` goes to the library (the place is kept, and the book stays first
  in `Recent`); the book panel opens with `Menu`.
- One function per button on every screen (ATCCS 4.2, WSHCI3 4.2.2.3). The only exceptions are
  holding `Power` (sleep) and app screens such as 2048.
- On every list screen the first row is `‹ Back`; at the root of the library it is `‹ Home`.
- After `Back`, the focus returns to the item that opened the closed screen.
- `Context` is never the only way to a command (1472H 5.17.3.1.5).

## 3. Target screen structure

**new** / **changed** — compared with the current code.

```
Sleep / clock
└─ Start ──► Book (if there was one) | Home

Home
├─ Continue: card of the book ─► Book
├─ Library, Apps, Settings
└─ status line: battery, clock, Wi-Fi, 🔒 when touch is locked           (changed)

Library — path as the title, "2/5" on long lists                         (changed)
├─ ‹ Home (root) / .. , Recent/, folders, archives, books
└─ Context on a book ─► Open / Details / Delete                           (new)

Book (page)
├─ Next / Prev, NextBig / PrevBig (chapter)
├─ Menu ─► Book panel                                                     (changed)
├─ Context ─► bookmark on/off, mark in the corner                         (new)
└─ Back ─► Library                                                        (changed)

Book panel
├─ top: ‹ Library · title · ⌂ Home
├─ progress: page N / total, %, chapter; "↶ Back to page N" after a jump  (new)
├─ tabs: Contents │ Bookmarks │ Go to │ Info   (variant C — menu rows)
└─ bottom: Aa Text │ ☀ Light │ 🔖 Mark │ Continue

Appearance (Aa) — the book page, an Apply button                          (new)
Light (☀) — Brightness −/+, Warmth −/+, Timer                             (new)

Settings — groups of ≤ 10 rows, each with a title                         (changed)
├─ Reading        default values of Appearance
├─ Display        Sleep screen, Language, Front light ›
├─ Clock & power  Clock, Date format, Time zone, Sync time ›, Auto sleep, Clock on battery
├─ Network        Wi-Fi networks ›, Calibre password ›
├─ Library        Books folder
├─ Controls       Page buttons, Swap side buttons, Tap zones, Edge swipes, Touch lock,
│                 Buttons guide ›                                          (new)
└─ System         Firmware update ›, About                                  (new)

Apps — 2048, File transfer, Calibre, LocalSend, Printer
```

### Setting values

| Kind | Example | Shown as | Changed with |
|---|---|---|---|
| on/off | Hyphenation, Smoothing | an `On`/`Off` switch or ✓ | `Select` toggles in place |
| two choices | 24h/12h, Alignment | segments, both choices visible | `Dec`/`Inc` or `Select` |
| list of up to 5 | Font size, Line spacing, Margins | segments on their own line under the label | `Dec`/`Inc`; without `Left`/`Right` — the value picker |
| long list | Font, Books folder, Date format, Time zone | the value on the right, `›` | the value picker: open on the current value |
| number | Brightness, Warmth | the value and `−`/`+` | `Dec`/`Inc`, repeating while held, without wrapping |

Device settings apply at once. Only "Appearance" has `Apply`, because it may lay the book out
again.

## 4. Common rules

### Sizes (X4 Pro, 219 ppi: 1 mm ≈ 8.6 px, 1 dp ≈ 1.37 px)

| What | At least | Basis |
|---|---|---|
| list row | 64 px (7.4 mm) | M3: 7–10 mm; WSHCI3 6.2.1.1 allows less than 20 mm when the touch acts on lift-off |
| button, tab, panel row | 80 px (9.3 mm) | M3: 48 dp ≈ 9 mm |
| main single button (`Continue`, `Apply`, `Stop`) | 96 × 80 px | as close to the 15 mm of 1472H as the 56 mm width allows |
| gap between separate targets | 12 px | M3: 8 dp; 1472H: 3 mm for large targets |
| screen margins | 22 px | M3: 16 dp |
| UI text / list rows | 19 px / 22 px | M3 Body M / Body L; WSHCI3 5.1.8 |

Without touch (X4, X3), row sizes are not bound by touch targets, but UI text is the same
19–22 px (on the X3, adjusted for 257 ppi).

### States

- **Focus** — an inverted row (or a 3 px frame on buttons). One focus per screen.
- **Selected** — ✓ or a filled icon. Focus and selection together — inversion with a white ✓.
- **Unavailable** — grey or dotted; the focus skips such a row.
- **Pressed** — an instant inversion with a fast refresh instead of a "ripple".

### Feedback and long work

| Duration | What shows | Basis |
|---|---|---|
| ≤ 0.2 s | the row or hint cell inverts | WSHCI3 10.3.2.4; 1472H table V |
| > 1 s | a label: "Opening…", "Laying out…" | 1472H 5.1.2.1.6 |
| > 5 s | a bar with a percentage, redrawn in 10 % steps | M3 progress; 1472H |
| any long work | `Cancel` (layout, network scan, transfer) | 1472H 5.17.9.7; WSHCI3 10.3.2.2 |

Input that does nothing (for example, `Back` on the home screen) briefly inverts the hint cell or
the title — no press goes unanswered (1472H 5.1.2.1.6.3).

### Questions and errors

- A question is specific and uses verbs, with at most two buttons; the confirming one on the
  right: "Apply new layout?" `[Discard] [Apply]`. `Back` — stay, doing nothing.
- Losing data — a warning, with the focus on the safe answer: "Delete Solaris.epub? It cannot be
  restored" `[Cancel] [Delete]`. A dangerous item in a menu comes last.
- An error names the cause in the user's words and what to do; buttons `Library` (`Back`) and
  `Retry` (`Select`). `Prev`/`Next` do not close it.
- Before a firmware update — a warning that it cannot be interrupted, and a battery check.

### Buttons

- Hold threshold 0.4 s; the first repeat at 0.6 s, then every 0.15 s (1472H 5.1.3.1.8).
- Holding `Back` on the keyboard deletes characters and does not turn into "leave".
- The layout can be changed (`Controls`), as in the stock firmware: `Swap side buttons`, the order
  of the bottom row, `Swap buttons in landscape`.

### Device state

The battery is always visible: in the book's status line and in list titles; when it is low — a
warning. Touch lock — a 🔒 icon. Network screens show the network name and signal strength.

## 5. Order of work

1. Map buttons to actions in one place of the shell; `Confirm`, `Left`, `Right` of the X4/X3 work
   on every screen (variant B, § 2).
2. `‹ Home` at the root of the library; `Back` on the page goes to the library.
3. A first-repeat delay of 0.6 s; the hint bar on boards without touch.
4. `Dec`/`Inc` and the value picker; settings groups. **Done** (2026-12-22), with five groups
   (Reading, Display, Clock & time, Device, Network) in place of the seven of § 3 and the changes
   applied on leaving the settings.
5. The book panel, "Appearance", "Light", "back to where you were".
6. Bookmark by `Context`; file details with delete.
7. `Cancel` for long work; questions and errors by the rules of § 4.
8. The `Controls` group: layout, tap zones, touch lock, `Buttons guide`.
