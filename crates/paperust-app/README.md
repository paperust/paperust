# paperust-app

The application: screens, reader, library, settings, apps, network screens and the one-time import of the PapyriX settings and Wi-Fi networks.

The application of [Paperust](https://github.com/paperust/paperust), an independent firmware for
Xteink e-paper readers, without any platform code. `Shell` keeps the screens on a stack: the
platform gives it each `Step` (an input event with the current time, the auto-sleep, a clock
tick, news from the radio) through `Shell::step`, and carries out the `Effect`s it returns, in
order: a request to the radio (`Effect::Radio`), the frame it drew (`Effect::Show` of an
`Action`: a refresh, a grayscale refresh, or sleep) and a firmware update (`Effect::Update`). It
never touches the hardware: the radio is reached through `NetRequest` and `NetEvent`, files
through `std::fs` under the card's mount point. The loop that carries out the effects is
[paperust-runtime](../paperust-runtime); the firmware (`firmware/paperust-fw`) and the PC
simulator (`bins/paperust-sim`)
of the paperust repository drive the same `Shell`.

## Features

- **Shell** (`Shell`): home, library, reader, book menu, notes, search, settings, apps and network screens,
  driven by buttons (`InputEvent` of paperust-platform), taps and swipes. Each screen is a
  module of `screens/` (the network and settings pages and the 2048 game have modules of their
  own) and implements one trait, `Screen`: it gets an `Event` (a button, Back, a tap, a swipe,
  news from the radio or the firmware update) with the `Ctx` the screens share, and returns a
  `Transition` (stay, redraw, push a screen, pop back, open a book, an error, long work, sleep);
  it draws itself on a `Canvas` of paperust-gfx in its orientation (portrait, or the reading
  orientation for the page of a book), and may save before sleep, name the network service to run, keep the device
  awake or re-centre its list when it is on top again. The shell keeps the stack (home or the
  page of the open book at the bottom), gives each event to the screen on top and carries out
  the transition; the open book is in the `Ctx`, outside the stack, so the screens over it never
  move it, and it is laid out once. What is no screen's stays in the shell: opening a book and
  long work (`shell/opening.rs`), sleep, the clock and the front light (`shell/power.rs`, one
  `Power` state: awake, the clock instead of sleep, or asleep), the refresh count of page turns
  and the gray planes of a page. The shell keeps the orientation of the frame it drew last, the
  one on the panel (`Shell::shown_orientation`): taps and swipes are mapped with it and the
  screen hit-tests on its `View`, the gray planes are drawn in it, and the platform shows the
  frame with it. The rows of the book menu and of the settings are typed actions
  (`BookAction`, `SettingsAction`) found from the row in one place. Every list (the library,
  the menus, the settings and the network pages) is the list widget of paperust-ui, drawn from
  a `RowSource` that writes only the rows on the screen into one buffer the list keeps, so a
  step through a list makes no text for the rows out of sight; the settings screen reads the
  number of saved networks when it opens and when a page over it closes, not at every key. What goes wrong with a book
  is an `AppError` (the book gone, unreadable or empty, the layout stuck, a page cache that does
  not read back, a working file not written), which the message screen words in the language of
  the interface and draws again at every redraw; it returns home if the book was chosen there,
  as the stack said then, otherwise to the library. Long work (opening a
  book, applying settings, laying out to the end) runs in steps through `Step::Settle`, which
  returns a progress frame now and then; `Shell::idle` lays out more of the open book while
  there is no input, on a thread of its own after `Shell::set_layout_thread`, and `Step::IdleSleep` handles the auto-sleep.
- **Home and sleep**: the card of the last book with its cover, title and author; a sleep screen
  with the cover, the text or a custom image; the clock while on external power
  (`Shell::set_clock`, `Step::Tick`). The custom image is the picture the web file manager puts
  in `/.config/paperust/sleep/image` (`SLEEP_DIR`, `SLEEP_IMAGE_FILE`): the cover converter of
  paperust-image turns it into a black-and-white frame that fits the portrait screen of the
  board, `sleep/frame.bmp` (`SLEEP_FRAME_FILE`), which every later sleep draws as it draws a
  cover. `sleep/frame.src` (`SLEEP_STAMP_FILE`) records what the frame was made from: the
  picture's length and modification time as the card gives them and the screen size, then
  `ok`, or `failed` for a picture that cannot be converted (not JPEG, PNG or BMP, interlaced
  PNG, larger than 2048 × 3072, a progressive JPEG over 512 KiB, damaged), which is not tried
  again until it changes. Any difference, such as a new picture or a card moved to another
  board, makes the frame again. The conversion runs at a sleep with the radio off: not at the
  sleep that leaves the file transfer screen (Wi-Fi and lwIP still hold their memory in that
  step), and not when the platform's probe (`Shell::set_largest_free_block`, set on the C3)
  finds no free block of `Limits::sleep_image_block` of the board's memory profile
  (`Shell::set_profile`: 112 KiB on `Profile::Lite`, no limit on `Profile::Full`, the default);
  that sleep shows the frame made before, if it is the
  picture's, or else the fallback, and a later one converts. Without a frame of the picture the
  sleep screen is the cover of the last book or the text. The conversion holds one row (or band
  of rows) of the picture at a time; measured with `just heap` at 2048 × 3072 on the X3: 57 KiB
  above the frame and the font table for a baseline JPEG, 77 KiB for an RGBA PNG, 103 KiB for a
  progressive JPEG.
- **Theme**: `Shell::inverted` tells the platform to show the frame inverted (the dark theme);
  the application always draws black on white. Asleep, the sleep screen and the clock keep their
  colours.
- **Library**: a browser rooted at the books folder of the settings (or the whole card), the
  recent books first; a zip archive named after a book format (`novel.fb2.zip`, `book.fbz`) opens
  as a book when it holds exactly one file of that format, any other archive like a folder.
- **Book** (`book`): `book::open` pairs the events of a book (`open` of paperust-formats: the
  source of its format and the `Rules` of its page filling) with the `Paginator` of
  paperust-layout and the reader's settings (`RenderConfig`: the font, the `LayoutSettings` of
  the paginator and whether pictures are shown; `cache_key` hashes every field and
  `LAYOUT_VERSION` of paperust-layout in a fixed order for the page cache), as a
  `ContentParser`. With `show_images` the
  pictures of FB2 and EPUB books go to `PageImages`, the image sink: each picture is converted by
  paperust-image into a 2-bit BMP that fits the page and kept as `<hash>.bmp` in the book's
  `images` folder (`IMAGES_DIR`, `bmp_path`), or marked `<hash>.failed` when broken (not JPEG,
  PNG or BMP by its first bytes, damaged, over 16 MiB), so it is not tried again; after three
  failures in a row a part of the book stops trying, and pictures under 20 pixels are not shown.
  The chapters of an EPUB book are the entries of its table of contents, given out as the
  paginator binds their pages: an entry with a fragment on the page of its anchor, others on the
  first page of their document, a book without a table of contents a chapter per document; the
  other formats take theirs from their events. `book::cover` makes the cover of a book,
  `cover.bmp` (1-bit, at most `CoverRequest`, the screen, in size), from the image `find_cover`
  of paperust-formats finds first that converts, and reduces it to the home-screen thumbnail
  `thumb.bmp` (at most 320 × 440), as the C++ firmware does; an EPUB book searches again until it
  has a cover, the other formats leave `.cover.failed` after a search that found nothing, and a
  cover that gives no thumbnail leaves `.thumb.failed`.
