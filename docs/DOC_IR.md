# The document IR: paperust-doc and the Paginator

Design of decision D4 of the [architecture review](ARCHITECTURE_REVIEW.md#d4-a-document-ir-between-the-parsers-and-layout)
and the plan of stage 3, step 1. Status (2026-12-18): the crate `paperust-doc` and the `Paginator`
exist; plain text is the first format on them, with the same pages as before. Markdown, FB2 and
HTML/EPUB still fill their own pages.

## Why

The page filling exists four times: `formats/src/html/chapter.rs` (`add_line`, `add_image`,
`layout_block`), `formats/src/fb2.rs` (`add_line`, `layout_block`, `add_vertical_spacing`),
`formats/src/markdown/mod.rs` (`run_layout`, the queue of pending blocks) and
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
  `EventSource` trait (and, with the first format that has pictures, `ImageSink`).
- formats depends on doc. Today it still depends on layout (the three formats not moved yet,
  `RenderConfig`, `Paginated` in `open`) and on fonts, hyphen and image; once HTML/EPUB has moved,
  `open` returns a `Box<dyn EventSource>`, the app pairs it with the paginator, and formats keeps
  only doc, text, image through `ImageSink`, zip and XML (D1).
- layout depends on doc. It keeps `TextMeasure` (the measuring half of the future `Shaper`, B7)
  and the `Hyphenator` of paperust-hyphen; the `Hyphenate` trait replaces the latter when the app
  wires hyphenation in, so that layout needs neither fonts nor hyphen.

## The events

```rust
pub enum Event<'a> {
    Language(&'a str),                       // BCP 47 tag: the hyphenation patterns from here on
    Direction(Direction),                    // Ltr or Rtl: the open block and every later one
    BlockStart(Block),                       // Block { role: Role, align: Align }
    Run { text: &'a [u8], style: InlineStyle },
    Image(Image),                            // Image { handle: ImageHandle(u64), width, height }
    Anchor(&'a str),                         // a link or table-of-contents target
    PageBreak,
    BlockEnd,
}
pub struct Located<'a> { pub pos: SourcePos, pub event: Event<'a> }
```

Rules:

- **Blocks do not nest.** All four fillers are flat today: a list item, a quote, a heading is one
  block, and an element that opens inside another ends the outer block first. The paginator
  closes an open block when the next opens. Nesting comes back only as style: the HTML slice
  adds box insets to `Block` (the margins and paddings that `BoxStyle` carries in `chapter.rs`).
- **`Role`** (`Paragraph`, `Heading(level)`, `ListItem`, `Quote`, `Preformatted`) says what a
  block is, so that the paginator, not each parser, decides spacing, size steps (B5) and
  keep-with-next. **`Align::Default`** is the reader's paragraph setting; CSS and Markdown give
  the others.
- **A run's words are separated by U+0020, and the end of a run ends its last word.** A word
  never spans two runs. This is what every filler does today: HTML ends a word when the style
  changes inside it (`<b>bold</b>er` is two words). When layout learns words of mixed style, a
  run gets a `glue` flag; nothing else changes.
- **Run text is bytes that should be UTF-8.** Plain text in UTF-8 passes broken bytes through
  as today, and layout decodes leniently. B10 (validate once, then `&str`) turns `text` into
  `&str`; that changes pages for broken input and goes with a version bump.
- **`Direction`** applies to the open block as a whole and to every later block, because that is
  what plain text and Markdown do: the first Arabic word turns the rest of the file, including
  the lines of its paragraph not laid out yet. HTML's `dir` attribute maps onto it by emitting
  `Direction` at each block whose direction differs.
- **`Language`** may come at any point; the patterns apply to words laid out after it. The
  paginator uses it only when hyphenation is on in `RenderConfig`.

Still to come, each with the first format that needs it: a vertical space (`<empty-line/>` of
FB2, `add_vertical_spacing`), a chapter start that carries the title into `sections()` (FB2
sections, Markdown headers, HTML headings with `with_header_sections`), and the box insets of
`Block`. The crate is unpublished until stage 3 ends, so new variants cost nothing yet.

## The position

```rust
pub struct SourcePos { pub spine: u16, pub byte: u32 }   // ordered by spine, then byte
```

It is the `SourcePos` of D5, so that D5 needs no new type: every event is tagged with one now,
and D5 only starts storing it.

- `spine` is the file of the book in reading order: the spine index of an EPUB, 0 for a book of
  one file.
- `byte` is an offset in that file as the parser reads it: after decompression (a ZIP entry, the
  XHTML of an EPUB), before any decoding of the text. A legacy 8-bit encoding counts its own
  bytes. Positions so depend on the book only, not on fonts, the screen or the parser's buffers.
- A `Run` is tagged with its first byte (plain text: the first byte of the word; a cut piece of a
  long run: the first byte of its first character). Other events are tagged with the markup that
  makes them (plain text: `BlockEnd` at the line break of the blank line, or the file size at the
  end). Positions never go backwards within a source.
- `u32` covers every file the reader opens: FAT32 caps a file at 4 GiB minus one byte, and an
  unpacked text is limited to 64 MiB. `SourcePos::at_offset` saturates.

## Text ownership and memory

`EventSource::next_event(&mut self) -> io::Result<Option<Located<'_>>>` lends the event: its text
borrows the source's own buffer until the next pull. It is a lending iterator without generic
associated types, and works behind `&mut dyn EventSource`.

- **Source side, zero copy.** A source decodes into one buffer it reuses. `TextSource` keeps its
  4 KiB read chunk (freed when paused, as `PlainTextParser` freed it at the end of a batch) and
  the word being read (at most 100 bytes), which it lends as the run and clears at the next
  pull; the at most four events one byte makes wait in a fixed ring. No event allocates.
- **Paginator side, one copy.** The paginator copies each word into its block (`ParsedText`
  owns its words, as before: they must survive the end of a batch). It never keeps borrowed
  text: the work of an event becomes a queue of owned steps first.
- **Bounds.** The paginator holds the page being filled, one block of at most
  `MAX_WORDS_PER_BLOCK` (512) words, and the steps of one event. A run is bounded by its source:
  the plain text source emits one word per run. Parsers that emit longer runs (HTML text nodes)
  must cut them at a bounded size, as the HTML normalizer already does (32 KiB per run).

Measured with the plain text scenarios of `just heap` (a 1.1 MB novel, opened cold and warm),
massif with an exact peak, before and after the change (KiB of the reader's heap):

| | X3 cold | X3 warm | X4 cold | X4 warm |
| --- | --- | --- | --- | --- |
| `PlainTextParser` | 139.8 | 125.8 | 130.8 | 116.7 |
| `TextSource` and `Paginator` | 139.2 | 125.6 | 131.5 | 116.7 |

The source and the paginator keep what the old parser kept (the 4 KiB chunk, one word, the
block, the page). The differences are a few hundred bytes either way: at its peak, the reader is
partway through a block, and how far depends on the word sizes. The firmware images grow by
2 to 3 KiB (the X4 Pro image from 4,649,024 to 4,651,104 bytes, the C3 one from 4,682,240 to
4,684,880).

## Resumability

### Between batches

`Paginator::paginate(source, measure, on_page, max_pages, should_abort)` pulls events until
`max_pages` pages are out or the document ends. The work of an event becomes steps:
`Open(block)`, `Word(text, style)`, `Drain` (lay out every word of the open block), `Continue`
(go on with the paragraph in a fresh `ParsedText`), `Spacing`, `Close`, `PageBreak`, `Finish`.
When the page limit stops `Drain`, the step stays at the front of the queue; the next batch
begins with it. The next event is pulled only when the queue is empty. So the state between
batches is: the page being filled and its `y`, the open block (its `ParsedText` keeps exactly the
words not on a page yet, as today), the queue, and the source's own place. This replaces every
`pending_*` field of the four fillers.

The source is paused at the end of every batch (`EventSource::pause`): it may close its file and
free buffers; the next pull reopens and seeks. `TextSource` does, so a book costs no open file
handle between batches on the device.

A failing source or `should_abort` returns false with the queue and the source where they were;
a later call goes on (tested in `paperust-layout/tests/paginator.rs`).

### From a page record, after a restart (D5, B3)

Not built yet; this is how the IR supports it. Greedy line breaking is a function of the block:
the same words from the same block start give the same lines, and the 512-word pieces are cut
from the block start too. So a page can be laid out again from the start of the block that holds
its first line:

1. A source offers **checkpoints at block starts**: `checkpoint() -> Checkpoint` and
   `seek(&Checkpoint)`. A checkpoint is the `SourcePos` of a `BlockStart` and the little state a
   parser needs there: for plain text the encoding, the language and the direction; for markup
   the stack of open elements and styles (B3: "spine, byte, stack of open styles").
2. Page cache v2 (B4) stores for every page its first `SourcePos` and the checkpoint of the block
   its first line belongs to; one file per chapter (spine item) makes a relayout start at the
   current chapter.
3. To resume at page N, the app seeks the source to that checkpoint and runs the paginator with
   a target `SourcePos`: lines before it are laid out and dropped, the page starts at the first
   line whose first word is at or after it, at `y = 0`.

The paginator needs a `start_at(SourcePos)` mode for step 3 and `TextLine` needs the
`SourcePos` of its first word (D5). Nothing in the events has to change.

## The image sink

A parser finds pictures (an FB2 `<binary>`, an EPUB manifest item) but must not decode them: that
is paperust-image, wired by the app. The trait lands in paperust-doc with the FB2 slice:

```rust
pub trait ImageSink {
    /// Converts a picture for the page, or finds it converted before. `key` names it within the
    /// book (an FB2 binary id, an EPUB path); `bytes` reads it. `None`: no picture to show (the
    /// parser then emits its `[Image]` placeholder as a run).
    fn picture(&mut self, key: &[u8], bytes: &mut dyn std::io::Read, max: (u16, u16)) -> std::io::Result<Option<Image>>;
}
```

The sink of the app is today's `ImageCache`: it converts to a 2-bit BMP that fits the page,
caches it as `<hash>.bmp` in the book's folder (or marks it `.failed`), and returns
`Image { handle: ImageHandle(hash), width, height }`; the 64-bit handle is the hash of the file
name, so the page can name the file without the paginator knowing about files. Picture placement
(`add_image` of `chapter.rs`: centred, a picture taller than half the page on a page of its own,
one that does not fit below the text on the next page, a line of space below) moves into the
paginator with the first format that emits `Image`.

## How the four fillers map onto the Paginator

The paginator implements today's plain text rules. Each other filler differs in a few rules; the
migration adds them as explicit options of the paginator, each with the format that needs it,
so that every format keeps its pages. A rule that later becomes common (or goes) changes the
pages of the formats it affects and bumps the version (see below).

| | Plain text (done) | Markdown | FB2 | HTML/EPUB |
| --- | --- | --- | --- | --- |
| Blocks | a paragraph per blank line | headers, list items, quotes, paragraphs; one queue of blocks per line | `<p>`, `<v>`, titles, epigraphs, subtitles | block elements by CSS `display` |
| Alignment | the setting (`Align::Default`) | headers centred, list items and quotes left | titles centred | CSS `text-align` |
| Inline style | regular | bold, italic, inline code italic | `<strong>`, `<emphasis>` | CSS and `<b>`, `<i>` |
| More than 512 words | the block is laid out and the paragraph goes on in a fresh block, which indents again (option `Cut`) | complete lines only, the last line waits (option `KeepLastLine`) | as Markdown | as Markdown (`long_paragraph_mark`) |
| Spacing | after a block with words; none after a 512-word piece that ends exactly at a blank line | after every block | after every block; `<empty-line/>` and some titles add a line | `skip_paragraph_spacing`, box insets above and below |
| Page breaks | none | none | every `<section>` | every spine item; CSS `page-break-*` later |
| Pictures | none | `[Image]` marker | `Image` through the sink | `Image` through the sink, placement of `add_image` |
| Chapters | none | headers, page of their first line | sections with titles | TOC entries by anchor, or headings |
| Anchors | none | none | none | ids bound to the page of the next word |
| Direction | first Arabic word, for the rest | the same | the same | CSS `direction` per block |

The plain text quirks are kept on purpose: the 512-word pieces re-indent and the spacing that a
piece ending exactly at a blank line drops change no book anyone reads and are cheap to keep,
while changing them would invalidate every cached text book. Markdown's queue of pending blocks
disappears: it existed only because its filler could not stop in the middle of a line; the
paginator's step queue can.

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

After HTML/EPUB, formats stops depending on layout and fonts: `open` returns the event source,
the app builds the `Paginated` parser, `RenderConfig` and the cover search move to the app (D1),
and formats gets its own CI without siblings.

## Page-cache compatibility

The goal is identical page breaks for every format, so that existing page caches and snapshots
stay valid. A page cache keys on `RenderConfig::cache_key` (with `LAYOUT_VERSION`) and on
`PARSER_VERSION` of paperust-formats; neither changes while pages stay identical.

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
- **The other formats:** identical is planned; their differences are rules the paginator can
  take as options (above). If a format cannot be identical (for example if two formats are made
  to share one long-paragraph rule), that change set bumps `PARSER_VERSION`, says why, and
  blesses the snapshots it changes. `PARSER_VERSION` covers all formats, so such a bump lays out
  every cached book again; page cache v2 (B4) can key on the format (`fmt` in its header) so that
  a bump costs only that format.
- **Progress** (`ContentParser::progress`, the bar of the work screen) is not part of the cache.
  Plain text keeps it exactly; later formats may report it at another granularity.

## Tests

- **paperust-doc**: the type rules (order of positions, saturation) and a lending source behind
  `Box<dyn EventSource>`.
- **Sources, without fonts**: the events of small inputs with their positions, and the same
  events when the source is paused after every event (`text.rs` of paperust-formats). Event-only
  fuzz targets come per format: balanced blocks, positions that never go back, no panic.
- **Paginator, on scripted events** with a monospace measure (`paperust-layout/tests/paginator.rs`):
  batch sizes 0, 1, 2, 5 and 50 give equal pages; every word is placed once and no line is wider
  than the viewport; styles and alignment; page breaks without empty pages; blocks left open;
  direction; language and the hyphenation setting; a failing source and aborts that resume to
  the same pages; the source paused after every batch; 512-word pieces. These are the property
  tests of D2 for layout, minus `SourcePos`, which comes with D5.
- **Differential, per migration step** (above), then digests.
- **Snapshots**: `testdata/golden/pages/*.txt` of paperust-formats unchanged, plain text included
  (`tests/txt.rs`).
- **The app**: the page-cache tests of paperust-app unchanged.
- **The reader**: the golden trace of the simulator (frames and status lines of 465 scripted
  cases on fresh cards, the plain text books among them) unchanged against `main`; `just heap`
  on the X3 and X4; the four firmware images built, sizes compared.
