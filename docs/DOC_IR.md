# The document IR: paperust-doc and the Paginator

Design of decision D4 of the [architecture review](ARCHITECTURE_REVIEW.md#d4-a-document-ir-between-the-parsers-and-layout)
and the plan of stage 3, step 1. Status (2026-12-18): the crate `paperust-doc` and the `Paginator`
exist, and every format is on them (plain text, Markdown, FB2, HTML/EPUB), with the same pages as
before (except where the old pages depended on where a batch ended; see page-cache
compatibility). The dependencies point the target way: `open` of paperust-formats returns the
events and the rules of a format, and paperust-app pairs them with the paginator, the image sink
and the chapters of the table of contents; formats depends on doc and text only and is checked
on its own. What is left of D4 is layout's own dependency on fonts and hyphen (`FontMeasure`
over the `Shaper` of B7, and the `Hyphenator`). D5 followed (stage 3, step 2): the pages, the reading place and the
bookmarks have their `SourcePos` (see "The position, stored").

## Why

The page filling existed four times: `formats/src/html/chapter.rs` (`add_line`, `add_image`,
`layout_block`, now gone), `formats/src/fb2.rs` (`add_line`, `layout_block`, `add_vertical_spacing`, now gone),
`formats/src/markdown/mod.rs` (`run_layout`, the queue of pending blocks, now gone) and
`layout/src/plain_text.rs` (`PageBuilder`, now gone). Each has its own `next_y`, its own picture
placement and its own `pending_*` state for the batch that stops in the middle of a block. Widows
and orphans, larger headings, footnotes or tables would each have to be built four times, and a
parser cannot be tested or fuzzed without fonts.

The target separates the two halves:

```text
                 events (paperust-doc)
  parser ───────────────────────────────▶ Paginator ──▶ Page ──▶ PageStore (app)
 (formats)    BlockStart Run Image ...    (layout)
     │                                       │
     ▼ ImageSink (doc trait, app impl)       ▼ TextMeasure, later Shaper + Hyphenate (layout traits)
  paperust-image                          paperust-fonts, paperust-hyphen (wired by the app)
```

- `paperust-doc` has no dependencies. It defines the events, the position type and the
  `EventSource` and `ImageSink` traits.
- formats depends on doc and text (and on crates.io for zip and XML), not on layout, fonts,
  hyphen or image (D1). `open` returns an `OpenBook`: the events of the book as a
  `Box<dyn BookEvents>` (an `EventSource` that also takes the em size for CSS, says where the
  chapters come from, `Chapters::Events` or the EPUB table of contents, and whether the book is
  broken) and the `Rules` of its format (its `LongBlocks` rule and whether it needs the HTML
  rules), which formats defines itself so that doc stays as it is. The image sink comes from the
  caller. Its limits are its own (`MAX_TOC_ENTRIES`, the FB2 binaries, the Markdown titles); the
  FB2 `<lang>` is a `Language` event as the book gives it; the cover search hands each image it
  finds to the caller's converter (`find_cover`).
- the app (`crates/paperust-app/src/book`) wires them: `book::open` pairs the events with
  `Paginated`, maps the rules to the paginator's options, builds the `PageImages` sink over
  paperust-image with the page size and names the picture files, and keeps the chapters of an
  EPUB table of contents (`TocChapters`, formerly `HtmlBook` of formats). `RenderConfig` and its
  cache key are the app's; the paginator takes the `LayoutSettings` it lays out by. The covers
  and thumbnails (`book::cover`) are made there from what `find_cover` finds.
- layout depends on doc. It keeps `TextMeasure`, which its `FontMeasure` implements with the
  `Shaper` of paperust-fonts (B7), and the `Hyphenator` of paperust-hyphen, so it still depends
  on fonts and hyphen; moving `FontMeasure` to the app and a `Hyphenate` trait for the latter
  would leave layout with neither, which nothing needs yet.

## The events

```rust
pub enum Event<'a> {
    Language(&'a str),                       // BCP 47 tag of the text that follows
    Direction(Direction),                    // Ltr or Rtl: the open block and every later one
    BlockStart(Block),                       // Block { role: Role, align: Align, insets: Insets }
    Run { text: &'a [u8], style: InlineStyle, glue: bool },   // at most MAX_RUN_BYTES (256)
    LineBreak,                               // a new line of the open block
    SpaceBelow(u16),                         // the bottom inset of the open block, from now on
    SoftBreak,                               // a line of the source ends inside the open block
    Image(Image),                            // Image { handle: ImageHandle(u64), width, height }
    Anchor(&'a str),                         // a link or table-of-contents target
    Chapter(&'a str),                        // the open block starts a chapter of this title
    ChapterStart,                            // a chapter starts here, titled by the next title
    TitleStart, TitleEnd,                    // the runs between them name the last chapter
    EmptyLine,                               // the next line starts one line lower
    Marker { text: &'a [u8], style: InlineStyle },   // one word made for markup: `[Image]`
    PageBreak,
    BlockEnd,
    NoteRef { spine: u16, id: &'a str },     // the word before refers to the note `id` of file `spine`
    NoteStart(&'a str), NoteEnd,             // a note body; in the flow back to back, its text left out
    LinkStart(Link<'a>), LinkEnd, Target(&'a str),   // links and their targets (G3)
    TableStart, RowStart,                    // a table and its rows (G5)
    CellStart(Cell), CellEnd, RowEnd, TableEnd,   // Cell { colspan: u16, rowspan: u16, header: bool }
}
pub struct Located<'a> { pub pos: SourcePos, pub event: Event<'a> }
```

Rules:

- **Blocks do not nest.** All four fillers are flat today: a list item, a quote, a heading is one
  block, and an element that opens inside another ends the outer block first. The paginator
  closes an open block when the next opens. Nesting comes back only as style: `Block` carries
  `Insets { top, bottom, left, right }` in pixels, the margins and paddings of the HTML elements
  around it added up by the source (the horizontal ones at most two line heights per block, the
  vertical ones four, as the old filler capped them). The paginator puts `top` above the first
  line, lays the lines out between `left` and `right`, and puts `bottom` below the last line,
  before the paragraph spacing. **`SpaceBelow`** updates `bottom` as elements that end inside the
  open block add theirs (the largest bottom margin and the sum of the bottom paddings).
  `Block::indent` is the block's own first-line indent in pixels (CSS `text-indent`; `None` is
  the reader's setting), and `Block::break_before` starts a page before the block unless the
  page is empty, without ending a part (CSS page breaks, B6).
- **`Role`** (`Paragraph`, `Heading(level)`, `ListItem`, `Quote`, `Preformatted`) says what a
  block is, so that the paginator, not each parser, decides spacing, size steps (B5) and
  keep-with-next. **`Align::Default`** is the reader's paragraph setting; CSS and Markdown give
  the others.
- **`Preformatted`** text (HTML `<pre>`, Markdown code fences) is a run per source line (or
  glued runs, when the line is long or changes style) followed by `LineBreak`; the spaces it
  keeps are U+00A0, which separates no words, so a line breaks only where it is too wide.
- **A run's words are separated by U+0020, and the end of a run ends its last word unless the
  next run has `glue`.** `glue` marks a run whose first word continues the last word of the run
  before, as in `<b>bold</b>er`. The paginator does not follow it yet: it starts a new word, as
  every filler does today (HTML ends a word when the style changes inside it, and Markdown's
  `**a**b` was two words before the events too, so its pages need no `glue`; FB2 sets it where a
  style tag splits a word, and its old filler split the word there too). When layout
  learns words of mixed style, it follows `glue`; no source changes.
- **A run is at most `MAX_RUN_BYTES` (256) bytes.** A source cuts longer text into runs at
  character boundaries (except FB2, which keeps its old filler's cut of a word after 200 bytes,
  inside a character if one is there: layout decodes the pieces leniently, as it drew them before;
  fixing it changes pages and goes with a version bump), at a space when it can, and tags each piece with its own position, so
  that the page of any word is found by a binary search over the positions of the pages (D5).
  It also bounds the paginator's copy of a run. The paginator checks the size in debug builds;
  plain text emits one word of about 100 bytes per run.
- **`LineBreak`** starts a new line of the open block without the space between blocks (HTML
  `<br>`, FB2 `<v>` lines, preformatted lines). The paginator lays out the block so far and goes
  on in a fresh piece, as a block that reaches 512 words does.
- **`SoftBreak`** ends a line of the source: inside a block it separates words as a space does
  and changes nothing else, except for a paginator with `LongBlocks::KeepLastLine`, which lays
  out a block of 512 words or more there by its complete lines (Markdown). Outside a block, or
  in one without words, it means nothing. Markdown ends every line with one, also a line whose
  words it drops, and the paginator polls `should_abort` once per 20 of them (as the old filler
  polled per 20 lines), besides once per 1024 events.
- **`Chapter`** makes the open block the start of a chapter, for `sections()`: the chapter is on
  the page of the block's first line, so the event may come after the block's words (a Markdown
  header's title is complete only at its end); a block without lines starts none. The title is
  at most `MAX_RUN_BYTES`, and the paginator keeps at most `MAX_SECTIONS` chapters.
- **`ChapterStart`** is a chapter that is a part of the document rather than a heading (an FB2
  `<section>`): it starts at that point of the flow, on the page being filled or, when the next
  event is a `PageBreak`, on the page that break opens; a chapter that starts on the page of the
  last one is the same chapter (nested sections that start together). Its title is empty until
  **`TitleStart` … `TitleEnd`** name it: the words of the runs between them, while the last
  chapter has no title, as far as `MAX_RUN_BYTES` holds them. Blocks open and close inside a title
  as anywhere else.
- **`EmptyLine`** is the vertical space of FB2 (`<empty-line/>`, the end of a title, the edges of a
  poem, a cite, an epigraph): the words of the open block so far are laid out, as at a
  `LineBreak`, and `y` moves one line down; the block goes on in a fresh piece.
- **`Marker`** is one word that a source makes instead of taking it from the text (the
  `[Image: alt]` placeholder of a picture that cannot be shown): one word whatever it holds,
  spaces included, at most `MAX_RUN_BYTES`, and not counted by `LongBlocks::MovingMark`.
- **`Image`** is placed by the paginator, as the old fillers placed it (`add_image` of
  `chapter.rs`, `place_pending_picture` of `fb2.rs`): the open block is laid out first; a picture
  taller than half the page starts a page of its own (unless the page is empty) and ends it, centred
  vertically when it starts the page; one that does not fit below the text goes to the next page;
  it is centred horizontally and followed by a line of space. `Paginated::with_image_names` turns
  the handle into the file name the page stores.
- **Run text is NFC; the source normalizes it.** It is bytes that should be UTF-8: plain text
  in UTF-8 passes broken bytes through as today, and layout decodes leniently. B10 (validate
  once, then `&str`) turns `text` into `&str`; that changes pages for broken input and goes with
  a version bump.
- **`Anchor`** is emitted only for ids that something in the book refers to (a link, the table
  of contents), so a book of many ids costs nothing. Ids are unique within one file only:
  consumers key an anchor on `(spine, id)`.
- **`Direction`** applies to the open block as a whole and to every later block, because that is
  what plain text and Markdown do: the first Arabic word turns the rest of the file, including
  the lines of its paragraph not laid out yet. HTML's `dir` attribute maps onto it by emitting
  `Direction` at each block whose direction differs.
- **A table is `TableStart`, rows (`RowStart` … `RowEnd`) of cells (`CellStart(Cell)` …
  `CellEnd`), `TableEnd`** (G5). A cell holds runs, markers, line breaks, links and references
  to notes only: no block opens inside a table, a paragraph of a cell is a `LineBreak`, a picture
  its placeholder, and tables do not nest (the source makes an inner table lines and words of its
  cell). `Cell` has its `colspan` and `rowspan`, at least 1, and whether it is a header. A caption
  is a block before the table. The paginator takes a table event outside a table, or a picture
  inside one, without harm.
- **`Language`** is the language of the text that follows, until the next one, when the
  source knows or guesses it. It may come at any point. The paginator uses it for the
  hyphenation patterns of the words laid out after it, only when hyphenation is on in
  `LayoutSettings`: the built-in patterns of paperust-hyphen, or for another language the
  pattern file the caller gives (`Paginator::with_pattern_files`, G9), or none.

`Chapter` came with Markdown; `ChapterStart`, the titles, `EmptyLine`, `Marker` and the pictures
with FB2; the insets and `SpaceBelow` with HTML/EPUB, whose headings (`with_header_sections`, a
whole `.html` file) use `Chapter` with `TitleStart` and `TitleEnd`, and whose spine items end
with a `PageBreak`. The chapters of an EPUB book are not events: they are the entries of its
table of contents, which `TocChapters` of the app (formerly `HtmlBook`) turns into sections with
the pages the paginator binds to their anchors. The crate is unpublished until stage 3 ends, so
new variants cost nothing yet.

## The position

```rust
pub struct SourcePos { pub spine: u16, pub byte: u32 }   // ordered by spine, then byte
```

It is the `SourcePos` of D5, so that D5 needed no new type: every event is tagged with one, and
D5 stores it (below).

- `spine` is the file of the book in reading order: the spine index of an EPUB, 0 for a book of
  one file.
- `byte` is an offset in the parser's decoded input stream of that file: after decompression (a
  ZIP entry, the XHTML of an EPUB), transcoding to UTF-8 and whatever normalization the parser
  applies. Each parser documents its stream. Plain text: the file in UTF-8, without the byte
  order mark and carriage returns, each word in NFC; for a UTF-8 file without those, the file
  offsets. Markdown: the same stream (the file in UTF-8 without the byte order mark and carriage
  returns, line feeds counted), with offsets taken before NFC; a marker run (a bullet, `[Code:`)
  is tagged with the markup it stands for. FB2: the file or archive entry transcoded to UTF-8
  (from Windows-1251 and the other encodings its declaration names) without the byte order mark,
  as the XML reader reads it; a run at the first byte of its word (a reference such as `&amp;` at
  its `&`, a word of a CDATA section at its own bytes, as other text), other events at their markup (a `TitleStart`
  at the word before it, when a word right before `<title>` belongs to the title). An offset in
  the decoded stream lets every parser say
  exactly where a word is in what it reads, whatever the encoding, and a cut piece of a run
  starts right after the piece before.
- Positions are deterministic for a given `PARSER_VERSION` of paperust-formats: the same file
  gives the same positions, independent of fonts, the screen, batch sizes or the parser's
  buffers. A change of a parser's decoded stream bumps `PARSER_VERSION`, and its page caches are
  laid out again. Saved positions do not store the version yet (decided with D5): a saved place
  without a `parser=` key is of version 1. A bump that moves the stream adds that key to the
  places saved from then on and converts the older ones itself; one that does not takes them as
  they are: a position finds the page that holds that offset of the new stream, the same place
  as far as the stream did not move.
- A `Run` is tagged with its first byte (plain text: the first byte of the word or of the cut
  piece). Other events are tagged with the markup that makes them (plain text: `BlockEnd` at the
  line break of the blank line, or the end of the stream). Positions never go backwards within a
  source.
- `u32` covers every stream the reader decodes: FAT32 caps a file at 4 GiB minus one byte, and
  an unpacked text is limited to 64 MiB. `SourcePos::at_offset` saturates.

## Text ownership and memory

`EventSource::next_event(&mut self) -> io::Result<Option<Located<'_>>>` lends the event: its text
borrows the source's own buffer until the next pull. It is a lending iterator without generic
associated types, and works behind `&mut dyn EventSource`.

- **Source side, zero copy.** A source decodes into one buffer it reuses. `TextSource` keeps its
  4 KiB read chunk (freed when paused, as `PlainTextParser` freed it at the end of a batch) and
  the word being read (about 100 bytes: a word is cut once it is longer), which it lends as the
  run and clears at the next pull; the at most four events one byte makes wait in a fixed ring.
  No event allocates.
- **Paginator side, one copy.** The paginator copies the text of a run once, into one buffer of
  at most `MAX_RUN_BYTES`, and feeds its words from there into the block (`ParsedText` owns its
  words, as before: they must survive the end of a batch), until the run ends or the block is
  full; the rest of the run waits for the next step. A run of one word, as plain text gives,
  moves into the block as it is. It never keeps borrowed text and never turns a run into a step
  per word. A block whose lines are all placed frees its word queue at the end of a batch.
- **Bounds.** The paginator holds the page being filled, one block of at most
  `MAX_WORDS_PER_BLOCK` (512) words, one run of at most 256 bytes with the place of its next
  word, and a queue of at most 8 steps (both checked in debug builds). Parsers whose text comes
  in longer pieces (HTML text nodes, cut at 32 KiB by the normalizer today) cut them into runs
  of 256 bytes.

Measured with the plain text scenarios of `just heap` (a 1.1 MB novel, opened cold and warm),
massif with an exact peak, before and after the change (KiB of the reader's heap):

| | X3 cold | X3 warm | X4 cold | X4 warm |
| --- | --- | --- | --- | --- |
| `PlainTextParser`, three runs | 138.1–139.8 | 125.8 | 130.8–131.8 | 116.7 |
| `TextSource` and `Paginator` | 139.9 | 126.6 | 131.1 | 116.5 |

The peaks of the reader's heap are those of the sampled snapshots, so they move by up to 2 KiB
between runs of the same build: the cold scenarios lay out in idle time, and the snapshot that
catches the line breaking of a long paragraph decides the figure. The first measurement of this
change showed the X4 cold peak 0.7 KiB above the old parser's, the same sampling noise. Exact
is the heap at each frame the simulator draws, where the reader rests between batches: the same
before and after, plus 0.2 to 0.3 KiB, the larger parser struct (`Paginated<TextSource>` keeps
the source's place, its word buffer and the language it lends, which the old parser kept on the
stack of one batch). Two differences the frames showed were fixed before the change was
committed: a second word buffer in the source and an emptied block kept until the next batch
(4 KiB of word queue).

The firmware images grow by about 2 KiB (the X4 Pro image from 4,649,024 to 4,651,104 bytes,
the C3 one from 4,682,240 to 4,684,032).

`MarkdownSource` reads a line at a time into one buffer (lines are cut at 64 KiB, as before) and
tokenizes it as the events are pulled: the tokenizer keeps offsets into the line, not the line,
and its tokens wait in a fixed queue of 8, the events in another. A read error leaves the source
where it was (the paginator stops the batch, a later one goes on); a line left in the middle that
does not take the same bytes and length when read again is an error, as the tokenizer's offsets
would not fit it. A word is copied once, into the buffer it is lent from. At a pause it closes the
file and frees the line; a line left in the middle is read again from its offset at the next pull.
The old filler kept a queue of pending blocks, each a `ParsedText`, between batches; the paginator
keeps the one open block.

Measured with the Markdown scenarios of `just heap` (the same novel as a 1.1 MB Markdown file,
a header per chapter and a bold word every fifth paragraph), massif (KiB of the reader's heap):

| | X3 cold | X3 warm | X4 cold | X4 warm |
| --- | --- | --- | --- | --- |
| `MarkdownParser` | 149.7 | 134.7 | 142.9 | 125.9 |
| `MarkdownSource` and `Paginator`, two runs | 145.0–146.5 | 134.7 | 135.7–136.0 | 125.9 |

The cold peak is lower: at the peak the old filler held 10 KiB of its own, the new source 4 KiB (its
read buffer). The heap at each frame the simulator draws (counted exactly with an allocator) is the
same as before at every frame but one: the first page of the book while the rest is laid out in idle
time, 328 bytes more, the parser struct (`Paginated<MarkdownSource>` is 808 bytes, the old parser
168 bytes and its pending block). It was 552 bytes more before the tokenizer kept its spans, its
queued token offsets and its search marks in 32 bits (its place in the line stays a `usize`), the
queues counted in bytes and the list number had its own four bytes. Plain text shows 56 bytes more
at that frame, the fields the paginator gained for chapters and long blocks. The C3 firmware image
grows by 832 bytes (4,684,032 to 4,684,864).

`Fb2Source` keeps the state machine of the old filler (open elements, styles, the title and
section flags, the word being read) and turns what the filler laid out into events. Its XML
reader keeps the file open between batches, as the filler did, since an archive entry cannot be
sought in; a pause frees the markup buffer unless a text is left in the middle. The word being
read is lent as the run (cut at 200 bytes, as before), a placeholder from the markup buffer, and
the at most 8 events one piece of markup makes wait in a fixed queue. A read error or broken
markup leaves the source where it was: the next pull opens the book again and skips to the end of
the last markup read, so a book that got shorter is an error at every pull, and broken markup fails
again where it is. `should_abort` is polled once per 256 elements and texts, as often as the old
filler polled it, once per 64 KiB of a skipped element (a binary of megabytes; the old filler
read it without a poll), and before, during and after a picture is converted.

Measured with the FB2 scenarios of `just heap`, which this change adds (the same novel as a
1.2 MB FB2 book of 40 titled sections and a bold word every fifth paragraph, opened cold and warm,
`images.fb2` with pictures) and the reference FB2 it had, massif (KiB of the reader's heap, `main`
and this change built and measured one after the other):

| | X3 cold | X3 warm | X4 cold | X4 warm | X3 pictures | X4 pictures | X3 reference | X4 reference |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Fb2Parser` | 153.7 | 134.4 | 146.6 | 125.8 | 196.8 | 187.8 | 128.3 | 120.4 |
| `Fb2Source` and `Paginator` | 155.1 | 134.4 | 148.0 | 125.8 | 197.3 | 188.2 | 128.7 | 121.6 |

The peaks are made of the same allocations (the 8 KiB markup buffer, the 4 KiB decoder, the block
being laid out, the converter for pictures); the cold and reference figures move by up to 2 KiB
with the sampling, as above (in the same two runs the EPUB novel, whose code did not change,
moved by +1.9 and −6.3 KiB). Exact is the heap at each frame the simulator draws (counted with an
allocator, every scenario above and the plain text, Markdown and EPUB ones): equal to `main` at
every frame but one, the first page of an FB2 book while the rest is laid out in idle time, 398
bytes more (68 to 196 with pictures; measured again after the review fixes), mostly the larger parser struct (`Paginated<Fb2Source>` is 904
bytes in the 64-bit simulator, the old parser 712). It was 606 bytes more before the source lent
the word it reads instead of copying it, kept a placeholder in the markup buffer, held its event queue in two arrays of 8 and kept its
language as bytes, and before the paginator kept its step queue inline and its picture and mark
in fewer bytes; plain text and Markdown now equal `main` at every frame (they were 56 bytes
above). The C3 firmware image grows by 5,024 bytes (4,685,488 to 4,690,512, both built on the
same day): about 1.6 KiB the paginator's new events and picture placement, 1.5 KiB more in the
FB2 source than in the filler, the rest inlining in the HTML filler. Three things were cut on the
way: formatting the errors of the XML reader (10 KiB; errors carry their kind only), a
`dyn io::Write` over a `BufWriter<File>` for the picture bytes (1.5 KiB; they go to a callback),
and `#[inline(never)]` on the conversion of the image cache was tried and dropped (48 bytes).

The HTML/EPUB source (`HtmlSource`, `html/source.rs`) is a port of the chapter filler's element
handling. It keeps the document open between batches, lends the word it reads as the run (cut at
200 bytes at a character boundary) and a placeholder from its own buffer, and holds the at most 7
events one step makes in a fixed queue of 10, with the one block and the one picture a step can
make beside it. A pause frees the markup buffer, keeping only the rest of a text a batch stopped
in; the end of a document frees its stacks of boxes, lists and open elements, and the end of the
book the buffers of the word. A read error leaves the source where it was: the next pull opens the
document again and skips to the end of the last markup read; a document missing or damaged in
the archive has no events, as before, and one that got shorter ends where it was read. Only a
document missing from the archive or damaged is lost; an archive that cannot be opened or read
(the card) is an error the next pull tries again, so no cache is marked complete without it.
`should_abort` is polled once per 256 elements and texts (as the old filler polled it), after
each 4 KiB of skipped text and each 64 KiB piece of it, and before, during and after a picture is
converted. The paginator's HTML rules add the anchors waiting for their page (at most 32), the
anchors bound (only the ids the table of contents points at, at most 65,535 per document, each
kept as a 64-bit hash of its id with its page), the first page of each document once a second
one comes, and the lines past the page limit of one block (its mark plus one text piece of at most
one window). The source keeps the archive of an EPUB book open for the pictures of a document
until the batch or the document ends, and a picture path of at most 1 KiB (a longer one names no
entry: its picture is broken).

Measured with the EPUB scenarios of `just heap` (the novel, 40 chapters of about 25 KB of XHTML
in a 181 KB EPUB, cold and warm, and `images.epub`), massif, KiB of the reader's heap, `main` and
this change built and measured one after the other:

| | X3 cold | X3 warm | X4 cold | X4 warm | X3 pictures | X4 pictures |
| --- | --- | --- | --- | --- | --- | --- |
| `EpubParser` | 215.1 | 134.3 | 203.8 | 125.8 | 242.9 | 234.6 |
| `HtmlSource` and `Paginator` | 212.2 | 134.3 | 207.3 | 125.8 | 241.7 | 233.4 |

The cold peaks are made of the same allocations (the frame buffer, the inflate buffers of the zip
entry, the pages of the batch, the parser) and move by up to 3.5 KiB with the sampling: in the
same two runs the Markdown and plain text figures, whose code did not change, moved by up to 1.8
KiB. Exact are two other measurements. The heap at each frame the simulator draws (counted with
an allocator; 320 frames of `images.epub`, `reference.epub`, `reference.html`, the novel and the
golden trace's `long.epub` on the X3 and the X4, opened cold, warm and paged through with
restarts) is at most `main`'s at every frame, and below it at 64 (by up to 4.6 KB, while the rest
of a book is laid out in idle time). The heap of the parser alone, live after each batch and its
peak within it (122 batches of the same books, the reader's batch sizes, with and without
pictures), is at most `main`'s peak for every book (`long.epub` 133.6 KB for 137.0, the novel
99.6 for 100.1); in single batches it is above by up to 213 bytes (peak) and 166 bytes (live),
and `reference.html` peaks 119 bytes higher. The C3 firmware image grows by 5,584 bytes
(4,690,512 to 4,696,096): the paginator's HTML rules and the source against the old filler; the
deleted filler was no longer linked.

