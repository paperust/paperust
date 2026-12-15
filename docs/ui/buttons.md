# Variant B: seven buttons, no touch (X4, X3)

The X4 and X3 boards (ESP32-C3): no touch and no front light, seven buttons. The common rules and
the action model are in [`README.md`](README.md); how it works now — [`screen-graph.md`](screen-graph.md);
the reasons for the decisions — [`research.md`](research.md).

The principle: **each button has one meaning on every screen, the same as in the stock firmware,
and it is written on the screen above the button.**

## 1. Buttons on the case

From the diagrams in the Xteink guides (`references/xteink/x4-user-guide/page_p03.png`,
`references/xteink/x3-user-guide-eng/page_p03.png`):

```
X4 (4.3″, 480 × 800)                    X3 (3.7″, 528 × 792)
                    ┌─┐ Power                  Reset  SD   Power
 ┌─────────────────┐│                      ┌──────▀───▀────▀──┐
 │                 │█ Up (Prev)            │                  │
 │                 │█ Down (Next)   Up    █│                  │█  Down
 │     screen      │               (Prev)  │      screen      │  (Next)
 │                 │                       │                  │
 │                 │                       │                  │
 └─────────────────┘                       └──────────────────┘
  [Back][Confirm][Left][Right]              [Back][Confirm][Left][Right]
                  (Prev)  (Next)                           (Prev)  (Next)
```

- The bottom row is the same: `Back`, `Confirm`, `Left` (Previous Page), `Right` (Next Page).
- **X4**: `Power`, `Up`, `Down` on the right edge, top to bottom. The side buttons turn pages
  with the right hand.
- **X3**: `Up` on the left edge, `Down` on the right, `Power` on the top edge. The side buttons
  turn pages with two hands, or with the thumb of either hand.
- That the firmware's `Up` is Previous Page, and which side button of the X3 is `Up`, has not been
  checked on the devices yet.

## 2. Input mapping

| Button | Short press | Hold (≥ 0.4 s; repeat from 0.6 s) |
|---|---|---|
| `Up` / `Down` | `Prev` / `Next`: a row; in a book — a page | `PrevBig` / `NextBig`: a screen of a list; in a book — a chapter |
| `Left` / `Right` | `Dec` / `Inc`: a value, without wrapping; in a book — a page; in tabs — a tab | repeat; in a book — a chapter |
| `Confirm` | `Select`; in a book — `Menu` | `Context` |
| `Back` | `Back` | `Home` |
| `Power` | the quick panel (§ 6) | `Sleep` |

This matches the stock firmware: `Confirm` in a book opens the menu, holding `Confirm` sets a
bookmark, holding `Back` leaves the page, `Left`/`Right` turn pages, holding `Left`/`Right` in a
list moves a screen of the list (`references/xteink/x3-user-guide-eng/X3-ENG-User-Guide.txt`,
`references/xteink/firmware-page/release-notes.md`).

Compared with the current code: `Confirm` selects everywhere (now only in apps, the keyboard,
the network, the update), `Left`/`Right` turn pages and change values, `Power` stops being
"select". During the transition, `Power` still selects in lists, while the hints already show
`Confirm`.

## 3. Book

| Button | Action |
|---|---|
| `Right`, `Down` | next page |
| `Left`, `Up` | previous page |
| `Right⏵`, `Down⏵` | start of the next chapter |
| `Left⏵`, `Up⏵` | start of the current chapter, then of the previous one |
| `Confirm` | book panel |
| `Confirm⏵` | bookmark on/off, a 🔖 icon in the corner |
| `Back` | to the library (the place is kept) |
| `Back⏵` | home |
| `Power` | quick panel |

`Controls`: `Swap side buttons` (as in the stock firmware), `Page buttons`: `Left/Right` · `Right/
Left` · `Side only` (`Left`/`Right` — chapters), `Swap buttons in landscape`.

The hint bar is not drawn on the page: on the X3, with 528 px of width, it would eat a line of
text. The page hints show on the first page after opening a book, and always in the book panel
and in `Controls → Buttons guide`.

## 4. Hint bar

On every screen except the book page and 2048 — a bottom bar one UI line high, four cells
above `Back`, `Confirm`, `Left`, `Right` in the order of the row (if the order is reassigned, the
cells move with it). Like the hints of the stock X3 firmware (`Back · Select · Left ·
Right`) and the soft keys of ATCCS 4.4.3.

```
┌──────────────────────────────┐
│ books/Sci-fi         82 % 2/3│
│  ..                          │
│▶ Solaris.epub                │
│  Roadside Picnic.fb2         │
├───────┬───────┬───────┬──────┤
│ ‹ Up  │ Open  │       │      │  ← above Back · Confirm · Left · Right
└───────┴───────┴───────┴──────┘
```

