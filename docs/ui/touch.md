# Variant A: touch screen (X4 Pro)

The X4 Pro: 4.3″, 480 × 800, 219 ppi (1 mm ≈ 8.6 px), touch (GT911); `Up` on the left edge,
`Power` and `Down` below it on the right edge, a touch `Back` key (Home) below the screen, a front
light (`references/xteink/x4pro-quick-start-guide/page_p03.png`). The common rules, sizes and the
action model are in [`README.md`](README.md); how it works now — [`screen-graph.md`](screen-graph.md);
the reasons for the decisions — [`research.md`](research.md).

The principle: **touch is the main way; the buttons are a full backup for one hand.**

## 1. Input mapping

| Input | Action |
|---|---|
| `Up` / `Down` | `Prev` / `Next`; in a book — a page |
| `Up⏵` / `Down⏵` | `PrevBig` / `NextBig`; in a book — a chapter |
| `Power` | `Select`; in a book — `Menu` |
| `Power⏵` | `Sleep` |
| `Back` key | `Back` |
| `Back` key, hold | `Home` (or, chosen in `Controls`: the light on/off, as in the stock firmware) |
| `Tap` | `Select` what is under the finger; acts when the finger lifts, sliding off the target cancels |
| `Swipe ↑` / `↓` on a list | `NextBig` / `PrevBig` |
| `Swipe ←` / `→` on a page | `Next` / `Prev` |
| `Hold` with a finger ≥ 0.6 s (**new** input event) | `Context` |

**No edge gestures by default.** The edges are where the hand grips, and most accidental touches
happen there (1472H 5.19.6.5, WSHCI3 6.1.5); M3 also advises against competing swipes. The stock
X4 Pro firmware changes light, warmth, font or progress by a swipe along the left/right edge; here
this is the setting `Controls → Edge swipes` (`Off` by default, `Light`: the left edge is
brightness, the right is warmth), with a zone no narrower than 10 mm (86 px) and a swipe no shorter
than 15 mm.

## 2. Sizes and feedback

| Target | Size |
|---|---|
| list row | ≥ 64 px high, full width |
| button, tab, panel row | ≥ 80 px high |
| main button (`Continue`, `Apply`, `Stop`) | ≥ 96 × 80 px, at the bottom edge |
| bookmark corner | 96 × 96 px |
| gap between separate targets | ≥ 12 px; list rows may touch |

- Finger lifts → the row inverts with a fast refresh (≤ 0.2 s) → the action.
- A touch during a refresh is dropped (as now); buttons wait in the queue.

## 3. Book

```
┌──────────────────────────────┐
│                         ┌───┐│
│                         │ 🔖││ ← 96 × 96 corner: bookmark on/off
│  back   │   menu   │ forward │
│  (1/3)  │  (1/3)   │  (1/3)  │
│         │          │         │
├─────────┴──────────┴─────────┤
│ 12 / 340 · Ch. 3 · 75 % · 🔒 │ ← Tap: Go to
└──────────────────────────────┘
```

| Input | Action |
|---|---|
| `Tap` the left / right third | previous / next page |
| `Tap` the middle | book panel |
| `Tap` the top right corner | bookmark on/off (the `Tap zones` setting can turn it off) |
| `Tap` the status line | book panel on `Go to` |
| `Swipe ←` / `→` | next / previous page |
| `Hold` | bookmark (`Context`) |
| `Up`/`Down`, hold | page, chapter |
| `Power` | book panel |
| `Back` | to the library (the place is kept) |
| `Back⏵` | home |

`Controls → Tap zones`: `Left back, right forward` (default) · `Both forward` (one hand,
back — by swipe) · `Off`. In landscape orientation the thirds follow the rotated page, the
buttons follow `Swap buttons in landscape`.

## 4. Book panel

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

| Element | Action |
|---|---|
| `‹ Library` | to the library |
| `⌂` | home; the book stays the last one |
| `↶ Back to page N` | return to where you jumped from by chapter, bookmark or percent (as in the stock firmware) |
| tabs | `Tap` — switch (tabs do not switch by swipe: that would compete with the list swipe) |
| `Contents` | chapters, open on the current one |
| `Bookmarks` | bookmarks; `Hold` — delete, with a question |
| `Go to` | a 0–100 % scale with chapter marks, `−10 %` `−1 %` `+1 %` `+10 %`, `Go` |
| `Info` | reading statistics |
| `Aa Text` · `☀ Light` · `🔖 Mark` | appearance, light, bookmark (the icon is filled if there is one) |
| `Continue`, `Back` | close the panel |

With buttons: `Up`/`Down` — the focus in the list, `Up⏵`/`Down⏵` — between the rows of the panel,
`Power` — choose.

## 5. Light and quick panel

`☀ Light` in the book panel, or the `Quick panel` row in the title of lists (a tap on the
clock/battery):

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

`−`/`+` — a 10 % step, without wrapping, applied at once. `🔒 Touch` is touch lock: the screen
does not react to the finger, the controls follow variant C ([`three-buttons.md`](three-buttons.md)),
the status line shows 🔒; it is lifted by the `Unlock touch` row of the book menu.

## 6. Appearance (`Aa Text`)

Only what changes the page. A row is a label, and under it, on their own line, segments of ≤ 5
values (`[XS] [S] [M] [L]`, each ≥ 96 px wide); `Font` is a value picker; `Hyphenation`,
`Smoothing` are switches; `Alignment` is a pair of segments.

At the bottom, `Cancel` and `Apply` (on the right; unavailable without changes and skipped by the
focus), and a note "Book will be laid out again" if a re-layout is needed. The re-layout shows
progress and `Cancel` (a return to the old appearance). `Back` with changes: "Apply new layout?"
`[Discard] [Apply]`, `Back` — stay.

## 7. Other screens

| Screen | Touch | Buttons |
|---|---|---|
| Home | the card — continue; four buttons 2 × 2, each ≥ 96 × 80 px | `Up`/`Down` — focus, `Power` — open; `Back` — a response without an action |
| Library | a row — open; `Hold` — file details; a segment of the path in the title — go up | `Up`/`Down`, `Power`; `Back` — up, at the root — home |
| File details | `Open`, `Details`, `Delete` (last, with a question) | the same |
| Settings | groups; segments, switches, `−`/`+`, `›` | `Up`/`Down`, `Power` — the value, wrapping, or the value picker |
| Keyboard | keys ≥ 44 × 64 px (a 10-column grid), the control row at the bottom | as now |
| Network service | a `Stop` button at the bottom; network name and signal in the title | `Power` does not stop it silently; `Back` while receiving asks |
| Error | the cause and what to do; `Library`, `Retry` | `Back` — `Library`, `Power` — the focused button |

The keyboard is the exception to 64 px: 10 columns over 436 px give a width of 43 px (5 mm).
Acting on lift-off and the visible key under the finger make up for the errors.

## 8. Differences from the current behaviour

| Now | Proposed |
|---|---|
| `Back` on the page — the book menu | `Back` — the library; the menu — the middle, `Power` |
| `Back` on the home screen opens the book | a response without an action |
| the book menu is a long list | a panel with tabs and a labelled bottom row |
| light — two menu rows, only `+10 %`, wrapping | `−`/`+` without wrapping, a timer |
| no bookmark gesture | a 96 × 96 corner, `Hold` |
| `Up`/`Down` closes an error | only `Library` / `Retry` |
| row height — the UI font + 6 px | ≥ 64 px |
| long work cannot be interrupted | `Cancel` |