## Resumability

### Between batches

`Paginator::paginate(source, measure, on_page, max_pages, should_abort)` pulls events until
`max_pages` pages are out or the document ends. The work of an event becomes steps:
`Open(block)`, `Restyle` (the open block, with no words waiting, takes the style and insets of
the next block start and goes on: the HTML rules), `Words` (the words of the run copy into the
block, until the block is full), `Marker` (the run as one word), `Drain` (lay out every word of
the open block), `Keep` (lay out its complete lines; the last one waits for more words:
`LongBlocks::KeepLastLine`), `Continue` (go on with the paragraph in a fresh `ParsedText`),
`Spacing`, `Gap`, `Picture`, `Close`, `PageBreak`, `Finish`. When the page limit stops `Drain`, the
step stays at the front of the queue; the next batch begins with it. With the HTML rules the line
breaking of the block runs to its end first and the lines past the limit wait in the paginator,
as the old HTML filler's pages otherwise depended on where the batch ended. The next event is pulled
only when the queue is empty. So the state between batches is: the page being filled and its
`y`, the open block (its `ParsedText` keeps exactly the words not on a page yet, as today), the
rest of the last run, the queue, and the source's own place. This replaces every `pending_*`
field of the four fillers.

The source is paused at the end of every batch (`EventSource::pause`): it may close its file and
free buffers; the next pull reopens and seeks. `TextSource` and `MarkdownSource` do, so a book
costs no open file handle between batches on the device.

A failing source or `should_abort` returns false with the queue and the source where they were;
a later call goes on (tested in `paperust-layout/tests/paginator.rs`). The error of the source is
kept: `Paginator::last_error` (and `Paginated::last_error`) returns it until the next batch, so
the app can tell a read error from an abort. A source that stopped for `should_abort` (an error of
kind `Interrupted`, below) leaves none.

`EventSource::next_event_or_abort(should_abort)` is the pull of a paginator that can be asked to
stop: a source whose next event can take long (a picture converted through the sink, a long
stretch of markup that makes no event, such as the notes after the first `<body>` of an FB2 book)
polls it and returns an error of kind `Interrupted`, staying where it was. The default ignores it.

### The position, stored (D5)

