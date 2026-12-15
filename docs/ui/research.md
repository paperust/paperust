# Research: sources, contradictions, decisions

2026-12-15. What was collected, what follows from it, and which decisions in [`README.md`](README.md)
and the variant documents rest on it. Paths such as `xteink/…`, `m3/…`, `army/…` are files in
[`references/`](references/). The original PDF and HTML files are there too, but only locally
(`.gitignore`); git holds text extracts, page images and a `SOURCES.md` with the addresses to
download them again.

## 1. Sources

| Set | What | Index |
|---|---|---|
| Xteink | guides for the X4 Pro, X4 (EN, JA, ZH), X4 Classic (two versions), X3 (two versions), product pages, the blog, firmware release notes for every model | [`references/xteink/SOURCES.md`](references/xteink/SOURCES.md) |
| Material Design 3 | 50 pages of m3.material.io: accessibility, states, input, layout grid, typography, every control with its size tokens | [`references/m3/SOURCES.md`](references/m3/SOURCES.md) |
| US Army | MIL-STD-1472H (2020), MIL-HDBK-759C (1995), Weapon Systems HCI Style Guide v1–v3 (1996–1999), ATCCS Soldier-Machine Interface Guidelines v2.0 (1992), DoD HCI Style Guide (TAFIM vol. 8, 1996) | [`references/army/SOURCES.md`](references/army/SOURCES.md) |

**Library of Congress.** None of the US Army interface guides is in the digitized collections of
loc.gov, and the LoC catalog has no records of them either (searched through the SRU catalog
`lx2.loc.gov:210/lcdb` and the loc.gov search; the loc.gov JSON API answers 403 to automated
clients). The catalog has only records without a digital copy: *Human engineering guide to
equipment design* (LCCN 63011910, 72600054), *Scaling robotic controls and displays for army
soldiers* (ARL, LCCN 2011010157). So the documents come from other open sources (EverySpec, OSTI,
the DTIC archive on the Internet Archive); the source of each is in `SOURCES.md`. If a LoC copy
specifically is needed, that is a request to the reading room; it cannot be fetched automatically.

## 2. Devices by the Xteink documents

| | X4 Pro | X4 | X3 |
|---|---|---|---|
| Screen | 4.3″, 480 × 800, 219 ppi (≈ 8.6 px/mm) | 4.3″, 480 × 800 | 3.7″, 528 × 792, ≈ 257 ppi (≈ 10.1 px/mm) |
| Side buttons | left edge: Previous Page; right: Power, Next Page below it | right edge, top to bottom: Power, Previous Page, Next Page | left edge: Previous Page; right: Next Page; Power on the top edge |
| Bottom row | touch Home key in the middle | Back, OK/Confirm, Previous Page, Next Page | Back, OK/Confirm, Previous Page, Next Page |
| Touch | yes | no | no |
| Front light | yes | no | no |

Sources: `xteink/x4pro-quick-start-guide/page_p03.png`, `xteink/x4-user-guide/page_p03.png`,
`xteink/x3-user-guide-eng/page_p03.png`, `xteink/product-*/`, `xteink/blog-x4pro-vs-x4-vs-x3/`.

**Conventions of the stock firmware** that users already know:

| Convention | Where it is stated |
|---|---|
| `Confirm` in a book opens the menu; holding `Confirm` sets a bookmark | `xteink/x3-user-guide-eng/X3-ENG-User-Guide.txt` (Bookmark, Fonts) |
| holding `Back` leaves the page; on the keyboard `Back` deletes | the same |
| on the X3 home screen, a hint line `Back · Select · Left · Right` above the bottom row | the same, p. 5 |
| the order of the bottom buttons can be reassigned (`Customize Main Button`), the side buttons swapped (`Swap Side Buttons`) | `xteink/x4-user-guide/X4_User_Guide.txt` |
| holding `Left`/`Right` in the file list moves a page of the list, wrapping | `xteink/firmware-page/release-notes.md` |
| X4 Pro: a swipe along the left/right edge changes light, warmth, font or progress; a long touch on the bottom key turns the light on and off; a double touch can be set to lock the screen | the same |
| after a jump from the contents or a bookmark, a "back to where you were" button in the reading menu | the same |
| firmware from the card: hold `Power` and both side buttons for 5 s while turning on | the same |

