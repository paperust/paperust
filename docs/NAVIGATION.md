# Paperust: screens and navigation

This document describes every screen of the application, every kind of input and every transition
between screens. The source of truth is `crates/paperust-app/src/screens/` (a module per
screen: what it does with each input and which screen it opens), `shell/mod.rs` (the stack of
screens and what each transition does), `browser.rs`, `reader.rs`, `settings.rs`, and the list of
`crates/paperust-ui/src/list.rs`. Interactive version:
[`navigation.html`](navigation.html) (opens in a browser without a network). The graph of all
screens in one picture, including the network, services, the update and the clock, and the
interface variants for boards with and without touch are in [`ui/`](ui/README.md).

State as of 2026-12-13, device Xteink X4 Pro. On-screen labels are in English or in Russian
(the `Language` setting); here they are given in English, the Russian ones are in the table in
`crates/paperust-app/src/strings.rs`. Error reasons that carry system text (`cannot open: …`,
`cache: …`, `cannot open the archive: …`) and the label of a bookmark on a page without words
(`[Page N]`) are technical text, always English. The settings screen is drawn in the language
being chosen, so that the choice is visible at once.

## 1. Screen tree

```
Sleep (the device is off)
└─ Start ─┬─ there is a last book and it opens ──► Book
          └─ otherwise ─────────────────────────► Home screen

Home screen (Paperust, battery, card of the last book with its cover)
├─ Read (Power, Back, tap on the card) ──► Book         (only if there is a book)
├─ Library (Down) ──► Library (books folder); Back at its root ──► Home screen
├─ Apps (Down⏵) ────► Apps ──► 2048 (Back: to the list; Back in the list: home)
└─ Settings (Up) ───► Settings (groups) ──► Back / Apply and return ──► Home screen
                       ├─ Reading, Display, Clock & time, Device ──► the rows of the group ──► a list of values or a stepper
                       └─ Network ──► Wi-Fi networks ────────┬─ Add ──► Network name ──► Password ──► Wi-Fi networks
                                                             └─ Network ──► Edit / Move up / Move down / Forget

Library
├─ Recent ─ Book …                   (first row at the root, if books have been opened)
├─ Folder ─ Folder ─ …               (any nesting, the first row is "..")
├─ .zip archive as a folder ─ Folder inside the archive ─ …
└─ Book   (.txt, .md, .fb2, .fbz, .epub, .html, .htm, .xhtml, *.fb2.zip, *.md.zip,
   │        *.txt.zip, *.html.zip, a file inside an archive)
   └─ Book menu
      ├─ Continue reading ──► Book (the same page)
      ├─ Library ───────────► Library
      ├─ Settings ──────────► Settings, the reading group ──► All settings ──► Settings (groups)
      │                        └─ Apply ──► "Applying settings" ──► Book (the same place)
      ├─ Go to... ──► (layout to the end) ──► Go to: 0 % … 100 % ──► Book
      ├─ Statistics ──► Reading statistics ──► Book menu
      ├─ Add / Remove bookmark ► Book (the same page)
      ├─ Search in the book ──► Search: recent queries / keyboard ──► "Searching the book" ──► Search results
      │                          └─ Search results ──► Book (the match, underlined) / the next matches
      ├─ Search results ──► Search results (on the match shown last)      (after a search of the book)
      ├─ Next match / Previous match ──► Book (the match, underlined)    (after a search of the book)
      ├─ Return ──► Book (the page the last link or match was left from) (after a link or a match)
      ├─ Notes on this page ──► Note (one note) / Notes list ──► Note     (a page with references)
      ├─ Links on this page ──► Links list ──► Book (the link's target) / Note / a notice
      ├─ * Bookmark 1 … N ──► Book (the bookmark's page)
      └─ Chapter 1 … Chapter N ─► Book (the first page of the chapter)

Book ── tap on a reference (X4 Pro) ──► Note (a sheet over the page) ── Back, Power ──► Book (the same page)
Book ── tap on a link (X4 Pro) ──► Book (the link's target) ── Back ──► Book (the page of the link)

Outside the tree:
• "Cannot read": an error message, from any screen; it leaves to the Library.
• Sleep: holding Power on any screen: the cover of the last book or "Sleeping"; then deep sleep.
```

```mermaid
stateDiagram-v2
    [*] --> Sleep
    Sleep --> Start: Power ≥ 0.4 s
    Start --> Book: the last book opened
    Start --> Home: no book, or it did not open
    Home --> Book: Read, Power, Back, tap on the card
    Home --> Library: Library, Down, Recent
    Home --> Error: the book did not open
    Error --> Home: the book was opened from the home screen
    Home --> Settings: Settings, Up
    Library --> Home: Back at the root
    Library --> Library: folder, archive, "..", Back
    Library --> Book: open a book
    Library --> Error: it did not open
    Book --> Book: page, chapter
    Book --> BookMenu: Power, Back, tap in the middle
    BookMenu --> Book: Continue reading, chapter, Back
    BookMenu --> Library: Library
    BookMenu --> Settings: Settings
    BookMenu --> Layout: Go to, the book is not fully laid out
    Layout --> GoTo: the book is laid out
    BookMenu --> GoTo: Go to, the book is laid out
    GoTo --> BookMenu: Back
    BookMenu --> Statistics: Statistics
    Statistics --> BookMenu: Power, Back, tap
    Statistics --> Sleep: Power, hold
    Book --> Note: tap on a reference
    BookMenu --> Note: Notes on this page, one note
    BookMenu --> NotesList: Notes on this page, more notes
    NotesList --> Note: a note
    NotesList --> BookMenu: Back
    Note --> Book: Back, Power, tap above the sheet, tap on the last page
    Book --> Book: tap on a link, Back after a link
    BookMenu --> Book: Return
    BookMenu --> Search: Search in the book, Search results
    Search --> Search: a query, Back from the keyboard
    Search --> Searching: a query confirmed, the next matches
    Searching --> Search: the matches found, a key or a tap
    Search --> Book: a match
    BookMenu --> Book: Next match, Previous match
    Search --> BookMenu: Back
    BookMenu --> LinksList: Links on this page
    LinksList --> Book: a link in the book
    LinksList --> Note: a link to a note
    LinksList --> LinkNotice: a link out of the book or to nothing
    LinkNotice --> LinksList: any key, tap
    LinksList --> BookMenu: Back
    GoTo --> Book: percent
    Settings --> BookMenu: Back without changes
    Settings --> Applying: Back with changes
    Applying --> Book: laid out again
    Applying --> Error: it did not open
    Book --> Error: read error
    Error --> Library: any press
    Library --> Sleep: Power, hold
    Book --> Sleep: Power, hold
    BookMenu --> Sleep: Power, hold
    Settings --> Sleep: Power, hold
    GoTo --> Sleep: Power, hold
    Error --> Sleep: Power, hold
```