- **Reader**: pages laid out a few ahead and, while idle, to the end of the book, kept in a page
  cache per book on the card, so a book reopens at once on its page. With a `LayoutThread`
  (feature `layout-thread`, on by default; the X4 Pro) idle time lays out on a thread that gets
  the parser with each batch and gives it back with the pages, so the thread of the shell alone
  writes the page file and the two leave the same files (`reader/worker.rs`). The cache (`page_store`,
  format 8) is one append-only file, `pages.bin`, of parts: the pages of one file of the source
  (one part for a plain book, one per EPUB document, a spine item). Its 1024-byte header holds the
  key (magic `PRPG`, format, book format, layout and parser versions, a key of the settings and
  the font, a fingerprint of the book file) and two commit slots, each in a 512-byte sector of
  its own (the last part end, the counts of pages and parts, a sequence number, whether the book
  is laid out to its end, a hash); then come records, each a
  kind and length and an FNV-1a hash: a page (its start, the counts, the words as 4-byte spans
  and one arena of texts and picture paths, read with one allocation, then the references to
  notes of its words and its links, each a run of its words with the target, and the boxes of
  the cells of its tables with the lines repeated from a header row, if it has any), or
  the end of a part (its
  spine, first page and count, the offset of the part end before it, an index of record offsets
  and page starts, and the anchors the table of contents points at). Pages are synced per
  batch; a part end is synced, then the slot that does not hold is written with it and synced,
  so a torn slot is not taken. Opening follows the chain of part ends back from the later slot
  (no folder listing), or from the earlier one when those part ends do not read, walks the
  pages after them, and cuts off a torn tail and the part ends no slot commits; only damage
  stops the walk, other errors of the card are returned; nothing is renamed.
  After a restart the layout of an EPUB book goes on at the document after the last part that
  ended (`book::open_at` with a `Resume`, `EventSource::seek_part`), with the first pages and
  anchors of those parts for the chapters, and drops only the pages after them that it lays out
  again; other books start over and drop the pages stored. Whether a book is laid out to its end is
  the slot's, committed with its last part; `complete` in `cache.txt` follows it. A book that
  is open is closed before it is opened again, so its page file is never open twice. A cache of
  format 2
  is not converted: the book is laid out again; chapter jumps, the table of contents,
  bookmarks, "Go to" in 5 % steps, reading statistics (time, sessions, progress, pages turned),
  reader fonts from the card. The place (`position.txt`, `pos=spine:byte`) and the
  bookmarks (`bookmarks.txt`) are kept as positions in the source (`SourcePos` of paperust-doc,
  the start of a page, `Page::start` of paperust-layout): in another layout (font, margins,
  orientation, a lost page file) the book is laid out until the page that holds the position,
  found by binary search over the starts of the page files. The chapters (`sections.txt`) are
  kept by page: the table of contents and the chapter jumps go by the pages of this layout,
  found again as the book is laid out. The page numbers that the firmware before the positions
  saved are converted once (`reader::legacy`): the place when such a book opens, the bookmarks
  when the book menu first lists them; exact if the cached pages were of the same settings
  (`position.txt` keeps `guess=1` once the pages are laid out again, so an open cut short does
  not take a guess for exact), otherwise by the distance into the chapter, and for a bookmark by
  its words on the pages near it. Pages with anti-aliased text come back as
  `Action::RefreshGray`, and the platform asks for each grayscale `Plane` with
  `Shell::draw_plane`.
