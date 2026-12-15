# Variant C: three buttons (X4 Pro without touch)

When this applies:

- the X4 Pro finds no touch controller, or it fails — both touch and the `Back` key are gone
  (the key is part of the same controller);
- **touch lock** is on (the quick panel or `Controls → Touch lock`): the `Back` key stays if the
  controller works; the status line shows 🔒.

What remains is `Up` (left edge), `Power` and `Down` (right edge). This is the smallest set, and
the interface must be complete on it too. The common rules are in [`README.md`](README.md); how it
works now — [`screen-graph.md`](screen-graph.md); the reasons — [`research.md`](research.md).

## 1. Input mapping

| Button | Short press | Hold (≥ 0.4 s; repeat from 0.6 s) |
|---|---|---|
| `Up` / `Down` | `Prev` / `Next` | `PrevBig` / `NextBig`: a screen of a list; in a book — a chapter |
| `Power` | `Select`; in a book — `Menu` | `Sleep` |

`Back`, `Home`, `Context`, `Dec`/`Inc` have no buttons of their own and are always reachable as
rows:

| Action | Where |
|---|---|
| `Back` | the first row of every list — `‹ Back` (at the root of the library — `‹ Home`) |
| `Home` | a row of the book menu |
| `Context` | `Add bookmark` in the book menu; `Folder actions ›` in the library |
| `Dec` / `Inc` | the value picker screen |

Lists wrap: from the last row, `Next` reaches `‹ Back` in one press (both M3 and the current
code do this). Values do not wrap.

## 2. Book

`Down`/`Up` — a page, hold — a chapter, `Power` — the book menu. In landscape orientation,
`Swap buttons in landscape` (on by default) swaps `Up` and `Down` if "forward" would otherwise
end up under the wrong hand.

## 3. Book menu

Tabs need left and right arrows, so the menu is one short list (≤ 10 rows, WSHCI3
10.6.1.3), and the long parts are separate screens:

```
┌──────────────────────────────┐
│ Solaris        p. 12/340 82 %│
├──────────────────────────────┤
│▶ Continue reading            │
│  Contents ›          Ch. 3   │
│  Bookmarks ›             4   │
│  Add bookmark                │
│  Go to ›               4 %   │
│  Appearance ›                │
│  Light ›              40 %   │
│  Library                     │
│  More ›                      │  Statistics, Home, Unlock touch, Buttons guide
└──────────────────────────────┘
```

- It opens on `Continue reading`: `Power` twice — back to the page.
- `↶ Back to page N` appears as the second row after a jump by chapter, bookmark or percent.
- `Contents ›`, `Bookmarks ›`, `Go to ›` are screens of their own, with `‹ Back` as the first row
  and the list screen number in the title.
- `Unlock touch` in `More ›` moves up to the last row of the main menu while touch is
  locked.

## 4. Value picker screen

`Power` on a setting row opens the picker, open on the current value:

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

`Up`/`Down` — the neighbouring value, hold — repeat, `Power` — accept and return to the row,
`‹ Cancel` or the `Back` key — cancel. `On/Off` switches do not open the picker screen:
`Power` toggles in place. Moving the time zone back an hour is `Power`, `Up`, `Power`.

## 5. Hints

There is no hint bar: the three buttons are on the edges, and everything that can be done is a
row of a list. The first start shows the line `Up/Down — choose · Power — open · hold Power — sleep`;
the full list is `More › Buttons guide`.

## 6. Other screens

| Screen | Now | Proposed |
|---|---|---|
| Home | `Up` → Settings, `Down` → Library, `Down⏵` → Apps, `Power` → Read | focus over four items, `Power` — open; nothing is hidden behind a hold |
| Library | without `Back` there is no way home from the root | the first row of the root is `‹ Home`, in a folder — `..` |
| Files | open only | `Folder actions ›` at the end of the list: `Details`, `Delete` for a file chosen in a second list |
| Settings | 26 rows, the value wraps | groups of ≤ 10 rows; the value picker |
| Question | — | buttons as rows, the safe one (`Cancel`) first |
| Keyboard | `Up`/`Down` — a key, hold — a row, `Power` — press | the same; the control row first |
| Network service | `Power` = `Back`, stops it | rows `‹ Back` and `Stop`; while receiving — a question |
| Long work | cannot be interrupted | a `Cancel` row with the focus, `Power` — cancel |
| Error | any button — to the library | rows `Library`, `Retry`; `Up`/`Down` move the focus |

## 7. Checking

In the simulator this is the X4 Pro without touch: `just sim` scenarios without `tap:*`, `swipe-*`
and without the `Back` key. A test walks the graph of [`screen-graph.md`](screen-graph.md) and
checks that from any state every other state can be reached with the `Up`, `Down`, `Power` buttons
alone.