## 2. Controls

The positions follow the manufacturer's guide ("Device overview" on p. 3 of the PDF
[X4 Pro Quick Start Guide 0818](https://cdn.shopify.com/s/files/1/0759/9344/8689/files/X4_Pro_User_Guide_0818.pdf),
linked from the [User Guides](https://eu.xteink.com/pages/user-guide) page; a copy is in
[`ui/references/xteink/x4pro-quick-start-guide/`](ui/references/xteink/SOURCES.md)); the device
is upright, with the screen facing you. The X4 and X3 layouts are in
[`ui/screen-graph.md`](ui/screen-graph.md) § 1.

```
          microSD             Reset
     ┌──────▀▀▀────────────────▪───┐
     │ ┌─────────────────────────┐ │
     │ │                         │ █  Power   — right edge, upper
     │ │                         │ │
Up   █ │                         │ █  Down    — right edge, lower
     │ │         screen          │ │            (Next Page)
(Previous                        │ │
 Page) │        480 × 800        │ │
     │ │                         │ │
     │ │                         │ │
     │ └─────────────────────────┘ │
     │             (⌂)             │  Back    — touch Home key,
     └─────────────────────────────┘            centred below the screen
```

| In this document | In the Xteink guide | Where |
|---|---|---|
| `Up` | Previous Page | left edge, in the upper half |
| `Power` | Power On/Off | right edge, the upper button |
| `Down` | Next Page | right edge, below Power |
| `Back` | Home Button | front, centred below the screen (touch) |
| — | Reset | top edge on the right, recessed |

That `Up` = Previous Page and `Down` = Next Page comes from the button names in the original
firmware (GPIO0 and GPIO7); it has not been checked separately on the board. The microSD slot is
on the top edge on the left, the charging contacts are on the back at the bottom.

## 3. Kinds of input

| Input | Notation | How it is recognised |
|---|---|---|
| Up button, short | `Up` | a press and a release before 0.4 s |
| Down button, short | `Down` | the same |
| Power button, short | `Power` | a release before 0.4 s |
| Holding Up / Down | `Up⏵` / `Down⏵` | 0.4 s and longer; fires once, without waiting for the release; then, while the button is held, a repeat every 0.15 s (the book does not use the repeat) |
| Holding Power | `Power⏵` | 0.4 s and longer |
| Key below the screen | `Back` | a touch key of the screen controller; fires on release |
| Tap | `Tap` | the finger is lifted where it was put down (a shift of up to 24 pixels) |
| Swipe | `Swipe ←→↑↓` | a shift of 40 pixels or more, no longer than 1 s, almost straight (the main axis is 1.5 times the cross axis) |

Details:

- In lists the selection moves at the moment of the **press** of Up/Down; in a book the page
  turns on the **release** (so that a hold can mean a chapter jump).
- In lists (library, book menu, settings) holding Up/Down repeats the step every 0.15 s, with a
  fast refresh. Power does not repeat. A repeat that arrives during a refresh is dropped: the
  next one comes no earlier than the previous one has been handled.
- Button presses during a refresh and during layout **are not lost**: they wait in the queue.
- Taps and the Back key during the handling of an event and a screen refresh **are dropped**:
  they are addressed to a screen that is no longer there.
- Two fingers at once cancel the gesture. A touch right after a release (up to 40 ms) counts as bounce.
- A finger or a key held at the moment of start does not count as a command. Neither does the
  Power press that woke the device.

## 4. Screens and transitions

Refresh kinds: **full** (a flash, a clean screen), **half** (clears ghosting), **fast** (no flash).

### 4.0. Home screen

The first screen, if no book is open at start. At the top, the name `Paperust` and the battery
charge; in the middle, the card of the last book read (the first in `Recent`, if it is still on
the card):
the cover, or without one the `No Cover` placeholder, and below it the title and the author from the book (EPUB, FB2; for other formats, the file name without the extension). At the bottom, four
buttons: `Read`, `Library`, `Apps`, `Settings`. Without a book the card is a frame with the text
`No book open` and a hint, and there is no `Read` button. It is drawn like the C++ `HomeView`
(`paperust-ui`, the `home*` scenes match pixel for pixel).

The cover is the thumbnail `thumb.bmp` in the book's folder (`.config/paperust/cache/<hash>/`).
It is made from the book's cover or from a picture next to the book while idle, once the book is
laid out (once per opening of the book); the home screen only takes the finished one. The
battery charge, while unknown, is `--%`. If the book did not open, the error message closes back
to the home screen, and the book is removed from `Recent`.

| Input | What happens | Refresh |
|---|---|---|
| `Power` | there is a book: open it → **Book**; there is none: → **Library** | half |
| `Back` | there is a book: open it; there is none: nothing | half |
| `Down` | → **Library** (the root of the books folder) | half |
| `Up` | → **Settings**, the groups; `Back` or `Apply and return` come back here | half |
| `Down⏵` (hold) | → **Apps** (three buttons leave no button of its own for `Apps`) | half |
| `Tap` on `Read` or on the card | open the book | half |
| `Tap` on `Library` / `Apps` / `Settings` | → **Library** / **Apps** / **Settings** | half |
| `Tap` elsewhere, swipes | nothing | — |
| `Power⏵` | → **Sleep** | full |

### 4.0.1. Apps and 2048

The list: `Back` and the games (for now only 2048). `Up`/`Down` move the selection, `Power` or a
tap on a row opens, `Back` goes home. Mini apps work like the C++ `src/apps`: an app takes the
screen until it exits; saves are in `/.config/paperust/apps/`.

**2048** (`Game2048*.cpp`): a 4 × 4 board, equal tiles merge when shifted, the score grows by
the sum of the merged tiles. It is drawn like the C++ `renderGame2048` (the `game2048*` scenes
match pixel for pixel). The game lives in memory and is written to the card only on exit and
before sleep; the end of the game erases the save.

| Input | What happens | Refresh |
|---|---|---|
| `Up` / `Down` | tiles up / down | fast |
| `Swipe` over the board, `Tap` on an arrow | tiles in that direction (left and right only by touch) | fast |
| `Power` | game menu: `Resume`, `New game` (the question "Start a new game?", `Yes` erases the save) | fast |
| `Back` | from the menu or the question: back; from the board: save and → **Apps** | half |
| `Power⏵` | save and → **Sleep**; if the write failed: the question `Retry` / `Cancel` / `Discard changes`, the device does not go to sleep | full |

2048 reached: the question `Continue` / `New game`; no moves left: `Game over` (`New game`,
`Back`); the save cannot be read: `Cannot load game` (`Retry`, `New game`, `Back`).

### 4.1. Library (file list)

The library starts at the **books folder**, `/books` by default; the `Books folder` row in the
reading settings changes it. If the card has no such folder, the library is the whole card.
There is no way above the books folder. The title is the path from the root of the card
(`books`, `books/Sci-fi`; `SD card` when the library is the whole card). Rows: `Recent/` (first,
only at the root and only if books have been opened), `..` (everywhere except the root), folders
and archives with a trailing `/`, books. Hidden files and files of unsupported formats are not
shown. An empty folder: "No folders or books here".

**Recent** holds up to 20 books opened last, newest on top; the title is `Recent`. A row: the
file name of the book and, on the right, the page it was left on, or `page / total` once the
book is laid out to the end. On entry the newest book is selected. A book that is no longer on
the card (or in the archive) is removed from the list for good when the list is shown; a book
that did not open, on the failed attempt. If all are removed, the list is empty (only `..`), and
the `Recent/` row disappears from the root. `..` and `Back` return to the root, onto the
`Recent/` row. From a book opened here, `Library` returns to this same list.

| Input | What happens | Refresh |
|---|---|---|
| `Up` / `Down` | selection one row up / down, wrapping | fast |
| `Power` on a folder | enter the folder | fast |
| `Power` on `..` | one level up; the place you came from is selected | fast |
| `Power` on a `.zip` archive | open the archive as a folder | fast |
| `Power` on `Recent/` | the list of recent books | fast |
| `Power` on a book | open the book → **Book**; the book is remembered as the last one and becomes first in `Recent` | half |
| `Power`, the book did not open | → **Error** | half |
| `Back` | one level up; at the root → **Home screen** | fast; home is half |
| `Tap` on a row | the same as `Power` on that row | as for `Power` |
| `Tap` outside the rows | nothing | — |
| `Swipe ↑` / `Swipe ↓` | the list one screen down / up; at the end, nothing | fast |
| `Swipe ←` / `Swipe →` | nothing | — |
| `Up⏵` / `Down⏵` | a step on the press, then a repeat every 0.15 s while the button is held | fast |
| `Power⏵` | → **Sleep** | full |

The zip rule: a `*.fb2.zip`, `*.md.zip`, `*.txt.zip`, `*.html.zip` or `.fbz` file opens as a **book**
if it holds exactly one file of the named format; otherwise, and any other `.zip`, as a **folder**.
Inside an archive only books and the folders that hold them are visible.

### 4.2. Book (page)

At the bottom: `page / total` (with `+` while the book is being laid out), the battery charge
(`75%`; `--%` until the sensor has given a value; the simulator has no charge) and the file
name. The charge is read once every 30 s and
is updated at the next refresh of the page. The page
is rotated by the `Reading orientation` setting; the thirds of the screen for taps go across the
width of the screen as the device is held (800 pixels in landscape). The buttons are not
remapped, as in C++.

| Input | What happens | Refresh |
|---|---|---|
| `Down` | the next page; on the last one, nothing | fast; every 10th is half |
| `Up` | the previous page; on the first one, nothing | the same |
| `Down⏵` | the start of the next chapter | half |
| `Up⏵` | the start of the current chapter; if already there, of the previous one | half |
| `Power` | → **Book menu** | half |
| `Back` | after a link was followed (X4 Pro): back to the page of the link; otherwise → **Book menu** | half |
| `Tap` on a reference to a note (12 px beside its word, anywhere on its line; the nearest; not on the side margins) | → **Note** | fast |
| `Tap` on a link (on its words or 12 px beside them, anywhere in the height of its line; the nearest; not on the side margins; a reference to a note wins) | → **Book**, the page of the link's target (see 4.3.2) | half |
| `Tap` in the left third | the previous page | as for `Up` |
| `Tap` in the right third | the next page | as for `Down` |
| `Tap` in the middle third | → **Book menu** | half |
| `Swipe ←` | the next page | as for `Down` |
| `Swipe →` | the previous page | as for `Up` |
| `Swipe ↑` / `Swipe ↓` | nothing | — |
| `Power⏵` | the position is saved → **Sleep** | full |
| read error | → **Error** | half |

Chapter jumps:

- forward, the chapter is not laid out yet: layout continues for up to 60 pages ahead; if the
  chapter was not found, the page does not change (another hold searches further);
- back before the first chapter: to the first page of the book;
- in a book without chapters (TXT, FB2 without sections) a hold does nothing.

The position is saved to the card on every page turn.

### 4.3. Book menu (contents)

The title is the file name. Rows: `Continue reading` (the current page number on the right), `Library`,
`Settings`, `Go to...`, `Statistics` (on the X4 Pro then `Brightness` and `Warmth`), `Add bookmark` (on a page with
a bookmark, `Remove bookmark`; at 50 bookmarks, `Bookmarks are full`), `Search in the book`, `Search results`,
`Next match` and `Previous match` (only after a search of this book, while there is such a match, 4.3.3), `Return`
(only after a link was followed or a match shown, 4.3.2), `Notes on this page` (only on a page that
refers to notes), `Links on this page` (only on a page with links), then the bookmarks in book order (`* first words of the page`, the page
number on the right), then the chapters with the number of their first page. A chapter without a
title is `Section N`. The menu opens on the current chapter, placed in the middle of the screen;
if there are no chapters or the page is before the first chapter, on `Continue reading`. While
the book is being laid out, only the chapters found so far are visible (a note at the bottom).

Bookmarks are kept in `bookmarks.txt` in the book's folder (up to 50). A bookmark remembers the
page, the chapter and the fraction of the chapter. For the fraction to be known, setting a
bookmark lays the book out to the end of the current chapter. After the settings change, the
page number of a bookmark is no longer exact: the place is found by the chapter and the
fraction, then refined by the first words (up to two pages either way), and the bookmark
remembers the new page. In a book without chapters only the page number remains.

| Input | What happens | Refresh |
|---|---|---|
| `Up` / `Down` | selection up / down, wrapping | fast |
| `Power` on `Continue reading` | → **Book**, the same page | half |
| `Power` on `Library` | the position is saved, the book is no longer the "last" one → **Library** | half |
| `Power` on `Settings` | → **Settings**, the reading group | half |
| `Power` on `Statistics` | → **Reading statistics** | half |
| `Power` on `Go to...` | the book is not fully laid out: the message "Go to / Laying out the book to its end", layout to the end; → **Go to** | fast, then half |
| `Power` on a chapter | → **Book**, the first page of the chapter | half |
| `Power` on `Add bookmark` | a bookmark on the current page → **Book**, the same page | half |
| `Power` on `Remove bookmark` | the bookmark is removed → **Book**, the same page | half |
| `Power` on `Bookmarks are full` | nothing | — |
| `Power` on a bookmark | → **Book**, the bookmark's page | half |
| `Power` on `Notes on this page` | one note: → **Note**; more: → **Notes list** | fast; half |
| `Power` on `Search in the book` | → **Search**: the recent queries, or the keyboard if there are none | half |
| `Power` on `Search results` | → **Search**, the results, on the match shown last | half |
| `Power` on `Next match` / `Previous match` | → **Book**, the page of that match, underlined; past the matches kept, the search goes on first ("Searching the book"); at the end "No more matches" | half |
| `Power` on `Return` | → **Book**, the page the last link was followed from or the last match chosen in the results was left from | half |
| `Power` on `Links on this page` | → **Links list** | half |
| `Back` | → **Book**, the same page | half |
| `Tap` on a row | the same as `Power` on that row | half |
| `Tap` outside the rows | nothing | — |
| `Swipe ↑` / `Swipe ↓` | the list one screen down / up | fast |
| `Swipe ←` / `Swipe →` | nothing | — |
| `Power⏵` | → **Sleep** (it wakes in the book) | full |

### 4.3.1. Note and notes list

A note (G1: EPUB `noteref` links and links of raised note numbers, FB2 `type="note"` links,
Markdown `[^1]`) opens in a sheet over the bottom two fifths of the page: a rule, the note laid
out at the reader's style, `Back: close` at the bottom left and, for a note of more than one
page, `2/8` at the bottom right. The page above stays as it was (a line the sheet cuts through
is covered whole); closing the sheet returns to it without changing the place. A note of more
than eight pages of the sheet is cut after the eighth, which shows `8/8+`. A note that is not in
the book shows "Note not found". On the X3 and X4 "Opening the note" shows first (the layout of
the book pauses for the note's memory and goes on later); without the memory for it, "Not
enough memory for the note" shows instead.

| Input | What happens | Refresh |
|---|---|---|
| `Down` / `Up` | the next / previous page of the note; on the last / first, nothing | fast |
| `Power`, `Back` | → **Book**, the same page | half |
| `Tap` on the sheet | the next page; on the last page → **Book** | fast; half |
| `Tap` above the sheet | → **Book** | half |
| `Swipe ←` / `Swipe ↑` | the next page | fast |
| `Swipe →` / `Swipe ↓` | the previous page | fast |
| `Power⏵` | → **Sleep** (it wakes in the book) | full |

The notes list (the title `Notes on this page`) has `Back`, then a row per reference of the page,
`Note 1`, `Note *`, by the reference's word. `Power` or a tap on a note opens it; `Back`, or
`Power` on `Back`, returns to the book menu.

### 4.3.2. Links

A link (G3: EPUB and HTML `<a href>` to an id, to another document or to an id in it; FB2
`<a l:href="#id">` that is not a note; Markdown `[text](#anchor)` to a heading or an anchor) is
drawn with a thin line under its words, a dotted one for a link out of the book (`http:`,
`mailto:`…). Plain text has no links. Following a link in the book moves the place, and saves
it, to the page of its target (the start of the document for a link to a document); a link to
a note opens the note (4.3.1). The page left is kept to go back to (not for a target on the
page shown): up to four pages, the oldest dropped, in memory only (closing the book, a restart,
a sleep or new reading settings forget them; the place saved is the target's). A target found
before shows at once. Otherwise, in a book of one file (FB2, Markdown, HTML, text) on every
board and in any book on the X3 and X4, "Following the link / Finding where the link leads"
shows while the target is looked for; a key or tap stops the search and acts on the screen
under it, shown again (on the X3 and X4 the layout of the book pauses, as for a note; without the
memory for it, "Not enough memory for the link" shows). A target past the pages laid out so far
shows "Following the link / Laying out the book up to the link" with the progress while the book
is laid out to it. A link whose target is not in the book shows "Link not found"; a link out of the book is
not followed: its address shows above "Link out of the book". Any key or a tap closes a notice.

The links list (the title `Links on this page`) has `Back`, then a row per link of the page by
its words, on the right its number on the page or `web` for a link out of the book. `Power` or a
tap on a link follows it; `Back`, or `Power` on `Back`, returns to the book menu. The row
`Return` of the book menu goes back to the page the last link was followed from, or the last
match chosen in the results of a search was left from (4.3.3): they share the four pages kept;
on the X4 Pro `Back` in the book does the same while there is such a page.

### 4.3.3. Search

The search (G4) looks for a query in the whole text of the book in reading order, in every
format, case and diacritics aside: `ёлка` finds `Ёлка` and `елка`, `cafe` finds `CAFÉ`, `strasse`
finds `Straße`, `fin` the ligature `ﬁn`. A query matches across lines, pages and the
hyphenation of the layout, through soft hyphens, no-break spaces and runs of white space; the
spaces of the query stand for any white space. It looks in the text of the pages only, not in
the bodies of notes that show in their sheet (4.3.1) nor in the placeholders of pictures. A
query is at most 64 bytes, the limit of the keyboard: 64 Latin letters, 32 Cyrillic ones; white
space at either end is dropped.

The screen of the search opens on `New search` and the last five queries (kept in memory only:
a restart forgets them), or on the keyboard of the search if there are none: the Latin letters,
the Cyrillic letters of Russian, Ukrainian and Belarusian, digits and punctuation, `Backspace`,
`Space` and `Confirm`; the buttons and taps work as on the keyboard of the Wi-Fi networks
(4.4.1). `Confirm`, or a recent query, starts the search: "Searching the book" shows how far into
the book it got and how many matches it found; a key or a tap stops it where it is and shows the
matches found so far. On the X3 and X4 the layout of the book pauses for the search, as for a note;
without the memory for it, "Not enough memory for the search" shows.

The results (the title `Search: query`) list `New search` with the number of matches found so
far on the right, then a row per match: the text around it (from a few words before the match,
after `…`, so that the match shows on the narrow screen), on the right its page, or how far into
the book it is (`37%`) while the pages do not reach it. A search keeps up to 100 matches at once on the X3 and
X4, 500 on the X4 Pro (fewer when their pieces of text are long); the last row, `Next matches`, replaces them with the next ones, from the
top of the list (`Search further` goes on with a search a key stopped; `Nothing found` when
there are none). `Power` or a tap on a match shows its page, laid out to it first ("Search / Laying out
the book up to the match" with the progress) if the pages do not reach it,
with the words of the matches on it underlined by a thick bar; the place moves and is saved,
and the page left is kept to go back to with `Return` (4.3.2). The bar goes when the page
turns. `Power` on `New search` opens the keyboard with the query; `Back` on the keyboard returns
to the list, `Back` in a list to the book menu.

While a search of the open book is kept (until the book closes, a restart, or the radio closes
the book on the X3 and X4), the book menu has `Search results` and `Next match` / `Previous
match`, which show the match after or before the one shown last; `Next match` past the matches
kept goes on with the search.

### 4.4. Settings

Two levels: the groups, each with a summary of its main values on the right, and the rows of a
group. From the home screen the groups open, on `Reading`; from the book menu the reading group
opens at once, on `Font size`, with a last row `All settings ›` that leads to the groups. The first
row of the groups, and of the reading group opened from a book, is `Back`; after any change it is
called `Apply and return` (`Apply and return to the book` from a book). The first row of any other
group is `‹ Settings`.

A setting of two values switches in place, except the language. Any other opens the list of its values over the rows,
on the value in use, which has a check mark; the lists of the font size, line spacing, margins
and first-line indent show a sample paragraph as the focused value lays it out. The brightness
and the warmth open a stepper. A row with `›` opens a screen of its own.

| Group | Setting | Values | Changed with | Default |
|---|---|---|---|---|
| Reading | Font size | Extra small, Small, Medium, Large | list | Small |
| | Font | Built-in, then the families from the card in alphabetical order (its own for each font size) | list | Built-in |
| | Line spacing | Tight, Normal, Wide | list | Normal |
| | Page margins | Narrow, Normal, Wide (side margins of 4, 8, 16 pixels) | list | Normal |
| | First-line indent | None, Small, Normal, Large | list | None |
| | Alignment | Justified, Left | in place | Justified |
| | Hyphenation | On, Off | in place | On |
| | Text smoothing | Off, On (smoothed text: grey edges of the letters) | in place | Off |
| | Reading orientation | Portrait, Landscape CW, Inverted, Landscape CCW (only the book page; lists, menus and messages are always portrait) | list | Portrait |
| Display | Theme | Light, Dark (every screen but the sleep screen white on black; shown at once while the settings are open) | in place | Light |
| | Language | English, Russian (the interface language; the Russian value is shown under its own name) | list | English |
| | Sleep screen | Cover (the cover of the last book over the whole screen; without a cover, the text), Text ("Sleeping"), Custom image (the picture of the web file manager's Sleep tab over the whole screen; without a usable one, as Cover) | list | Cover |
| | Brightness, Warmth (X4 Pro) | 0 % to 100 % by 10 % | stepper | 0 %, 50 % |
| | Light timer (X4 Pro) | Off, 30 s, 1 min, 2 min, 5 min | list | Off |
| | Smooth light (X4 Pro) | Off, On | in place | Off |
| Clock & time | Time zone | the zones of tzdata by region, with daylight saving time, and the fixed offsets UTC−12 to UTC+14 | list | UTC |
| | Sync time | opens the time sync | `›` | — |
| | Clock | 24-hour, 12-hour | in place | 24-hour |
| | Date format | YYYY/MM/DD, DD/MM/YYYY, MM/DD/YYYY, DD.MM.YYYY | list | YYYY/MM/DD |
| | Clock on battery | Off, Power saving | in place | Off |
| Device | Auto sleep | 5 min, 10 min, 15 min, 30 min, Never | list | 10 min |
| | Books folder | `/` (the whole card), then the folders at its root in alphabetical order, hidden ones not offered, then the folder in use if it is not among them | list | `/books` |
| | Firmware update | opens the update from `/firmware.bin` | `›` | — |
| Network | Wi-Fi networks | opens **Wi-Fi networks** (on the right, how many networks are saved) | `›` | — |
| | Calibre password | opens its keyboard | `›` | — |

**The time zone** list opens on the zones of the region of the zone in use, each with its offset
from UTC now (before the clock is set, as in January 1970); its first row, `‹ All regions`, and
`Back` lead to the regions, and a region opens its zones. `Back` from the regions closes the list without a change.

**Fonts from the card** work as in C++: a family is a folder in `/.config/paperust/fonts/` with
the file `regular.epdfont` and, optionally, `bold.epdfont` (italic is taken from regular). The
`Font` row shows the family of the current size: each of the four sizes has its own, like the
`reader_font_xsmall` … `reader_font_large` fields of the C++ theme. Changing the family lays the
book out again. A family that did not load (a broken file, larger than 4 MiB) is silently
replaced by the built-in font.

| Input on the rows | What happens | Refresh |
|---|---|---|
| `Up` / `Down` | selection up / down, wrapping | fast |
| `Power`, `Confirm` or a tap on a group | → the rows of the group | half |
| the same on a setting of two values (not the language) | the other value | fast (`Theme`: full) |
| the same on another setting | its list or stepper | fast; half for a list as high as the screen |
| `Left` / `Right` (X3, X4) | the value before / after in place, without wrapping | fast (`Theme`: full) |
| `Back` in a group, or its first row `‹ Settings` | → the groups, on the row of the group | half |
| `Back` in the groups, or in the reading group of a book, nothing was changed | → **Home screen**, or **Book menu** on `Settings` | half |
| the same after changes | the settings are saved → **Home screen**, or **Applying** → **Book** | half; fast, then half |
| the same, only settings that keep the layout changed (`Text smoothing`, `Language`, a 180° rotation, the display, clock and device groups) | the settings are saved → **Book**, the same page, without a new layout | half |
| `Swipe ↑` / `Swipe ↓` | the list by one screen (now everything fits: nothing) | — |
| `Power⏵` | → **Sleep**; changes not applied are lost | full |

| Input in a list of values | What happens |
|---|---|
| `Up` / `Down` | the value before / after, wrapping |
| `Left` / `Right` (X3, X4), `Up⏵` / `Down⏵`, a swipe | a sheet of values at a time |
| `Power`, `Confirm`, a tap on a value | sets it and closes the list, the selection on its row |
| `Back`, a tap outside the sheet | closes the list without a change |

| Input in the stepper | What happens |
|---|---|
| `Up` / `Right`, a tap on `+` | 10 % more; the light follows at once |
| `Down` / `Left`, a tap on `−` | 10 % less |
| a tap on a segment of the bar | that level |
| `Power`, `Confirm`, a tap on `Done` | keeps the level |
| `Back`, a tap outside the sheet | the level before |

The settings are shared by all books. A value returned to the original does not count as a change.

With smoothing, every page of the book is shown as in C++: first a black-and-white frame (with
the usual refresh; a page with pictures, with two fast ones: first without the pictures, then
whole), then two grey planes on top of it and a grey refresh. This takes longer than a usual
page turn. Lists, menus and messages stay black and white. A panel without grey waveforms shows
the page in black and white.

### 4.4.1. Wi-Fi networks

The saved networks, up to eight, in the order in which the device will try to connect
(connecting will come together with the radio). Rows: `Back`, the networks, `Add`. `Power` on a
network opens its actions: `Back`, `Edit` (name and password), `Move up`, `Move down`, `Forget`
(with a `Yes`/`No` question). `Add` with eight networks writes "Network limit reached" in the
title.

The name and the password are typed on the on-screen keyboard (the 10 × 10 grid from C++: a
control row, lower case, upper case, digits and symbols); the password is shown as asterisks,
up to 64 characters.

| Input on the keyboard | What happens |
|---|---|
| `Up` / `Down` | the previous / next key (moving on to the neighbouring row) |
| `Up⏵` / `Down⏵` (hold, repeat) | one row up / down |
| `Power` | press the key; `Confirm`: go on (name → password → save), `Backspace`: erase |
| `Tap` on a key | press it; the buttons at the bottom are `Back`, `Select`, `<`, `>` |
| `Back` | a step back: password → name → the network's actions (or the list) |

An empty name or one longer than 32 bytes: "SSID: 1-32 characters"; the name of another saved
network: "Already saved"; a failed write: "Save failed"; the input stays on the screen. `Back`
in the list goes to the settings, onto the `Wi-Fi networks` row.

### 4.5. Applying settings

The message "Applying settings / Laying out the book again". The book is laid out again and
opens at the same place: the chapter and the fraction of its length are remembered, not the
page number. Deep in a large book this may take up to a minute. Input is not handled on this
screen; button presses wait in the queue and fire once the book is shown.

Outcome: **Book** (half refresh) or **Error**.

### 4.6. Go to

The title is `Go to`, the rows are `0 %` … `100 %` in steps of 5 %, with the page number on the
right. The percentage is counted from the number of pages of the whole book, so before this
screen the book is laid out to the end (if it is not yet) under the message "Go to / Laying out
the book to its end"; in a large book, up to a minute.
While layout runs, input is not handled: button presses wait in the queue, taps are dropped.
The screen opens on the row nearest to the current page; `Power` on it leads to the page of that
row (it may differ from the current one by 2.5 % of the book; the number is shown on the right).

| Input | What happens | Refresh |
|---|---|---|
| `Up` / `Down`, hold | selection up / down, wrapping; a hold repeats the step | fast |
| `Power` on a row | → **Book**, the page of that row | half |
| `Back` | → **Book menu**, `Go to...` selected | half |
| `Tap` on a row | the same as `Power` on it | half |
| `Swipe ↑` / `Swipe ↓` | the list one screen down / up | fast |
| `Power⏵` | → **Sleep** (it wakes in the book) | full |

### 4.7. Reading statistics

The title is the file name. Rows: `Back` (selected), `Progress`: how much of the book has been
read, as a percentage of the pages (`—` until the book is laid out to the end), `Time read`: the
reading time (`45s`, `12m`, `3h 25m`; the Russian interface uses its own unit names; `—` if
nothing was read), `Sessions`: how many times the book was opened and read, `Pages turned`: the
pages turned (jumps to a chapter, a bookmark or a percentage are not counted). What is shown is
the saved figures together with the current session.

The time is the sum of the intervals between actions in the book (a page turn, a jump), each
interval no longer than 90 s: a book left open does not run up hours. A session starts when the
book is opened (or on waking on it) and ends on leaving to the Library, on sleep or on an error;
that is also when it is saved. A session with no time read does not increase the session count.

| Input | What happens | Refresh |
|---|---|---|
| `Power`, `Back`, `Tap` anywhere | → **Book menu**, `Statistics` selected | half |
| `Up` / `Down`, swipes | nothing | — |
| `Power⏵` | the session is saved → **Sleep** (it wakes in the book) | full |

### 4.8. Error

The message "Cannot read" and the reason (`cannot open: …`, `the book has no text`, `cache: …`,
`cannot open the archive: …`).

| Input | What happens |
|---|---|
| `Up`, `Down`, `Power`, `Back`, `Tap` | → **Library** (half refresh) |
| `Swipe` | nothing |
| `Power⏵` | → **Sleep** |

### 4.9. Sleep and start

| Event | What happens |
|---|---|
| `Power⏵` on any screen | the position of the open book is saved, the sleep screen (full refresh): with `Sleep screen: Custom image`, the picture of the web file manager's Sleep tab, converted for the screen at a sleep with the radio off (not the one that leaves the file transfer screen) and kept as `/.config/paperust/sleep/frame.bmp` until the picture or the board changes; with `Cover` (or without a usable picture), the cover of the open book (or of the home screen's book) over the whole screen, fitted with its proportions kept; if there is no cover or `Text` is chosen, "Sleeping / Hold Power to wake". The cover is made from the book on the first sleep with it and kept as `cover.bmp` in the book's folder. The sleep screen keeps its colours with the dark theme; the panel and the card are switched off, deep sleep |
| `Power` in sleep, shorter than 0.4 s | the device stays asleep |
| `Power` in sleep, 0.4 s and longer | start |
| Start, there is a last book | **Book** on the saved page (full refresh) |
| Start, there is no last book or it did not open | **Home screen** |
| Loss of power | at the next start, the same as after sleep: the book and the page are saved |

A book becomes the last one when it is opened and stops being it on leaving through `Library`.
The folder the Library was on is not remembered between starts.

## 5. What is remembered

| What | Where on the card | When it is written |
|---|---|---|
| The last book | `/.config/paperust/last-book.txt` | on opening; erased on leaving to the Library |
| Reading statistics | `/.config/paperust/reading-stats.txt` (lines `path⇥archive entry⇥seconds⇥sessions⇥percent or -⇥pages`, up to 64 books) | at the end of a session: leaving to the Library, sleep, an error |
| Recent books | `/.config/paperust/recent.txt` (lines `path⇥archive entry⇥title⇥page⇥total`) | on opening a book and on leaving to the Library |
| The place in the book | `/.config/paperust/cache/<book>/position.txt` (page, chapter, fraction of the chapter) | on every page turn, on entering the menu, before sleep |
| Reading settings | `/.config/paperust/settings.txt` (and `reader_font_<size>=family`, `books_folder=/path`) | on applying; on the first start, when `/.config/paperust/` does not exist, from the PapyriX `/.papyrix/settings.bin`, once |
| Fonts | `/.config/paperust/fonts/<family>/regular.epdfont`, `bold.epdfont` | put there by the owner of the card |
| The custom sleep image | `/.config/paperust/sleep/image` (JPEG, PNG or BMP) and its frame `sleep/frame.bmp` | the picture by the web file manager's Sleep tab, which also removes the frame and `frame.src`; the frame and `frame.src` (the picture's length and time, the screen size and the memory budget it was made from, or that the picture failed) at a sleep with the radio off |
| Wi-Fi networks | `/.config/paperust/wifi.txt` (lines `network=<name in base64> <password in base64>`; base64 is masking, not encryption) | on every change of the list; on the first start, when `/.config/paperust/` does not exist, the networks of the PapyriX `/.papyrix/wifi.bin` not saved yet, once |
| The PapyriX import question | `/.config/paperust/papyrix-import.txt` (lines `file=.papyrix/settings.bin`, `file=.papyrix/wifi.bin`, `file=.papyrix/wifi.bin.bak`: the PapyriX files the first start imported, and the backup of `wifi.bin`) | written by the import; removed when the question "Erase the imported PapyriX files from the card?" is answered (Yes erases those files, No or Back keeps them) |
| The 2048 game | `/.config/paperust/apps/2048.txt` (lines `cells=` 16 powers of two, `score=`, `won=`) | on leaving the game and before sleep |
| Laid-out pages and the contents | `/.config/paperust/cache/<book>/pages.bin`, `sections.txt` | as layout proceeds |
| Where the notes of a book are | `/.config/paperust/cache/<book>/notes.bin`, FB2 books with notes only (a hint: a note it lacks is read from the start of its file) | as layout proceeds |

The `/.paperust/` folder of earlier versions is moved to `/.config/paperust/` at start.

## 6. Shortest paths

| Task | With buttons | With touch |
|---|---|---|
| Turn pages | `Down` / `Up` | the edges of the screen or a swipe |
| To the next chapter | `Down⏵` | the middle → the chapter's row |
| Contents | `Power` | the middle of the screen or `Back` |
| Read a note | `Power`, select `Notes on this page`, `Power` | tap the reference |
| Search the book | `Power`, select `Search in the book`, `Power`, type, `Confirm`, the match, `Power` | the middle → `Search in the book`, tap the keys, `Confirm`, tap the match |
| Follow a link and return | `Power`, select `Links on this page`, `Power`, the link, `Power`; then `Power`, `Return` | tap the link; then `Back` |
| Return from the menu | `Power` on `Continue reading` | `Back` |
| Leave the book | `Power`, select `Library`, `Power` | the middle → `Library` |
| Change the font size | `Power` → `Settings`, `Power` (the list of sizes), the size, `Power`, `Back` | the middle → `Settings` → `Font size`, tap the size, `Back` |
| Set the time zone | home, `Up` → `Clock & time` → `Time zone`; in another region `Back` → the region; the city | the same with taps |
| One folder up | `Power` on `..` | `Back` |
| A recent book | at the root, `Power` on `Recent/`, `Power` | tap `Recent/`, tap the book |
| Turn off | `Power⏵` | — |

## 7. Checking in the simulator

```sh
nix develop -c just sim x4pro --script down,power,idle,tap:400:400,tap:240:400,power-hold
nix develop -c just sim-window x4pro      # arrows, P = Power, mouse = finger
```

PGM frames are saved in the reading orientation: a landscape page is 800×480. The `swipe-*`
directions are as the reader sees the screen shown. The `tap:X:Y` coordinates and the mouse in
the window are always portrait 480×800, like the panel held upright; the window also shows the
panel upright.

Script steps: `up`, `down`, `power`, `up-hold`, `down-hold`, `power-hold`, `up-repeat:N`,
`down-repeat:N` (a hold with N repeats), `tap:X:Y`
(screen coordinates 480×800), `swipe-left`, `swipe-right`, `swipe-up`, `swipe-down`, `idle`,
`restart`, `wait:S` (S seconds pass, and auto sleep fires when they run out; every other step
takes a second, which is how a script accumulates reading time). The simulator has no Back key.

## 8. What is missing so far

- the search keeps its recent queries in memory only, and finds whole matches only (no
  regular expressions or word starts); the keyboard has no Greek letters, though the search
  folds them;
- notes only in a sheet over the page, not at the bottom of the page as printed books place
  them; references inside a note are not followed;
- links are followed in the book only (an address out of the book is shown, not opened), and the
  way back from a link is not kept across a restart; a link on a picture alone (no words) is
  not followed;