- **Hyphenation patterns from the card** (`hyphen`, G9): a book in a language that
  paperust-hyphen has no built-in patterns for (pl, cs, nl, pt…) takes them from the pattern
  file `/.config/paperust/hyphen/<language>.hyph` (`HYPHEN_DIR`), in the format of
  paperust-hyphen; the order is built-in patterns, then the file, then none. The tag of the book
  is normalised first (`pt-BR` → `pt`, `pol` → `pl`; `nb`, `nn` and `no` stand in for each
  other), and only a language of 2 to 8 ASCII lower-case letters is looked up, used in a path or
  written to `cache.txt` (a tag such as `../x`, `a b` or `pl=x` names no file). The paginator
  asks for the file when the source names its language (`Paginated::with_pattern_files`), so
  the file cannot be part of `cache_key`, which is made before the book is read: instead
  `cache.txt` records, in its `hyphen=` line, each language that was asked for with the file it
  found (name, size, modification time and a hash of the whole file but its checksum field, the
  minimum letters and the tag included) and whether that file was used. When the book opens with
  hyphenation on, a file of the same size and time counts as the same, another is hashed through
  a 512-byte buffer, and the pages are laid out again when a file was added, changed or removed
  (a cache without the line is kept only when the folder holds no pattern file, so the first
  `.hyph` file put there lays every such book out again once). Leaving the transfer screens
  checks the files of the open book the same way and opens it again when they changed (the X4
  Pro keeps the book open while the web server runs); a file replaced while its book is being
  laid out, which that check misses, leaves the pages before with the old patterns. Built-in
  languages never ask, so their pages are unchanged. A missing file means no patterns; a file
  that does not read, is damaged, is too large or names another language means no patterns and
  a log line, is not read again (nor hashed) until its size or time changes, and its book is not
  laid out again at each open. The X4 Pro keeps the last two files read (up to 1 MiB each) for
  the next books; the C3 keeps one, up to 32 KiB, only while its book is open, reads it only when
  the largest free block holds it and 96 KiB more (what the layout took after the file in
  `just heap`, with room to spare), and marks the load in `hyphen-loading.txt` until the layout
  has finished a batch: after a restart that cut a load short the file is not loaded again until
  it changes (`Limits::hyphen_files`, `hyphen_file_bytes`, `hyphen_reserve`).
- **Settings** in five groups (`screens/settings`: `Group`; from a book the reading group opens
  first): a setting of two values switches in place, the language and any other opens a list of its values (a
  `Picker` of paperust-ui, with a sample paragraph for the layout), a level of the front light a
  `Stepper`; Left and Right step a value in place. The settings: font size, alignment, line spacing, indent, hyphenation, margins, text
  smoothing, orientation, language, sleep screen (cover, text, custom image), clock and date
  format, time zone, auto-sleep, clock on battery, theme (light or dark; a switch is a full
  refresh), books folder, reader fonts, front light (brightness, warmth, timer, fades;
  `Shell::front_light` gives the level to set), Wi-Fi networks, the Calibre password, firmware
  update. Kept in `/.config/paperust/settings.txt`: `key=value` lines after a version line
  `v=2`; unknown keys are ignored. The `utc_offset` of version 1 is read as the `Etc/GMT` zone of
  the same offset. A file with a newer `v=` is read as version 2 and saved as version 2, without
  the keys it does not know. Every
  setting is a typed field (`FontSize`, `Orientation`, `SleepScreen`, `Theme`, …), and one table
  of keys says how each is read and written.
