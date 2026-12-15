---
title: Three buttons
description: Proposed controls for the X4 Pro without touch, or with touch locked, where Up, Down and Power reach every screen.
---

:::caution[Proposal]
A design, not yet the firmware. Today's behaviour is on the [screen map](/interface/screen-map/);
the shared rules are in [Interface design](/interface/); the reasons are in
[research and sources](/interface/research/).
:::

Three buttons remain:

- when the X4 Pro finds no touch controller, or it fails: both touch and the Back key are gone,
  since the key is part of the same controller;
- when **touch lock** is on (the quick panel, or Controls → Touch lock): the Back key stays if
  the controller works; the status line shows 🔒.

What remains is Up (left edge), Power and Down (right edge). This is the smallest set, and the
interface must be complete on it.

## Input mapping

| Button    | Short press                   | Hold (0.4 s or more; repeat from 0.6 s)                 |
| --------- | ----------------------------- | ------------------------------------------------------- |
| Up / Down | Prev / Next                   | PrevBig / NextBig: a screen of a list; in a book, a chapter |
| Power     | Select; in a book, Menu       | Sleep                                                   |

Back, Home, Context and Dec / Inc have no buttons of their own and are always reachable as rows:

| Action    | Where                                                                      |
| --------- | -------------------------------------------------------------------------- |
| Back      | the first row of every list, `‹ Back` (`‹ Home` at the root of the library) |
| Home      | a row of the book menu                                                     |
| Context   | Add bookmark in the book menu; `Folder actions ›` in the library           |
| Dec / Inc | the value picker                                                           |

Lists wrap: from the last row, Next reaches `‹ Back` in one press (M3 and the current code both
do this). Values do not wrap.

## Book

Down and Up turn pages, holding them jumps chapters, Power opens the book menu. In landscape,
**Swap buttons in landscape** (on by default) swaps Up and Down when "forward" would otherwise end
up under the wrong hand.

## Book menu

Tabs need left and right arrows, so the menu is one short list (at most 10 rows, WSHCI3
10.6.1.3), and the long parts are screens of their own:

```
┌──────────────────────────────┐
│ Solaris        p. 12/340 82 %│
├──────────────────────────────┤
│▶ Continue reading            │
│  Contents ›         Ch. 3    │
│  Bookmarks ›            4    │
│  Add bookmark                │
│  Go to ›              4 %    │
│  Appearance ›                │
│  Light ›             40 %    │
│  Library                     │
│  More ›                      │  Statistics, Home, Unlock touch, Buttons guide
└──────────────────────────────┘
```

- It opens on Continue reading: Power twice returns to the page.
- `↶ Back to page N` appears as the second row after a jump by chapter, bookmark or percent.
- Contents ›, Bookmarks › and Go to › are screens of their own, with `‹ Back` as the first row and
  the list screen number in the title.
- While touch is locked, Unlock touch moves from More › up to the last row of the main menu.

## Value picker

Power on a setting row opens a picker, open on the current value:

```
┌──────────────────────────────┐
│ Time zone                    │
├──────────────────────────────┤
│  ‹ Cancel                    │
│  UTC+2                       │
│▶ UTC+3                    ✓  │
│  UTC+4                       │
└──────────────────────────────┘
```

Up / Down move to the neighbouring value, holding them repeats, Power accepts and returns to the
row, `‹ Cancel` or the Back key cancels. On / Off switches do not open a picker: Power toggles
them in place. Moving the time zone back an hour is Power, Up, Power.

## Hints

There is no hint bar: the three buttons are on the edges, and everything that can be done is a
row of a list. The first start shows the line `Up/Down — choose · Power — open · hold Power —
sleep`; the full list is More › Buttons guide.

## Other screens

| Screen          | Today                                                        | Proposed                                                                        |
| --------------- | ------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| Home            | Up: Settings, Down: Library, hold Down: Apps, Power: Read    | focus over four items, Power opens; nothing hidden behind a hold                |
| Library         | without Back there is no way home from the root              | the root starts with `‹ Home`; a folder with `..`                               |
| Files           | open only                                                    | `Folder actions ›` at the end of the list: Details, Delete for a file chosen in a second list |
| Settings        | 26 rows, values wrap                                         | groups of at most 10 rows; the value picker                                     |
| Question        | —                                                            | buttons as rows, the safe one (Cancel) first                                    |
| Keyboard        | Up / Down step keys, holding moves a row, Power types        | the same; the control row first                                                 |
| Network service | Power acts as Back and stops the service                     | rows `‹ Back` and Stop; asks while receiving                                    |
| Long work       | cannot be interrupted                                        | a Cancel row with the focus, Power cancels                                      |
| Error           | any button returns to the library                            | rows Library and Retry; Up and Down move the focus                              |

## Checking

In the simulator this is the X4 Pro without touch: `just sim` scripts without `tap:*`, `swipe-*`
and without the Back key. A test walks the graph of the [screen map](/interface/screen-map/) and
checks that from any state every other state can be reached with Up, Down and Power alone.
