---
title: Seven buttons (X4, X3)
description: Proposed controls for the X4 and X3, where every one of the seven buttons has one meaning, the one users know from the stock firmware, and a hint bar names it.
---

:::caution[Proposal]
A design, not yet the firmware. Today's behaviour is on the [screen map](/interface/screen-map/);
the shared structure and actions are in [Interface design](/interface/); the reasons are in
[research and sources](/interface/research/).
:::

The X4 and X3 (ESP32-C3) have no touch screen and no front light, and seven buttons. The
principle: **each button has one meaning on every screen, the same as in the stock firmware, and
it is written on the screen above the button.**

## Buttons on the case

From the diagrams in the Xteink guides (`xteink/x4-user-guide/page_p03.png` and
`xteink/x3-user-guide-eng/page_p03.png` in the reference copies):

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

- The bottom row is the same on both: Back, Confirm, Left (Previous Page), Right (Next Page).
- **X4**: Power, Up and Down on the right edge, top to bottom. The side buttons turn pages with
  the right hand.
- **X3**: Up on the left edge, Down on the right, Power on the top edge. The side buttons turn
  pages with two hands, or with the thumb of either hand.
- That the firmware's Up is Previous Page, and which side button of the X3 is Up, has not been
  checked on the devices yet.

## Input mapping

| Button       | Short press                                                         | Hold (0.4 s or more; repeat from 0.6 s)                |
| ------------ | ------------------------------------------------------------------- | ------------------------------------------------------ |
| Up / Down    | Prev / Next: a row; in a book, a page                               | PrevBig / NextBig: a screen of a list; in a book, a chapter |
| Left / Right | Dec / Inc: a value, without wrapping; in a book, a page; in tabs, a tab | repeat; in a book, a chapter                       |
| Confirm      | Select; in a book, Menu                                             | Context                                                |
| Back         | Back                                                                | Home                                                   |
| Power        | the quick panel (see below)                                         | Sleep                                                  |

This matches the stock firmware: Confirm in a book opens the menu, holding Confirm sets a
bookmark, holding Back leaves the page, Left and Right turn pages, holding Left or Right in a list
moves a screen of the list (`xteink/x3-user-guide-eng/X3-ENG-User-Guide.txt`,
`xteink/firmware-page/release-notes.md`).

Compared with the current code: Confirm selects everywhere (now only in apps, the keyboard, the
network screens and the update), Left and Right turn pages and change values, Power stops being
"select". During the transition, Power still selects in lists while the hints already show
Confirm.

## Book

| Button                    | Action                                              |
| ------------------------- | --------------------------------------------------- |
| Right, Down               | next page                                           |
| Left, Up                  | previous page                                       |
| hold Right, hold Down     | start of the next chapter                           |
| hold Left, hold Up        | start of this chapter, then the one before          |
| Confirm                   | book panel                                          |
| hold Confirm              | bookmark on / off, 🔖 in the corner                 |
| Back                      | to the library (the place is kept)                  |
| hold Back                 | home                                                |
| Power                     | quick panel                                         |

**Controls**: Swap side buttons (as in the stock firmware); Page buttons: Left/Right ·
Right/Left · Side only (Left and Right jump chapters); Swap buttons in landscape.

The page has no hint bar: on the X3, with 528 px of width, it would eat a line of text. The page
hints show on the first page after opening a book, and always in the book panel and in Controls →
Buttons guide.

## Hint bar

On every screen but the book page and 2048: a bottom bar one UI line high, with four cells above
Back, Confirm, Left and Right, in the order of the row (if the order is reassigned, the cells move
with it). Like the hints of the stock X3 firmware (`Back · Select · Left · Right`) and the soft
keys of ATCCS 4.4.3.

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

- An empty cell means the button does nothing here; a press briefly inverts the cell.
- On a row with a value: `◂ Small` and `Large ▸`, the neighbouring values; at an end the cell is
  empty.
- The hint changes with the focus in the same fast refresh.
- Holds are not labelled (except on the keyboard: `⏵ row`); they are listed in Buttons guide.

## Book panel