- **Time zones** (`time_zone`): a static table of the 434 zones of tzdata 2026f and their POSIX TZ
  rules, by region and city, made by `tools/tz/generate.py` (a pinned download, `zic`), with the
  listed changes of the zones that have some from 2026 on. paperust-platform (`tz`) evaluates the
  rules; the tests compare the offsets with those of Python's zoneinfo
  (`testdata/time_zones.txt`).
- **Strings**: every text of the interface in English and Russian.
- **Apps**: the 2048 game (`apps::game2048`, a screen like any other), and the entries File transfer, Calibre
  Sync, LocalSend and Printer.
- **Network screens**: saved Wi-Fi networks (`wifi`, at most eight, in the order they are
  tried), a scan, the hotspot `HOTSPOT_SSID` with its password (`secrets`, made once from
  the random source of `Shell::set_random` and kept in `hotspot.txt`), the key of the LocalSend
  certificate (`localsend.txt`, made the same way), the web server screen
  with its access code (`Shell::web_access_code`), the Calibre, LocalSend and
  printer screens and time sync. `Effect::Radio` and `Step::Net` exchange requests and events
  with the platform's radio, and `Shell::service` tells which service of paperust-net the
  platform should run. One network service runs at a time: a network screen pushed while another
  is on the stack shows a notice instead, and the screen under it keeps its service and its
  news. On a board whose `Limits::book_with_radio` is false
  (`Profile::Lite`, the X3 and the X4) the open book closes in the step that first asks for the
  radio (its place saved, the reader, its pages and pictures and the glyph cache of a family
  from the card freed, so they are gone before the platform starts the radio) and opens again
  on its place, as long work under the screens that were over it ("Sync time" in its settings),
  when the network screen is left and the radio is off: the platform settles that work once
  its driver is gone (`Shell::resume_pending`, `Host::radio_released` of paperust-runtime). A
  sleep meanwhile keeps the place, draws only a cover made before, and the wake opens the book
  again. A book gone in the meantime shows its error, which returns to
  the library. On `Profile::Full` the book stays open.
- **Firmware update**: the update screen for `/firmware.bin` (`Effect::Update`,
  `Step::FirmwareProgress`, `Step::FirmwareFinished`) and the notices of the update at start
  from `FORCED_FIRMWARE_FILE` (`Step::FirmwareNotice`, `Step::FirmwareFileKept`); the platform
  verifies and writes the image.
- **Clock asleep on battery**: `ClockFrame` packs what a timer wake needs into `FRAME_WORDS`
  words with a magic, a version and a checksum; `draw_clock_frame` redraws the clock without the
  card or the settings, and `next_minute_delay` sets the next wake.
- **PapyriX import** (`import`): on the first start, when the card has no `/.config/paperust`
  yet, `Shell::new` reads `/.papyrix/settings.bin` (versions 3 to 19) and writes the settings
  that have an equivalent (font size, line spacing, alignment, hyphenation, text smoothing,
  orientation, auto-sleep, front light timer and fades, sleep screen; PapyriX's custom sleep
  screen becomes "Custom image", which shows the cover until a picture is uploaded through the
  Sleep tab: the BMP files of PapyriX's `/sleep` folder are not used) to `settings.txt`. It also
  reads the saved networks of `/.papyrix/wifi.bin` (or of `wifi.bin.bak` when that does not
  read) and adds those Paperust does not have to `wifi.txt`; a network already saved keeps its
  password. The data folder marks the import as done, so it comes last: the files and the list
  below are written, flushed to the card, to `/.config/paperust.import`, which is then renamed
  to `/.config/paperust`. A power loss or a failed write before the rename leaves no data
  folder, and the next start clears the staging folder and imports again; a card that has the
  data folder never imports. On a card that fails writes, a later write to the data folder
  (such as the settings saved from the settings screen) makes the folder, which then counts as
  the mark, and the import is not tried again. Nothing else of PapyriX is read. Before it, the shell moves the
  data folder of earlier Paperust versions (`.paperust`); while that folder remains, nothing is
  imported. When there is nothing to import, no data folder is made.
- **Erasing what was imported**: the import lists the PapyriX files it read in
  `/.config/paperust/papyrix-import.txt`; with `wifi.bin` it also lists `wifi.bin.bak` when there
  is one, since it holds the same masked passwords and PapyriX falls back to it. While that list is there, `Step::Start` shows a
  Yes/No dialog ("Erase the imported PapyriX files from the card?", "No" selected) before
  anything else. "Yes" erases the listed files, "No" or Back keeps them; either answer removes
  the list (or empties it, if it cannot be removed), so the question is asked once. A list that
  can be neither removed nor emptied is not asked about again until the next start. Switched off before the answer, the reader asks again
  at the next start. Only the PapyriX settings and Wi-Fi files can be named by the list, whatever
  it holds; erasing them is the only write ever made to `/.papyrix`, whose other files and
  folder stay.

## Limits and security

Every file on the card is treated as hostile: it is read up to a fixed size, a damaged or
oversized file counts as absent, and every write goes through a temporary file, so a power loss
leaves the previous version.

The shell reaches the card only through the `Storage` of paperust-hal given to `Shell::new`: the
reader's files (settings, the last and recent books, statistics, the place, bookmarks, chapters
and cache state of each book, Wi-Fi networks, the Calibre and hotspot passwords, app saves, the
list of imported PapyriX files, the sleep frame and its record) go through
`Storage::write_durable` (a temporary file flushed with fsync, the old file moved to `.bak`, the
new one renamed into place, the backup removed) and are read back with `Storage::open_durable`,
which falls back to the backup. Listings, fonts, thumbnails, pictures and the firmware image are
read through it too. The sleep picture is converted between the `File`s of `Storage::open_std`
and `create_std`, for which the covers (`book::cover`) build the converter already; a
storage without them cannot convert it (the tests convert on a card in memory all the same).
What stays on `std::fs`: the page cache `pages.bin` (`page_store`, a file appended to and open
while the book is, rebuilt when lost) and the note index `notes.bin` beside it (`note_index`), the pictures of a book in its `images/` folder, its cover and
thumbnail (`book`) and the removal of the folder, and everything paperust-formats reads and
writes itself (the books, the archive entries it unpacks, the copies of a cover image it finds).

