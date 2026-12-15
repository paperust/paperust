---
title: Touch screen (X4 Pro)
description: Proposed controls for the X4 Pro, where touch leads and three buttons and the touch Back key do everything touch does.
---

:::caution[Proposal]
A design, not yet the firmware. Today's behaviour is on the [screen map](/interface/screen-map/);
the shared structure, sizes and actions are in [Interface design](/interface/); the reasons are in
[research and sources](/interface/research/).
:::

The X4 Pro: 4.3″, 480 × 800, 219 ppi (1 mm ≈ 8.6 px), touch (GT911); Up on the left edge, Power
and Down below it on the right edge, a touch Back key (Home) below the screen, a front light
(`xteink/x4pro-quick-start-guide/page_p03.png` in the reference copies).

The principle: **touch leads; the buttons do everything touch does, with one hand.**

## Input mapping

| Input                                    | Action                                                                                         |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Up / Down                                | Prev / Next; in a book, a page                                                                 |
| hold Up / Down                           | PrevBig / NextBig; in a book, a chapter                                                        |
| Power                                    | Select; in a book, Menu                                                                        |
| hold Power                               | Sleep                                                                                          |
| Back key                                 | Back                                                                                           |
| hold the Back key                        | Home (or, chosen in Controls, the light on / off, as in the stock firmware)                    |
| Tap                                      | Select what is under the finger; acts when the finger lifts, sliding off the target cancels   |
| Swipe ↑ / ↓ on a list                    | NextBig / PrevBig                                                                              |
| Swipe ← / → on a page                    | Next / Prev                                                                                    |
| Hold a finger 0.6 s or more (**new** input event) | Context                                                                               |

**No edge gestures by default.** The edges are where the hand grips the device, and where most
accidental touches happen (1472H 5.19.6.5, WSHCI3 6.1.5); M3 also advises against competing
swipes. The stock X4 Pro firmware changes light, warmth, font or progress by a swipe along the
left or right edge; here this is the setting **Controls → Edge swipes** (Off by default; Light:
the left edge is brightness, the right is warmth), with a zone at least 10 mm (86 px) wide and a
swipe at least 15 mm long.

## Sizes and feedback

| Target                                     | Size                                         |
| ------------------------------------------ | -------------------------------------------- |
| list row                                   | at least 64 px high, full width              |
| button, tab, panel row                     | at least 80 px high                          |
| main button (Continue, Apply, Stop)        | at least 96 × 80 px, at the bottom edge      |
| bookmark corner                            | 96 × 96 px                                   |
| gap between separate targets               | at least 12 px; list rows may touch          |

- Finger lifts → the row inverts with a fast refresh (within 0.2 s) → the action runs.
- A touch during a refresh is dropped (as today); buttons wait in the queue.

## Book

```
┌──────────────────────────────┐
│                         ┌───┐│
│                         │ 🔖││ ← 96 × 96 corner: bookmark on / off
│  back   │   menu   │ forward │
│  (1/3)  │  (1/3)   │  (1/3)  │
│         │          │         │
├─────────┴──────────┴─────────┤
│ 12 / 340 · Ch. 3 · 75 % · 🔒 │ ← tap: Go to
└──────────────────────────────┘
```

| Input                        | Action                                                          |
| ---------------------------- | --------------------------------------------------------------- |
| Tap the left / right third   | previous / next page                                            |
| Tap the middle               | book panel                                                      |
| Tap the top right corner     | bookmark on / off (the Tap zones setting can turn it off)       |
| Tap the status line          | book panel on Go to                                             |
| Swipe ← / →                  | next / previous page                                            |
| Hold                         | bookmark (Context)                                              |
| Up / Down, and holding them  | page, chapter                                                   |
| Power                        | book panel                                                      |
| Back                         | to the library (the place is kept)                              |
| hold Back                    | home                                                            |

**Controls → Tap zones**: Left back, right forward (default) · Both forward (one hand; back by
swipe) · Off. In landscape the thirds follow the rotated page, and the buttons follow Swap
buttons in landscape.

## Book panel

Over the page, with a medium refresh. The status line and the battery stay visible.

```
┌──────────────────────────────┐
│ ‹ Library    Solaris      ⌂  │ 80 px
├──────────────────────────────┤
│ p. 12 / 340 · 4 % · Ch. 3    │
│ ↶ Back to page 98            │ (only after a jump)
├────────┬─────────┬─────┬─────┤
│Contents│Bookmarks│Go to│Info │ 80 px
├────────┴─────────┴─────┴─────┤
│ Chapter 1                  1 │ rows ≥ 64 px
│▶Chapter 3                 12 │
│ Chapter 4                 31 │
│                         2 / 9│ list screen number
├───────┬───────┬──────┬────────┤
│Aa Text│☀ Light│🔖 Mark│Continue│ 80 px
└───────┴───────┴──────┴────────┘
```