## 3. Contradictions

### Between the Xteink documents

1. **Order of the X3 bottom buttons**: the guide's text (p. 16) says "Previous Page, Next Page,
   Back, OK"; the diagram of the same guide (p. 3), the on-screen hints (p. 5) and the 0914 guide
   say Back, OK, Previous, Next. The diagram is right: it matches the X4 and the hints.
2. **The side buttons of the X4 and X3 differ**: on the X4 both are on the right edge, on the X3
   they are on different edges.
3. **The X4 Pro PDF hides the text of the X4 settings** (`Customize Main Button`, `Swap Side
   Buttons`); the visible pages show the touch interface.
4. **The X4 Classic 0715 guide repeats the X4 Pro** ("touch and hold a file", "brightness"),
   though the X4 Classic has neither touch nor a front light.
5. **Reset**: the web flasher says both "on the back" and "on the top edge"; every diagram shows
   the top edge.
6. Small things: the X4 card size (32 GB in EN, 16 GB in JA/ZH), the X3 card limit (512 / 256 GB),
   the X4 weight (74 / 77 g), X3 wallpapers "480×800" with a 528×792 screen, TTF fonts on the X4
   Pro ("supported" / "planned").
7. The European and the global store give different versions of the X3 and X4 Classic guides.

### The Xteink documents and ours

| Our document | Was | By the Xteink documents | Fixed |
|---|---|---|---|
| `NAVIGATION.md` § 2 | X4 Pro: `Up` on the left, `Power` and `Down` on the right, `Back` is a key below the screen; a link to the user-guide page | confirmed; the diagram is in the Quick Start Guide PDF, not on the page | link to the PDF |
| `ui/buttons.md` | X3/X4: bottom row `Back Confirm Left Right`, `Up`/`Down` "on the side edge", `Power` apart | the bottom row is right for both; on the X4, `Power` is above `Up`/`Down` on the right edge; on the X3, `Up`/`Down` are on different edges, `Power` is on top | layout per model |
| `ui/screen-graph.md` | "the X3/X4 button positions are not described in the repository", "the side `Power`", a 480 × 800 screen on every board | described; on the X3, `Power` is on top; the X3 is 528 × 792 | fixed |
| `ui/touch.md` | a swipe from the left edge is `Back` | on the X4 Pro the edges are taken by the light and font gestures | edge swipe removed |

Not confirmed by any document: that the firmware's `Up` is Previous Page (on the X4 Pro and X4),
and which side button of the X3 is `Up`. To be checked on a device.

## 4. What M3 and the Army guides say

They agree with each other and with our goals (one function per button, labels above the buttons,
`Back` is one level up, confirmation before losing data, an error does not close by accident,
shallow menus, values in steps without wrapping, visible state). The main differences from the
previous version of our documents:

| Topic | M3 | US Army | We had | Decision |
|---|---|---|---|---|
| Touch target size | 48 dp ≈ 9 mm; 7–10 mm (`m3/foundations-accessibility-designing.md`) | ≥ 15 × 15 mm, 3 mm gap (1472H fig. 3); 20 mm, less if the touch acts on lift-off (WSHCI3 6.2.1.1) | 56 px ≈ 6.5 mm | list rows ≥ 64 px (7.4 mm; acting on lift-off), buttons and tabs ≥ 80 px (9.3 mm), main actions ≥ 96 × 80 px; gap between targets ≥ 12 px |
| Screen edges | no competing swipes (`m3/components-tabs.md`) | edges are where the hand grips, accidental touches (1472H 5.19.6.5; WSHCI3 6.1.5) | 24 px swipe for `Back`, 40 px swipe for the panel | no edge gestures by default; edge light gestures as in Xteink — as an option, zone ≥ 10 mm |
| Dialog | ≤ 2 actions, the confirming one on the right, a specific title (`m3/components-dialogs.md`) | verbs instead of OK, a warning before loss, focus on the safe answer (ATCCS 2.5.2–2.5.12) | `Apply / Discard / Cancel` | `[Discard] [Apply]`, `Back` — stay; delete: "Delete X? It cannot be restored" `[Cancel] [Delete]`, focus on `Cancel` |
| `Back` on the book page | — | one function per button (ATCCS 4.2, WSHCI3 4.2.2.3) | `Back` opens the book panel — against our own goal 4 | `Back` on the page goes to the library (the place is kept); the panel — `Confirm`/`Power`/a tap |
| Input with no action | — | every input gets a response (1472H 5.1.2.1.6.3, ATCCS 2.5.11) | `Back` on the home screen — nothing | a brief inversion of the hint cell / the title line |
| Long work | < 0.2 s — nothing, > 5 s — progress with % (`m3/components-loading-indicator.md`) | > 1 s — "busy", > 10 s — progress, a way to interrupt (1472H 5.1.2.1.6, 5.17.9.7) | "Opening…" with a bar, no cancel | feedback ≤ 0.2 s; a label after 1 s; a bar in 10 % steps; `Cancel` for layout, network scan, transfer; a warning before a firmware update |
| Repeat while held | — | first delay 500–750 ms (1472H 5.1.3.1.8) | hold 0.4 s, repeat at once | hold 0.4 s, repeat from 0.6 s |
| State | — | battery always visible, a special mode visible (1472H 5.19.2.4.3, 5.17.13.2) | battery in the book's line, touch lock not shown | a lock icon in the status line; a low-battery warning |
| Menu size | menu ≤ 280 dp wide, the first row has the focus | ≤ 10 items, better 3–5 (WSHCI3 10.6.1.3); ≤ 3 levels | the variant C book menu — 11 rows | 9 rows, the rare ones under `More ›` |
| Where am I | a title on every level | a title on submenus, "2/5" on long lists (1472H 5.17.3.2.2.3, WSHCI3 11.1.7) | none | a title and the list screen number |
| Icon labels | labels are required in navigation | — | `Aa │ ☀ │ 🔖` | icon + word |
| Two values | a switch — only for "on/off"; a pair of choices — a button group (`m3/components-switch.md`, `-button-groups.md`) | — | everything binary — a switch | `On/Off` — a switch; `24h/12h`, alignment — segments |
| Segments | 2–5, no wrapping | — | to the right of the label | on their own line under the label; > 5 values — the value picker |
| Focus and selection | one point of focus, focus ≠ selection, ≥ 2 cues per state (`m3/foundations-interaction-states.md`) | highlighting ≠ activation (WSHCI3 6.1.6) | not described | focus — an inverted row; selection — ✓; both — inversion with a white ✓ |
| Focus return | after closing — on the item that opened it | — | not described | a rule for every screen |
| UI font | Body L 16 sp ≈ 22 px, Body M 14 sp ≈ 19 px | ≥ 15′, better 20′ of arc (WSHCI3 5.1.8) | not set | UI text no smaller than 19 px, list rows 22 px; no grey antialiasing |
| Help | every shortcut is listed (`m3/foundations-accessibility-designing.md`) | help on commands (1472H 5.17.12) | holds are listed nowhere | a `Controls → Buttons guide` screen |

Conversion: the X4 Pro and X4 are 219 ppi, 1 dp ≈ 1.37 px, 1 mm ≈ 8.6 px; the X3 is ≈ 257 ppi,
1 mm ≈ 10.1 px. The Army's 15 mm (≈ 130 px) is meant for gloves and vibration; on a screen 56 mm
wide that is three targets in a row, so it is used only for main single buttons, and for rows —
the WSHCI3 allowance for touches that act on lift-off (the firmware already works this way: a tap
is a finger lifted where it was put down).

## 5. What to do in the code before the interface

- Check on the devices: `Up` = Previous Page on the X4 Pro and X4; which side button of the X3 is
  `Up`.
- Make the first-repeat delay of a button (`paperust-platform::input`) separate from the hold
  threshold: 0.4 s hold, 0.6 s first repeat.
- A "long touch" event for `Context` on the X4 Pro.