- `page_store` reads page records through a bounds-checked cursor: a truncated record, a hash
  that does not match, an unknown element kind or block style, an arena that the spans do not
  fill, or a page record longer than 32 KiB (`MAX_PAGE_LEN`, a dozen times the longest page of
  the test books; never allocated, and a buffer is reserved with `try_reserve_exact`) is an
  `io::Error`, not a panic; records are hashed in 256-byte pieces on the stack when the file is
  opened; a damaged record drops the cache of the book.
- Notes (G1): the references of a page (`PageView::notes`) open a note in a sheet over the
  page (`screens/note.rs`): a tap on the reference on a touch screen (`Reader::note_at`), or
  "Notes on this page" in the book menu, a row only on a page with references (one note opens
  at once, more are listed). `book::note_pages` lays the note out alone, from a second source
  of the book (`EventSource::select_note`), at the reader's settings and the sheet's height, at
  most `MAX_NOTE_PAGES` (8, the last marked `8/8+` when the note goes on); the place does not
  change. On a small heap (`Limits::note_block`, the C3) a message comes first, the layout stops
  (`Reader::release_layout`) and goes on later, and a notice shows without a free block of
  48 KiB. `notes.bin` (`note_index`, beside `pages.bin`, on `std::fs`; FB2 only, whose source
  starts a note at its place, `Format::seeks_notes`; made with the first note found) keeps
  where each note body is, appended with the pages after every batch, at most `MAX_NOTES`
  (16,384) records of 16 bytes searched 32 at a time, never held: a hint, as a note it lacks is
  read from the start of its file.
- Links (G3): the links of a page (`PageView::links`) are underlined at draw time, a link over
  two lines in two boxes (`Reader::page_links`), solid for a link in the book, dotted for one
  out of it. A tap on a link on a touch screen (`Reader::link_at`, after the references to
  notes) or a row of "Links on this page" in the book menu (`screens/links.rs`) follows it
  (`Reader::follow_link`): its target is found by a scan of the events of its file from a
  second source (`book::TargetScan`, in steps that stop for input, with a message, in a book of
  one file and on a small heap), at most `MAX_LINK_PLACES` (16) found targets kept, shown at
  once the next time; a target laid out already is shown at once, a later one lays the book out
  to it with the long work screen, a note opens its popup, a missing target or a link out of the
  book a notice (the address shown, not opened). The page left is kept to go back to (not for a
  target on the same page), `MAX_HISTORY` (4) pages, in memory only (closing the book, a
  restart, sleep or new settings forget them): Back on a touch screen and the menu row "Return"
  go back. On a small heap the layout stops, as for a note. A page keeps each of its URLs once,
  within `MAX_PAGE_URL_BYTES` (4 KiB).
- Tables (G5): the boxes of the cells of a page (`PageView::cells`, x, y, width, height and
  whether the rule at the top or the bottom is left out, nine bytes each) are drawn as thin
  frames under the lines, and the lines of a header row repeated on a page (`PageView::repeats`)
  are drawn but left out of the matches of a search and of the words of a bookmark. A search
  reads the table events as spaces, so a match does not run from one cell into the next.