| Element                       | Action                                                                                           |
| ----------------------------- | ------------------------------------------------------------------------------------------------ |
| ‹ Library                     | to the library                                                                                   |
| ⌂                             | home; the book stays the last one                                                                |
| ↶ Back to page N              | return to where you were before a jump by chapter, bookmark or percent (as in the stock firmware) |
| tabs                          | tap to switch (tabs do not switch by swipe: that would compete with the list swipe)              |
| Contents                      | chapters, open on the current one                                                                |
| Bookmarks                     | bookmarks; hold one to delete it (asks first)                                                    |
| Go to                         | 0–100 % bar with chapter marks, `−10 %` `−1 %` `+1 %` `+10 %`, Go                                |
| Info                          | reading statistics                                                                               |
| Aa Text · ☀ Light · 🔖 Mark   | Appearance, Light, bookmark (the icon is filled if there is one)                                 |
| Continue, Back                | close the panel                                                                                  |

With buttons: Up / Down move the focus in the list, holding them moves between the rows of the
panel, Power chooses.

## Light and quick panel

☀ Light in the book panel, or the Quick panel row in the title of lists (a tap on the clock or
battery):

```
┌──────────────────────────────┐
│ 21:40   Wi-Fi: Home    82 %  │
├──────────────────────────────┤
│ Brightness  [ − ] 40 %  [ + ]│ 80 px
│ Warmth      [ − ] 20 %  [ + ]│
│ Timer       Off ·30 s·1·2·5 m│
├───────┬────────┬─────┬───────┤
│ Sleep │🔒 Touch│Wi-Fi│ Close │
└───────┴────────┴─────┴───────┘
```

`−` / `+` step by 10 %, without wrapping, and apply at once. **🔒 Touch** is touch lock: the
screen stops reacting to the finger, the controls follow the
[three-button](/interface/three-buttons/) layout, and the status line shows 🔒; it is lifted by
the Unlock touch row of the book menu.

## Appearance (Aa Text)

Only what changes the page. Each row is a label with segments of at most 5 values on their own
line under it (`[XS] [S] [M] [L]`, each at least 96 px wide); Font is a value picker; Hyphenation
and Smoothing are switches; Alignment is a pair of segments.

At the bottom, Cancel and Apply (on the right; unavailable and skipped by the focus while nothing
has changed), and a note "Book will be laid out again" when the layout must be redone. Laying out
again shows progress and Cancel (which returns to the old appearance). Back with changes asks
"Apply new layout?" `[Discard] [Apply]`; Back stays.

## Other screens

| Screen          | Touch                                                                       | Buttons                                                                         |
| --------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Home            | the card continues; four buttons 2 × 2, each at least 96 × 80 px            | Up / Down move the focus, Power opens; Back responds without an action          |
| Library         | a row opens; hold: file details; a part of the path in the title goes up    | Up / Down, Power; Back goes up, home at the root                                |
| File details    | Open, Details, Delete (last, asks first)                                    | the same                                                                        |
| Settings        | groups; segments, switches, `−` / `+`, `›`                                  | Up / Down, Power: the value, wrapping, or the value picker                      |
| Keyboard        | keys at least 44 × 64 px (a 10-column grid), the control row at the bottom  | as today                                                                        |
| Network service | a Stop button at the bottom; network name and signal in the title           | Power does not stop it silently; Back while receiving asks                      |
| Error           | the cause and what to do; Library, Retry                                    | Back is Library, Power presses the focused button                               |

The keyboard is the exception to 64 px: 10 columns over 436 px give keys 43 px wide (5 mm).
Acting on lift-off and showing the key under the finger make up for the errors.

## Changes from today

| Today                                              | Proposed                                             |
| -------------------------------------------------- | ---------------------------------------------------- |
| Back on the page opens the book menu               | Back goes to the library; the menu is the middle, Power |
| Back on the home screen opens the book             | a response without an action                         |
| the book menu is one long list                     | a panel with tabs and a labelled bottom row          |
| light: two menu rows, only +10 %, wrapping         | `−` / `+` without wrapping, a timer                  |
| no bookmark gesture                                | a 96 × 96 corner, Hold                               |
| Up or Down closes an error                         | only Library / Retry                                 |
| row height is the UI font plus 6 px                | at least 64 px                                       |
| long work cannot be interrupted                    | Cancel                                               |
