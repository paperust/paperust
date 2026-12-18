# The document IR: paperust-doc and the Paginator

Design of decision D4 of the [architecture review](ARCHITECTURE_REVIEW.md#d4-a-document-ir-between-the-parsers-and-layout)
and the plan of stage 3, step 1. Status (2026-12-18): the crate `paperust-doc` and the `Paginator`
exist; plain text and Markdown are on them, with the same pages as before (Markdown: except
where the old pages depended on where a batch ended; see page-cache compatibility). FB2 and
HTML/EPUB still fill their own pages.

## Why

The page filling exists four times: `formats/src/html/chapter.rs` (`add_line`, `add_image`,
`layout_block`), `formats/src/fb2.rs` (`add_line`, `layout_block`, `add_vertical_spacing`),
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
    Language(&'a str),                       // BCP 47 tag of the text that follows
    Direction(Direction),                    // Ltr or Rtl: the open block and every later one
    BlockStart(Block),                       // Block { role: Role, align: Align }
    Run { text: &'a [u8], style: InlineStyle, glue: bool },   // at most MAX_RUN_BYTES (256)
    LineBreak,                               // a new line of the open block
    SoftBreak,                               // a line of the source ends inside the open block
    Image(Image),                            // Image { handle: ImageHandle(u64), width, height }
    Anchor(&'a str),                         // a link or table-of-contents target
    Chapter(&'a str),                        // the open block starts a chapter of this title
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
- **`Preformatted`** text (HTML `<pre>`, Markdown code fences) is a run per source line (or
  glued runs, when the line is long or changes style) followed by `LineBreak`; the spaces it
  keeps are U+00A0, which separates no words, so a line breaks only where it is too wide.
- **A run's words are separated by U+0020, and the end of a run ends its last word unless the
  next run has `glue`.** `glue` marks a run whose first word continues the last word of the run
  before, as in `<b>bold</b>er`. The paginator does not follow it yet: it starts a new word, as
  every filler does today (HTML ends a word when the style changes inside it, and Markdown's
  `**a**b` was two words before the events too, so its pages need no `glue`). When layout
  learns words of mixed style, it follows `glue`; no source changes.
- **A run is at most `MAX_RUN_BYTES` (256) bytes.** A source cuts longer text into runs at
  character boundaries, at a space when it can, and tags each piece with its own position, so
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
- **`Language`** is the language of the text that follows, until the next one, when the
  source knows or guesses it. It may come at any point. The paginator uses it for the
  hyphenation patterns of the words laid out after it, only when hyphenation is on in
  `RenderConfig`.

Still to come, each with the first format that needs it: a vertical space (`<empty-line/>` of
FB2, `add_vertical_spacing`) and the box insets of `Block`. `Chapter` came with Markdown; FB2
sections and the HTML headings of `with_header_sections` will use it too. The crate is
unpublished until stage 3 ends, so new variants cost nothing yet.

## The position

```rust
pub struct SourcePos { pub spine: u16, pub byte: u32 }   // ordered by spine, then byte
```

It is the `SourcePos` of D5, so that D5 needs no new type: every event is tagged with one now,
and D5 only starts storing it.

- `spine` is the file of the book in reading order: the spine index of an EPUB, 0 for a book of
  one file.
- `byte` is an offset in the parser's decoded input stream of that file: after decompression (a
  ZIP entry, the XHTML of an EPUB), transcoding to UTF-8 and whatever normalization the parser
  applies. Each parser documents its stream. Plain text: the file in UTF-8, without the byte
  order mark and carriage returns, each word in NFC; for a UTF-8 file without those, the file
  offsets. Markdown: the same stream (the file in UTF-8 without the byte order mark and carriage
  returns, line feeds counted), with offsets taken before NFC; a marker run (a bullet, `[Code:`)
  is tagged with the markup it stands for. An offset in the decoded stream lets every parser say
  exactly where a word is in what it reads, whatever the encoding, and a cut piece of a run
  starts right after the piece before.
- Positions are deterministic for a given `PARSER_VERSION` of paperust-formats: the same file
  gives the same positions, independent of fonts, the screen, batch sizes or the parser's
  buffers. A change of a parser's decoded stream bumps `PARSER_VERSION`, and saved positions of
  an older version are invalid, as its page caches are; D5 stores the version with each saved
  position and decides the fallback (such as the progress fraction).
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

## Resumability

### Between batches

`Paginator::paginate(source, measure, on_page, max_pages, should_abort)` pulls events until
`max_pages` pages are out or the document ends. The work of an event becomes steps:
`Open(block)`, `Words` (the words of the run copy into the block, until the block is full),
`Drain` (lay out every word of the open block), `Continue` (go on with the paragraph in a fresh
`ParsedText`), `Spacing`, `Close`, `PageBreak`, `Finish`. When the page limit stops `Drain`, the
step stays at the front of the queue; the next batch begins with it. The next event is pulled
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
the app can tell a read error from an abort.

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
    fn picture(&mut self, key: &[u8], bytes: &mut dyn std::io::Read) -> std::io::Result<Option<Image>>;
}
```

The parser knows nothing of the page: the app builds the sink with the page size (the viewport
of the `RenderConfig`), so the size does not pass through the parser. The sink of the app is
today's `ImageCache`: it converts to a 2-bit BMP that fits the page,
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

| | Plain text (done) | Markdown (done) | FB2 | HTML/EPUB |
| --- | --- | --- | --- | --- |
| Blocks | a paragraph per blank line | headers, list items, quotes, paragraphs; a header, quote line, code fence or rule closes its block, and the words of the lines after it are dropped until a blank line or the next block opens | `<p>`, `<v>`, titles, epigraphs, subtitles | block elements by CSS `display` |
| Alignment | the setting (`Align::Default`) | headers centred, list items and quotes left | titles centred | CSS `text-align` |
| Inline style | regular | bold, italic, inline code italic | `<strong>`, `<emphasis>` | CSS and `<b>`, `<i>` |
| More than 512 words | the block is laid out and the paragraph goes on in a fresh block, which indents again (option `Cut`) | at the end of a line of the file (`SoftBreak`), complete lines only, the last line waits (option `LongBlocks::KeepLastLine`) | complete lines only, checked as the words come, with a mark that moves on after each layout (`long_paragraph_mark`) | as FB2 |
| Spacing | after a block with words; none after a 512-word piece that ends exactly at a blank line | after every block | after every block; `<empty-line/>` and some titles add a line | `skip_paragraph_spacing`, box insets above and below |
| Page breaks | none | none | every `<section>` | every spine item; CSS `page-break-*` later |
| Pictures | none | `[Image]` marker | `Image` through the sink | `Image` through the sink, placement of `add_image` |
| Chapters | none | headers with words (`Chapter`), page of their first line | sections with titles | TOC entries by anchor, or headings |
| Anchors | none | none | none | ids bound to the page of the next word |
| Direction | first Arabic word, for the rest | the same | the same | CSS `direction` per block |

The plain text quirks are kept on purpose: the 512-word pieces re-indent and the spacing that a
piece ending exactly at a blank line drops change no book anyone reads and are cheap to keep,
while changing them would invalidate every cached text book. Markdown's queue of pending blocks
is gone: it existed only because its filler could not stop in the middle of a line; the
paginator's step queue can. Markdown's own quirks are kept as well: every line is tokenized on
its own, words are cut at 200 bytes (inside inline code the rest is dropped), and a header with no
words leaves an empty centred block open.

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
  out again, from the chapter and the place in it that were saved. The cost is small, as
  continuing parses from the start anyway; it goes with page cache v2 (B4), which keys on the
  format. In the golden trace of the simulator 9 of 465 cases differ. Three show the old batch
  dependence, all in `long.md` of the harness (a header, a quote with a lazy line and a code
  fence, 120 times), where the old page count was 46 to 48 depending on the batches and is now 45,
  the count of the old filler without a page limit. Six reopen a Markdown book not laid out to its
  end after a restart: they show the progress of opening the book (2 to 10 frames) and then the
  same frames as before. The digests of the test stay in `tests/markdown.rs`; the snapshots
  `reference.md.txt` and `features.md.txt` did not change.
- **Risks left as they were** (the old filler had both; the differential test shows them as
  equal pages):
  - `ParsedText` splits a word wider than the line again after an interrupted layout, so a
    book with such words can lay out differently with other batch sizes (plain text and
    Markdown alike). The fix is to split such words once, as they enter the block; it changes
    the pages of those books and goes with a `LAYOUT_VERSION` bump.
  - Markdown takes every word of a line into the block before the next soft break, so a line of
    64 KiB can hold a block of tens of thousands of words in memory (the line breaking still
    works in windows of 512). The fix is a soft break per 512 words inside a long line; it
    changes the pages of such lines and goes with a `PARSER_VERSION` bump, best with page cache
    v2.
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
- **Sources, without fonts**: the events of small inputs with their positions, and the same events
  when the source is paused after every event (`text.rs` and `markdown/mod.rs` of paperust-formats);
  for Markdown also read errors at the start, in a line and between lines, which a later pull goes
  on from, a line cut short after a pause, which is an error, and an abort within 4 MB of dropped
  lines (`tests/markdown.rs`). Event-only fuzz targets come per format: balanced blocks, positions
  that never go back, no panic.
- **Paginator, on scripted events** with a monospace measure (`paperust-layout/tests/paginator.rs`):
  batch sizes 0, 1, 2, 5 and 50 give equal pages; every word is placed once and no line is wider
  than the viewport; styles and alignment; page breaks without empty pages; blocks left open;
  direction; language and the hyphenation setting; a failing source and aborts that resume to the
  same pages; the source paused after every batch; 512-word pieces; long blocks laid out by complete
  lines at soft breaks; chapters on the page of their block's first line, and their cap; an abort
  polled every 20 soft breaks. These are the property tests of D2 for layout, minus `SourcePos`,
  which comes with D5.
- **Differential, per migration step** (above), then digests.
- **Snapshots**: `testdata/golden/pages/*.txt` of paperust-formats unchanged, plain text and
  Markdown included (`tests/txt.rs`, `tests/markdown.rs`).
- **The app**: the page-cache tests of paperust-app unchanged.
- **The reader**: the golden trace of the simulator (frames and status lines of 465 scripted
  cases on fresh cards, the plain text and Markdown books among them) unchanged against `main`
  (Markdown: the nine cases above); `just heap` on the X3 and X4; the four firmware images built,
  sizes compared.