- Search (G4): "Search in the book" in the book menu (`screens/search.rs`) takes a query on the
  keyboard of paperust-ui in its search layout (Latin and Cyrillic letters, digits) or one of the
  last `MAX_RECENT_QUERIES` (5, in memory only). `book::search` reads the events of a second
  source of the book (`SearchScan`) in steps that stop for input, through the folded matcher of
  paperust-text: runs joined into the text of the pages, every other event of the flow a space,
  note bodies and markers left out. A match keeps where it starts (`SourcePos`), how far into
  the book it is and a piece of text of at most 448 bytes (`Hits`); a search keeps
  `Limits::search_hits` matches (100 on Lite, 500 on Full) within `TEXT_PER_HIT` (128) bytes of
  text a match, both reserved with the first match of a batch and given back at its end, and goes
  on after them from where it stopped with the same source (on a small heap only while the screen
  of the search is on top; else opened again). A match chosen shows the page that holds it
  (`Reader::show_match`, laid out to first with the long work screen if needed; the page before
  for a match in the first piece of a word cut at its end), the page left
  kept for "Return"; the words of the matches on that page get a bar under their letters
  (`Reader::match_boxes`, from the words drawn, a match cut by the end of a line or of the page
  followed onto the next words) until the page changes. "Search results", "Next match" and
  "Previous match" are rows of the book menu while a search of the book is kept (`Ctx::search`).
  On a small heap the layout stops first, as for a note.
- Recent books: `MAX_RECENT` (20), a file of at most 64 KiB; bookmarks: `MAX_BOOKMARKS` (50) per
  book, labels of `MAX_BOOKMARK_LABEL_BYTES` (63), a file of at most 64 KiB; a position that does
  not parse, and in a file of the older form a page number above 1 000 000, is a damaged line.
- Reading statistics: `MAX_RECORDS` (64) books, paths of at most 1023 bytes, a file of at most
  192 KiB; a pause counts as reading for at most `MAX_IDLE_MS` (90 s).
- Wi-Fi: `MAX_NETWORKS` (8), names of `MAX_SSID_BYTES` (32), passwords of `MAX_PASSWORD_BYTES`
  (64), a file of at most 16 KiB; `MAX_SCANNED` (16) networks after a scan.
- Calibre password: `MAX_PASSWORD_BYTES` (64), a file of at most 1 KiB.
- Hyphenation pattern files (`/.config/paperust/hyphen/<language>.hyph`): read whole, at most
  32 KiB on the C3 and 1 MiB on the X4 Pro (`Limits::hyphen_file_bytes`), with
  `try_reserve_exact`, and on the C3 only when the largest free block holds the file and 96 KiB
  more, with a marker of the load on the card; the header, sizes, offsets, the checksum, the
  trie and the exceptions are checked by `PatternFile` of paperust-hyphen before use, and a
  file that fails any check is not used. Names come only from valid tags (2 to 8 ASCII
  lower-case letters), so a book's tag never reaches a path or `cache.txt` otherwise. At most
  one file kept on the C3 (let go when the book closes) and two on the X4 Pro; at most four
  languages recorded per book in `cache.txt`; a file over 4 MiB is named by its size and time
  without being hashed.
- Reader fonts: a family is a folder `/.config/paperust/fonts/<family>/` with `regular.epdfont`
  and an optional `bold.epdfont`, of `.epdfont` version 1 or 2 (the web file manager uploads
  them there); at most 64 families (`MAX_FONT_FAMILIES`), names of `MAX_FONT_NAME_BYTES` (31).
  A family is read in place, its glyphs as the pages need them, through one glyph cache of the
  board's `Limits::glyph_cache` (16 KiB on the C3, 32 KiB on the X4 Pro), its files kept open
  while a book is open or being opened and let go with the cache when none is (so the web
  server never replaces a face under an open file) (a storage of no platform files, the tests', reads font files of at most `MAX_FONT_BYTES`,
  4 MiB, whole); a file that is not a font falls back to the built-in font. When the file of the
  family in use stops reading (the card removed), the book opens again with the built-in font,
  as after a change of the font, and the family is tried again when the settings screen
  opens; `Shell::glyph_cache_stats` gives the counts of the cache (of the last one after the
  book closed), which the C3 logs when a book opens and closes. The list is read each time the
  settings screen opens, so a new family shows up there without a restart; new files of the
  family in use are read when the next book opens. The crate exports these constants so that the simulator's tests check the web
  server against them.
- Books folder: at most 255 bytes. 2048 save: at most 1 KiB.
- PapyriX import: a `settings.bin` of at most 16 KiB; a `wifi.bin` of at most 16 KiB, version 1,
  at most 8 networks, names of 1 to 32 bytes and passwords of at most 64 without NUL, anything
  else refuses the file; a `papyrix-import.txt` of at most 1 KiB.