Built 2026-12-18. The paginator gives each word a position: its run's position plus its byte
offset in the run's text, never before the word before it (a run whose text is longer than its
place in the stream, as after an entity, cannot make words go back); a CJK character split out of
a word gets its own offset, and the pieces of a hyphenated or split word keep the word's. A
picture has its event's position, never before the last word or CJK character before it either.
The position does not depend on the settings, and neither does it of a `Marker` (its event's).
From them:

- `Page::start` is the position of the page's first word or picture (a page that starts with
  the end of a hyphenated word: that word's), never before the start of the page before; a page
  without either (an empty part of an EPUB) starts at the last event taken. The page that holds
  a position in any layout is the last one that starts at or before it, the first page if none
  does. Pages can start at the same position (the pieces of a word split over more than one
  page): a place saved on any of them reopens on the last.
- Chapters, anchors and part starts stay pages (`Section { page, title }`, `anchor_page`,
  `part_start`): the table of contents and the chapter jumps go by the pages of the current
  layout, which the layout finds again, so nothing reads a position of theirs yet. Keeping one
  cost 8 bytes per chapter of the list the reader holds (a `Section` is 16 bytes on riscv32,
  24 with it, for up to `MAX_SECTIONS` = 1000 chapters) and holding each chapter back until its
  first word was placed. Search can add them when it reads them; notes (G1, below) keep the
  position of each note body in an index of their own, beside the pages.
- The page cache of the app (`page_store`, format 2; format 4 since page cache v2, below) stores
  the start in each record (six bytes, read alone for a binary search, not kept in memory; a
  record too short to hold one is dropped with what follows, as a torn one); `position.txt` is `pos=spine:byte`, the start of the
  current page; `bookmarks.txt` has a line `positions` (a file that lost it is still read when
  its first line is a bookmark), then `spine:byte<TAB>label`. Opening a book lays it out until
  the last page laid out starts after the saved position (or the book ends), then shows the page
  that holds it; a bookmark finds its page the same way. The word indexes of `TextLine` (counted
  inside one block) are gone.
- Saved places of the form before (a page with the chapter and the distance into it; bookmarks
  of pages with their first words) are converted once: the place when such a book opens, the
  bookmarks when the book menu first lists them, so that opening does not lay the book out as
  far as its last bookmark. A page is exact if the cached pages were laid out with the current
  settings, since the pages did not change, otherwise found by the distance into the chapter,
  and for a bookmark then by its words on the pages near it (the fuzzy search, kept only for
  this). Whether the cached pages were of the current settings is read from `cache.txt` before
  the old page cache (format 1) is laid out again, which rewrites it; `position.txt` keeps the
  answer as `guess=1` before that, so an open cut short (or a failed write of the converted
  place) converts the same way the next time. The start of the page found is saved.

### Page cache v2: parts, and the start of a file as a checkpoint (B3, B4)

Built 2026-12-18 (stage 3, step 3, slices a and b). The page cache of the app is one
append-only file, `pages.bin`, of parts: the pages of one file of the source
(`SourcePos::spine`), so one part for a plain book and one per EPUB document (spine item).
Format 8 (`page_store::FORMAT_VERSION`; format 5 came with the sizes of G6, 6 with the
references to notes of G1, 7 with the links of G3, 8 with the tables of G5):

- a 1024-byte header: the key (magic `PRPG`, format, book format, `LAYOUT_VERSION`,
  `PARSER_VERSION`, a 64-bit key of the layout settings and the font from
  `RenderConfig::cache_key` over explicit fields, a 64-bit fingerprint of the book file) and two
  16-byte commit slots, A at byte 32 and B at byte 512, so that a 512-byte sector torn by a power
  loss loses one at most: the offset of the last part end, the count of pages and of parts it
  ends, a sequence number, a flag for a book laid out to its end, and a hash. The valid slot
  with the later sequence holds, or the other when the part ends it names do not read;
- records, each a kind and a 24-bit length, an FNV-1a hash, then the rest:
  - a page: the start (six bytes), the counts of elements and words, the elements (a line: x,
    y, block style, its count of words; a picture: x, y, size, the length of its path), each
    word as a 4-byte span (x in 11 bits with the size step in 4 and the right-to-left flag;
    font style, baseline and a length of 12 bits), and one arena of the word texts and the
    paths. A page is read with one allocation into a `PageBuf` and drawn from its bytes
    (`PageView`), where format 2 allocated every word; then, only on a page that has them, the
    references to notes of its words (format 6), its links (format 7, see "Links: parser
    version 5 (G3)") and the boxes of the cells of its tables with its repeated lines (format 8,
    see "Tables: parser and layout version 6 (G5)"); a page longer than 32 KiB (a dozen times the longest page of the test
    books) is damage;
  - a part end, once the part is laid out to its end: its spine, the count of its anchors, its
    first page, its count of pages, the offset of the part end before it, then the index (per
    page the offset of its record and its start, 10 bytes) and the anchors the table of
    contents points at (a 64-bit hash of the id and the page in the part, 12 bytes).

Durability (D7): pages are appended and synced after every batch. A part ends by appending its
end, a sync, then the slot that does not hold, with the next sequence number, and a sync: a
power loss leaves the slot before, or a torn slot that does not hash and is not taken. The
slot, not the order of the writes, makes a part end count, as a card may write sectors in any
order. Opening follows the chain of part ends back from the slot that holds, checking each by
its hash, then walks the pages after the last page of the last part that ended by the lengths
of their records, counting them as it goes, verifies the last ones by their hashes backwards
until one holds (what was synced before it holds too), and cuts the file after that page or
after the committed part end, whichever is later: a record cut short and the part ends no slot
commits go. Only damage stops the walk; another error of the card is returned. Hashes are
taken in 256-byte pieces on the stack, never over an allocation. The book is laid out to its
end when the slot says so, in the same commit as its last part; `cache.txt` follows it. Nothing is renamed or removed, so the FAT of the card does not see a rename that a
power loss could leave half done, and a book takes one file: a file per part (format 3, never
released) cost a cluster per chapter, 1.3 MB for a 40-chapter book of 0.2 MB of pages on a card
with 32 KiB clusters, and a listing of the folder to open. Memory: 16 bytes a part, and the
offsets of the records of the parts still laid out (four bytes a page); the index of a part
that ended is read where a page is needed. The first pages are in the part ends, so parts could
later be appended in another order than their spines (below).

**The start of a file is a checkpoint.** Each document of an EPUB book starts afresh: a block of
its own, left to right, no open element or style of the document before, a new page. So
`EventSource::seek_part(spine)` (paperust-doc; before the first pull) is a checkpoint that needs
no state of the source, only the spine: `HtmlSource` reads the package as before, emits the
book's language and then the events from that document on, counting progress from the bytes of
the documents before it; the default is `Unsupported` past the first file. After a restart the
app opens the book at the document after the last part that ended (`book::open_at` with a
`Resume`: that spine, the first page after the parts that ended, and their first pages and the
anchors of those with any, for the chapters of the table of contents), and drops only the pages
after them, which it lays out again. The paginator counts its pages from there; the chapters
of the table of contents see one view of the parts that ended and the paginator
(`book::Layout`). The pages and the chapters are those of the whole layout:
`tests/epub_parts.rs` of the app resumes every EPUB book of the corpus at its documents (every
one of a short book, a sample of a long one) in three layouts (426 resumed layouts) and
compares. Plain text, Markdown, FB2 and HTML have one part and start over as before.

### Still to do: checkpoints inside a file, and laying out the current chapter first (B3)

What page cache v2 does not do yet: resume inside a long file (a plain-text book, an FB2 book, a
long EPUB document), and after a settings change lay out the chapter of the place first, with
the others in idle time. The plan, in two independent steps:

1. **Out of order parts (EPUB, needs nothing new in the sources).** After a settings change open
   the book at the part of the place (`seek_part`), show the page that holds the place as soon as
   its part is laid out, then lay out the parts from the first one in idle time and go on after
   the current one. The page file takes the parts in the order they are laid out; a part end
   holds its first page, so it is written once the parts before it have ended (until then the
   pages of a part are counted from its start), and the parts are put in order of first pages
   when the file opens. The reader keeps its place as (part, page in part) while numbers are unknown, and the
   UI copes with them: the status line shows the page in the chapter and the chapter ("3/12 ·
   ch. 21") or the percent of the book by source bytes; the table of contents shows the chapters
   whose pages are known and the others without a number; "Go to" by percent goes by source
   bytes (`EventSource::progress`); bookmarks are positions already (D5); the recent list and
   the statistics take the percent. The golden trace changes where these screens show a total
   ("N+" in place of a number).
2. **Checkpoints inside a file (all formats).** A source offers `checkpoint() -> Option<Checkpoint>`
   at a `BlockStart` and `seek(&Checkpoint)`: the `SourcePos` of the block and the little state
   a parser needs there, kept in a few bytes: plain text none (the encoding and the language are
   of the book, the direction of each paragraph is found again); Markdown the container stack
   (list and quote nesting, a code fence), offered at top-level blocks only; FB2 the stack of
   open elements (body, section depth, title, epigraph, poem, cite) and the section counter;
   HTML the stack of open elements with their computed style and the list counters, offered at
   shallow depth only, outside tables and `pre`. The paginator needs a `start_at` mode: greedy
   line breaking is a function of the block (the same words from the same block start give the
   same lines, and the 512-word pieces are cut from the block start), so a page can be laid out
   again from the block that holds its first line, dropping the lines before the page; what the
   HTML rules carry across blocks (pending space below, collapsed margins) goes into the
   checkpoint. Page cache v2 keeps, per page in the index, the checkpoint of the block of its
   first line (a few bytes more per entry; the format goes to 5). A restart then lays out again
   from the last page committed, whatever the format, and slice 1 works for every
   format with chapter-sized parts cut at checkpoints.

Each step keeps the pages: the digest tests take a resumed layout at every checkpoint, as
`tests/epub_parts.rs` does at every document now.

## The image sink

A parser finds pictures (an FB2 `<binary>`, an EPUB manifest item) but must not decode them: that
is paperust-image, wired by the app. The traits are in paperust-doc:

```rust
pub enum Picture { Shown(Image), TooSmall, Missing, Unavailable }

pub trait PictureBytes {
    /// The picture as the file it is (a JPEG, a PNG), piece by piece to `out`. `InvalidData`:
    /// broken for good; any other error (a failing card, `Interrupted` after `should_abort`) may
    /// pass on a later try.
    fn write_to(
        &mut self,
        out: &mut dyn FnMut(&[u8]) -> io::Result<()>,
        should_abort: &mut dyn FnMut() -> bool,
    ) -> io::Result<()>;
}

pub trait ImageSink {
    /// `key` names the picture within the book (an FB2 binary id, an EPUB path); the sink asks
    /// `bytes` for it only when it has to convert it. `Missing`: broken for good (placeholder);
    /// `Unavailable`: not converted now, for a reason that may pass (a failing card, a stop).
    fn picture(&mut self, key: &[u8], bytes: &mut dyn PictureBytes, should_abort: &mut dyn FnMut() -> bool) -> Picture;
    /// A new part of the book starts (an FB2 section, an EPUB document).
    fn start_part(&mut self) {}
}
```

The parser knows nothing of the page: the sink is built with the page size (the viewport of the
reader's `RenderConfig`), so the size does not pass through the parser. A source with a sink emits
`Image` for a shown picture, nothing for one too small to see, and its placeholder (`Marker`) for
a missing one; it asks again for a picture whose conversion was stopped, also when the sink took
the stop for a failure (the source watches `should_abort` for the sink, so a caller that says
stop once is heard). For an `Unavailable` picture the source returns an error (`Other`) and keeps
the picture, so the next pull asks for it again: a placeholder that a later session would not
repeat never reaches a page. The cache counts only permanent failures towards giving up on a
part, and an archive of an EPUB book that cannot be opened is an error, not a broken picture. The sink of FB2 and EPUB is
`PageImages` of paperust-app (`book/images.rs`, formerly `html/images.rs` of paperust-formats), over the `ImageCache` the HTML filler used: it
converts to a 2-bit BMP that fits the page, caches it as `<hash>.bmp` in the book's folder (or
marks it `.failed` with the cause: `failed` for a picture that is broken, of another type than
JPEG, PNG and BMP by its first bytes, or longer than `MAX_IMAGE_FILE_BYTES`, which the sink stops
copying; `toolarge <bytes> <w>x<h>` for one over the board's memory budget, tried again under a
larger budget; a marker of an older firmware, without a cause, is tried once more; a heap too
fragmented for the buffers leaves none; `RenderConfig::cache_key` hashes `PICTURE_RULES`, so
pages laid out under the old rules are laid out again), gives up on the pictures of a part after failures one after another (until
`start_part`), and returns `Image { handle: ImageHandle(hash), width, height }`. The paginator
places the picture (see `Image` above) and names its file with `Paginated::with_image_names`
(`bmp_path` of the book's folder and the handle), so it knows nothing of files. `PictureBytes` of
FB2 decodes the base64 of its `<binary>` from the book (`fb2_binary::extract`); the index of the
binaries (the hash of each id and where it starts, built at the first picture) that cannot be built
is a transient failure, so a failing card marks no picture as broken. `PictureBytes` of EPUB
reads the picture's zip entry (its path resolved against the document's folder) in 4 KiB pieces,
polling `should_abort` between them; the key is the resolved path, so the cached files of a book
are those the old filler made. EPUB calls `start_part` at each document of the spine, as the old
filler made a new image cache per chapter. A `data:` URL is not decoded, as before.
`book::open` of the app makes the sink only when pictures are shown and the format has them
(`Format::has_pictures`: FB2 and EPUB).

## How the four fillers map onto the Paginator

The paginator implements today's plain text rules. Each other filler differs in a few rules; the
migration adds them as explicit options of the paginator, each with the format that needs it,
so that every format keeps its pages. A rule that later becomes common (or goes) changes the
pages of the formats it affects and bumps the version (see below).

| | Plain text (done) | Markdown (done) | FB2 (done) | HTML/EPUB (done) |
| --- | --- | --- | --- | --- |
| Blocks | a paragraph per blank line | headers, list items, quotes, paragraphs; a header, quote line, code fence or rule closes its block, and the words of the lines after it are dropped until a blank line or the next block opens | `<p>`, `<v>`, titles, epigraphs, subtitles; an empty block stays open and takes the words that come, in its style | `p`, `div`, `li`, `blockquote`, `pre`, `br` and the others the old filler knew, or what CSS `display` makes a block or keeps inline (B6); `display: none` hides; a `BlockStart` before any word restyles the open block instead of closing it (`with_html_blocks`) |
| Alignment | the setting (`Align::Default`) | headers centred, list items and quotes left | titles centred | CSS `text-align` |
| Inline style | regular | bold, italic, inline code italic | `<strong>`, `<emphasis>` | CSS and `<b>`, `<i>` |
| More than 512 words | the block is laid out and the paragraph goes on in a fresh block, which indents again (option `Cut`) | at the end of a line of the file (`SoftBreak`), complete lines only, the last line waits (option `LongBlocks::KeepLastLine`) | complete lines only, checked as the words come, with a mark that moves on after each layout (option `LongBlocks::MovingMark`) | as FB2, but the mark is checked at a `SoftBreak` only, which the source emits after a word that white space ends and at the end of each text, where the old filler checked (option `LongBlocks::MarkAtSoftBreak`) |
| Spacing | after a block with words; none after a 512-word piece that ends exactly at a blank line | after every block | after every block; `<empty-line/>`, the end of a title and the edges of poems, cites and epigraphs add a line (`EmptyLine`) | after every block with words; the insets above and below (`Insets`, `SpaceBelow`); `<br>` is a `LineBreak` |
| Page breaks | none | none | every `<section>` but the first of the body (`PageBreak`, which starts a page unless the page is still empty) | every spine item (`PageBreak` between documents; each is a part whose last page is emitted even when empty); CSS `break-before`, `break-after` and `page-break-*` (`Block::break_before`, B6) |
| Pictures | none | `[Image]` marker | `Image` through the sink, placed by the paginator; `[Image: alt]` (`Marker`) when missing | `Image` through the sink, placed by the paginator, which lays out the open block to its end first and goes on with it after the picture; `[Image]` and `[Image: alt]` (`Marker`) |
| Tables | none | none (pipe tables stay text) | `table` (G5): rows of cells, `th` bold headers, `colspan`, `rowspan`; a paragraph of a cell a line of it | `table` (G5): rows of cells, a header row of `thead` or `th`, `colspan`, `rowspan`, a caption before the rows, a block of a cell a line of it, an inner table lines and words of its cell |
| Chapters | none | headers with words (`Chapter`), page of their first line | sections (`ChapterStart`), named by their first title (`TitleStart`, `TitleEnd`) | EPUB: the table of contents, an entry with a fragment on the page of its anchor (`TocChapters` of the app); a whole `.html` file: headings (`Chapter`, `TitleStart`, `TitleEnd`) |
| Anchors | none | none | none | the ids the table of contents points at (`Anchor`), bound to the page of the next line or picture, or to the last page of their document, keyed on `(spine, id)` |
| Direction | first Arabic word, for the rest | the same | the same | CSS `direction` per block |

The plain text quirks are kept on purpose: the 512-word pieces re-indent and the spacing that a
piece ending exactly at a blank line drops change no book anyone reads and are cheap to keep,
while changing them would invalidate every cached text book. Markdown's queue of pending blocks
is gone: it existed only because its filler could not stop in the middle of a line; the
paginator's step queue can. Markdown's own quirks are kept as well: every line is tokenized on
its own, words are cut at 200 bytes (inside inline code the rest is dropped), and a header with no
words leaves an empty centred block open. So are FB2's: words outside a block are dropped, an empty
block takes the words that come, a word right before `</title>` loses the bold of the title, one
right before `<title>` belongs to it, and the end of the book closes an open empty block. So are
HTML's: a block ends only when the next starts (text after `</p>` joins the paragraph), a
`BlockStart` before any word restyles the open block, a heading with no words starts no chapter,
and an empty document still takes a page.

## Migration order

TXT, then Markdown, FB2, HTML/EPUB: from the simplest filler to the one with the most rules, so
that each step adds a few paginator rules to a proven base.

Every step is one change set:

1. a source that emits events for the format, beside the old parser;
2. `open` uses the source with the paginator;
3. a differential test runs the old parser and the new path over every book of that format in
   the test data (also inside archives) and a set of generated inputs, in several layouts and
   batch sizes, and requires the same pages byte for byte, the same results and the same
   progress after every batch;
4. the old filler is deleted; the test keeps a digest per input, taken from the old parser, so
   the proof outlives it;
5. `just check` in every repository touched, the golden trace of the simulator, the heap of the
   format on the X3, and the size of the four firmware images.

Every format is on the events now. The dependency direction followed (2026-12-18), with the
same pages: the FB2 language tag stopped asking paperust-hyphen; the limits on chapters, titles
and binaries became formats' own; formats keeps the events of every test book as digests
(`tests/events.rs` over `tests/corpus`), with no fonts; `open` returns the events and the rules
of the format, and the app builds the `Paginated` parser, the `PageImages` sink and the chapters
of the table of contents (`book::open`), with the page tests and snapshots moved to it
unchanged; `RenderConfig` moved to the app, the paginator taking `LayoutSettings`; the cover
search stayed in formats (`find_cover`) and the cover and thumbnail files moved to the app; and
formats got its own CI without siblings. The pages were checked to be the same: the digest
tables and snapshot files moved byte for byte and pass through the new wiring, the golden trace
of the simulator is unchanged against `af0963b`, and `PARSER_VERSION` (1), `LAYOUT_VERSION` (2)
and the cache key of the settings are unchanged.

## Page-cache compatibility

The goal is identical page breaks for every format, so that existing page caches and snapshots
stay valid. A page cache keys on `RenderConfig::cache_key` of the app (with `LAYOUT_VERSION`) and on
`PARSER_VERSION` of paperust-formats; neither changes while pages stay identical. The
typesetting rules of B5 change the pages on purpose and bumped `LAYOUT_VERSION` to 3 ("Typesetting
rules (B5)", below); the style sheets of B6 change the pages of the EPUB and HTML books that use
them and bumped `PARSER_VERSION` to 2 ("Style sheets (B6)", below). Neither changes a position:
the caches are laid out again, once, and the saved places open on the page that holds their word.

Page cache v2 (format 4) kept the pages too and changed only the file: a header with the key and
two commit slots, records with spans and an arena, the index in the part ends ("Page cache v2",
above). A cache of format 2 is not converted: the book is laid out again, once (from the start; `LAYOUT_VERSION`, `PARSER_VERSION` and the
cache version 6 stay, for the same reason as below). The page digests did not change.

D5 kept the pages and changed only the page record: it holds the start of the page now, and no
word indexes. The record format of `pages.bin` went from 1 to 2 (`page_store::FORMAT_VERSION`), so
a cache of the firmware before is laid out again, once; `LAYOUT_VERSION` (2), `PARSER_VERSION` (1)
and the cache version of the app (6) stay, since a change of the fingerprint would hide from the
conversion of the saved places whether the old pages were of the current settings. The page text
is the same: the page digests of every book of the four digest tests (330 inputs), taken with the
starts left out of each page, are those of `main` (`a174f54`) with the word indexes left out, and
so are the sections reported after each batch; the digests of the tests now include the starts.

- **Plain text: identical.** `PARSER_VERSION` (1) and `LAYOUT_VERSION` (2) are unchanged. The
  differential test (paperust-formats `e307af0`, `tests/txt_differential.rs`) compared
  `PlainTextParser` and the new path on every text file of the test books (`reference.txt`, the
  same text in `reference.txt.zip` and `library.zip`, `two.txt.zip`, the `readme.txt` of
  `reference.fb2.zip`, `bom.txt`, the three UTF-16 files) and 45 generated texts (paragraphs of
  511, 512, 513, 1024 and 1500 words, an Arabic word right after a 512-word piece, CJK,
  Windows-1251, KOI8-R, Windows-1252, CRLF, runs of 101 to 450 bytes, broken UTF-8, 24 random
  mixtures), in five layouts and four batch sizes: equal byte for byte, batch by batch, with the
  same progress. Its digests stay in `tests/txt.rs`. The snapshot `reference.txt.txt` did not
  change, nor did the page-cache tests of the app or the golden trace of the simulator.
- **Markdown: identical, except where the old pages depended on the batch size.**
  `PARSER_VERSION` and `LAYOUT_VERSION` are unchanged. The differential test (paperust-formats
  `2094bd0`, `tests/markdown_differential.rs`) compared `MarkdownParser` and the new path on every
  Markdown file of the test books (`reference.md`, `features.md` and its copies in
  `features.md.zip` and `library.zip`, `hostile/bom.md`, the 4 MB `hostile/nested.md.zip`) and
  64 generated texts (headers, lists, quotes, code, rules, pictures, emphasis glued to words,
  paragraphs of 511 to 513 words, lines of 10 to 6000 words, a line longer than the 64 KiB cap,
  long words, Arabic, CJK, CRLF, a lone CR, broken UTF-8, NFD, Windows-1251, KOI8-R,
  Windows-1252, 30 random mixtures), in five layouts and four batch sizes: 1400 runs, 91,139
  pages. Without a page limit the two agree byte for byte on every batch: pages, results,
  progress and chapters. With one they agree too, except for two quirks of the old filler at the
  end of a batch, which the paginator does not copy:
  - the next batch opened a fresh paragraph, so when a batch ended right after a header, a quote
    line, a code fence or a rule, the words of the lines after it were kept, which are dropped
    otherwise (129 runs, in texts made to hit it, and random ones). The old pages of such a book
    depended on where the batches ended, and the reader mixes batches of 5 and 2 pages (idle
    time), so they were not reproducible on the device either. The new pages are the old ones
    without a page limit, whatever the batches;
  - it laid out the complete lines of the open paragraph before reading on, so a batch could end
    one line of the file earlier, with the same pages (2 runs; progress only).

  Neither is a reason to bump the version: a completely laid out book keeps its pages, and the pages
  laid out now are those the old filler gave when no batch ended at such a line. A partial cache
  is another matter: the app continues one by laying the book out again from the start and
  skipping the pages it has, so a partial cache of the old filler continued with the new pages
  could repeat or lose a line at the seam. The app therefore uses the cached pages of a Markdown
  book only when the book is laid out to its end (`BookFiles::cache_state` of paperust-app, tested
  in `cache_is_valid_only_for_the_same_book_and_settings`); a book not laid out to its end is laid
  out again, from the chapter and the place in it that were saved (since the FB2 slice only a
  cache of the old filler: those of the events are marked and continued, see FB2). The cost is
  small, as continuing parses from the start anyway; it goes with page cache v2 (B4), which keys on the
  format. In the golden trace of the simulator 9 of 465 cases differ. Three show the old batch
  dependence, all in `long.md` of the harness (a header, a quote with a lazy line and a code
  fence, 120 times), where the old page count was 46 to 48 depending on the batches and is now 45,
  the count of the old filler without a page limit. Six reopen a Markdown book not laid out to its
  end after a restart: they show the progress of opening the book (2 to 10 frames) and then the
  same frames as before. The digests of the test stay in `tests/markdown.rs`; the snapshots
  `reference.md.txt` and `features.md.txt` did not change.
- **FB2: identical, except where the old pages depended on the batch size.** `PARSER_VERSION`
  and `LAYOUT_VERSION` are unchanged. The differential test (paperust-formats `aa6649d`,
  `tests/fb2_differential.rs`) compared `Fb2Parser` and the new path on the 14 FB2 books of the
  test books (`reference.fb2`, `scripts.fb2`, `images.fb2` and the copies in `images.fb2.zip`,
  `reference.fb2.zip` and `library.zip` with its `__MACOSX` shadow, and the hostile `empty`,
  `garbage`, `laughs`, `truncated`, `utf16`, `long-names.fb2.zip` and `nested.fb2.zip`) and 80
  generated books (every element, nested and empty sections, titles before sections, long titles,
  paragraphs of 511 to 5000 words, a styled long paragraph, words cut by markup, long words, a long
  poem, empty lines and blocks, references, CDATA, pictures that are small, tall, too small to see
  or broken, in a long paragraph and between sections, deep nesting, unclosed and broken markup,
  Arabic, NFD, CRLF, a truncated book, Windows-1251, 40 random mixtures, and five of them inside an
  archive), with and without pictures, in six layouts and four batch schedules (the reader's: 5
  pages, 50 from page 30 on; 1; 3; unlimited): 2256 runs, 92,733 pages, 11,664 pictures. Without a page limit the two
  agree byte for byte on every batch: pages, pictures, results, progress and chapters; the new
  pages never depend on the batch size. With one they agree too, except for quirks of the old
  filler at the end of a batch, which the paginator does not copy (447 runs, all in the random
  books): once the limit was reached it ignored the start of a title or a subtitle in the same
  markup, so their words were dropped or kept in another style; it put the empty line after a
  title, a subtitle or a poem before the lines of their last block that did not fit; a section that
  started where the limit stopped the last paragraph took the rest of it onto its first page. In 6 more runs the old filler gave more pages than a batch asked
  for (a section or the end of the book after the limit), with the same pages. A mutation check
  (nine changes of the new path, such as an empty line after a title, `KeepLastLine` for
  `MovingMark`, a picture too small shown, progress altered) was caught by the test every time.
  As with Markdown, the app lays a partial FB2 cache of the old filler out again instead of
  continuing it. Caches that the events made are continued, for both formats: `cache.txt` notes
  `events=1` for text, Markdown and FB2 books, and `BookFiles::cache_state` lays out again only an
  unmarked partial cache of Markdown or FB2 (tested with old and new caches, a Markdown file, an
  entry `.MD`, an FB2 file and an entry `.FB2`). The golden trace of the simulator now has 635
  cases, 170 of them on a card of FB2 books (`images.fb2` plain and zipped, the reference zipped,
  `scripts.fb2`, a Windows-1251 book, a long book). Before the marker, 11 differed from `main`,
  all because an FB2 book not laid out to its end was laid out again when opened (the progress of
  opening it, 1 to 3 frames, or once a lower page count, `2 / 5+` instead of `2 / 10+`); a
  simulator built without the rule reproduced all 11 frame for frame. With the marker the FB2
  cases equal `main`, and 6 cases differ the other way: they reopen a Markdown book not laid out
  to its end after a restart, which `main` lays out again (the Markdown slice's rule, shown in its
  9 cases above) and which this change continues from its marked cache; each trace is `main`'s
  without the 2 or 10 frames of the opening progress. The digests of the test stay in `tests/fb2.rs` (94 inputs,
  six layouts, four schedules); the snapshots `reference.fb2.txt` and `scripts.fb2.txt` did not
  change.
- **HTML/EPUB: identical, except where the old pages depended on the batch size.**
  `PARSER_VERSION` and `LAYOUT_VERSION` are unchanged. The differential test (paperust-formats
  `b882c11`, `tests/html_differential.rs`) compared `HtmlChapterParser` and the `EpubParser`
  around it with `HtmlSource`, `HtmlBook` and the paginator on the 19 HTML and EPUB files of the
  test books (`reference.html`, `reference.epub`, `images.epub` and the hostile `bomb`, `empty`,
  `garbage`, `huge-css`, `many-rules`, `nested`, `nested-toc`, `no-package`, `spine-loop`,
  `spine-self`, `truncated`, `truncated-directory` EPUBs, `garbage.html`, `utf16.html` and the
  zipped `long-words.html` and `nested.html`), 67 generated documents both as HTML files and as
  one-document EPUB books (every element, text outside paragraphs, CSS insets and alignment,
  paragraphs of 511 to 5000 words, a styled long paragraph, words cut by markup, text and styles
  without spaces, long words and `pre`, long lists, empty and nested blocks, headings, references,
  CDATA, hidden elements, pictures shown, tall, wide, too small, broken and in a long paragraph,
  deep nesting, unclosed and broken markup, right-to-left text, NFD, CRLF, a byte order mark, a
  truncated file, HTML5, footnotes, 30 random mixtures), nine books of many documents (with and
  without a table of contents, fragments into every document, a missing document, a style sheet
  too large, six random books) and four documents inside an archive, with and without pictures,
  in six layouts and four batch schedules: 3984 runs, 383,891 pages, 8,832 pictures. Without a
  page limit the two agree byte for byte on every batch: pages, pictures, results, progress and
  chapters; the new pages never depend on the batch size. With one they agree too, except for
  84 runs where the old pages themselves depended on the batch size and 319 where only the
  progress after some batches differs. The old filler broke the lines of the rest of a block anew
  in the next batch when the limit fell inside it, so a word its line breaking had split went
  back together and lines changed at the seam; the paginator breaks such a block to its end and
  keeps the lines past the limit for the next batch (HTML mode only, so that the other formats
  keep their pages), which gives the old pages without a limit. The source reads ahead in other
  steps than the old filler, so the progress after a batch can differ; the pages and the chapters
  cannot. A mutation check (seven changes of the new path: the insets of a continued block, the
  cap of vertical insets, the rule for a fragment that an earlier entry has, the restyle of an
  empty block, the soft break at the end of a text, the anchor of a picture, the lines kept past
  the limit) was caught every time, and two more by the digests. As with Markdown and FB2,
  `cache.txt` now notes `events=1` for every format, and `BookFiles::cache_state` lays out again
  an unmarked partial cache of Markdown, FB2, HTML or EPUB (tested with an `.html` file, an
  `.xhtml` entry and an `.epub` file). The golden trace of the simulator now has 829 cases, 194
  of them on a card of EPUB and HTML books (`images.epub`, `reference.epub`, `reference.html` and
  a generated `long.epub` of ten chapters with a table of contents of fragments, footnotes and
  their links, CSS, pictures and a missing chapter; jumps through the table of contents, pages
  turned forward and back, 80 random walks; the reader does not follow links yet, G1). 4 differ from `main`, all in
  the bar of "Laying out the book to its end" on that card, which shows other percentages (19 %
  where `main` shows 24 %, 50 % for 60 %) and one frame more, as the progress after a batch
  differs; every other frame is the same. The digests of the new path stay in `tests/html_digests.rs` (166 inputs, six
  layouts, two batch schedules whose pages must agree); the snapshots `reference.html.txt`,
  `reference.epub.txt` and `images.epub.txt` did not change. After the review two chapter rules
  were fixed, pages unchanged: a table-of-contents fragment into a document missing from the
  archive no longer holds back the chapters after it (it takes where the next document starts),
  and no chapter starts past the last page of a finished book. Only the digest of `many.epub`
  changed, in its chapters; with the chapters left out all 166 digests are equal.
- **Risks left as they were** (the old filler had both; the differential test shows them as
  equal pages):
  - `ParsedText` splits a word wider than the line again after an interrupted layout, so a
    book with such words can lay out differently with other batch sizes (plain text and
    Markdown alike; not HTML/EPUB, whose lines past the page limit are kept). The fix is to split such words once, as they enter the block; it changes
    the pages of those books and goes with a `LAYOUT_VERSION` bump.
  - Markdown takes every word of a line into the block before the next soft break, so a line of
    64 KiB can hold a block of tens of thousands of words in memory (the line breaking still
    works in windows of 512). The fix is a soft break per 512 words inside a long line; it
    changes the pages of such lines and goes with a `PARSER_VERSION` bump, best with page cache
    v2.
  - The insets of deeply nested HTML blocks add up across levels; when they are wider than the
    page, the block keeps the page's width but still starts at its left inset, so its text is
    drawn off the screen (the old filler did the same). Capping them changes the pages of such
    books and goes with a `PARSER_VERSION` bump.
- **The other formats:** identical is planned; their differences are rules the paginator can
  take as options (above). If a format cannot be identical (for example if two formats are made
  to share one long-paragraph rule), that change set bumps `PARSER_VERSION`, says why, and
  blesses the snapshots it changes. `PARSER_VERSION` covers all formats, so such a bump lays out
  every cached book again; page cache v2 has the book format in its header, so a version per
  format (not there yet) would cost only that format.
- **Progress** (`ContentParser::progress`, the bar of the work screen) is not part of the cache.
  Plain text keeps it exactly; later formats may report it at another granularity.

## Typesetting rules (B5)

Layout version 3 (`LAYOUT_VERSION` of paperust-layout, bumped once for all of them) changes the
pages on purpose, unlike the steps above. Each rule is a switch of `Typesetting` in
`LayoutSettings`, so that a test can lay a book out with one rule alone: `Typesetting::CURRENT`
(every rule on) is what the reader uses, `Typesetting::VERSION_2` (every rule off) gives the
pages of version 2 exactly. `RenderConfig::cache_key` of the app hashes the switches only when
they are not `CURRENT`, so the key of the reader's settings is one value per layout version.
`VERSION_2`, like `CssRules::VERSION_1` of B6, stayed for the tests that compared with it, and
went with layout version 4 (B7), with the digest tables kept for it.

| Rule | What changes on the page |
| --- | --- |
| `hyphen_flag` | A word split at a line end has a `hyphen_after` flag; the shown hyphen is added when the line is emitted. Version 2 marked the piece with a soft hyphen in its text, so a word of the content that ended with a soft hyphen was joined to the next word after an interrupted layout. Only such content changes (random inputs of the corpus). |
| `spread_leftover` | A justified line ends at the right edge: the pixels that do not divide evenly among its gaps are spread over them, a pixel each, instead of dropped. Words move by less than a pixel per gap; no line or page break changes. |
| `indent_box` | The first-line indent is space before the first word (on the right of a right-to-left line), as wide as the em and en spaces of the regular face (`TextMeasure::indent_width`), instead of those spaces in the word's text. A word wider than the line that starts a paragraph is split so that its first piece fits after the indent (version 2 split it against the whole line, and the indent pushed the piece past the edge). Otherwise left-to-right lines look the same, except where a paragraph starts in another face whose em differs (one generated Markdown file); the page text has no spaces the book does not have. |
| `widows_orphans` | A page does not end with the first line of a block alone, nor start with its last line alone: a line or two go to the next page, which then ends a line or two short. A block of one line does not move; one of two lines goes whole. A page of only the block, and pictures, do not move. |
| `keep_with_next` | A heading (`Role::Heading`) does not end a page: when the first line of the block after it goes to the next page (it does not fit, or the orphan rule takes it), the heading lines right before it go too, four lines at most (more are text in a heading block, such as a heading left open by broken markup), unless the page would be empty. A heading followed by a picture is not kept. |

The Paginator keeps, for the page being filled, where the lines of the current piece of a block
start and which lines are headings (`Tail`); when a line does not fit, `Sheet::cut` says which
lines go along, and `Batch::add_line` moves them to the fresh page with their chapter marks and
anchors (`Moved`), so the table of contents and the links keep the page their lines are on.
`ParsedText` hands each line out with a `LineInfo`: whether it is the first and the last of its
block across the 512-word windows.

What each rule changes, measured by `crates/paperust-app/tests/typesetting.rs` over every book
of the corpus of paperust-formats in two layouts (pages changed of the pages of version 2, and
the pages after):

| Rule | Plain text (2499) | Markdown (13697) | FB2 (10123) | HTML and EPUB (39970) |
| --- | --- | --- | --- | --- |
| `hyphen_flag` | 336 | 392 (13696) | 0 | 0 |
| `spread_leftover` | 1897 | 1786 | 2762 | 5713 |
| `indent_box` | 1271 (2501) | 1709 (13700) | 4525 (10127) | 18916 (39977) |
| `widows_orphans` | 1945 (2548) | 7979 (13737) | 1172 (10138) | 5868 (40043) |
| `keep_with_next` | 0 | 515 (13773) | 849 (10222) | 8497 (40713) |

The test checks for every rule alone and for all of them together that the words of all pages,
concatenated without hyphens and the indent, are those of version 2 (no word lost or repeated);
that `spread_leftover` moves only words of justified lines, by less than a pixel per word;
that `indent_box` changes nothing without an indent and reports any line break it moves; that
`widows_orphans` and `keep_with_next` keep every line as it was and in its order, with at most
a quarter more pages (half with headings: a generated book of 1100 chapters of one line, three
lines to a page in the small layout, takes 1197 pages for 831); and that the start of every
page of version 2 (a saved place, D5) finds, as `PageStore::page_holding` does, a page of
version 3 that has its first word as a word of its own, or starts at the same position (a
piece of the same split word), or, for a word that is split elsewhere now or that version 2
joined across a soft hyphen, has it in its text. The digest tests run twice:
with `VERSION_2` against the tables of version 2, unchanged, and with `CURRENT` against tables
re-blessed once per rule. An ignored test (`draw_pages_before_and_after`) draws pages a rule
changes before and after into `out/b5`.

The cost: no allocation more per page turn (13 on `main` and now, on the X4 Pro and the X3,
generated EPUB and TXT novels); the peak heap of `just heap` from 1.0 KiB below to 2.0 KiB
above `main` (`da61a90`), the most in the cold layouts of FB2 (+2.0) and plain text (+1.3) on
the X3, where the peak falls at another moment of the layout (the XML buffer, the vector of the
page being filled, the lines being extracted); the state the rules keep is a few words in the
page being filled, with no allocation of its own. The C3 image is 3.7 KiB larger (4,707,488
bytes against 4,703,744): the cut and carry of lines with their chapters and anchors, the
`LineInfo` of the line breaking, the spread of the leftover pixels and the indent width.

Known limits, left as they are:

- A saved place opens on the page that holds its word, but not always near its top: a page
  that moves lines to the next starts a line or more earlier than in version 2, and the shift
  adds up over a run of such pages until a page break falls where it fell before. Over the
  corpus 64,536 saved places of version 2 open on their word, 64,134 of them in the first
  7 lines, the lowest on line 20.
- A heading followed by a picture is not kept with it: a picture ends what the page knows of
  the lines before it.
- In a layout of very few lines to a page, keeping headings with the next block can add many
  pages (the book of 1100 one-line chapters above: 1197 pages for 831).
- The indent is the em of the regular face, so a paragraph that starts in italic or bold is
  indented by a pixel or so more or less than in version 2.

Not done yet:

- **Headings by size steps**: done in layout version 5, with the sizes of CSS (G6, "Typographic
  scale: layout version 5" below).
- **Knuth-Plass line breaking** on the S3 only (`Profile::Full`): the total-fit breaks over the
  512-word window that `ParsedText` already lays out, with the greedy breaks kept on the C3.
  The plan: a `LineBreaking { Greedy, TotalFit }` in `LayoutSettings`, chosen by the profile and
  part of the cache key; for `TotalFit`, the box-glue-penalty items of the window (word widths
  measured once, glue of the space width stretchable by half and shrinkable by a third, a
  penalty with the hyphen width at every hyphenation point), the active-node algorithm with a
  cap on the active list (a few dozen nodes, about 32 bytes each, so a few KiB per window on
  the S3), fitness classes and the demerits of TeX, and a fall-back to the greedy breaks for
  a window where no feasible breaks exist (a word wider than the line); the last line of a
  window that is not the last of the block stays open as now, so windows join the same way.
  Its test compares the total badness with the greedy breaks over the corpus and checks that
  the words are those of the greedy layout.

## Style sheets (B6)

Parser version 2 (`PARSER_VERSION` of paperust-formats) reads the style sheets of a book as
books write them. Like the typesetting rules, each part is a switch, of `CssRules`, set on the
source by `BookEvents::set_css_rules` and carried in `RenderConfig::css` of the app, which the
cache key hashes only when it is not `CURRENT`: `CssRules::CURRENT` is the reader's,
with every part off the events, and so the pages, are those of version 1 exactly, for style
sheets within the caps below (past them version 2 keeps what fits differently). The constant
`CssRules::VERSION_1` and the digest tables of version 1 went with layout version 4 (B7); the
switches stay.

| Part | What it reads |
| --- | --- |
| `cascade` | Selectors compiled to the hashes of a tag (or `*`), up to two classes and an id, with one ancestor compound before them through a descendant (`div.poem p`) or child (`ol > li`) combinator, matched against the stack of open elements; ordered by specificity and then by order, the `style` attribute after them and `!important` last; tags in any case. Version 1 knew `tag`, `.class` and `tag.class` as written, in the order of the element's classes. |
| `text_indent` | `text-indent`, inherited, as `Block::indent` in pixels: the first-line indent of the block instead of the reader's setting, as CSS `text-align` replaces the alignment setting. At most two line heights; a hanging (negative) indent is none; the line after a `<br>` or a kept line break has none. The paginator puts it in the indent box of B5 (with `indent_box` off, in the em spaces of the setting's level). |
| `page_breaks` | `break-before`, `break-after` (`page`, `left`, `right`, `recto`, `verso`, `always`) and `page-break-before`/`-after` (`always`, `left`, `right`) as `Block::break_before`; after a block, on the block that follows. The paginator ends the page before such a block unless the page is empty, and never ends a part there, so a document still ends with a page of its own and the parts of page cache v2 stay; a page that only such a break started and that is still empty when the part ends (`break-after` on the last element of a document) is left out. |
| `white_space` | `white-space`, inherited: `pre`, `pre-wrap` and `break-spaces` keep spaces (U+00A0) and line breaks as `<pre>` does, in a block of the element's own role and alignment; `pre-line` keeps line breaks; `nowrap` joins the words of a line with U+00A0, which the line breaking does not break at. `<pre>` with `white-space: normal` stays preformatted. |
| `display` | `block` (and `list-item`, `table`, `flex` and the other block boxes) makes an inline element a block; `inline` (and `inline-block`) keeps a block element in the line of the block around it: an inline heading is bold text, no heading or chapter, an inline list item has no marker. `br` and `pre` stay themselves. `none` hid already in version 1. |

What is left out, on purpose: attribute selectors, pseudo-classes and pseudo-elements, the
sibling combinators, a third compound and escapes drop the selector, so a rule never applies to
more than it says; `@` rules are skipped. **`font-size`, `line-height` and small capitals** came
with parser version 3 (G6, "Typographic scale: layout version 5" below).

Memory: all style sheets of a book compile into at most 512 selectors (`MAX_SELECTORS`, 28 bytes
each, 16 more for one with an ancestor compound) and 2048 declarations (`MAX_DECLARATIONS`,
8 bytes each), 38 KiB at most whatever the style sheets hold (hostile ones included); a style
sheet of 286 selectors takes 12.3 KiB. Styling an element allocates nothing: the
`class`, `id` and `style` attributes are borrowed from the markup, the matches sorted in an
array of 64 on the stack (past 64, those that would apply first are left out), and the open elements (tag, id and four classes, 24 bytes each) kept
only when some selector has an ancestor, in a vector that grows to the depth of the document
once. Over a generated CSS-heavy EPUB (20 documents of 200 paragraphs, a style sheet of 286
selectors, 8040 blocks, every element with two or three classes), parsing allocates 5,542 times
(123,164 on `main`: two `format!` per class of each element), 3.26 MB in all (3.74), with a peak
of 85.8 KiB live (85.8 on `main` built alike; the peak is the XML buffer and the zip window, as
before, and falls on the first document). The peak heap of `just heap` is from 0.7 KiB below to 1.6 KiB above `main` (`ff3ee0b`): +1.6
in the reference FB2 on the X3, which reads no CSS, and +1.5 in the cold EPUB novel on the X4,
whose book has no style sheet. The peak falls at another moment of the layout (the lines being
extracted, the page being filled, the read buffer): with `CssRules::VERSION_1` in the reader,
which allocates exactly as the current rules do for that book, the novel peaks at 189.1 KiB
against 189.7, and before the last fixes of B6 it peaked at 191.3 with the same allocations as
now, so differences of a KiB or two here are the moment massif catches, not memory that reads
CSS. The C3 image is 7.8 KiB larger (4,715,808 bytes against 4,707,840); of the code, the new
properties in the source and the declaration parser take 7.2 KiB more, the compiled selectors
1.5, the page break and the indent of the paginator (inlined into the reader) 0.5, the bounds
and edge cases of the review 0.8, and the hash map of version 1 with its SipHash, gone, 5.0
less; the selectors and matches are sorted by an insertion sort, as the sort of the standard
library cost 7.7 KiB more for its two instances.

What the parts change, measured by `crates/paperust-app/tests/css.rs` over every HTML and EPUB
book of the corpus of paperust-formats in two layouts, against `VERSION_1`: the test books
(reference, images, the hostile ones) keep every page, as their style sheets use only what
version 1 read. `text_indent` changes the generated books that give an indent (`insets`, `many`,
the random books: 3,940 of their 6,922 pages in the two layouts) and `css.epub`, a generated
book that uses every selector and property above (105 pages in the two layouts, of which
`cascade` changes 2, `text_indent` 14, `page_breaks` 59, `white_space` 21, `display` 23 and all
together 105); `cascade`, `page_breaks`, `white_space` and `display` change only `css.epub`. The test checks for every part alone and all together that the text of every book
(its words concatenated, without hyphens and no-break spaces) is that of version 1, except the
list markers of inline list items in `css.epub`; that every start of a page of version 1 (a
saved place, D5) finds, as `PageStore::page_holding` does, a page that holds its first word as
a word of its own, or starts with it at the same position (a piece of a word split at a line end,
or of one that no-break spaces joined, may be cut elsewhere); and
which books each part changes. The event digests of paperust-formats and the page digests of
the app run with `VERSION_1` against the tables of version 1, unchanged, and with `CURRENT`
against tables that differ for exactly the books above.

## Zip archives: one index per book (B9)

Before, `ZipArchive::open` read the last 64 KiB of the file and the whole central directory into
memory and kept a `ZipEntry` with its name as a `String` for every entry, about 100 bytes each.
The EPUB source opened the archive again for the package, for every document and for the
pictures of every batch, and let it go at the end of each batch. A book of 2000 files
(`novel-many.epub` of `tools/heap/genbook.py`: 200 chapters and 1800 pictures, a directory of
135.5 KiB) was opened 202 times to be laid out, reading 41 MB of directory, and the directory
and its entries took 325 KiB at the peak.

Now an archive is opened once per book and keeps an index of 8 bytes an entry:

- **Opening** finds the end record by searching the end of the file backwards in pieces of 1 KiB
  (one piece for an archive without a comment) and reads the central directory once, in pieces
  of 2 KiB. Each record leaves a slot: the 32-bit FNV-1a hash of its name (as decoded: UTF-8, or
  Latin-1 when the bytes are not UTF-8) and the offset of its record in the directory. Nothing
  else stays; the directory is never in memory whole, and no file stays open. A name longer
  than 1 KiB refuses the archive, so the buffer of the directory never grows past its 2 KiB
  piece.
- **A lookup** (`find`) hashes the name and reads the records of the slots with that hash: one,
  but for a collision, in one read of 256 bytes (more for a long name). A record whose stored
  name is longer than the name looked up is passed over without reading its name. The names
  are compared, so a collision costs a read, never a wrong entry; but a lookup reads at most
  four records with one hash, and a fifth makes the directory damaged: names collide by chance
  one pair in millions, and an archive made to collide would otherwise make every lookup read
  them all. The record gives the sizes, the checksum and where the data is, as `ZipEntry` did;
  the first entry of a name wins, as before. `lookups` shares one opening of the file and one
  record buffer among many names (the package's spine); `entry` is `find` with an error for a
  missing name.
- **Listing** (`entries`) reads the directory again in order, in pieces of 2 KiB; the browser,
  `single_book` and the corpus tests use it.
- Each lookup and each `read` opens the file. An open file costs FatFs a sector cache of 512
  bytes on the device (which the simulator does not show) and one of the 8 files the card is
  mounted with, so an archive kept for a book holds none. `is_current` compares the size and the
  time of the file with those at the opening.

Who keeps an archive:

- **The EPUB source** (`HtmlSource`) opens it to read the package (`EpubBook::open` takes the
  archive) and keeps it for every document and picture until the book ends. Before each use it
  checks `is_current` (a `stat`) and opens it again if the file changed: a book replaced while
  it is read is read from its new directory, as when the archive was opened for every document.
  A lookup that fails after a good opening, as damage too, drops the archive and is a failure
  that may pass (the document or picture is tried again with the archive opened again); only
  an entry whose data is damaged loses its document or picture. Reading the package polls the
  abort between the documents of the spine, lets the lookups' file go before the style sheets
  are read (at most two files open), and treats a style sheet or table of contents that is
  missing or damaged as absent but a card error as an error, so no pages without the book's
  style sheets are cached after a card failed.
- **FB2 and HTML in an archive** (`.fb2.zip`, `.fbz`, `.html.zip`) open it when they open the
  book: the text once per layout, the index of the binaries once, the entry of a picture again
  only when the reading goes back. Their directory is one record, as a rule.
- **The cover search** opens it once per search, as before. It does not share the book's: the
  reader drops its parser once the book is laid out, before it makes the thumbnail, and a cover
  is made once per book (the cover and the thumbnail are kept on the card), so an `Rc` shared
  with the book, as the review proposed, would have no second owner. The archive is owned where
  it is used.
- **The browser and the recent list** open an archive, look up or list, and drop it. The recent
  list opens each archive once for all its books. A book in an archive that cannot tell (damaged,
  beyond the board's limits, a failing card) stays on the list, and the list is not written
  then; only an archive that is gone, or that lacks the entry, drops its books.

The limits are the caller's: `ZipLimits { max_entries, max_directory_bytes }`, 10,000 entries and
4 MiB by default. `ZipArchive::open_with` takes them, and so do `paperust_formats::open` (for the
sources it makes), `find_cover` and `book_metadata`. The entries bound the index (80 KB at
10,000); the directory is read through 2 KiB, so its size bounds only the time to open it. The
app gives them from `Limits::zip_entries` of the board's profile (B11): 4096 on the C3, 10,000 on
the X4 Pro and the PC.

Measured on `novel-many.epub` laid out to its end in the simulator on the X3
(`power,power,idle`), against `main` (`3a003d6`), with the same frames:

| | `main` | now |
| --- | --- | --- |
| Indexes built (archive opened) | 202: the package, 200 documents, the cover search | 2: the book, the cover search |
| Directory read | 41 MB: 202 × (64 KiB of the end + 135.5 KiB of the directory) | 347 KB in 397 reads: per index one piece of the end, the end record and 68 pieces of the directory; then 256 bytes per lookup |
| Files opened | 407: 202 archives, 205 entries | 413: 2 indexes, 206 lookups, 205 entries; and 200 `stat`s |
| Peak heap, X3 / X4 (`just heap`) | 509.3 / 505.5 KiB | 378.9 / 375.6 KiB |

The 40-chapter `novel.epub` reads 21 KB of directory in 63 reads, where `main` read about 2.9 MB
(42 openings of 64 KiB and its directory). The index of the large book takes 15.7 KiB. What is
left at its peak is the package file, read whole (135 KiB), and its 2000 manifest items, kept as
strings while it is parsed (about 147 KiB on the X3). A book of thousands of files therefore
still does not open on the C3. The next step for such books, outside B9, is to read the package
as a stream and keep only the items of the spine.

The other cases of `just heap` are those of `main` within 0.1 KiB, except for three. The EPUBs
with pictures take 0.8 KiB less on both boards. The EPUB novel takes 0.5 KiB more on the X3
(151.8 KiB against 151.3) and 0.4 KiB less on the X4: a book keeps its index for as long as it
is read (44 entries: 0.4 KiB with the path). `main` opened the archive for every document
instead, and its buffers (64 KiB for the end of the file, then the directory and its entries)
came and went with it. The C3 image is 4.7 KB larger (4,720,480 bytes against 4,715,808), the X4
Pro image 3.6 KB (4,691,200 against 4,687,552). About 2.1 KB of that is the index and its reads
(`Window`, `find`, `record`, `Entries`, `entry`, `lookups`), 0.3 KB the reopening on a changed
file, about 0.9 KB the bounded lookups, the retried lookups and the card errors of the package
step, and the rest the lookups' errors at their callers; inlining moves the total by about 0.2
KB from build to build. The reading of the package is kept out of the HTML source's event loop
(`#[inline(never)]`), into which it was inlined; that alone made the loop 7 KB smaller and the
image 0.2 KB smaller.

`just heap` changed on the way: massif takes the exact peak and 1000 snapshots timed by bytes
(it took 100 by instructions, between which the app's peak often fell), and the simulator's
copies of a shown frame no longer count as the app's (`analyze.py` charged every frame buffer to
the app, so a case peaked where a frame was shown). The numbers include the board's frame
buffer (51 KiB on the X3) and are not those of the sections before; `main` was measured again
with the same tool.

API changes of paperust-formats (with the app, its tests and the fuzz targets):
- `entries()` yields `io::Result<ZipEntry>` read from the directory, instead of a slice;
- `find`, `entry`, `lookups`, `len`, `is_current`, `open_with` and `ZipLimits` are new;
- `single_book` returns `io::Result<Option<ZipEntry>>`;
- `open`, `find_cover` and `book_metadata` take `ZipLimits`.

`PARSER_VERSION` is unchanged: every entry is found as before, and the events are the same.

## Limits (B11)

The limits are of three kinds. Those that must differ between the boards are in
`paperust_platform::Limits`, which the board's `Profile` gives (`Lite` on the C3 boards X3 and
X4, `Full` on the X4 Pro; the simulator takes the profile of the board it runs, the host tests
`Full`); the shell keeps them in its `Ctx` and hands them on (`Ctx::set_limits`). The libraries,
which know no boards (D1), take theirs as parameters with defaults, which the app sets from
`Limits`. Everything else stays a constant where it is, for one of the reasons below.

| `Limits` field | Lite (C3) | Full (S3, PC) | Where it goes | What it bounds |
| --- | --- | --- | --- | --- |
| `sleep_image_block` | 112 KiB | none | app, `Shell` | the free block the custom sleep image waits for before it is converted |
| `remote_parked` | 2 | 4 (simulator 8) | paperust-remote | requests of the remote API waiting at once |
| `zip_entries` | 4096 | 10,000 | `ZipLimits::max_entries` of paperust-formats, through `book::zip_limits` | entries of an archive that opens: the index, 8 bytes each (32 KiB, 80 KB) |
| `glyph_cache` | 16 KiB | 32 KiB | `GlyphCache::new` of paperust-fonts, through `fonts::load` | the glyph cache of a font family read from the card in place (B8) |

`zip_entries` is new, and it is the one value that changes for a board: on the C3 an archive of
4097 to 10,000 entries no longer opens, with the error of an archive too large. Before, opening
one took about 100 bytes an entry and a copy of the directory (1 MB and more), which the C3 does
not have, so such a book failed there anyway, by running out of memory; 4096 keeps the index
within a block the C3 can give while a book is open. No book of the test corpus or the golden
trace comes near it, so no page changes, and nothing changes on the X4 Pro and the PC.

The library parameters with defaults: `ZipLimits` of paperust-formats (above; the directory's
4 MiB is the same everywhere, as it bounds only the time to open), `CssRules` and
`Typesetting`, which are switches rather than limits, and `Server::set_read_cap` of
paperust-remote.

The constants that stay, by why they are not per board. Counted over this repository and the
sibling libraries, 356 named limits, chunk sizes and caps: 101 in paperust-net, 89 in
paperust-formats, 47 in the app, 32 in paperust-image, 23 in paperust-epd, the rest a few per
crate; the firmware adds its pins, timeouts and the two chips' memory settings.

| Kind | Examples (value, where) | Why one value everywhere |
| --- | --- | --- |
| They decide the pages, the chapters or the positions | `MAX_RUN_BYTES` 256 (doc, the pieces a position names), `MAX_WORDS_PER_BLOCK` 512 (layout, the window of the line breaking), `MAX_SECTIONS` 1000 and `MAX_TOC_ENTRIES` 1000, `MAX_SECTION_TITLE_BYTES` 120, `MAX_KEPT_HEADING_LINES` 4, `MAX_PENDING_ANCHORS` 32 (layout), `TEXT_RUN_BYTES` 32 KiB (the HTML normalizer cuts text there), `MAX_WORD_BYTES` 100 to 200, `MAX_STYLE_SHEET_BYTES` 64 KiB (a book with a larger sheet is read without any), `MAX_SELECTORS` 512, `MAX_DECLARATIONS` 2048, `MAX_MATCHES` 64 (CSS), `MAX_BINARIES` 1000 (FB2), `LANGUAGE_SAMPLE_BYTES` 4096 (text), the reader's `BATCH_PAGES` 5 (the pages of the formats without the HTML rules depend on it) | A book must read the same on every board (D8: the same features; the page cache and the places of D5 depend on them). A smaller value on the C3 would change its pages. |
| The C++ firmware had them, and a book reads as it did | `MAX_COVER_IMAGE_BYTES` 512 KiB, `MAX_COVER_PAGE_BYTES` 64 KiB, `MAX_COVER_LINKS` 32, `MAX_COVER_DEPTH` 50 (cover search), Thai `MAX_SEGMENT_TEXT_BYTES` 511 (text), `MAX_WORD_BYTES` 160 and `MAX_WORD_CHARS` 70 (hyphen) | The same reason; they are small. |
| They bound one element or one request of damaged or hostile input to a few KiB | `MAX_DEPTH` 100 (FB2, HTML: one bit per level in a `u128`), `MAX_OPEN_ELEMENTS` 10,000 and `MAX_OPEN_NAME_BYTES` 64 KiB, `MAX_EVENT_BYTES` 128 KiB (formats), `MAX_ID_BYTES`, `MAX_SRC_BYTES`, `MAX_HREF_BYTES`, `MAX_CLASS_BYTES`, `MAX_STYLE_BYTES`, `MAX_LINE_BYTES` 64 KiB (Markdown), `MAX_TAG_BYTES`, `MAX_PAGE_LEN` 32 KiB (page store), most of the about 100 caps of paperust-net (names, UUIDs, JSON fields, URIs, header lines, chunk lines) | No real input comes near them; they only stop growth. A real book never needs a larger value on the S3, and a smaller one on the C3 would only cut real books sooner. |
| They are part of a file format or a protocol | the zip, PNG, JPEG, BMP and `.epdfont` structure sizes, `DICT_SIZE` 32 KiB (deflate), `MAX_RECORD_LEN` (24 bits) and `MAX_WORD_BYTES` 0x3fff (fields of the page records), `APP_SLOT_SIZE` (the partition table), `UPLOAD_CHUNK` 1436 (one TCP segment), IPP and PWG header sizes | Fixed by the format. |
| They bound files written to the card or streamed, not memory | `MAX_UNPACKED_BYTES` 64 MiB, `MAX_IMAGE_FILE_BYTES` 16 MiB, `MAX_FB2_COVER_BYTES` 16 MiB (formats, app), `MAX_FONT_BYTES` and `MAX_SLEEP_IMAGE_BYTES` 4 MiB (web), `MAX_BOOK_SIZE` 100 MiB (Calibre), `MAX_FILE_BYTES` 256 MiB (LocalSend), the settings, Wi-Fi, recent, bookmark and statistics files (16 to 192 KiB, read whole but small) | The card's space, the same on every board. |
| Buffers of a few KiB | read chunks of 256 B to 4 KiB in formats, net, the page store and the firmware update, the zip pieces (1 and 2 KiB, 256 B), `COPY_CHUNK` 4 KiB | A smaller buffer on the C3 would save a few KiB at most, at the price of more reads; not worth two code paths. |
| Counts of the interface | `MAX_RECENT` 20, `MAX_BOOKMARKS` 50, `MAX_FAMILIES` 64, `MAX_NETWORKS` 8, `MAX_PRINTOUTS` 64, `MAX_DIRTY` 8 (gfx), `MAX_NET_EVENTS` 8 (runtime), `MAX_QUEUED` 64 (remote) | The same screens on every board. |
| The firmware of one chip | `PSRAM_FROM_BYTES` 16 KiB and `INTERNAL_RESERVE_BYTES` 64 KiB (the S3's allocator), `CHUNK` 4092 and `DMA_BYTES` 4096 bytes (the C3's SPI) | Only one board has them. |

The image limits of paperust-image (2048 × 3072, a progressive JPEG up to 512 KiB, a PNG
scanline up to 64 KiB) became one `MemoryBudget` per board in stage 5, step 4 (I4):
`Limits::image_memory` and `Limits::image_max_size`, 120 KiB and 2048 × 3072 on the C3 (what the
converters took there before, so its pages stay), 1 MiB and 8192 × 8192 on the X4 Pro, where a
book with larger pictures may now show them instead of the placeholder.

Limits that would move to `Limits` when a measurement asks for it, each with the stage that
brings it: `MAX_PACKAGE_FILE_BYTES` 4 MiB (an EPUB package read whole, which a stream
would replace, see B9); the threads' stacks of paperust-net (12 to 24 KiB) and the layout
window (`BATCH_PAGES`, `LOOKAHEAD_PAGES`; stage 3 and G10), with the C3's radio measurement.

## Fonts: .epdfont version 2 and a glyph cache (B8)

Version 1 of `.epdfont` has whole-pixel advances (`u8`), no kerning and no glyph identifiers, and
a family from the card was read into memory whole: 280 KiB at the peak on the X3 for the novel in
a family of two faces, the largest block the reader asked for. Version 2 (specified in the
README of paperust-fonts) is a header with a section count and a directory of tagged sections:
`METR` (line height, ascender, descender, the unit of the advances: 16 to a pixel), `CMAP`
(intervals of code points), `GLYF` (per glyph: its box, the whole advance of version 1, the
advance in sixteenths, a left and a right kerning class, where its bitmap is), `KERN` (a matrix
of left by right classes, cells of 1 or 2 bytes in sixteenths), `NAME` (strings by identifier:
family, style, source, license, converter) and `BITS`. A reader skips the sections it does not
know and reads the known prefix of each record, whose size the array gives, so a later writer
adds sections and fields without a new version. Kerning by classes: Roboto's 52,000 pairs per
face are 81 to 91 left by 101 to 105 right classes, 8 to 19 KB a face, where a list of pairs
would take 310 KB.

Reading (paperust-fonts):

- `EpdFont` reads both versions: from memory (`parse`, `from_shared`; every interval and glyph
  checked once) or from a file in place (`open(file, &GlyphCache)`): the header, the directory,
  the section headers and all the intervals (sorted, disjoint, inside the glyph table, read in
  pieces of 768 bytes) are read and checked, then glyphs as they are needed. A line height of 0
  or past 1024 pixels is refused. A face is 72 bytes, as in version 1 (a test keeps it; the
  reader holds dozens).
- `GlyphCache::new(budget)` is shared by the faces of a family: half the budget for glyph slots
  of 32 bytes (an LRU list keyed by face and glyph, found by a Fibonacci hash: 227 slots in 16
  KiB; the bitmap's place in the ring in 32 bits, cleared before they could repeat), a
  sixteenth for kerning cells (direct-mapped), the rest a ring of bitmaps (a bitmap older than
  half a ring is copied to its head when used, so the glyphs of every page stay). The first
  split, a quarter for slots of 48 bytes, gave 78 slots, fewer than a page of Cyrillic in two
  faces uses. The intervals of a face stay in memory when they take at most 4 KiB
  (`MAX_INTERVAL_BYTES`), otherwise they are searched in the file. A budget below 4 KiB is
  raised to it.
- Bitmaps are lent to a closure (`with_bitmap`), as a font in a file has none to borrow; a
  bitmap larger than the ring goes through a scratch buffer.
- A failed read marks the face (`read_failed`): the glyph is missing, no panic, no retry.
- `Spacing { fractional, kerning }` and `place` put the glyphs of a word at the pixel nearest a
  pen in sixteenths, with the kerning of the classes of neighbouring base glyphs;
  `Spacing::WHOLE` measures and draws exactly as version 1 (Arabic and Thai always do).
- `FontBuilder` writes version 2; the converter `tools/epdfont` (a binary of the workspace, the
  one user of ttf-parser) converts version 1 or 2, adding the fractional advances and the
  kerning of an outline font at the pixel size the bitmaps were made at (given, or the roundest
  size, in steps of 1/64 px, of the longest run of sizes at which the most rounded outline
  advances equal the whole advances), with the kern lookups of every script merged (a face has
  one kerning), and its copyright, license and license URL as name 4.

The built-in fonts are version 2, read in place from flash as before. The twelve reader faces
were converted with Roboto 3.016 (the bitmaps match its outlines at 25, 29, 33 and 38 px: 917
to 923 of 926 rounded advances agree) with fractional advances but no kerning, which would take
162 KB of flash before the layout uses it (B7 converts them again with it; kerned copies of the
small faces are the test data of `Typesetting::FINE`); the UI faces (Ubuntu, Noto Sans) have
whole advances. Every face names its family, style, source and license; the licenses (SIL Open
Font License 1.1, Ubuntu Font Licence 1.0) are in NOTICE and `crates/paperust-builtin-fonts/
LICENSES`. The inputs are pinned (`tools/fonts/convert.sh`: the faces of version 1 at
`69298d6`, the Roboto release by URL and SHA-256, the size of each face): `just fonts`
converts them and `just fonts-check` checks the assets byte for byte. The bitmaps and the whole
advances are those of version 1, so with the switches below off every page is the same: the
page digests and snapshots are unchanged, and the golden trace against `69298d6` gives 949
cases, 0 differ. The assets grow by 54,736 bytes (2,328,723 to 2,383,459): 2 bytes per glyph
record, the 1/16 advances, and the names.

The app (`fonts.rs`, `ctx.rs`, `reader`, `shell`): a family from the card is opened in place
(`Storage::open_std`) with one `GlyphCache` of `Limits::glyph_cache`, 16 KiB on the C3 and 32
KiB on the X4 Pro, its files kept open (two of the eight the card is mounted with) while a book
is open or being opened: with no book, after any screen change or step, the family lets its
files and cache go, so the web server never replaces a face under an open handle and the home
and Wi-Fi screens hold none; the next book loads it again. A storage
without platform files (the tests' memory storage) still reads them whole, up to
`MAX_FONT_BYTES`. When the file stops reading (the card removed), `extend_step` and `draw_on`
see `read_failed`, the layout stops with `AppError::FontLost`, the shell forgets the family
(the renderer and memory let it go) and opens the book again at its place with the built-in
font, as after a change of the font; the family is tried again when the settings screen lists
the fonts. The C3 logs the counts of the cache (`glyph cache: ...`) when a book opens and closes.
The web file manager takes uploads of version 1 and 2 (the magic and the version are checked).

Over a Markdown book of 150 paragraphs of Cyrillic and Latin in a regular (version 1) and a
bold face (version 2), about 200 glyphs a page, and Greek, on the C3 profile (`shell::tests`, a
cache of 16 KiB): the layout of the book and 8 page turns took 46,423 glyph hits and 103 misses
(99.8 %), 4,174 bitmap hits and 80 misses (98.1 %), 200 reads of 9,435 bytes, and no turn read
the card. Heap, `just heap` (the novel in that family on the X3,
a new case): the novel opened cold peaks at 169.6 KiB against 432.0 KiB on `main` (the X4
167.2 against 427.7): the whole read of 280 KiB is gone, and the cache takes 16.3 KiB (its 16
KiB and the intervals); the same novel in the built-in font peaks at 151.8 KiB. Every other case
of `just heap` is that of `main` to 0.1 KiB: the built-in faces are read in place as before, and
a face takes the 72 bytes of version 1 again (at first it took 136, which showed as 5.5 KiB more
on every screen of the C3). The budget of the cache is the one difference per frame, and only
while a family from the card is in use.

Fractional advances and kerning are two switches of `Typesetting` (`fractional_advances`,
`kerning`), off in version 3 and on in version 4 (B7, which converted the reader faces again
with kerning); `Typesetting::FINE` was version 3 with both, and `Typesetting::spacing` gives the measure (`FontMeasure::with_spacing`) and the
renderer (`draw_text_spaced`) the same `Spacing`. With them on, the typesetting test of the app
(every book of the corpus in two layouts) keeps the text of version 3 and opens every place
saved in version 3 on a page that holds its word, and changes 21,615 pages of about 66,000
(txt 2,324, Markdown 2,488, FB2 5,693, HTML and EPUB 11,110). They are not on by default yet:
the gain is visible but small (`draw_pages_with_fine_spacing` draws pages both ways into
`out/b8`: the letters of a word more evenly spaced, kerned pairs closer), and the
`Shaper` of B7 changes the measuring of every word again; turning them on with it made one
new layout version instead of two, and every book on the card is laid out again once.

The C3 image grows by 68,608 bytes (4,789,088 against 4,720,480), the X4 Pro image by 72,208
(4,763,408 against 4,691,200): 54,736 bytes are the new data of the built-in fonts, and 14 to 17
KB code: the reading in place and the glyph cache, the parsing of version 2 beside version 1,
the placing with fractional advances and kerning and its drawing, and the fallback of a lost
font. With the kerning in the faces (the first conversion) the C3 image was 231 KB larger.

## Shaping, bidi and CJK line breaks: layout version 4 (B7)

A word was measured by the box of its ink (Arabic and Thai words by the sum of their advances)
and drawn by a loop of the renderer of its own; right-to-left text only flipped the alignment,
and every CJK character was a word with a space before it. B7 puts measuring and drawing on one
`Shaper`, adds a minimal bidi and CJK line breaking, and turns them on with the fine metrics of
B8 in one new layout version.

The `Shaper` (paperust-fonts, `shape.rs`) places the glyphs of a `Run` (text in one direction,
`Dir` of paperust-text) in a font: `shape(run, font, bitmaps, f)` hands each glyph in drawing
order, left to right, to `f` as a `GlyphPos` (code point after joining and mirroring, glyph,
origin in whole pixels from the run's start) with its bitmap when asked, and returns the
`Extent` (where the pen ends, the box of the ink); `width(run, font)` is what the layout
measures. Nothing is allocated per glyph: a run is placed as it is read, and one that is
reordered or joined is decoded into a buffer of 64 code points on the stack (`STACK_CODEPOINTS`;
a longer run, which no word of the corpus is, takes a heap buffer). `TextShaper` is the
reader's: `TextShaper::VERSION_3` is the shaping of version 3 exactly (the old loops of the
renderer moved into it), and with `runs` on (version 4) a run is drawn by a pen in sixteenths
of a pixel with the kerning of the font's classes between base glyphs, Arabic letters joined to
the presentation forms of the font in logical order (`arabic::join_in_place_with`: a letter
whose forms the font lacks is drawn as itself and joins nothing; the letters of Persian and
Urdu join too), a right-to-left run from its end with its brackets mirrored, Thai text in
clusters, and marks over their base (combining marks and the other non-spacing marks of bidi:
harakat and Hebrew points, which take no advance and keep the kerning of the letters around
them). `FontMeasure::with_shaper` measures with a shaper and `Canvas::draw_run` of
paperust-gfx draws with any shaper, so the layout and the renderer cannot drift: the reader
measures and draws with `Typesetting::shaper()`. The screens, the remote mirror and the gray
planes go through the same `draw_run`; the UI text keeps `TextShaper::VERSION_3` (the UI faces
have whole advances and no kerning), so no screen changed.

Bidi (paperust-text, `bidi.rs`) is UAX #9 without explicit embeddings and isolates (the
`Direction` event of a block is the only explicit level) and without bracket pairs (N0): the
classes of the characters by a table of ranges, the paragraph level from a `Direction` of `Ltr`
or `Rtl` (HTML and EPUB give them for `dir` and `direction`, and `Auto` after the element) or
else the first strong character (P2, P3), boundary neutrals removed for the rules (X9), the
weak types (W1 to W7, a mark at the start of a paragraph taking its direction), the neutrals between
strong types (N1, N2), the implicit levels (I1, I2), separators and white space before them or
at the end at the paragraph level (L1), reordering by levels (L2) and mirroring (L4). The layout resolves a block
a word at a time: each word gets a `Context` (the strong type before it, the one after it, from
the words around it in the window) that gives the same levels as the whole paragraph would, so
no buffer of the paragraph is needed. A word of more than one level is split into pieces of one
level, each a `LineWord` with `rtl` set for odd levels; a line is reordered (L2) over its pieces
and the gaps between them, set from its start, or from the right edge in a right-to-left
paragraph; the gap between two glued pieces takes the lower of their levels, so it stays between
them. The page record keeps `rtl` in bit 15 of a word's `x`.

Line breaking (paperust-text, `linebreak.rs`) is the part of UAX #14 that CJK text needs: a
break is allowed between two characters only next to an ideographic one (class ID: Han, kana,
Hangul syllables, CJK symbols), and not before closing punctuation, small kana, the prolonged
sound mark, iteration marks or other non-starters (CL, CP, EX, IS, NS, SY), nor after opening
punctuation (OP), nor next to glue (GL, WJ, ZWJ) or before combining marks and variation
selectors, nor inside a number with its prefix and postfix (NU, PR, PO: fullwidth `１２`,
`５０％`, `￥５`); halfwidth katakana are ideographic. Other words break at spaces as before. The pieces of a word broken so are glued: no gap between them, stretched like spaces
in a justified line. Thai text is not segmented (it has no spaces between words; a dictionary
would be needed), as before.

`Typesetting` has a switch for each rule of version 4, and `CURRENT` (`VERSION_4`) turns them
all on; `LAYOUT_VERSION` is 4, so every cached book is laid out again once:

| Rule | What changes on the page |
| --- | --- |
| `fractional_advances` | The glyphs of a word advance by the font's advances in sixteenths of a pixel, each at the pixel nearest its pen: letters more evenly spaced, words a pixel or so narrower or wider. |
| `kerning` | The kerning classes of the font move pairs of glyphs closer or apart (`AV`, `To`, `r.`). |
| `advance_widths` | A word is as wide as its advance (where the pen ends) rather than the box of its ink, so the space between two words is the font's space and side bearings: lines hold a little less. |
| `bidi` | Right-to-left and mixed text is read by UAX #9: Arabic and Hebrew from the right, Latin words and numbers among them from the left, brackets and punctuation where they belong ("(Lorem Ipsum)" in an Arabic line was drawn "Ipsum) (Lorem"). |
| `cjk_breaks` | CJK words break between characters by kinsoku instead of every character being a word with a space before it: no spaces in CJK text, no line that starts with "。" or "ょ" or ends with "「". |

The built-in reader faces were converted again with the kerning of Roboto (`tools/fonts/
convert.sh`; `just fonts-check` reproduces them byte for byte): 30,524 bytes more for the
twelve faces (2,088,399 to 2,118,923), with the same bitmaps and advances. Their kerning
matrices are 5 % full (about 870 of 8,500 cells), so they are stored as sparse rows, `KERN`
format 1 of paperust-fonts (each left class's pairs that kern, sorted for a binary search),
which an older reader ignores; the dense matrices of format 0 took 164,940 bytes. so the pages of
version 3 are the same with them (the digests of version 3 unchanged). The kerned copies of
the small faces in the tests, `Typesetting::FINE` and `Typesetting::VERSION_2` (B5) and
`CssRules::VERSION_1` (B6) with their digest tables are gone: version 3 is the baseline now
(`Typesetting::VERSION_3` and its page digests stay, as the shaping of the screens is version
3's anyway).

What each rule changes, measured by `crates/paperust-app/tests/typesetting.rs` over every book
of the corpus of paperust-formats in two layouts (pages changed of the pages of version 3, and
the pages after):

| Rule | Plain text (2551) | Markdown (13816) | FB2 (10240) | HTML and EPUB (40891) |
| --- | --- | --- | --- | --- |
| `fractional_advances` | 2242 (2553) | 2483 (13817) | 3454 | 8865 (40911) |
| `kerning` | 977 (2548) | 238 | 2853 | 4830 |
| `advance_widths` | 2174 (2568) | 13107 (14490) | 5121 (10250) | 11936 (40909) |
| `bidi` | 478 | 1008 | 990 | 3254 (40895) |
| `cjk_breaks` | 301 (2546) | 278 | 29 (10239) | 0 |
| all | 2441 | 13446 | 7558 | 16210 |

The test checks for every rule alone and for all of them together that the words of all pages,
concatenated without hyphens, are those of version 3 (a word drawn in pieces or broken into
glued pieces is the same text in the same order); that `bidi` changes only books with
right-to-left text and `cjk_breaks` only books with CJK text; and that the start of every page
of version 3 (a saved place, D5) finds, as `PageStore::page_holding` does, a page of version 4
that holds its word (65,634 places over the corpus, 65,568 of them in the first 7 lines, the
lowest on line 21). The digest tests run with `VERSION_3` against the tables of version 3,
unchanged, and with `CURRENT` against new tables; two page snapshots changed: `scripts.fb2`
(its mixed Arabic lines, whose pieces the text dump shows with a space between them, as
"( Lorem Ipsum )") and `features.md` (lines that break elsewhere). The review of B7 (explicit
directions, marks, missing forms, glued gaps, fullwidth numbers, joiners) changed the page
digests of version 4 of 16 of 386 books, `scripts.fb2` again (an ideograph, a zero-width joiner
and an ideograph are one word now), and the event digests of 68 of 258 HTML and EPUB inputs
(those with `dir` or `direction`). An ignored test
(`draw_pages_of_version_3_and_4`) draws pages of both versions side by side into `out/b7`.
A fuzz target, `shape` (`crates/paperust-gfx/fuzz`), runs hostile text through bidi, line
breaking and the shaper as the layout measures and the renderer draws it, and checks that the
levels of a line are a permutation when reordered, that a word resolved with its context has a
level per code point, and that a run measures as it is placed.

Known limits, left as they are:

- No explicit embeddings, overrides or isolates (the control characters are classes of their
  own, BN), no bracket pairs (N0): a bracket takes the direction of the text around it, which
  is what N0 gives in most text but not all.
- The context of a word comes from its 512-word window; a paragraph longer than the window may
  resolve the neutrals at a window's edge as the paragraph direction.
- The built-in faces have no Hebrew and no CJK glyphs: such text shows the replacement glyph
  in its right order and with its right breaks, and a card font gives the glyphs.
- Arabic is joined only where the font has the presentation forms, letter by letter: the
  built-in faces have those of Arabic (FE70 to FEFC) but not those of Persian and Urdu (FB50 to
  FDFF), so Peh, Tcheh, Jeh, Keheh, Gaf and Farsi Yeh are drawn unjoined, as are the letters of
  a card font without forms.
- Plain text, Markdown and FB2 have no direction markup: their sources turn the rest of a book
  right to left from its first Arabic word (`Direction::Rtl`), and before it each paragraph
  takes its own direction (`Auto`).
- Thai is not broken between words, and there is no hyphenation of CJK, Thai or Arabic.

The cost: no allocation more per page turn (13 or 14, 50 KB on the X4 Pro and 54 KB on the
X3, generated EPUB and TXT novels, as on `main`): a word is shaped on the stack, and the bidi
contexts and pieces are made only for a paragraph with right-to-left text. The peak heap of
`just heap` is that of `main` (`6a67295`) within 1.0 KiB in every case but two: the cold EPUB
novel on the X4, 3.0 KiB above, where the peak now falls while the lines of a 512-word window
are extracted (11.7 KiB of lines and widths) rather than in `extend_step`, and the cold
Markdown novel on the X3, 20.4 KiB below, whose peak was on the home screen before; with the
rules of version 3 in the same build the novel peaks at 147.2 KiB (`main` 146.8), so the code
costs no memory and the new pages only move the moment massif catches. The C3 image is 50.8 KB
larger (4,839,936 bytes against 4,789,088), the X4 Pro image 52.2 KB (4,815,632 against
4,763,408): 30.5 KB of kerning in the reader faces (sparse rows; 164.9 KB as matrices), and
20.3 to 21.7 KB of code and tables: the bidi classes (243 ranges) and line-break classes
(181 ranges), about 5 KB, the joining forms of Persian and Urdu, the resolution
of levels and the reordering of lines, the shaper of version 4 beside that of version 3, the
pieces and glued words of the line breaking. The golden trace against `6a67295` differs in 675
of 949 cases (the default card 315, the EPUB card 180, the FB2 card 156, the card of many books
24): 662 in page images only, 12 also in the number of frames, where the progress and refresh
frames follow the changed page counts, and one where a scripted walk lands on another screen
(a frame the same case showed earlier) as a book has another number of pages. The screens draw
with the shaping of version 3, and the UI and gfx goldens are unchanged.

## Typographic scale: layout version 5 (G6)

Built 2026-12-20. Headings, the font sizes of style sheets and small capitals are drawn at the
sizes the font has, never by scaling a bitmap.

**Sizes in the events** (paperust-doc, additive): `Block::size` (the size of a block's text in
percent of the body text; `None`, the size of its role), `Block::line_height` (in percent of
the font size, as CSS gives it; `None`, the font's own), `InlineStyle::size` (a run's size in
percent of its block's, 100 by default), `InlineStyle::small_caps` and `InlineStyle::baseline`
(normal, raised for `sup`, lowered for `sub`). Their debug forms leave out the defaults, so the
digests of events and pages that do not use them stay.

**Size steps** (paperust-layout). A size is a step from the body text: 0 for the body text, -1
the next size down, +1 the next up. `TextMeasure::size_step(from, percent)` finds the size of
the font whose line height is nearest `percent` of the body text's (integer arithmetic, a tie
keeps `from`), and `TextMeasure::at_step` measures at it. `FontMeasure::with_sizes` holds up to
`MAX_SIZES` (8) faces around the body text; a measure of one face (a family from the card, or
a test) has one size, so every step is that size and nothing changes. The reader measures with
the four sizes of the built-in reader face, extra small, small, medium and large (lines of 25,
29, 33 and 38 px, about 15 % apart), the body text being the size of the setting.

| What | Size | With the built-in face |
| --- | --- | --- |
| `Heading(1)`: `h1`, an FB2 `title` of a body, a Markdown `#` | 132 % (`HEADING_SIZES`) | up to two sizes up, limited by the largest face |
| `Heading(2)`: `h2`, an FB2 section title, `##` | 115 % | up to one size up, limited by the largest face |
| `Heading(3)` to `(6)` | 100 % | the body size, bold |
| CSS keywords | `xx-small` 60 %, `x-small` 75 %, `small` 89 %, `medium` 100 %, `large` 120 %, `x-large` 150 %, `xx-large` 200 %, `xxx-large` 300 % of the body text | nearest size |
| CSS `em`, `%`, `smaller` (0.83), `larger` (1.2) | of the parent's size | nearest size |
| CSS `rem` | of the size of `html` | nearest size |
| CSS `px`, `pt` | of the body text, 16 px and 12 pt being 100 % (CSS's medium) | nearest size |
| `font-size` of `html` and `body` | the body text stays at the reader's size (100 %); that of `html` is what `rem` is of | none |
| other units, bare numbers | left out | none |
| `small`, `sub`, `sup`; `big` | 0.83 em; 1.2 em, unless the style sheet gives a size | nearest size |
| any size | within 50 % and 300 % of the body text | at most the largest, at least the smallest |
| small capitals | lower-case letters as capitals at 80 % (`SMALL_CAPS_PERCENT`) | one size down |

A heading takes the size of its level unless the style sheet gives it one of its own (an
inherited size does not count, so a size on a `section` leaves headings to their levels). A
word whose letters change size (small capitals) is laid out as runs, each a `LineWord` with its
size; combining marks stay with their letter. Markup inside a word (`note<sup>12</sup>`,
`<span>T</span>he`, `<b>bold</b>er`) ends a run, and the rest of the word comes in a run with
`glue` (FB2 and Markdown have emitted it since version 4, the HTML parser with
`CssRules::glue`); the layout joins a glued run to the word before it
(`Typesetting::joined_runs`): no space between them, no stretch in a justified line, and no line
break, so a word cut by markup moves to the next line whole (unless it starts the line, when it
breaks as a word wider than the line does). Without `joined_runs` a glued run was a word of its
own, a space before it and a line break allowed, as in version 4.

`line-height` takes a number (a factor of the font size, which the elements inside inherit as
a factor), a percentage, `em` or `px` (a length, which the elements inside inherit as the length
it computes to where it is set, as CSS does), and `normal`; other units are left out. That of
`html` and `body` is left out too: the line spacing of the reader's settings is the body
text's, and only line heights set on elements below `body` change it. The `font` shorthand is
not read (neither its size nor its line height nor its `small-caps`); `font-variant` and
`font-variant-caps` give small capitals when a word of their value is `small-caps`,
`all-small-caps`, `petite-caps` or `all-petite-caps`.

A line is as tall as the line height of its largest size, times the line spacing setting and
the block's line height (`line_height_scale`: CSS `normal` is taken as 1.2, and a line is never
closer than the font's nor more than twice as far apart); paragraph spacing, gaps and pictures
keep the body text's. The space between words and the indent are those of the block's size.
The renderer draws each word with the face of its size, the words of a line on the baseline of
its largest ascender; a raised word (`sup`) half the ascender of its size above it, a lowered
one (`sub`) a quarter below (`LineWord::raise`). The line keeps its height, so a raised word may
reach into the spacing above it.

**Switches**: `Typesetting::heading_sizes` and `joined_runs` (layout), and
`CssRules::font_size`, `line_height`, `small_caps` and `glue` (parser version 3), all on in
`CURRENT`. `Typesetting::VERSION_4` and
`CssRules::VERSION_2` give the pages of layout version 4 and parser version 2 byte for byte,
with the four sizes measured: their digest tables stay in the tests of paperust-app, beside
those of version 5. `LAYOUT_VERSION` went from 4 to 5 and `PARSER_VERSION` from 2 to 3, so
cached pages are laid out again. The page records of `pages.bin` keep the step of each word in
the x of its span, and its baseline in two bits of its length, which leaves twelve (format 5).

**What changed** (`tests/scale.rs` of paperust-app: every book of the corpus in two layouts,
each part alone against version 4 and all together; the text of every book is that of version
4, in capitals with small capitals, and every place saved in version 4 opens on a page that
holds its word):

| Part | Books changed | Pages changed | Why |
| --- | --- | --- | --- |
| `heading_sizes` | 0 of 55 plain text, 35 of 70 Markdown, 58 of 94 FB2, 88 of 167 HTML and EPUB | 0, 1,526 of 14,493, 6,554 of 10,245, 10,723 of 40,942 | exactly the books with a heading of level 1 or 2 (checked by book: a page changes if and only if it holds a word of a heading size); FB2 changes most, as every book starts with a title two sizes up and every page after it moves |
| `font_size` | 7 HTML and EPUB | 59 | `sup` of the generated footnotes (alone and in the four books made of them) and the generated book of every CSS property |
| `line_height` | 1 | 13 | the generated book of every property only: no test book gives a line height |
| `small_caps` | 1 | 2 | likewise |
| `glue` (with `joined_runs`) | 26 Markdown, 8 FB2, 13 HTML and EPUB | 213, 310, 967 | the books with a word cut by markup (`**modi quis**,`, a note number, bold or italic inside a word), whose parts no longer split at a line end or take a space; listed by kind in `GLUED` |
| all | 42 Markdown, 60 FB2, 94 HTML and EPUB | 1,667, 6,722, 11,128 | the union |

Examples (`cargo test --release -p paperust-app --test scale -- --ignored draw` draws pages of
both versions side by side into `out/g6/`): the title of `reference.fb2` two sizes up; the
headings of `headings.html` (48 pages become 54, as the larger headings take more lines and are
kept with their text); in `css.epub`, `small`, `sup` and `13px` a size down, `big` and `large`
one size up, `15pt` and `1.4rem` two, `line-height: 1.6` spreading the lines of a `div`, and a
paragraph of small capitals; the note numbers of the generated footnotes raised.

**Cost**: the built-in faces of every size were in flash already, so the sizes cost no RAM;
a family from the card has one size, and its glyph cache sees no other face (on the C3, a
Markdown book with two headings to every paragraph laid out and read for 8 page turns: glyph
hits 99.8 %, bitmap hits 97.2 % against 98.1 % without headings, no bitmap read on a page turn
after the first). The peak heap of `just heap` is that of `main` (`e6e9c1b`) within 3.1 KiB
below and 3.1 KiB above (an EPUB book on the X3 with the radio on, whose peak now falls while a
window of lines is laid out; 2 % of its 157 KiB). Allocations per page turn over `Shell::handle` (counting allocator, generated EPUB,
FB2 and Markdown novels and `reference.fb2`, profiles Full and Lite) are those of `main`: 11,
once 12, of 1.4 to 2.7 KB. The word of the layout stays 32 bytes (the size step in four bits
of its flags, with the font style, the baseline and whether it is joined to the word before).
The C3 image is 13,280 bytes larger (4,943,680), the X4 Pro image 14,192 (4,921,728); of the
12.5 KB of code that `nm` finds more on the C3, 6.9 KB are the CSS of paperust-formats (the
declarations, the sizes on the stack of elements), 4.7 KB the layout (runs of sizes, small
capitals, joined words) and 1.2 KB the app. The golden trace against `e6e9c1b`: 0 of 973 cases
differ with the scale wired but off, 473 with it on (default card 216, EPUB card 139, FB2 card
104, card of many books 14), 445 in page images only, 28 also in the number of frames, where the
page counts move the progress and the chapter jumps. The book fuzz targets measure with the four sizes and ran 60 s each
without a finding.

Not done: **drop caps** (an initial two or three lines tall needs lines of two widths beside it,
a float the paginator does not have, and a rule for a page that ends inside the drop; more than
a day to do robustly), sizes between those of the font (no scaling of bitmaps, by design), and
the sizes of a family from the card, which has one.

## Notes: parser version 4 (G1)

Built 2026-12-20. A reference to a note is marked on its word, the note bodies a book keeps
for them are left out of the reading flow, and the reader shows a note in a popup over the
page, laid out alone at the reader's style.

**Events** (paperust-doc, additive). `NoteRef { spine, id }` follows the word that refers to a
note (its position is the reference's end, so positions never go back): `id` is the target's
id, `spine` the file it is in (an EPUB link to another document names that document's spine).
`NoteStart(id)` and `NoteEnd` mark a note body; in the reading flow they come back to back at
the body's position and its text is not read. `NoteId { spine, id: u64 }` names a note by the
64-bit FNV-1a hash of its id (`NoteId::new`), the key of the index and of the references kept
on pages. `EventSource::select_note(note, at)` turns a source into the source of one note: the
events of its body between `NoteStart` and `NoteEnd`, read from `at` (the body's byte in its
file, a hint) or from the start of its file; `NoteEvents` ends the stream at `NoteEnd`. A
source that has no notes answers `Unsupported` (plain text).

**What a note is** (paperust-formats, behind `CssRules::notes`, bit 9):

| Format | Reference | Body, left out of the flow |
| --- | --- | --- |
| EPUB, HTML | a link of `epub:type` or `role` `noteref` (`doc-noteref`); or a link whose words are all raised (`sup`) note marks: digits, `*`, `†`, `‡`, `§`, `¶`, `#`, in brackets or not | an element of `epub:type` or `role` `footnote` (`doc-footnote`) with an id |
| FB2 | `<a type="note">` with an `l:href` (any prefix of the xlink namespace) to `#id` | a `section` with an id in a `body` after the first |
| Markdown | `[^label]`, shown as the label raised | `[^label]: text` to the next blank line or the next definition |

End notes and rear notes (`endnote`, `rearnote`, `doc-endnote`) stay in the flow, a chapter of
notes to read through, and still open alone in the popup. Anything else stays as it was: a plain
link, an `aside` without a note type (the notes of
`long.epub` in the golden trace: their references are found by their raised numbers, their
text stays in the flow), a `section` of the first FB2 body. A note selected alone is the body
with its id; in HTML an element of the text (`a`, `span`, `sup`: a number in front of the
note) starts a note that runs to the end of the block around it, any other element is the
note to its end; an `<a name>` of older books is an id. A link's path and fragment and the ids
are compared with their `%XX` escapes decoded. Ids longer than 256 bytes (HTML) or 128 (FB2),
and Markdown labels longer than 64, are not notes.

**Layout** (paperust-layout). The word before a `NoteRef` gets the flag `NOTE` and its page
keeps it in `Page::notes` (`PageNote { line, word, note }`, 16 bytes; one list per page, so that a
line costs nothing), at most `MAX_NOTES_PER_BATCH` (64) a batch;
`NoteStart` and `NoteEnd` are skipped in the flow. With `Paginated::with_note_index` the
paginator keeps the position of every note body it passes (`take_notes`), up to 64 a batch.
`LAYOUT_VERSION` stays 5: no page of a book without notes changes.

**Storage** (paperust-app). The page records of `pages.bin` (format 6) end with an optional
table of the references of the page: a count and, per reference, the word and the `NoteId`
(12 bytes); a page without references has none, so its record is that of format 5 with the new
version. `notes.bin` beside the pages is the note index, only for FB2, whose source reads a note
from the position it is given (`Format::seeks_notes`; the other formats read the note's file from
its start anyway), made when the first note is found: a 32-byte header (`PRNT`, version 1,
the key of the pages) and records of 16 bytes (the id, the spine, the byte of the body),
appended after every batch with the pages, at most 16,384 (256 KiB on the card), never held in
memory (searched 32 records at a time). It is a hint: a note it lacks, or holds at a wrong
place, is read from the start of its file, which costs time and nothing else. While the layout
goes on the index is searched through its open file, as FatFs does not open a file again that
is open for writing.

**The popup** (paperust-app, `screens/note.rs`). `book::note_pages` opens a second source of
the book (`paperust_formats::open_again`: an archive entry that the reader's source unpacked
is read as it is, not unpacked again under it), selects the note and lays it out with the reader's settings at the width of the page
and the height of the sheet (two fifths of the screen), at most `MAX_NOTE_PAGES` (8): a longer
note is cut there, and its last page says so ("8/8+"). The sheet is drawn over the bottom of the
page with a rule above it, a line of the page it cuts through covered whole, a hint ("Back:
close") and the page of the note ("2/8"); a turn of the note's pages draws the sheet only. The
reader's place does not change: the popup is a screen over the reader, which closes back to the
page as it was. On the X3 and X4 (`Limits::note_block`, 48 KiB) a message ("Opening the note")
comes first, the layout of the book stops, its parser freed, and goes on at the next idle time
from the start of its last part laid out to its end; without a free block of 48 KiB a notice
("Not enough memory for the note") shows instead of the note.

| Board | Opens a note | In the popup |
| --- | --- | --- |
| X4 Pro (touch) | a tap on a reference: within 12 px beside its word, anywhere on its line with half the gap to the next (the nearest reference wins; never on the side margins, where taps turn pages); the book menu, as below | a tap on the sheet: the next page, on the last page closes; a swipe: next or previous page; a tap above the sheet, Back or Power: close; Down and Up turn pages |
| X3, X4 (buttons) | the book menu: "Notes on this page", a row after the bookmark row only on a page with references; one note opens at once, more open a list ("Note 1", "Note *") | Down and Up: the pages of the note; Back or Power: close |

The remote image mirrors every frame the panel gets, so the popup is mirrored as any screen.
Notes at the bottom of the page (as printed books place them) are not done and are not planned
here: they need the paginator to reserve room at the foot of a page for bodies it has not read
yet, and change every page of a book with notes.

**Switch and versions**: `CssRules::notes` (on in `VERSION_4` = `CURRENT`, off in `NONE`,
`VERSION_2` and `VERSION_3`, which give the events of parser version 3 byte for byte: their
digest tables stay in the tests). `PARSER_VERSION` went from 3 to 4 and the page store from
format 5 to 6, so every cached book is laid out again once; `LAYOUT_VERSION` stays 5.

**What changed** (`tests/notes.rs` of paperust-app: every FB2, HTML, EPUB and Markdown book of
the corpus laid out with parser version 3 and 4, the references taken off the lines; every
place saved with version 3 (D5) opens on a page with words of its page that the book kept):

| Book | Pages, version 3 | Pages, version 4 | Pages of version 3 not kept as they were | References |
| --- | --- | --- | --- | --- |
| `notes` (FB2, generated: 150 notes) | 42 | 42 | 42 | 150 |
| `footnotes.html`, `footnotes.epub` | 46 | 46 | 4 | 3 |
| `many.epub`, `many without toc.epub` | 321 | 320 | 8 | 3 |
| `too much css.epub` | 104 | 104 | 4 | 3 |
| `random book 0.epub` | 151 | 150 | 8 | 3 |
| `notes.epub` (generated: 240 references, footnotes and rear notes) | 32 | 27 | 22 | 240 |
| `footnotes` (Markdown, generated) | 30 | 21 | 30 | 121 |

Every other FB2, HTML, EPUB and Markdown book of the corpus has the same pages, byte for byte
(plain text has no notes). The generated FB2 book keeps its page count but every page changes:
FB2 never showed the notes body, but a reference was a word of its own after a space, and now
joins the word before it as in the source (`sed.1`). The HTML books with footnotes lose the
bodies of their `aside`s of `epub:type="footnote"` (`notes.epub` keeps its rear notes), the
Markdown book its definitions.

**Cost** (against `main`, `2fbf3b0`). Heap (`just heap`, the application's part): the popup of
a long FB2 note read through its eight pages 110.0 KiB on the X3 (103.4 on the X4), of an EPUB
note in a book laid out to its end 157.1 (161.8), of an EPUB note while the book is still laid
out 123.4 (119.3), and the novel's EPUB with a note per chapter opened cold with a note at once
(`novel-with-notes-cold`) 153.3 (147.7), as the novel alone (153.9, 147.2): on the X3 and X4 the
layout stops for the note (`Limits::note_block`), so that two parsers are never open at once, and
in every scenario the peak is the book's own layout, not the popup. The popup's own share: 42.3
KiB of inflate state for the second reader of the archive (one block, which `note_block`, 48
KiB, asks for) and 8.1 KiB of HTML source for an EPUB note, 16 KiB of words for an FB2 note. The
other scenarios are within 1.1 KiB below and 2.2 KiB above `main`: a page keeps its references in
one list (`Page::notes`), and a line waiting for its page holds them behind one pointer.
Allocations over `Shell::step` (counting allocator, generated EPUB, FB2 and Markdown novels, the
books with notes of the golden trace and the novel with notes): a page turn makes the 11 or 12
allocations of `main`, 2.1 to 2.7 KB; opening a note 233 allocations and 30 KB (FB2) or 355 and
180 KB (EPUB, with the archive's inflate state), turning its pages none or two, closing it two.
The C3 image is 28,480 bytes larger than `main` (4,972,160), the X4 Pro image 26,832
(4,948,560); `llvm-nm` puts 14.5 KB (C3) and 12.9 KB (X4 Pro) of it in functions of notes,
after a sort of the references of a page (3 KB) was dropped. The golden trace against `2fbf3b0`: 45 of
973 cases differ, all on the EPUB card, whose `long.epub` links raised letters to a notes
document: those are references now (the notes stay in the flow, an `aside` without a note
type), so the book menu of their pages has "Notes on this page" and its frame differs, and
three scripts that walk the menu by rows take another path (48 frames become 34, 50 become 47,
23 become 21); 80 page turns of `long.epub` on each board in two settings give the same frames
as `main`. Appended: 25 cases of a card of two books with notes (the menu on every board, with
the popup's pages, the list, a restart and a place saved by an earlier firmware; taps on the X4 Pro).
The book fuzz targets now lay out the first eight notes found in a book alone, as the popup
does; they ran 60 s each without a finding. The fatlock emulation of the golden trace refused
nothing (it found the index opened twice before the popup searched it through its open file).

Not done: notes at the bottom of the page (above), references inside a note (shown as text in
the popup, not followed), links of other kinds (G3), and notes longer than eight pages of the
sheet (cut).

## Links: parser version 5 (G3)

Built 2026-12-21. The words of a link are marked on their page, a thin line is drawn under them,
and the reader follows a link to its target and back.

**Events** (paperust-doc, additive). `LinkStart(Link)` and `LinkEnd` come around the words of a
link: `Link::Internal { spine, id }` (an id of a file of the book; an empty id is the file's
start) or `Link::External(url)`. Links do not nest, and a link never cuts a word: it ends after
the word it ends in, and a word two links cut goes on glued into the second. `Target(id)` stands
where an element with an id starts (and an HTML `<a name>`, and every Markdown heading by the
anchor GitHub gives it from the heading's text as it shows, a repeated anchor with `-1`, `-2`),
whether or not anything links to it. The id of a target is named as a
note is, `NoteId { spine, id: FNV-1a }`. `NoteEvents` (a note read alone) drops all three.

**What a link is** (paperust-formats, behind `CssRules::links`, bit 10):

| Format | In the book | Out of the book |
| --- | --- | --- |
| EPUB, HTML | `<a href>` to `#id`, `other.xhtml#id`, `other.xhtml` (a document of the spine; `%XX` and `.` segments resolved as for notes, a `?query` left out) | a URL with a scheme, or a file the book does not hold |
| FB2 | `<a l:href="#id">` without `type="note"` | `http:`, `mailto:`… |
| Markdown | `[text](#anchor)` | any other URL (an empty one is no link) |

A link that is a reference to a note (G1) stays one: its `NoteRef` comes before its `LinkEnd`,
and the reader opens the note. URLs and ids are cut at 256 bytes (`MAX_RUN_BYTES`); ids are
decoded alike in every format (entities, then `%XX` escapes: `html::decoded_id`).

**Layout** (paperust-layout). The words of a link get the flag `LINK` (the first `LINK_START`),
the line marks the runs of its words with their target, and the page keeps them in
`Page::links` (`PageLink { line, first, last, target }`; `LinkTarget::{Internal(NoteId),
Start(spine), External(Arc<str>)}`), one list per page beside the notes. A link over two lines
is two runs. `LAYOUT_VERSION` stays 5: a page with its links taken off is the page of parser
version 4, but for the glue of a word two links cut.

**Storage** (paperust-app). The page records of `pages.bin` (format 7) end, after the optional
table of references to notes (whose count may now be 0 when links follow), with an optional
table of links: a count and, per run, in the order of the words and each after the one before,
its first and last word among the words of the page, a kind (an id, the start of a file, out of
the book), the spine or the index of the URL and the id's hash (15 bytes); then the URLs of the
page, each once: their count, where each ends, and their bytes, at most 4 KiB
(`MAX_PAGE_URL_BYTES`; a URL past them is kept empty, the link still out of the book). A page
of a list of references (300 links out of the book over two lines each) stays within the 32 KiB
of a record. A page without links has none, so its record is that of format 6. The boxes of a link are measured when the page is drawn, from the words of its runs.

**Finding a target: a scan, not an index.** A target is found by reading the events of its file
from a second source of the book (`book::find_target`, as `note_pages` does): the position of
the first word, picture or marker after the `Target`, the note of a `NoteStart` of that id, or
missing; the page is then the one holding that position (`PageStore::page_holding`). The reader
keeps the last 16 places found (`MAX_LINK_PLACES`). Measured on the host (release) with the
generated novels of `tools/heap/genbook.py` (40 chapters, 1600 ids):

| Book | Scan of the whole book | A target deep in its file | The start of a file | Layout of the book | Index (16 bytes an id) |
| --- | --- | --- | --- | --- | --- |
| `novel-links.epub` (40 documents) | 19.8 ms | 0.52 ms | 0.24 ms | 129.5 ms (1248 pages) | 25.6 KB |
| `novel-links.fb2` (one file) | 7.6 ms | 7.1 ms | — | 114 ms (1253 pages) | 26.2 KB |

The scan costs at most about 6 % of the layout of the book, and a target past the pages laid
out needs the layout anyway; an index would cost 26 KB of card and a write per batch for every
book, with or without links, and a second file to keep in step with `pages.bin`. So no index. A
book of one file (FB2, Markdown, HTML, text) is the slow case, read from its start: on the C3
perhaps 30 to 50 times the host's time, a quarter to a third of a second for the FB2 novel (a
check to make on a device), so its search has a message on every board and stops for input.

**Following** (paperust-app, `screens/links.rs`, `Reader::follow_link`). A target found before
and laid out shows at once, on every board, the layout left as it is. Otherwise its search has a
message first ("Following the link / Finding where the link leads") in a book of one file on
every board, and in any book on the X3 and X4 (`Limits::note_block`), where the layout also stops
and its parser is freed, and without a free block of 48 KiB a notice shows ("Not enough memory
for the link"); the search then reads its file in steps (`book::TargetScan`, 4096 events a
step), and stops when input waits (the runtime tells the shell before each step of long work,
`Shell::set_input_waiting`), the screen under the message shown again. An EPUB document on the
X4 Pro is read at once. A target on a page laid out then shows; one past them lays the book out
to it with the long work screen ("Following the link / Laying out the book up to the link", as a
jump in "Go to"); a note opens its popup; a missing target shows "Link not found", a link out of
the book its address ("Link out of the book"), never opened. A jump moves and saves the place,
so the place is the target's after a restart. The page left is kept to go back to (not for a
target on the page shown), up to `MAX_HISTORY` (4), the oldest dropped, in memory only: closing
the book, a restart, sleep and new reading settings (which lay the book out again) forget it.

| Board | Follows a link | Goes back |
| --- | --- | --- |
| X4 Pro (touch) | a tap on its words or 12 px beside them, anywhere in the height of its line (a reference to a note wins; never on the side margins); the book menu, as below | Back in the book while there is a page to go back to (else the menu, as before); the menu row "Return" |
| X3, X4 (buttons) | the book menu: "Links on this page", a row after the bookmark row (and the notes) only on a page with links; a list: `Back`, then the links by their words, their number or `web` on the right | the menu row "Return", before the notes, while there is a page to go back to |

Links are underlined at draw time, 2 px below the words: a solid line for a link in the book, a
dotted one (2 on, 2 off) for a link out of it; plain text has no links. The links of the table of
contents and the chapter rows of the menu are as before.

**Switch and versions**: `CssRules::links` (on in `VERSION_5` = `CURRENT`, off in `NONE` to
`VERSION_4`, which give the events of parser version 4 byte for byte: their digest tables stay in
the tests). `PARSER_VERSION` went from 4 to 5 and the page store from format 6 to 7, so every
cached book is laid out again once; `LAYOUT_VERSION` stays 5.

**What changed** (`tests/links.rs` of paperust-app: every FB2, HTML, EPUB and Markdown book of
the corpus laid out with parser version 4 and 5, the links taken off): the text, the lines and
the page starts, so every place saved before (D5), are those of version 4 in every book; one page
of one book differs (a random Markdown text with `[link](url)[link](url)`: the word the two
links cut is two glued pieces now, and the words after it on the line move by a pixel). 37 books
hold links: the generated books of links (FB2 340 runs, EPUB 159, Markdown 270), the FB2 book of
notes (150 plain links to its notes), `notes.epub` (80 links back from its notes), and Markdown
texts with URLs (`features.md` and its archives, `glued styles`, 28 random texts). The links of
the book of links of each format lead where they point, a missing one is missing and the
external ones are external, read by `find_target` as the reader does.

**Cost** (against `main`, `bf34668`). Heap (`just heap`, the application's part): a link
followed from the contents of the generated novel opened cold, deep into its 38th chapter, which
lays the book out to it, and "Return": 154.4 KiB on the X3 (151.9 on the X4) as EPUB, 102.2
(98.1) as FB2, where the novel opened cold alone takes 154.2 (147.5) and its FB2 100.1 (94.9):
the peak of a jump is the book's own layout, as on the X3 and X4 the layout stops and its parser
is freed before the target is looked for, so two parsers are never open at once. The other
scenarios are within 2.1 KiB below and 2.9 KiB above `main` (the peaks are sampled). Allocations
(valgrind dhat, the simulator on the X3 with a fresh card each run): ten page turns of the novel
make the 382 allocations and 12.9 MB of `main`, byte for byte, in EPUB and FB2; opening it cold
and laying it out to its end 948,290 allocations as on `main` (a first version collected every
word of every line as a possible link: 13 % more, fixed in paperust-layout before the merge).
The jump deep into the novel cold is the layout of the book up to the target, 896,803
allocations (all of it, from the start, 948,290); found again from the cache of the reader, a
target needs no scan. The C3 image is 36,272 bytes larger than `main` (4,972,160), the X4 Pro
image 38,352 (4,948,560); by `nm`, of the 34.8 KB more in symbols on the C3, 16.3 KB are the
application's (following, the list and notice, the boxes of links, the page record, the steps
of the search), 8.8 KB paperust-formats' (3.2 KB the anchors of Markdown headings, the reading
of links in each format), 4.9 KB paperust-layout's (the runs of links on lines), 3.4 KB the
standard library's (1.5 KB of it the table of Unicode letters the anchors need), 0.8 KB the
runtime's. The ids of links are decoded by one helper in every format, and repeated anchors are
told apart in a sorted list (a hash map cost 4 KB). The golden trace against `bf34668`: 95 of 998 cases differ, all on the
second page of `features.md`, whose link out of the book is underlined with dots now (one frame
per board and settings); three of them walk the book menu of that page by rows, which has
"Links on this page" now, and take another path (18 frames become 17 twice, 48 become 49).
Appended: 23 cases of a card of two books with links (EPUB and FB2): from the book menu on every
board in two settings a near link and back, the notices of a link out of the book and of a
missing one, a far link laid out to with the work screen (the message first on the X3 and X4)
and "Return", an FB2 link to a note; a restart after a jump (the place is the target's, no
"Return"); taps and Back on the X4 Pro. The book fuzz targets now look up the targets of the
first eight links of a book, as the reader does; they and the fuzz targets of paperust-formats
ran 60 s each without a finding.

Not done: links inside a note (the popup shows them as text), links of a picture alone (a link
with no words: the paginator marks words, and a picture would need a run of its own in the page
record; the link is not listed and a tap on the picture turns the page), the history kept across
a restart, a QR code or any way to open an address out of the book, and links drawn in plain
text.

## Search in the book (G4)

Built 2026-12-21. The reader searches the whole text of a book for a query, lists the matches
and shows each on its page with its words underlined. No event, layout version, parser version
or page record changed: a search reads the events the layout reads, from a second source.

**The matcher** (paperust-text, `search`, general-purpose per D1). `fold` says what a code
point is to a search: ignored (soft hyphen, zero-width characters and joiners, variation
selectors, combining marks, controls), white space (every Unicode space, NBSP among them), or one
to three code points compared in lower case without diacritics: Basic Latin, Latin-1 and Latin
Extended-A by table (`ß` is `ss`, `æ` `ae`, `œ` `oe`, `ĳ` `ij`), the Romanian comma letters,
Greek (accents, final sigma), Cyrillic (`ё` is `е`, `Ѐ` `е`, upper case of the Russian,
Ukrainian, Belarusian and Serbian letters), the typographic apostrophes and hyphens, and the
Latin ligatures `ﬀ` to `ﬆ` spelled out. Other scripts are compared as they are. A `Query` is
folded once (runs of white space one space, none at either end), at most 64 units, cut at a
character. The `Matcher` is a shift-and over the units of the query: a bit per unit in a `u64`,
masks of ASCII in a table of 128 and the others in a sorted list, a run of white space one
space; each code point costs the same whatever the text, and only `new` allocates. Each bit
carries the position of the first code point of its partial match, a type of the caller's, so a
match comes with the positions of its first and last code point; matches do not overlap.
`push_optional` takes a code point as there or not (a hyphen at a line end, which may be the
layout's). `find_all` searches a string. Tested against a plain search of the folded text on
random strings of letters with case, diacritics, `ß`, ligatures, combining marks, soft hyphens
and spaces, and by the `search` fuzz target.

**The text a search reads** (paperust-app, `book::search`). `SearchScan` opens the book again
without pictures (as `find_target` does); `BookSearch::step` reads at most a number of events and
gives every character of a run to the matcher with its position (the run's position plus the
byte offset in its text, as the paginator places words). A run joins the word before it only
when glued (as the layout joins it); every other event of the flow is a space between words: a
block, a line break, a page break, a picture, a chapter start, the start of the next file. So a
query matches across lines, pages and the hyphenation of the layout, which the events do not
have. The bodies of notes that the format leaves out of the flow (`NoteStart` to `NoteEnd`)
are not searched, nor the markers a source makes for markup (`[Image: …]`, which the page shows
as the picture). A match keeps where it starts (`SourcePos`, so the page that holds it is found
in any layout, D5), how far into the book it is (the source's progress, in percent), and a piece
of text cut from a window of the last 128 characters: 24 characters on either side, cut at a
space, at most 448 bytes. The matches of a batch are kept in one string of text and one list
(`Hits::with_limits`): at most a number of them (`Limits::search_hits`: 100 on Lite, 500 on
Full) within a budget of 128 bytes of text a match; the search stops as full before the next
match could pass either. Both are reserved at once with the first match of a batch, so they
never grow past it (no doubling of a vector), and given back to what the matches take when the
batch ends: 12,800 bytes of text and 2,400 of matches (24 bytes each) on Lite, 64,000 and 12,000
on Full, at most. The search state (`BookSearch`) is 3.2 KB besides: a window of the last 128
characters with their places, and the matcher, whose positions are the numbers of the
characters (`Matcher<u64>`, 1.6 KB; the reader's highlight uses the same type, so the firmware
has one matcher). The search goes on from where it stopped with the same source, across steps,
input and batches (the rest of a run a batch filled within is kept, at most 256 bytes), or, on
Lite once the source was closed, with the source opened again (`Resume`: the event, its count at
that position, the offset within its run), which skips the events read, its progress followed
from where it was and never back (the bar on the screen does not drop to the start of the
file and climb again); a book of one file is read from its start up to there (as for a link's target;
seeking a plain text file to the byte is not done: its positions are offsets in the decoded
text, which differ from the file's in a single-byte encoding, and the paragraph open there is
not known). A step passes `should_abort` to `next_event_or_abort`, as the search of a link's
target does.

**Measured** on the host (release, Apple M-series), with the novels of `tools/heap/genbook.py`
(`tests/search.rs`, `speed_of_a_search_against_the_layout`):

| Book | Pages | Layout of the book | A search of all of it |
| --- | --- | --- | --- |
| `novel.epub` (40 documents) | 1245 | 152.4 ms | 32.8 ms (21 %) |
| `novel.fb2` (one file) | 1250 | 116.2 ms | 17.3 ms (15 %) |
| `novel.txt` | 1247 | 109.5 ms | 17.6 ms (16 %) |

The time does not depend on the query (two matches, 162, none). G3 put the C3 at 30 to 50
times the host: about one to one and a half seconds for the EPUB novel, half a second to a
second for the FB2 and text (a check to make on a device). So a search always runs as long work
with its message and progress ("Searching the book / 37%   Found 12"), in steps of 4096 events
that stop when input waits; the matches found so far are listed then, and the search goes on
from the list ("Search further").

**The flow** (`screens/search.rs`, `search.rs`). "Search in the book", a row of the book menu
after the bookmark row, opens the recent queries (the last five, in memory only) or the keyboard
of paperust-ui in its search layout (`KeyboardLayout::Search`: Latin and Cyrillic letters of
Russian, Ukrainian and Belarusian, digits, punctuation; `Key::Letter` carries a character, and
Backspace takes a whole character). The search (`Ctx::search`, one, of the open book) is long
work (`Work::Search`). On Lite (`Limits::note_block`) the layout stops first and its parser is
freed (`Reader::release_layout`), and without a free block of 48 KiB a notice shows ("Not enough
memory for the search"), as for a note and a link. There the second source stays open only
while the screen of the search is on top (`Screen::keeps_search_source`; the layout's idle work
waits meanwhile): it is closed before a match shows, and before any other screen comes on top
(`Shell::release_search_source`), so the layout never reads the book beside it. On Full it stays
open until the search ends or another replaces it. The results list the matches with their
pieces of text (from about a third of a row before the match, after an ellipsis, so the match
shows on screens 480 and 528 pixels wide; a long row is hidden to the edge of the screen behind
the page number) and, on the
right, the page that holds each (`Reader::match_page`) or its percent while the pages do not
reach it; the last row goes on: "Next matches" replaces the matches kept with the next ones, from the top of the
list. A match chosen moves the place to it and saves it (`Reader::show_match`): a page laid out
shows at once, one past the pages lays the book out to it behind the work screen ("Search /
Laying out the book up to the match"), as a far link does; the page left is kept for "Return"
(the four pages of G3). While a search of the book is kept, the book menu has "Search results"
(on the match shown last), "Next match" and "Previous match" before "Return"; "Next match" past
the matches kept goes on with the search first, and at the end says "No more matches". Closing
the book, the radio on X3 and X4 (which closes it) and a restart forget the search.

| Board | Typing | The search | Memory |
| --- | --- | --- | --- |
| X4 Pro (touch, Full) | taps on the keys | from the open layout; 500 matches at once | the second source beside the layout, kept across batches; 76,000 bytes for the matches at most |
| X3, X4 (buttons, Lite) | the buttons, as on the Wi-Fi keyboard | the layout stops first, goes on after; 100 matches at once | one parser at a time, a free block of 48 KiB; 15,200 bytes for the matches at most |

**Highlight.** The page of the match shown draws a bar 3 px thick, 2 px below the baseline, under
the letters of every match of the query on it (`Reader::match_boxes`), until another page shows
(also after "Return" or a turn and back). The page store keeps no positions of words, so the
matches are found again in the words drawn: they are given to a matcher in the order of the
page (`WordFeed`): two words of a line apart are a space, pieces of one word that touch are one
word, the end of a line a space, but after a hyphen. A hyphen that ends a word is held to the
next word: at the end of a line it may be the layout's and is taken either way
(`push_optional`), but a match of the hyphen alone is none, so the query `-` does not underline
the hyphens of the layout; within a line it is a hyphen. The bars are made once for a page and
the number of pages laid out, and drawn from there for every plane. A match that the end of the
page cuts is followed onto the first words of the
next page, if it is laid out, to tell it from words that only begin the query; its words on
this page get the bar. A word is measured to its matched letters (`text_width` of the prefix),
so the bar sits under the letters of the match and not under the rest of the word or the
punctuation; a right-to-left word gets the bar under all of it.

**The page of a match.** A page that starts with the second piece of a word cut by the layout
starts at the word, so the store's page for a match is not always the page that shows it.
`Reader::match_page` takes the page before when the match starts in the first piece of the word
that page ends with (`book::search::starts_in_first_piece`): the offset of the match from the
start of the page is within the piece, and the query reads on as the piece and the first word of
the page do, with or without the hyphen. So a match at the word or inside its first piece is on
the page before, one in the second piece on this page, and a word that only ends with a hyphen
of its own before the page (`pre-` of "pre- and post-war") does not take the next word's
matches.

**Cost** (against `main`, `5d6d71e`). Heap (`just heap`, the application's part): a search of
the generated novel opened cold for "chapter 4", typed with the buttons, and its second match
(the heading of chapter 40), which lays the book out to it: 160.1 KiB on the X3 (154.3 on the
X4) as EPUB, 106.7 (107.0) as FB2, where the novel opened cold takes 154.2 (147.5) and 100.1
(94.9), and a link followed to chapter 38 152.6 (149.7) and 101.1 (96.9): the peak is the
layout of the book up to the match, as on the X3 and X4 the layout stops for the search and two
parsers are never open at once. A search that fills the 100 matches kept ("magna aliqua", 183
in the novel) and its last match, laid out to in chapter 25 with the matches kept: 165.0 KiB
(163.7), the most of all the searches, the layout's peak with the matches beside it; within the
15,200 bytes they may reserve. The other scenarios are within 2.2 KiB below and 4.1 above
`main` (the peaks of cold layouts are sampled at another paragraph). Allocations (valgrind dhat,
the simulator on the X3 with a fresh card each run): ten page turns of the novel make the 382
allocations and 12.9 MB of `main`, in EPUB and FB2; opening it and laying it out to its end
948,214 (`main` 948,290). A search of the whole novel laid out already, typed on the keyboard,
and its match shown: 67,382 allocations and 5.7 MB as EPUB, 65,347 and 2.8 MB as FB2 without
the simulator's copies of the frames, all but about 440 of them (26 KB: the matches' bounds
reserved with the first, the search state, the screens) made by the second source reading the
book, as the layout's source does (the NFC of its words). The C3 image is 25,344 bytes larger
than `main` (5,033,776 against 5,008,432), the X4 Pro image 26,448 (5,013,360 against
4,986,912); against `main` built again with the same libraries (5,009,744 and 4,988,544),
24,032 and 24,816. Its symbols grow by 22.8 KB on the C3 (22.4 on the S3): the application 16.4
KB (the search screen and steps, the highlight in `draw_on`, `match_page`, the matches' text),
paperust-text 3.6 KB (`fold` and one `Matcher<u64>`, the only position type in the firmware),
and 2.3 KB of the shell inlined into `Core::step`. The golden trace against `5d6d71e`: 686 of
1021 cases differ, every one from the row "Search in the book", which every book menu now has
(the menu drawn differently, and walks of the menu by rows reach other rows): a build of this
tree with that row taken out gives the trace of `main` in all 1021 cases. A list row whose
label runs under its note on the right (a long chapter title with its page) is now hidden up to
the edge of the screen behind the note, which changes 46 of those cases again. Appended: 18
cases of search on every board: a query typed with the buttons, the results, a match, "Next
match", "Previous match", a page turn that takes the bar away, "Return" and a restart; the next
matches past the cap and one of them laid out to on the C3; in `reference.epub` "ежиум" finding
"ёжиум" in its second chapter, the recent query again and its second match, and a query found
nowhere with Back to the menu. The book fuzz targets now search the book for the longest word
of its first page in batches of seven matches, with the same source and with the source opened
again for two of them; they and the new `search` target (the matcher against a plain search of
the folded text) ran 60 s each without a finding. A first version of the targets timed out on a
seed of 13 MB of XHTML whose search was opened again 40 times, each reading the file from its
start; the source kept across batches has no such cost, which remains for "Next matches" on
the C3 in a large book of one file.

Not done: whole words and word starts, regular expressions, the recent queries kept across a
restart, a match inside a note body or a picture's text, Greek on the keyboard (the search
folds Greek), and an index of the text on the card (a search reads the book each time).

## Tables: parser and layout version 6 (G5)

Built 2026-12-21. The tables of EPUB, HTML and FB2 books are laid out as rows of framed cells,
in place of `[Table omitted]` (HTML) and of the text of the cells run together (FB2).

**Events** (paperust-doc, additive). `TableStart`, `RowStart`, `CellStart(Cell)`, `CellEnd`,
`RowEnd`, `TableEnd`; `Cell { colspan, rowspan, header }`, each span at least 1
(`Cell::spanning` makes a 0 one). A cell holds runs, markers, line breaks, links and references
to notes, with their positions, so places (D5), notes (G1), links (G3) and the search (G4) work
inside cells as anywhere else.

**Sources** (paperust-formats, behind `CssRules::tables`, bit 11):

| Format | A table |
| --- | --- |
| EPUB, HTML | `table`, `tr`, `td`, `th` (bold), the cells of `thead` headers, `colspan` up to 64 and `rowspan` up to 1000 (their leading digits); a `caption` a centred block before the first row; a block of a cell (`p`, `div`, a list item…) and `br` a `LineBreak`; a picture its placeholder; a table inside a cell its rows as lines and its cells as words of that cell; no chapter or `SpaceBelow` inside; the end tag of a table ends the cells, rows and paragraphs left open in it, one a step; a table left open ends with its document or note; the rows of `tfoot` where the source has them |
| FB2 | `table`, `tr`, `td`, `th` (bold) of FB2 2.1 with `colspan` and `rowspan`; a paragraph of a cell a line of it; `empty-line` and pictures left out; a table inside a cell lines of it |
| Markdown, text | none: a GitHub pipe table stays text (telling it from text needs the line after its header row, which the line reader of Markdown does not look ahead to) |

With the switch off the events are those of version 5.

**Layout** (paperust-layout, behind `Typesetting::tables`, bit 12; `paginator/table.rs`). The
cells of a table are kept until it ends, each word with its face (style, size step, small
capitals, baseline) and position, then measured once with the `TextMeasure` of the layout (the
Shaper on the device):

- **Columns.** A cell's narrowest width is its widest word with the words glued to it, or with
  hyphenation on the widest piece of a word between its break points with its hyphen (either
  counted as a third of the page at most); its widest the width of its paragraphs each on one
  line. A column takes the most of the cells that span it alone; a cell spanning columns adds
  what they lack, shared out evenly. If the widest widths fit, the columns take them; if the
  narrowest fit, each gets its narrowest and a share of the rest by what it lacks of its widest;
  if the narrowest pass the page by at most three quarters, they are squeezed to it. A word
  wider than its column is cut once into pieces as wide as the column takes, at its break points
  with hyphenation, else, or when none fits, at the last letter that fits; its pieces are not
  hyphenated again at line ends. Cell text wraps and is hyphenated within its column, left
  aligned, header cells centred, a right-to-left paragraph from the right of its cell; the
  columns keep their order from the left.
- **The list** (the stacked fallback): when the narrowest widths pass the page by more than
  three quarters, or the columns would be narrower than a line and a half each, every cell goes
  in a row of its own with the words of its column's header on its left (in at most two fifths
  of the width): "header: value" lines. One header row whose every cell is over one cell of the
  first row shows as the labels of that row, with no box of its own; other header rows go first
  in one box, line under line.
- **Rows.** A row is as tall as its tallest cell and goes to the next page whole; a row taller
  than a page is cut between lines, the rest in boxes without their top rule, and the next page
  starts after the last word of this one, so that a place among its lines stays on it. A
  heading right before a table goes with its first row. The header rows (the first rows of
  header cells, at most three, within a third of the page) go on a page only with the first
  row under them (its first lines if it is taller than a page) and come again at the top of
  every page the table goes on to, as repeated lines.
- **Spans.** `colspan` is exact. `rowspan` is degraded: the words of the cell go in its first
  row, which grows to hold them, and the rows below get empty boxes that go on the boxes they
  overlap in the last row of the page (no rule between them), so the frame reads as one but the
  rows below do not share its height. No box goes on a header box.
- **Bounds** (C3): at most 64 columns (a cell past them joins the last of its row), 256 cells,
  512 words and 6 KiB of text are kept, about what one paragraph keeps, with 768 marks between
  them (words, line breaks, the starts and ends of links, references to notes; 16 bytes each),
  the targets of the links that have a word (4 KiB of addresses at most) and the references to
  notes (one a word). The marks, the text and the cells are reserved once when a table starts
  (23 KiB); the targets and notes take at most about 14 KiB more, so a table holds about 37 KiB
  at worst and 23 KiB in a table of plain text. At a bound the complete rows kept are laid out,
  their columns or the list chosen from them, and the rest of the table follows row by row in
  those columns; a row too long for the bounds alone is cut there, and the rest of the row goes
  on in boxes without their top rule. If not even the first row fits, the table is laid out as
  paragraphs, one a cell. Words of another file of the book end the table.

The words of a page stay in the order of the source but for a row cut between pages: there the
later lines of an earlier cell follow the first lines of the cells after it.

**Pages** (page store format 8). After the references to notes and the links, a page record
holds the boxes of its cells (x, y, width, height, and whether the rule at the top or the bottom
is left out: nine bytes each) and the indexes of its repeated lines. The reader draws a box as a
1 px frame under the lines; the rules of cells side by side fall on the same pixels. Repeated
lines are drawn but are no words of the page for bookmarks or the bars of the search, and carry
no notes or links; a search reads the table events as spaces, so a match never runs from one
cell into the next.

**Versions.** `PARSER_VERSION` 6 (`CssRules::CURRENT` = `VERSION_6`), `LAYOUT_VERSION` 6
(`Typesetting::CURRENT` = `VERSION_6`), page store format 8, a new `STABLE_KEY`: every book is
laid out again once; the places and bookmarks stay, being positions in the source.

**Measured.** The test books of `testdata/books` have no table, and their pages are those of
version 5. Of the generated books (`tests/tables.rs` of paperust-app; the EPUB versions have a
language, so their words are hyphenated): FB2 `tables` 1 page before (the cells' text) and 32
now, with 357 boxes and 44 repeated lines; `huge table` (400 rows of 8 cells and a table of 100
columns) 1 and 218, 3737 boxes; `tables.html` 1 and 25, `tables.epub` 1 and 32; `huge
table.epub` 1 and 224; `table notes.epub` (30 rows of notes and links) 2 and 35; `headings` 54
and 56; the 58 random HTML and EPUB documents with small tables 1636 pages and 1645. Their words
are those of version 6 laid out as paragraphs, in the order of the source but in a row taller
than a page. The golden trace against `d6ccd7f`: 63 of 1039 cases differ, all on the EPUB card,
whose filler book holds a table of one cell (now a framed cell, not `[Table omitted]`); a build
with both switches off differs in none. Allocations per page turn are those of `main`: 13 for
each pair of pages read (none for the other), on the X4 Pro and the X3, in the generated novel
and in the novel with tables, as EPUB and FB2, on its table pages.

The novel with tables (`tools/heap/genbook.py`: 200 tables of a header and 30 rows of four
cells of 1 to 10 words, and one of 1500 more rows) has 5158 pages on the X4 as FB2 against 1258
in version 5, 4675 on the X3: a table takes about 18 pages. Its columns are some 106 pixels
wide at the reader's font, so its words go one or two a line and a row takes 2 to 12 lines;
as a list (before the narrowest widths could be squeezed by three quarters) the book had 4184
pages. Peak heap (`just heap`, against `d6ccd7f` with the same books): laid out cold, +21.1 KiB
on the X3 as EPUB (169.0) and +22.0 on the X4; laid out to its end, +20.2 on the X3 as EPUB
(174.1) and +45.3 as FB2 (146.4), +48.1 on the X4 as FB2 (143.4). 23 KiB of it are the buffers
of the table; the rest of the FB2 growth is the index of the pages of the part laid out, four
bytes a page, 32 KiB for 5158 pages (a vector that doubles) against 8 for 1258. Books without
tables move by -3.6 to +4.5 KiB, the sampled peak at another moment. The C3 image is 37,088 B
larger, the X4 Pro image 35,024 B. The fuzz targets of paperust-formats and the book targets
of paperust-app ran 60 s each with books of tables among their seeds (`fuzz/seeds` of
paperust-formats: spans, a caption, a header, nesting, unclosed cells, a picture, notes and
links in cells, right-to-left text); `html` found that the end of a table inside a heading
started two blocks in one step, fixed.

Not done: Markdown pipe tables; a true `rowspan` (the rows below sharing the cell's height);
pictures in cells (a placeholder in EPUB and HTML, left out in FB2); `tfoot` at the end of its
table; nested tables as tables; column alignment from `align` or CSS; borders and
widths from CSS (`border`, `width`, `<col>`); a table of more than 64 columns as such (the cells
past them join the last); right-to-left column order.

## Hyphenation patterns from the card (G9)

Built 2026-12-21. A book in a language without built-in patterns hyphenates with a pattern file
on the card, `/.config/paperust/hyphen/<language>.hyph`. No event, parser or layout version
changes; the pages of books in the built-in languages, or in languages without a file, are
those of version 6.

**Format** (paperust-hyphen, `file.rs`, version 1): a 56-byte header (magic `PHYP`, version,
left and right minima, the language tag, the file length, an FNV-1a checksum of the rest, and
the offset and length of three sections), the letters (code point and lowercase pairs), the
trie of the built-in patterns' format (hypher's automaton) and the exceptions (an offset index
and sorted entries of a word and its break indexes). `PatternFile` checks it all once and then
hyphenates in place: no expansion, one allocation of the file's size. The converter
`tools/hyph-convert` of paperust-hyphen makes it from the TeX patterns of hyph-utf8
(`CTAN-2024.12.31`) and checks it against TeX's Liang on word lists; the files of pl, nl, pt,
da, et, lt and sl are shipped in `patterns/` (licences that allow it), cs, sk, hu and others
are only converted by the user.

**Lookup** (paperust-layout): on `Language`, `Hyphenator::for_language`; when it has no
patterns, the paginator asks the closure of `with_pattern_files` with the tag and hyphenates
with the file it returns. The tag is normalised (`pt-BR` → `pt`, ISO 639-2 codes to 639-1, `nb`,
`nn` and `no` each other's stand-ins) by `paperust_hyphen::normalize_language` and
`pattern_tags`, which give nothing unless the primary subtag is 2 to 8 ASCII letters
(`is_valid_tag`, the rule of the header): only such a name reaches a path or `cache.txt`. A word
of the exceptions of a file breaks only where they say (one without breaks never, as in TeX),
not by the fallback for words wider than a line.

**Cache** (paperust-app, `hyphen.rs`): the language of a book is known only when its source
names it, after `cache_key` is made, so the pattern file is not in the key. `cache.txt` records
the languages asked for in a `hyphen=` line, each with the file found (name, size, time in
seconds and an FNV-1a hash of the whole file but its checksum field, so the minimum letters
count) and whether it was used (`pl=pl:16459:1766300000:1a2b3c4d`, `cs=-cs:…` found but not
usable, `nl=` none); at open, with hyphenation on, a file of the same size and time holds,
another is hashed (a 512-byte buffer), and any difference lays the book out again. Leaving the
transfer screens checks the open book the same way and opens it again (the X4 Pro keeps it open
under the web server). A cache without the line (before G9) holds while the card has no pattern
file, so the first `.hyph` file lays every such book out once. A file that cannot be used is
recorded as such (and hashed once), so the book is not laid out again at every open; it is read
again when its size or time changes. A file replaced while its book is being laid out is read at
the next language event: the pages before keep the old patterns while `cache.txt` names the new
file, until the next change. The X4 Pro keeps two files read (LRU), the C3 one, while its book is
open, at most 32 KiB and only with 96 KiB more free in the largest block: after the file is read
the layout took 76 to 84 KiB more (`just heap`, the Dutch novel cold and laid out to its end as
EPUB). On the C3 a load is marked in `hyphen-loading.txt` until its layout has finished a batch;
after a restart that cut it short the file is not loaded again until it changes.

**Measured.** The converter's files break as TeX's Liang does on the word lists of pl, nl and pt,
on every exception and on 3000 random words a language in three cases (seven languages), and on
21 languages of hyph-utf8 with the ignored test. No book of the corpus of paperust-formats finds
a file with all seven shipped files on the card (Thai asks and finds none); the page digests
and the golden trace against `0a71457` (1039 cases) are unchanged. Generated books in pl, nl and
pt (`tests/hyphen.rs` of the app) keep their words, end 320, 160 and 160 lines with a piece
(none without the files) and take 22, 21 and 21 pages against 25, 22 and 22. Page turns allocate
as on `main` (13, one 14). Peak heap on the X3: the generated Polish novel 165.9 KiB laid out
cold as EPUB with `pl.hyph` (16.1 KiB) against 145.4 without, 172.2 against 151.9 laid out to
its end, 120.4 against 98.5 as FB2; the Dutch novel as without its file (`nl.hyph` is past the
32 KiB of the C3; it was 213.9 against 145.0 with the first limits of 96 KiB). The C3 image is
23,312 B larger than `main`, the X4 Pro image 23,408 B.

## Tests

- **paperust-doc**: the type rules (order of positions, saturation) and a lending source behind
  `Box<dyn EventSource>`.
- **Sources, without fonts**: the events of small inputs with their positions, and the same events
  when the source is paused after every event (`text.rs`, `markdown/mod.rs` and `fb2/mod.rs` of
  paperust-formats);
  for Markdown also read errors at the start, in a line and between lines, which a later pull goes
  on from, a line cut short after a pause, which is an error, and an abort within 4 MB of dropped
  lines (`tests/markdown.rs`, now of paperust-app); for FB2 positions in Windows-1251, a read error, a book that got
  shorter, broken markup that fails again, aborts within skipped markup and around a picture, and
  pictures through a sink; for HTML/EPUB long words cut at character boundaries, a read error, a
document that got shorter, broken markup, aborts within skipped markup and around a picture,
pictures through a sink, the documents of a book with a missing one and its anchors, and a book
that is no EPUB (`html/source.rs`). The events of every test book and of the generated inputs of
  each format (`tests/corpus/mod.rs`) are kept as digests, the source paused every 97 events, FB2
  and EPUB also with a sink that reads every picture, with positions that never go back and runs
  within `MAX_RUN_BYTES` (`tests/events.rs`); the hostile books are read as events to their end
  (`tests/hostile.rs`). The fuzz targets of the formats pull events only: positions that never go
  back, bounded runs, no panic. The fuzz targets `book_txt`, `book_markdown`, `book_fb2`,
  `book_html` and `book_epub` of paperust-app (`crates/paperust-app/fuzz`) open a book file with
  `book::open` and lay it out with the paginator to its end, as the reader does
  (`book_fb2_images` and `book_epub_images` with the pictures converted), and check that the
  chapters of a finished book are on its pages or at its end.
- **Notes** (G1; `fb2/mod.rs`, `html/source.rs`, `markdown/` and `tests/events.rs` of
  paperust-formats, the paginator tests of paperust-layout, `page_store.rs`, `note_index.rs`,
  `shell/tests.rs` and `tests/notes.rs` of paperust-app): the references and bodies of each
  format and a note read alone, from its place and from the start of its file (Markdown
  definitions on consecutive lines, escaped links, `<a name>`, rear notes kept in the flow);
  the events of parser version 3 kept with `CssRules::VERSION_3`; references through the page
  record and its damage; the index made with the first note, cut where the layout goes on,
  searched while open; the popup from the menu and by a tap closing on the same page, the reach
  of a tap, a note cut after eight pages, and on the Lite profile the message first, the layout
  going on after and the notice without a free block; the pages of every book with and without notes, the
  places of version 3 kept. The book fuzz targets lay out the first eight notes found alone.
- **Links** (G3; `html/source.rs`, `fb2/mod.rs`, `markdown/` and `tests/events.rs` of
  paperust-formats, the paginator tests of paperust-layout, `page_store.rs`, `shell/tests.rs`
  and `tests/links.rs` of paperust-app): the links and targets of each format (cross-document,
  start of a document, missing, external, adjacent links cutting a word, links inside notes left
  out, Markdown anchors as GitHub makes them and told apart, an empty URL, a query); the events
  of parser version 4 kept with `CssRules::VERSION_4`; links run by run on their lines; links
  through the page record and its damage (runs out of order, URL indexes and ends), a page of
  300 links out of the book within its bounds; a tap following a link and Back returning, a
  target on the page shown, the menu's list and "Return" (four pages kept), the search stopping
  for input, and on the Lite profile the message first, a known target at once and the notice
  without a free block; the pages of every book with and without links,
  the targets found per format. The book fuzz targets look up the targets of the first eight
  links found.
- **Search** (G4; `search.rs` of paperust-text, `book/search.rs`, `reader/mod.rs`,
  `shell/tests.rs` and `tests/search.rs` of paperust-app, `tests/keyboard.rs` of paperust-ui):
  the folding of every script it folds (case, accents, `ё`, `ß`, ligatures, Greek final sigma,
  apostrophes), what a search ignores (soft hyphens, zero-width characters, combining marks),
  runs of white space and NBSP, a query cut at 64 units, overlapping candidates, the positions of
  a match, a hyphen taken either way, and the matcher against a plain search of the folded text
  on random strings; the text of the events (glued runs one word, every other event a space,
  note bodies and markers left out), the pieces of text within their bound, the matches within
  their number and their budget of text, both reserved once with the first match and given back
  at the end of a batch, the search going on after a cap where it stopped, in and between runs,
  with the same source and with the source opened again, with every match once; the page of a
  match in the first piece of a word cut at a page end, and not of a word that only ends with a
  hyphen; a hyphen at a line end taken either way but never as a match of its own; in every format the matches across lines, pages and
  the hyphenation of the layout, and none in a note body, and the words of the pages of every
  test book found on their pages; the results, the bars under the letters of every match of a
  page across lines, hyphens and pages, gone with a page turn, "Next match", "Previous match",
  the next matches past the cap, a far match laid out to, "Return", the recent queries, the menu
  after a search, and on the Lite profile the search stopping for input, the notice without a
  free block, the second source kept under the screen of the search while the layout waits and
  closed before a match shows, and the search forgotten with the book; a row of the results from
  a few words before its match; the search keyboard's keys and the ellipsis in the interface
  font. The book fuzz targets search each book for the longest word of its first page in
  batches of seven matches; the `search` target checks the matcher.
- **Tables** (G5; `html/source.rs`, `fb2/mod.rs` and `tests/events.rs` of paperust-formats, the
  paginator tests of paperust-layout, `page_store.rs` and `tests/tables.rs` of paperust-app):
  per format a simple table, spans, a header row repeated over pages, a table too wide (the
  list), a nested table, a caption, notes and links in cells and a table left open, the end
  tag of a table with cells, rows and paragraphs open in it (and inside a heading), and a
  table past every bound (400 rows, 100 columns); the events of parser version 5 kept with
  `CssRules::VERSION_5`; column widths, with hyphenation keeping columns of long words, words
  wider than their column cut once and at a letter, the boxes of cells spanning columns and
  rows, the header kept with the first row (a tall one too) and never alone, a row taller than
  a page cut by lines with the next page starting after it and a place in its second cell
  kept, the labels of a list in its first row, a heading kept with the first row, a table past
  the bounds, 65,000 links without words keeping nothing and the addresses of links bounded;
  the boxes and repeated lines through the page record and its damage; in every
  test book the words of version 6 against its cells laid out as paragraphs, in the order of the
  source, and the pages of version 5 kept with both switches off; the words of cells found by the
  search on their page (a repeated header once), notes and links of cells and their targets.
- **Hyphenation patterns from the card** (G9; `src/file.rs`, `tests/breaks.rs` and
  `tools/hyph-convert/tests/round_trip.rs` of paperust-hyphen, the paginator tests of
  paperust-layout, `hyphen.rs`, `shell/tests.rs` and `tests/hyphen.rs` of paperust-app): the
  header, the exceptions within the minimum letters, damaged files refused and the limit of a
  read; the files against TeX's Liang; the tags normalised; a language not built in asking for
  its file; a file found by any of its tags, Norwegian stand-ins, a damaged, too large or
  wrongly tagged file, the free block on the C3, the files kept on each profile, a file replaced
  while kept; books in pl, nl and pt hyphenated with the same words, a damaged or missing file
  laying out as none, no book of the corpus finding a file; a book laid out again when its file
  comes, changes or is damaged, and kept otherwise. The fuzz target `pattern_file` of
  paperust-hyphen, and the book targets of paperust-app with the shipped files on the card.
- **Zip archives** (B9; `zip.rs`, `html/source.rs` of paperust-formats, `browser.rs` and
  `shell/tests.rs` of paperust-app): an archive of 3001 entries finds every entry by its name and
  the first of two with one name; names with the same 32-bit hash ("costarring" and "liquid")
  are told apart; Latin-1 and long names are found; the end record is found behind comments of
  every length around the 1 KiB pieces, up to 64 KiB, and not behind a longer one; archives
  beyond the entries or the directory bytes of their `ZipLimits` do not open; a rewritten file
  is no longer current. An EPUB book opens its archive once for three
  documents and their pictures, with the source paused after every event, and once more after
  its file is rewritten. The browser refuses an archive beyond the board's limits, and the
  profile sets the limits of the books, the browser and the recent list (10,000 entries on
  `Full`, 4096 on `Lite`). The `zip` fuzz target looks every listed name up again and opens the
  archive within limits of 8 entries and 1 KiB.
- **Fonts** (B8; `epdfont/tests.rs` of paperust-fonts, `fonts.rs` and `shell/tests.rs` of
  paperust-app, the builtin-fonts and layout tests): version 1 converted to version 2 without
  loss; advances, kerning, names and fine placing of a written font; files of a later writer
  (unknown sections, longer records, another kerning format); truncated and 4000 mutated files
  read from memory and through a cache, without a panic; a font in a file measures and draws as
  the same font in memory, at budgets of 0, 16 and 64 KiB; a page read again reads nothing; a
  file whose reads stop leaves the face marked, and in the shell the book opens again with the
  built-in font; line heights of 0 or past 1024 and intervals out of order in a file are
  refused, and books are laid out to their end with fonts at the limits (`tests/hostile.rs`);
  the family goes when the book is closed and is read again with the next; the web upload takes
  version 2; every built-in face is version 2 with a license, the reader faces with fractional
  advances and kerning (since B7), the UI faces with neither. The `epdfont` fuzz target parses fonts from memory and through a cache of 4 KiB and
  draws with both spacings.
- **Paginator, on scripted events** with a monospace measure (`paperust-layout/tests/paginator.rs`):
  batch sizes 0, 1, 2, 5 and 50 give equal pages; every word is placed once and no line is wider
  than the viewport; styles and alignment; page breaks without empty pages; blocks left open;
  direction; language and the hyphenation setting; a failing source and aborts that resume to the
  same pages; the source paused after every batch; 512-word pieces; long blocks laid out by complete
  lines at soft breaks; chapters on the page of their block's first line, and their cap; an abort
  polled every 20 soft breaks; chapter starts and titles, empty lines, markers, pictures and
  their placement, the moving mark, and a slow source that stops. These are the property tests of D2 for layout. With D5: every
  page starts at the position of its first word or picture (with and without hyphenation, in
  any batches, with long blocks and pictures), the starts never go back, a word never goes
  before the word before it (nor after a CJK word split in characters, nor a picture), and the
  page found by its start in another layout holds the word.
- **Shaping, bidi and line breaking** (B7; `bidi.rs`, `linebreak.rs` and `arabic.rs` of
  paperust-text, `shape/tests.rs` of paperust-fonts, `parsed_text.rs`, `measure.rs` and
  `page.rs` of paperust-layout, `page_store.rs` of paperust-app): the classes, the paragraph
  level, words resolved with their context as the whole paragraph, mixed lines reordered,
  mirrored brackets; kinsoku breaks of Japanese text and glued pieces; Arabic joined in logical
  order; the shaper of version 3 placing and measuring exactly as the old renderer, version 4
  measuring what it places, right-to-left runs drawn from their end; a line of Hebrew and Latin
  set from the right and justified edge to edge; `rtl` through the page record. The `shape`
  fuzz target.
- **Typesetting** (B5; `parsed_text.rs`, `measure.rs` and `tests/paginator.rs` of
  paperust-layout): justified lines that
  end at the margin, the indent before the first word (on the right of a right-to-left line),
  widows and orphans carried to the next page in any batches with every page at its first
  word, headings carried with the block after them (several in a row, four lines at most, not
  when the page would be empty), and chapters and anchors that go with their lines.
- **Paginator, HTML rules** (`paperust-layout/tests/paginator.rs`): insets and `SpaceBelow`, the
  restyle of an empty block, anchors bound per part with `part_start` and `parts_done`, and the
  pages of long blocks the same in any batches.
- **Differential, per migration step** (above), then page digests per input (`tests/txt.rs`,
  `markdown.rs`, `fb2.rs`, `html_digests.rs`), which moved with the page snapshots from
  paperust-formats to paperust-app (`crates/paperust-app/tests`, `testdata/pages`) unchanged when
  formats stopped laying out pages; they open the books through `book::open`, as the reader does,
  and include the corpus of formats.
- **Snapshots**: `crates/paperust-app/testdata/pages/*.txt` (formerly
  `testdata/golden/pages` of paperust-formats), unchanged until layout version 3, whose widow
  and orphan control moved their page breaks (B5), and version 4, which changed two (B7), every
  format included (`tests/txt.rs`,
  `tests/markdown.rs`, `tests/fb2.rs`, `tests/html.rs`, `tests/epub.rs` of paperust-app).
- **The app**: the page-cache tests of paperust-app unchanged; the stable cache key of
  `RenderConfig` the same as when it was in layout. With D5: the page records with their starts
  and the binary search over them (`page_store`); the starts of the pages of every book of the
  digest tests never go back; the place and the bookmarks in the files and in the form before;
  every format (txt, md, fb2, html, epub) reopens on the page that holds the first word of the
  page it was left on after a larger font, wider margins, a restart and a lost page file; a
  bookmark leads to its word in another layout; the place and the bookmarks of the form before
  are converted once, exactly in the same layout, by the chapter and by the words in another,
  the bookmarks only when the menu opens, and an open cut short after the pages were made again
  still takes the place for a guess (`shell/tests.rs`).
- **The reader**: the golden trace of the simulator (frames and status lines of 829 scripted
  cases on fresh cards, books of every format among them) unchanged against `main` (Markdown,
  FB2 and EPUB: the cases above); `just heap` on the X3 and X4; the four firmware images built,
  sizes compared. D5 added 96 cases (a change of the font or the margins in the middle of a book
  of every format, then a restart; a bookmark followed in another layout; the saved state of the
  firmware before the positions opened by the new one); the differences against `main` are
  explained in the status of D5 in the architecture review.