- An empty cell — the button does nothing here; a press briefly inverts the cell.
- On a row with a value — `◂ Small` and `Large ▸`: the neighbouring values; at an end the cell is
  empty.
- The hint changes with the focus, in the same fast refresh.
- Holds are not labelled (except on the keyboard: `⏵ row`); their list is `Buttons guide`.

## 5. Book panel

The same panel as in variant A ([`touch.md`](touch.md) § 4), with focus instead of touch.

| Button | Action |
|---|---|
| `Left` / `Right` | tab `Contents` ↔ `Bookmarks` ↔ `Go to` ↔ `Info` (without wrapping) |
| `Up` / `Down` | row of the tab; on `Go to` — ±1 % |
| `Up⏵` / `Down⏵` | a screen of the list; on `Go to` — ±10 % |
| `Confirm` | go |
| `Confirm⏵` on a bookmark | delete (with a question) |
| `Back` | close the panel → the page |
| `Power` | focus to the bottom row `Aa Text`, `Mark`, `Library`, `Home`; `Back` — return |

Hints: `‹ Page` · `Go` · `◂ Contents` · `Go to ▸`.

## 6. Quick panel (`Power`)

A short press of `Power` on any screen except 2048:

```
┌──────────────────────────────┐
│ 21:40   Wi-Fi: Home    82 %  │
├──────────────────────────────┤
│▶ Home                        │
│  Library                     │
│  Sleep now                   │
│  File transfer               │
│  Buttons guide               │
├───────┬───────┬───────┬──────┤
│ Close │ Open  │       │      │
└───────┴───────┴───────┴──────┘
```

On these boards `Power` is at the edge of the case (X4 — the right edge, X3 — the top), so it
carries only rare things: the panel and sleep. Frequent things are on the bottom row, under the
thumb.

## 7. Settings and values

Groups are a list; `Confirm` opens a group. Inside: `Up`/`Down` — the row, `Left`/`Right` — the
value back/forward without wrapping, hold — repeat, `Confirm` — a switch, the value picker or a
sub-screen, `Back` — to the groups. Moving the time zone back an hour is one press of `Left`.

## 8. Other screens

| Screen | `Up`/`Down` | `Left`/`Right` | `Confirm` | `Back` | Hints |
|---|---|---|---|---|---|
| Home | focus over the 2 × 2 buttons | focus across | open | a response without an action | `—` · `Open` · `◂` · `▸` |
| Library | row | a screen of the list | open; `⏵` — file details | up; at the root — home | `‹ Up` · `Open` · `◂ Page` · `Page ▸` |
| File details | `Open`, `Details`, `Delete` | — | choose | close | `‹ Back` · `Choose` |
| Question | — | focus between the buttons | press | the safe answer | `‹ Cancel` · `Delete` |
| Apps | row | — | open | home | `‹ Home` · `Open` |
| 2048 | tiles ↑↓ | tiles ←→ | game menu | back / leave | — |
| Keyboard | row above / below | key | type | delete; on an empty field — back; holding deletes with repeat but does not leave | `⌫` · `Type` · `◂` · `▸` |
| Network: list | row | — | choose | back | `‹ Back` · `Join` |
| Network: service | — | — | `Stop` / `Restart` | leave (while receiving — a question) | `‹ Exit` · `Stop` |
| Printer | — | older / newer printout | details | leave | `‹ Exit` · `Details` · `◂ Older` · `Newer ▸` |
| Update | — | — | start (after a warning) | back | `‹ Back` · `Update` |
| Long work | — | — | — | `Cancel` | `Cancel` |
| Error | — | — | `Retry` | `Library` | `‹ Library` · `Retry` |

Keyboard: two-dimensional movement (`Up`/`Down` — the row, `Left`/`Right` — the key) instead of
the current stepping through the keys; the control row (`OK`, `⌫`, `Shift`) is the one nearest the
start. A network from the scan fills in the name; the password shows its length.

## 9. Differences from the current behaviour

| Now | Proposed |
|---|---|
| `Confirm` does nothing in the book, library, menus, settings | `Select` everywhere; in a book — the menu |
| `Left`/`Right` do not turn pages | they turn pages; in settings — the value |
| selecting is `Power` on the edge of the case | `Confirm` under the thumb; `Power` — the quick panel and sleep |
| `Back` on the page — the book menu | `Back` — the library, hold — home |
| apps — holding `Down` on the home screen | four visible items, focus with the arrows |
| no hints | a bar above the bottom row, `Buttons guide` |
| values only forward, wrapping | `Left`/`Right` both ways, without wrapping |
| error: `Confirm` does nothing, `Up`/`Down` close it | `Confirm` — `Retry`, `Back` — `Library` |