The same panel as on the [touch screen](/interface/touch/#book-panel), with focus instead of
touch.

| Button                 | Action                                                                       |
| ---------------------- | ---------------------------------------------------------------------------- |
| Left / Right           | tab: Contents ↔ Bookmarks ↔ Go to ↔ Info (without wrapping)                  |
| Up / Down              | row of the tab; on Go to, ±1 %                                               |
| hold Up / Down         | a screen of the list; on Go to, ±10 %                                        |
| Confirm                | go                                                                           |
| hold Confirm on a bookmark | delete it (asks first)                                                   |
| Back                   | close the panel → the page                                                   |
| Power                  | focus to the bottom row: Aa Text, Mark, Library, Home; Back returns          |

Hints: `‹ Page` · `Go` · `◂ Contents` · `Go to ▸`.

## Quick panel (Power)

A short press of Power on any screen but 2048:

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

On these boards Power sits at the edge of the case (the right edge on the X4, the top on the X3),
so it carries only rare things: the panel and sleep. Frequent things are on the bottom row, under
the thumb.

## Settings and values

Groups are a list; Confirm opens a group. Inside: Up / Down choose the row, Left / Right step the
value back and forth without wrapping, holding them repeats, Confirm toggles a switch or opens the
value picker or a page, Back returns to the groups. Moving the time zone back an hour is one press
of Left.

## Other screens

| Screen          | Up / Down                    | Left / Right               | Confirm                            | Back                                                                  | Hints                                   |
| --------------- | ---------------------------- | -------------------------- | ---------------------------------- | --------------------------------------------------------------------- | --------------------------------------- |
| Home            | focus on the 2 × 2 buttons   | focus across               | open                               | a response without an action                                          | `—` · `Open` · `◂` · `▸`                |
| Library         | row                          | a screen of the list       | open; hold: file details           | up; home at the root                                                  | `‹ Up` · `Open` · `◂ Page` · `Page ▸`   |
| File details    | Open, Details, Delete        | —                          | choose                             | close                                                                 | `‹ Back` · `Choose`                     |
| Question        | —                            | focus between the buttons  | press                              | the safe answer                                                       | `‹ Cancel` · `Delete`                   |
| Apps            | row                          | —                          | open                               | home                                                                  | `‹ Home` · `Open`                       |
| 2048            | tiles ↑↓                     | tiles ←→                   | game menu                          | back / leave                                                          | —                                       |
| Keyboard        | row above / below            | key                        | type                               | delete; on an empty field, back; holding deletes with repeat but does not leave | `⌫` · `Type` · `◂` · `▸`      |
| Network list    | row                          | —                          | choose                             | back                                                                  | `‹ Back` · `Join`                       |
| Network service | —                            | —                          | Stop / Restart                     | leave (asks while receiving)                                          | `‹ Exit` · `Stop`                       |
| Printer         | —                            | older / newer printout     | details                            | leave                                                                 | `‹ Exit` · `Details` · `◂ Older` · `Newer ▸` |
| Update          | —                            | —                          | start (after a warning)            | back                                                                  | `‹ Back` · `Update`                     |
| Long work       | —                            | —                          | —                                  | Cancel                                                                | `Cancel`                                |
| Error           | —                            | —                          | Retry                              | Library                                                               | `‹ Library` · `Retry`                   |

Keyboard: two-dimensional movement (Up / Down for the row, Left / Right for the key) instead of
today's stepping through the keys; the control row (OK, ⌫, Shift) is the one nearest the start. A
network from the scan fills in the name; the password field shows its length.

## Changes from today

| Today                                                    | Proposed                                                   |
| -------------------------------------------------------- | ---------------------------------------------------------- |
| Confirm does nothing in books, library, menus, settings  | Select everywhere; in a book, the menu                     |
| Left and Right do not turn pages                         | they turn pages; in settings, they change the value        |
| selecting is Power on the edge of the case               | Confirm under the thumb; Power is the quick panel and sleep |
| Back on the page opens the book menu                     | Back goes to the library, holding it goes home             |
| Apps is holding Down on the home screen                  | four visible items, focus with the arrows                  |
| no hints                                                 | a bar above the bottom row, Buttons guide                  |
| values only step forward, wrapping                       | Left and Right step both ways, without wrapping            |
| error: Confirm does nothing, Up / Down close it          | Confirm is Retry, Back is Library                          |