- Wi-Fi and Calibre passwords are kept in base64 (not encryption, as the files say) and never
  go to the log: the `Debug` output of `NetRequest` and `CalibrePassword` leaves them out.
- Fuzz targets (`fuzz/`, `just fuzz` at the repository root): `book_txt`, `book_markdown`,
  `book_fb2`, `book_html` and `book_epub` write the input as a book file of that format, open it
  with `book::open` and lay it out with the paginator to its end in batches of five pages (at
  most 1000 pages), seeded with the test books of paperust-formats, the hostile ones among them;
  `book_fb2_images` and `book_epub_images` do the same with the pictures converted. A book laid
  out to its end must have its chapters on its pages or at its end (an FB2 section with no words
  at the end of the book starts one past its last page; the reader stays put for it).
  `book_pages` reads the page cache from damaged files (`fuzz_page_files`): a page file with
  parts of every kind or none, with the input appended or written over it, with the hashes of
  the records and the slots set right so that the input reaches the parsers behind them, or a
  single record; every page is loaded and its words walked, the starts searched, the parts
  before a resumed layout read, and a page appended and committed. `settings` reads the text of a
  `settings.txt`, writes it and reads it again: the same settings.
- `unsafe_code = "forbid"` for the whole workspace; there is no `unwrap` or `expect` outside the
  tests.

## Usage

```rust,ignore
use paperust_app::{Effect, Shell, Step};
use paperust_builtin_fonts as builtin;
use paperust_gfx::Renderer;
use paperust_platform::{Button, Framebuffer, InputEvent};

let mut renderer = Renderer::new(Framebuffer::new(800, 480));
for (id, family) in builtin::families() {
    renderer.insert_font(*id, family.clone());
}
// The card is mounted at /sdcard and reached through `std::fs`; the last argument is the footer
// of the library.
let storage = std::sync::Arc::new(paperust_hal::storage::StdStorage);
let mut shell = Shell::new(storage, "/sdcard", "Paperust");

/// Carries out the effects of a step in their order: the request to the radio, the frame, the
/// update. True if a frame was shown.
fn carry_out(shell: &mut Shell, renderer: &mut Renderer, effects: Vec<Effect>) -> bool {
    let mut shown = false;
    for effect in effects {
        match effect {
            // An answer of the radio goes back to the shell as a step of its own.
            Effect::Radio(request) => {
                if let Some(event) = radio(request) {
                    let answered = shell.step(renderer, Step::Net(event));
                    shown |= carry_out(shell, renderer, answered);
                }
            }
            // The platform sends the frame to the panel, or sleeps.
            Effect::Show(action) => {
                show(renderer, action);
                shown = true;
            }
            Effect::Update(image) => update(image),
        }
    }
    shown
}

let started = shell.step(&mut renderer, Step::Start { now_ms: now_ms() });
carry_out(&mut shell, &mut renderer, started);
loop {
    let event = InputEvent::Release { button: Button::Down, long: false };
    let effects = shell.step(&mut renderer, Step::Input { event, now_ms: now_ms() });
    carry_out(&mut shell, &mut renderer, effects);
    // Long work announced by the event goes on in steps while they show progress.
    loop {
        let effects = shell.step(&mut renderer, Step::Settle);
        if !carry_out(&mut shell, &mut renderer, effects) {
            break;
        }
    }
}
```

## Building and testing

This crate is part of the workspace of the [paperust](https://github.com/paperust/paperust)
repository. Run the checks at the repository root (see its
[Development setup](../../README.md#development-setup)):

```sh
nix develop -c just check   # cargo fmt --check, clippy -D warnings, tests of the whole workspace
cargo test -p paperust-app   # this crate only
```

The tests read the test-data directories set by the shared Cargo configuration
(`tools/siblings/config.toml`): the test books of paperust-formats (`PAPERUST_FORMATS_DIR`),
the test images of paperust-image (`PAPERUST_IMAGE_DIR`) and the pattern files of
paperust-hyphen (`PAPERUST_HYPHEN_DIR`, `patterns/*.hyph`). They also load the faces of
[paperust-builtin-fonts](../paperust-builtin-fonts) as fonts from the card, and the page tests
measure with its small reader face.

## Test data

| Golden | Produced by | Compared in |
| --- | --- | --- |
| `testdata/papyrix/settings.bin` | the serialization code of the PapyriX settings, built against the mocks of its unit tests: a version 19 file | the tests of `src/import.rs` |
| `testdata/papyrix/settings-v7.bin` | the same program: a version 7 settings file, written field by field | the tests of `src/import.rs` |
| `testdata/settings/*.txt` | by hand: settings files as a release writes them, as an early release wrote them, edited by hand with unknown keys and garbage values, and not UTF-8 | the tests of `src/settings.rs` |
| `testdata/settings/unversioned/*.txt` | the release before the typed settings (dd92e4a): what it wrote back for each sample above, and for the PapyriX import of `testdata/papyrix` | the tests of `src/settings.rs` and `src/import.rs`: the same values, written after `v=1` |
| `testdata/pages/*.txt` | the parsers of paperust-formats and the paginator of paperust-layout, with the small reader face and hyphenation on: the pages of the reference books, one line per text line and a marker per page (`just bless`) | `tests/txt.rs`, `markdown.rs`, `fb2.rs`, `html.rs`, `epub.rs` |

The page tests in `tests/` open the books of paperust-formats through `book::open`, as the reader
does: the books of `testdata/books` (also inside archives) and the generated books of
`tests/corpus/mod.rs` of paperust-formats, which they include. They compare the pages of the
reference books with the snapshots above, line by line, and keep a digest of every batch of
every book in several layouts (with and without pictures) and batch sizes: the pages byte for
byte in their debug form, the result, the progress and the chapters (`tests/txt.rs`,
`markdown.rs`, `fb2.rs`, `html_digests.rs`). The digests are those each format gave when it
moved onto the document events, after a differential test against its old page filler (see
`docs/DOC_IR.md`); they moved here from paperust-formats unchanged when the formats stopped
laying out pages, and are not blessed. `tests/hostile.rs` lays out every hostile book of
paperust-formats in batches of five pages, each within 60 s; `tests/epub.rs` and `tests/fb2.rs`
also check the pictures, their files and the chapters. `tests/epub_parts.rs` lays out every
EPUB book of the corpus in three layouts, then again from its documents (`book::open_at`, each
of a short book, a sample of a long one), and checks that the pages from there on and the
chapters are those of the whole layout. `tests/cover.rs` makes covers and
thumbnails of generated EPUB and FB2 books and compares them with what paperust-image converts
of the image that should be found, and checks the marks and a stop at any point.

The import tests put the settings file and hand-built `wifi.bin` files on a card in a temporary
folder, run the import and check what it wrote; a scripted shell test answers the erase question
with Yes, No and a tap. The other tests are unit tests in `src/`; they build their cards in temporary
folders and read the data of the sibling repositories through the directories above.
`src/storage_tests.rs` writes every durable file the reader keeps on a card in memory
(`paperust_hal::storage::MemoryStorage`) that fails each operation in turn and loses its power
before each one: what reads back is the old content or the new one, and the next write works.

The goldens of `testdata/papyrix` and `testdata/settings` are frozen: they were made once by a C++ oracle on the code of
[PapyriX](https://github.com/bigbag/papyrix-reader) (its program is in the history of the former
`paperust-app` repository) and are now the project's own snapshots, with no generator in
the tree (architecture review, D2). A change that alters the output updates them on purpose.

## Paperust dependencies

In this repository: [paperust-builtin-fonts](../paperust-builtin-fonts) (also the font of the page
tests),
[paperust-gfx](../paperust-gfx), [paperust-hal](../paperust-hal) (`RefreshMode`, `Storage`),
[paperust-platform](../paperust-platform), [paperust-ui](../paperust-ui). Libraries of their own repositories:
[paperust-doc](https://github.com/paperust/paperust-doc) (the image sink),
[paperust-fonts](https://github.com/paperust/paperust-fonts),
[paperust-formats](https://github.com/paperust/paperust-formats),
[paperust-hyphen](https://github.com/paperust/paperust-hyphen) (the pattern files),
[paperust-image](https://github.com/paperust/paperust-image),
[paperust-layout](https://github.com/paperust/paperust-layout).

Used by [paperust-runtime](../paperust-runtime), the firmware (`firmware/paperust-fw`) and the
simulator (`bins/paperust-sim`).

## Documentation

- [Architecture: repositories](https://paperust-site.paperust.workers.dev/developers/architecture/#repositories)
- [Architecture: the application](https://paperust-site.paperust.workers.dev/developers/architecture/#the-application)
- [Architecture: data on the card](https://paperust-site.paperust.workers.dev/developers/architecture/#data-on-the-card)
- [Features](https://paperust-site.paperust.workers.dev/features/)
- [Screen map](https://paperust-site.paperust.workers.dev/interface/screen-map/)
- [Settings](https://paperust-site.paperust.workers.dev/guides/settings/)
- [Switching from PapyriX](https://paperust-site.paperust.workers.dev/guides/migrating/)
- [Simulator](https://paperust-site.paperust.workers.dev/developers/simulator/)

## License

Licensed under either of [Apache License, Version 2.0](../../LICENSE-APACHE) or
[MIT license](../../LICENSE-MIT) at your option. It contains code derived from PapyriX
(https://github.com/bigbag/papyrix-reader, MIT, Copyright (c) 2026 Pavel Liashkov); see
[NOTICE](../../NOTICE).
