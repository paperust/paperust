# Paperust: detailed work plan for executors

This document splits the remaining work into tasks that can be handed one at a time to the
Claude Opus and Claude Sonnet models. The overall picture and the reasoning are in [`PLAN.md`](PLAN.md); here is only
what an executor needs: what to read, what to write, how to check it and where to stop.

State as of 2026-12-12. The C++ original lies next to the repository: `../papyrix-reader`
(the `PAPYRIX_CPP` variable in the `justfile`). Paths like `lib/…` and `src/…` below are in it; paths like
`bins/…`, `firmware/…` are in this repository. The crates were in `crates/…` here when the tasks were
written; each now is a repository of its own next to this one, so `crates/paperust-x/…` below is
`paperust-x/…` there (see 4.8 in `PLAN.md`).

## 1. How to use this document

1. Tasks are done one at a time, in the order of section 5, when the task's dependencies are done.
2. The executor is given: section 2 in full (the rules), section 3 (the code map) and the task card.
   The prompt template is in section 7.
3. One task is one commit in the local `main`. The owner pushes to `origin`.
4. After a task the executor adds a line to section 8 (the status section) of `PLAN.md` and puts
   a mark in the table of section 4 of this file.

Who gets what:

| Label | Who | Signs of the task |
|---|---|---|
| **S** | Sonnet | there is a ready sample in the repository, a golden or C++ tests; few decisions; a mistake shows in `just check` |
| **O** | Opus | a port of an algorithm of hundreds of lines, comparison with a golden, several modules, differences need analysis |
| **X** | do not hand off: a strong model or the owner | a mistake can cut power to the device, damage flash partitions or the card; product decisions are needed; can be checked only on hardware |

**X** tasks are described in the plan, but are done only with the device on the desk and the owner available.

## 2. Rules for the executor

These rules are part of every task. Breaking any of them is a reason to stop and ask.

### 2.1. Environment and commands

- Tools run only through Nix or Docker. Install nothing into the system
  (`brew`, `cargo install`, `rustup`, `pip install` are not allowed).
- All checks on the PC: `nix develop -c just check` (fmt, clippy `-D warnings`, all tests).
  This is the exit criterion of every task. The output is long: look at the errors, do not scroll through all of it.
- One crate: `nix develop -c cargo test -p paperust-formats`.
- Simulator: `nix develop -c just sim x4pro --script down,power,idle`. Frames are written to
  `out/sim/*.pgm`; the SD card is the folder `out/sdcard`. Script steps are described in
  `docs/NAVIGATION.md`, section 7.
- Goldens from C++: `nix develop -c just oracle <command>`; commands: `build`, `pages`, `screens`,
  `golden`, `epd-trace`, `gfx`, `images`, `hyphen`, `text`, `cpp-tests`. They run in Docker; the first run is slow. In a worktree the path to the C++ code is set explicitly: `PAPYRIX_CPP=/path/to/papyrix-reader`.
- Firmware: `nix develop -c just fw x4pro` (built in Docker, 3–10 minutes). An S or O executor
  **must not** flash the device (`just flash-app1`): only build and make sure it builds.

### 2.2. Git

- Do not create branches or pull requests. Work in `main` locally.
- One task is one commit. Squash intermediate commits before handing in
  (`git reset --soft origin/main` and one `git commit`, if only this task is on top of `origin/main`).
- `git push`, `--force` and merges are forbidden. The owner pushes.
- Commit message: the first line says what was done, in English, up to 60 characters; then a paragraph on "what and
  why". Do not write "phase", task numbers or the history of edits.

### 2.3. Code

- The port is literal. First repeat the C++ behaviour (quirks included), and simplify only after
  the golden matches. "Improvements" to the layout algorithm are forbidden: page numbers depend on
  pixel widths.
- No platform calls in the library crates: time, card files and restart come in as
  parameters or through traits. `std::fs` is allowed (on the device it is FAT); `std::time::Instant` and
  `SystemTime` in logic are not.
- Memory: input from a file always has a limit. Any string, list or buffer that depends on
  the book's content is limited by a constant with a comment (samples: `MAX_SECTIONS`,
  `MAX_SECTION_TITLE_BYTES`, `EventLimit` in `fb2/mod.rs`, the 64 MiB limit in zip decompression). A file on
  the card is treated as hostile: no `unwrap` on file data, no unchecked indexes.
- No `unsafe` in the library crates. In `firmware/`, only in `esp_sys_ext` (safe wrappers of the calls into `esp_idf_svc::sys`, each with a `SAFETY` comment); the crate roots deny `unsafe_code` elsewhere.
- New dependencies come only from table 4.4 in `PLAN.md`. For any other, ask.
- Comments are in English and explain "why", not "what". Documentation in `docs/` is in English, like everything else in the repository.
- Tests are written together with the code: unit tests in the same file, golden comparison in `tests/`.
  If `../papyrix-reader/test/unit` has a test for the module being ported, port its cases.
- Do not touch what does not belong to the task: no drive-by renames or formatting.

### 2.4. When to stop and ask

- the golden does not match and the cause is not found in two attempts: describe the difference (book, page,
  line, what was expected and what came out) and stop;
- the task requires changing a public interface used by other crates more widely than
  the card says;
- `firmware/paperust-fw/src/power.rs`, `tools/otadata.py`, `sdkconfig*` or the partition
  table need changing: this is always **X**;
- `just check` failed before the work started (report it first).

### 2.5. Handing in

The executor's report: what was done; which files; what the checks showed (the tail of the `just check` output);
what was **not** checked; differences from C++ left on purpose. The phrase "it should work" without
running the check is not a hand-in.

## 3. Code map

What already exists (everything builds and is tested on the PC, except `firmware/`):

| Crate | What is in it | A sample for |
|---|---|---|
| `paperust-platform` | `Framebuffer`, `Display`, `Button`, `InputEvent`, `ButtonTracker`, `touch` (GT911, `TapClassifier`) | porting a driver with a recording bus mock |
| `paperust-epd` | X4 Pro panel drivers, probe, `Bus` | comparing the command sequence with C++ (`testdata/golden/epd`) |
| `paperust-text` | UTF-8 as in C++, NFC | tables generated by a script from `tools/` |
| `paperust-fonts` | `.epdfont`, built-in fonts | parsing a binary format without copying |
| `paperust-gfx` | `Renderer`: orientations, text, rectangles, gray passes | pixel-by-pixel comparison (`testdata/golden/gfx`) |
| `paperust-hyphen` | Liang hyphenation | comparison on 6480 words |
| `paperust-doc` | `Event`, `SourcePos`, `EventSource` | the contract between parsers and layout |
| `paperust-layout` | `ParsedText`, `Page`, `ContentParser`, `Paginator` | layout, a resumable paginator |
| `paperust-formats` | `zip`, `fb2`, `markdown`, `TextSource` (plain text as events), encodings, `Utf8Source`, `open()` | a streaming format parser with memory limits |
| `paperust-image` | `BmpReader`, `convert_bmp`, `RowScaler`, ditherers, `write_header` | processing an image row by row, byte-for-byte comparison with `just oracle images` |
| `paperust-app` | `Shell` (the screen state machine), `Browser`, `Reader`, `ListState`, `Settings`, `BookFiles` | a screen, a list, a store on the card |
| `bins/paperust-sim` | simulator: scripts and window | — |
| `firmware/paperust-fw` | X4 Pro firmware: power, SD, panel, buttons, touch | — |

Key extension points:

- **A new book format**: a `paperust_doc::EventSource` that turns the file into events, paired
  with the `Paginator` as `paperust_layout::Paginated` in a branch of `paperust_formats::open` and
  of `Format::of_name`. The sample is `text.rs` of paperust-formats; [DOC_IR.md](DOC_IR.md) has
  the design. The formats not moved yet implement `paperust_layout::ContentParser` themselves
  (`parse_pages(measure, on_page, max_pages, should_abort)`, `has_more_content`, `progress`,
  `sections`), as `html/chapter.rs` does.
  The parser must give the same pages for any batch size (`max_pages` 1, 2, 5, 0);
  the sample test for this is `batch_size_does_not_change_pages` in `tests/fb2.rs`.
- **A new page element**: a `PageElement` variant in `crates/paperust-layout/src/page.rs`,
  its writing and reading in `page_store.rs`, drawing in `Reader::draw`. When the record format
  changes, raise `CACHE_VERSION` in `crates/paperust-app/src/library.rs`.
- **A new screen**: a module in `crates/paperust-app/src/screens/` with a type that implements
  `Screen` (`event` returns a `Transition`, `draw` draws it), opened from the screen under it with
  `Transition::Push`; a list is a `ListState` of paperust-ui drawn from a `RowSource`, which
  writes only the rows on the screen. Afterwards update
  `docs/NAVIGATION.md` and `docs/navigation.html`.
- **A new reading setting**: a row in `CHOICES` in `settings.rs` and a getter method; if it affects
  layout, a `RenderConfig` field (then the page cache is rebuilt by itself, by fingerprint).
- **Page snapshot**: `testdata/golden/pages/<book>.txt` of paperust-formats is a snapshot of the
  Rust parsers and layout (first made by C++ `reader-test --dump`; architecture review D2). The
  books are in its `testdata/books`; new books are added in `tools/gen_books.py` (`just books`),
  and `just bless` there writes the current pages over the snapshots.

## 4. Summary table

`✔` means done, empty means not started. Update when handing in.

| No. | Task | Who | Depends on | Status |
|---|---|---|---|---|
| F1 | CRC check in zip | S | — | ✔ |
| F2 | Hyphenation language for TXT and Markdown | S | — | ✔ |
| F3 | HTML entities and the markup normalizer | O | — | ✔ |
| F4 | Parsing a chapter's HTML into text blocks | O | F3 | ✔ |
| F5 | HTML format (single file) | S | F4 | ✔ |
| F6 | EPUB: container, OPF, reading order | O | F1 |✔ |
| F7 | EPUB: NCX and NAV table of contents | S | F6 |✔ |
| F8 | EPUB: a book from chapters, comparison with the golden | O | F4, F6, F7 |✔ |
| F9 | CSS: parsing and applying to blocks | O | F8 |✔ |
| F10 | Corpus of "bad" books and parser fuzzing | O | F8 | ✔ |
| I1 | Image crate: BMP and dithering | O | — | ✔ |
| I2 | JPEG row by row | O | I1 | ✔ |
| I3 | PNG row by row | S | I1 | ✔ |
| I4 | Images on the page | O | I1, F8 | ✔ |
| I6 | FB2 images | O | I4 | ✔ |
| I5 | Book cover | S | I2, I3, F6 | ✔ |
| R1 | Page margins in settings | S | — | ✔ |
| R2 | Step repeat on hold in lists | S | — | ✔ |
| R3 | Bookmarks | S | — | ✔ |
| R4 | Go to a page and by percent | S | — | ✔ |
| R5 | Smoothed text (gray pass) | O | — | ✔ |
| R6 | Screen orientation | O | — | ✔ |
| R7 | Russian labels and the string table | S | — | ✔ |
| R8 | Thai and Arabic shapers | O | — | ✔ |
| R9 | External fonts from the card | O | — |✔ |
| D1 | Recent books list | S | — | ✔ |
| D2 | Reading statistics | S | D1 | ✔ |
| D3 | Auto-sleep on inactivity | X | — | ◐ |
| U1 | UI crate: elements and themes, scene comparison | O | — | ✔ |
| U2 | Home screen | O | U1, D1, I5 | ✔ |
| U3 | Sleep screen with the cover | S | U1, I5 | ◐ |
| U4 | On-screen keyboard | S | U1 | ✔ |
| H1 | CW2017 battery gauge | O | — | ✔ |
| H2 | Front light | X | — | ◐ |
| H3 | Check of the second panel driver and exFAT | X | — | |
| N1 | Wi-Fi network store | S | U4 | ✔ |
| N2 | Web server core and file name validation | O | — | ✔ |
| N3 | Wi-Fi and web server on the device | X | N1, N2 | ◐ |
| N4 | Firmware update | X | N3 | ◐ |
| N5 | Calibre | O | N3 | ◐ |
| N6 | LocalSend and IPP printer | O | N3 | ◐ |
| A1 | Mini-app framework and 2048 | S | U1 | ✔ |
| A3 | Games Lights Out, Sokoban, Go (far backlog) | S | A1 | |
| N7 | Hotspot password and access code on screen (backlog) | S | N3 | |
| A2 | Clock | X | A1, D3 | |
| C1 | ESP32-C3 boards: panel drivers | O | — | ✔ |
| C2 | `xteink-c3` image and memory measurements | X | C1 | ◐ |
| M1 | `paperust-migrate` converter (replaced by the settings import of review D2) | O | D1, D2, R3 | ✔ |

## 5. Task cards

Card format: **Goal** is what the user gets; **Read** is the files to read before starting; **Do** is
the steps; **Acceptance** is what must hold; **Pitfalls** are known traps; **Out of scope** is what
not to do.

---

### F1. CRC check in zip — S

**Goal.** A corrupt file in an archive gives an error, not garbage on the screen.

**Read.** `crates/paperust-formats/src/zip.rs` (in full), `lib/ZipFile/ZipFile.cpp` (search for `crc`).

**Do.**
1. `ZipEntry` already carries the central directory fields; add `crc32` if it is missing.
2. In `ZipEntryReader` compute CRC-32 while reading: an own table implementation with 256 values
   in the same file (polynomial 0xEDB88320), without a new dependency.
3. When the last byte is read, compare; on a mismatch return `io::ErrorKind::InvalidData`
   from the `read` call that finished the file.

**Acceptance.** Tests: an intact archive reads; an archive with one changed byte of compressed data gives
an error; with a changed CRC field, an error; a "stored" (uncompressed) entry is checked too. `just check`.

**Pitfalls.** The reader may stop reading before the end; then there is no check, and that is fine.
Do not read the file twice. The test archive builder in `zip.rs` currently writes CRC = 0; it has to
learn to write the real sum, otherwise existing tests fail; likewise `tools/gen_books.py`
already writes correct sums (it uses `zipfile` from Python).

**Out of scope.** zip64, encryption, checking local headers.

---

### F2. Hyphenation language for TXT and Markdown — S

**Goal.** In text books words are hyphenated as in FB2.

**Read.** `crates/paperust-formats/src/fb2/mod.rs` (how the language from `<lang>` gets into
`Hyphenator::for_language`), `crates/paperust-layout/src/plain_text.rs`,
`crates/paperust-formats/src/markdown/mod.rs`, `lib/ScriptDetector` in C++.

**Do.**
1. A function `detect_language(sample: &[u8]) -> Option<&'static str>` in `paperust-text`: on the first
   4 KiB of text it counts letters by script; Cyrillic → `ru`, Latin → `en`, otherwise `None`.
   The Ukrainian-only letters (U+0457, U+0456, U+0454, U+0491) → `uk`, if there is a trie for it in `assets/hyphenation`.
2. `PlainTextParser` and `MarkdownParser` call it on the first block read and create
   the hyphenator the same way as the FB2 parser (now `Fb2Source`).

**Acceptance.** Unit tests of the function. Golden: `testdata/golden/pages/reference.txt.txt` and
`reference.md.txt` **must not change**: C++ in `reader-test` does not enable hyphenation for them.
So hyphenation is enabled only when `RenderConfig.hyphenation == true` **and** the source is not
a golden run: add a field `plain_text_hyphenation: bool` to `RenderConfig` (`false` in the golden
tests, the value of the `hyphenation` setting in `Reader::open`). Test: the same book
with hyphenation gives no more pages than without.

**Pitfalls.** The new `RenderConfig` field must be part of the cache fingerprint (`library.rs`, the
configuration hash); otherwise old pages stay.

---

### F3. HTML entities and the markup normalizer — O

**Goal.** The base for EPUB and HTML: text with `&nbsp;`, `&mdash;` and unclosed tags is readable.

**Read.** `lib/Html5/Html5Normalizer.cpp` (383 lines), its tests `test/unit/html5`,
how `fb2/mod.rs` uses `quick-xml` and `EventLimit`.

**Do.**
1. `crates/paperust-formats/src/html/entities.rs`: a table of named entities (take the list
   from C++; if it is in the expat DTD, find it with `grep -rn "nbsp" lib/Epub lib/Html5`), numeric
   `&#N;`, `&#xN;`; an unknown entity stays as text, as is.
2. `html/normalizer.rs`: a streaming converter "dirty HTML → well-formed XML" with the same
   rules as `Html5Normalizer` (void elements `br`, `img`, `hr`, `meta`, `link`; attributes
   without quotes; tag case). Interface: an `impl Read` that wraps an `impl Read`, with a limit
   on the size of one tag (128 KiB, like `EventLimit`).

**Acceptance.** All cases from `test/unit/html5/*.cpp` are ported and pass. Property: on any
input (including random bytes: a test with 1000 pseudo-random buffers with a fixed seed)
there is no panic and the output is no longer than `4 × input + 64` bytes.

**Pitfalls.** The normalizer works in chunks: a tag can be cut by a buffer boundary.

---

### F4. Parsing a chapter's HTML into text blocks — O

**Goal.** An XHTML chapter turns into pages the same way as in C++.

**Read.** `lib/Epub/ChapterHtmlSlimParser.cpp` (1583 lines, the main file), its tests in
`test/unit/epub`, `lib/PageCache/EpubChapterParser.cpp`, and the FB2 filler of the time (`fb2.rs`,
since replaced by `fb2/mod.rs` on the document events; the sample for structure: state,
`flush_word_bounded`, layout of long paragraphs in full lines, `pending_text`).

**Do.**
1. `html/chapter.rs`: `HtmlChapterParser`, implementing `ContentParser` over an `impl Read`.
   Port by the list: block tags (`p`, `div`, `h1`–`h6`, `li`, `blockquote`, `pre`, `br`,
   `hr`), inline styles (`b`, `strong`, `i`, `em`), skipping `head`, `script`, `style`, tables
   as in C++ (write the behaviour down from the source, do not invent it), spaces and the non-breaking space,
   headings as section boundaries (`sections`).
2. Images are skipped for now, with a `TODO(I4)` mark in one place.
3. CSS is not taken into account (task F9): classes and `style` are ignored.

**Acceptance.** The ported C++ test cases. Independence from the batch size (1, 2, 5, 0).
Memory limit: a test with a 2 MB paragraph without spaces and with 100 000 nested `<div>`: no panic,
memory is bounded (nesting depth is a counter, not a tag stack).

**Pitfalls.** Do not keep a stack of open tags of unbounded depth. Text inside `pre`
keeps its line breaks. Entities go through F3.

**Out of scope.** CSS, images, tables beyond the C++ behaviour, MathML, SVG.

---

### F5. HTML format (single file) — S

**Goal.** Files `.html`, `.htm`, `.xhtml` open as books.

**Read.** `lib/Html/Html.cpp`, `lib/PageCache/HtmlParser.cpp`, `crates/paperust-formats/src/lib.rs`
(`Format`, `open`), the tests `tests/markdown.rs` (the sample for golden comparison).

**Do.** A `Format::Html` variant, extensions in `of_name`, a branch in `open` (the F3 normalizer →
the F4 parser, encoding through `Utf8Source` with `<meta charset>` in the first 1024 bytes taken into account),
`*.html.zip` by the archive rule.

**Acceptance.** `tests/html.rs`: the pages of `testdata/books/reference.html` match
`testdata/golden/pages/reference.html.txt` word for word (the comparison function is as in
`tests/fb2.rs`). The simulator opens the file.

---

### F6. EPUB: container, OPF, reading order — O

**Goal.** An `.epub` file yields a list of chapters in reading order and the metadata.

**Read.** `lib/Epub/Epub.cpp`, `ContentOpfParser.cpp`, `BookMetadataCache.cpp`,
`CoverLinkParser.cpp`; `crates/paperust-formats/src/zip.rs`.

**Do.** `epub/package.rs`:
1. `META-INF/container.xml` → the path to the OPF.
2. OPF: `metadata` (title, creator, language), `manifest` (id → href, media-type, properties),
   `spine` (order, `linear="no"` as in C++), the link to the table of contents (`toc` in spine, `nav` in
   manifest), the cover (`meta name="cover"`, `properties="cover-image"`).
3. Resolving relative paths and `%XX` in href relative to the OPF folder.
4. A structure `EpubPackage { title, author, language, spine: Vec<SpineItem>, toc: Option<TocRef>, cover: Option<String> }`
   with limits: up to 10 000 manifest items, strings up to 1 KiB.

**Acceptance.** Tests on `testdata/books/reference.epub` and on 6–8 small archives built in
the test in memory (no container.xml; OPF in a subfolder; href with `%20`; no spine; spine refers to
a missing id; EPUB 2 with NCX; EPUB 3 with NAV). Errors come as text, without a panic.

**Pitfalls.** Names in a zip are compared case-sensitively, but C++ may search case-insensitively:
check in `Epub.cpp` and repeat it. `mimetype` is not checked.

**Out of scope.** DRM, fonts from the book, `encryption.xml`.

---

### F7. EPUB: NCX and NAV table of contents — S

**Goal.** Chapter titles for the book menu.

**Read.** `lib/Epub/TocNcxParser.cpp`, `TocNavParser.cpp` (200 lines each), F6.

**Do.** `epub/toc.rs`: a function `read_toc(archive, package) -> Vec<TocEntry { title, href, fragment, depth }>`
with the `MAX_SECTIONS` limit; NCX (`navPoint`/`navLabel/text`/`content@src`) and NAV
(`nav[epub:type=toc] ol li a`). Nesting is flattened, depth is kept.

**Acceptance.** Tests on both kinds of table of contents, on an empty one, on one with 5000 items (truncation).

---

### F8. EPUB: a book from chapters, comparison with the golden — O

**Goal.** An EPUB opens in the reader, the table of contents works.

**Read.** `lib/PageCache/EpubChapterParser.cpp`, `src/content` (search for `Epub`), F4, F6, F7;
`crates/paperust-formats/src/lib.rs` (`open`, how FB2 is read as a stream from a zip).

**Do.**
1. `epub/mod.rs`: `EpubParser`, implementing `ContentParser`: it walks the spine, for each chapter
   opens the zip entry as a stream and runs it through F3 + F4; a new chapter starts on a new page
   (as in C++, check it); `has_more_content`, `progress` by the sum of uncompressed chapter sizes.
2. `sections`: by the F7 table of contents, the page on which the chapter file starts; items with a `#fragment`
   inside a file are bound to the start of the file (as in C++, check it in `EpubChapterParser`).
3. `Format::Epub`, a branch in `open`. The hyphenation language comes from the OPF.

**Acceptance.** `tests/epub.rs`: a match with `testdata/golden/pages/reference.epub.txt`;
independence from the batch size; resuming in the middle of a chapter. In the simulator: open, jump to
a chapter through the menu. The firmware build passes.

**Pitfalls.** One open zip reader at a time: the chapter parser owns the reader, the archive
is reopened for the next chapter. A 5 MB chapter is not read into memory whole.

---

### F9. CSS: parsing and applying to blocks — O

**Goal.** Alignment, indents, italic and bold from the book's styles.

**Read.** `lib/Epub/CssParser.cpp` (776 lines), its tests `test/unit/css`, the places where it is used in
`ChapterHtmlSlimParser.cpp`.

**Do.** `epub/css.rs`: parsing of only those properties and selectors that C++ understands
(write the list from the source into the module comment): by tag, class, `tag.class`; properties
`text-align`, `font-style`, `font-weight`, `text-indent`, `margin-*`, `display: none`, if they are
there. A style table with limits (number of rules, selector length). It is applied in F4 through
a `StyleSource` trait, so that HTML without CSS does not depend on EPUB.

**Acceptance.** The ported C++ tests; the `reference.epub.txt` golden still matches;
a 10 MB CSS file of garbage: no panic and no longer than a second in the test.

---

### F10. Corpus of "bad" books and parser fuzzing — O

**Goal.** No file from the card crashes the device.

**Do.** A `fuzz/` directory (`cargo fuzz`, run through Nix: add `cargo-fuzz` to
`flake.nix`), targets: zip, fb2, markdown, html normalizer, html chapter, opf, ncx, css. In
`tools/gen_books.py`, 15–20 broken books (truncated, with a compression bomb, with a cycle in the spine,
with nesting of 1 million, with and without a BOM, in UTF-16). A test `tests/hostile.rs`: each gives an error or
a book, without a panic, in bounded time.

**Acceptance.** Every fuzz target has run for 5 minutes without findings; what was found is fixed and
added to the corpus as a test.

---

### I1. Image crate: BMP and dithering — O

**Read.** `lib/ImageConverter/ImageConverter.cpp`, `lib/JpegToBmpConverter`, the tests
`test/unit/gfxrenderer/Bmp*`, `crates/paperust-gfx` (how a bitmap is drawn, if that exists already).

**Do.** A new crate `crates/paperust-image`: pixel row types (8-bit gray), writing BMP at
1 and 2 bits per pixel row by row into an `impl Write`, scaling to given dimensions and Atkinson
dithering, with the same coefficients and thresholds as in C++. Reading such a BMP and drawing it in
`Renderer::draw_bitmap`.

**Acceptance.** The ported C++ tests; a pixel-by-pixel match with the golden: add to
`tools/oracle` a scene that converts 3 test images with the C++ code, and compare the output
byte for byte.

**Pitfalls.** Memory: work by rows; the dithering error buffer is two rows. No whole frame.

---

### I2. JPEG row by row — O

**Read.** `lib/picojpeg`, `lib/ProgressiveJpeg/ProgressiveJpeg.cpp`, table 4.4 in `PLAN.md`.

**Do.** Baseline JPEG: a port of picojpeg (or the crate from table 4.4, if it decodes
by MCU blocks without a frame in memory; check by measurement: peak heap on a 2000×3000 image is no more than
200 KiB). Progressive is a separate step, a port of `ProgressiveJpeg.cpp`.

**Acceptance.** A set of 10 images (baseline 4:4:4, 4:2:0, gray, progressive, with EXIF, broken):
the result after I1 matches C++ byte for byte or differs by no more than 1 gray level before
dithering (then compare before dithering). Broken ones give an error without a panic.

---

### I3. PNG row by row — S

**Do.** The `png` crate with row-by-row reading; palette, alpha (onto a white background), 16 bits, interlaced
(if memory allows; otherwise an "unsupported" error, as in C++; check `PngToBmpConverter`).
The image size limit is as in C++.

**Acceptance.** 8 images of different types, compared as in I2.

Later (2026-12-14, the owner's decision): the `png` crate was replaced by a port of pngle and its tinfl:
streaming, ~43 KiB instead of ~320; 59 PNG conversions match C++ byte for byte, including refusals
on broken files. See PLAN, section 8, the entry on streaming PNG.

---

### I4. Images on the page — O

**Read.** `lib/RenderTypes/ImageBlock.cpp`, `Page.cpp`, the handling of `img` in
`ChapterHtmlSlimParser.cpp`; section 3 of this file ("A new page element").

**Do.** `PageElement::Image { path, x, y, width, height }`; conversion of the book's image to BMP
in the book's cache folder during layout; sizes and the move to a new page as in C++; drawing in
`Reader::draw`; `CACHE_VERSION` + 1. FB2 is in I6.

**Acceptance.** Golden: a book with images in `tools/gen_books.py`, `just oracle golden`, the pages
match (images are marked in the `reader-test` output; look at the format). The image is visible in the simulator.

---

### I6. FB2 images — O

**Read.** `lib/Fb2/src/Fb2.cpp` (how the cover `<binary>` is found by offset), `Base64Decoder.h`;
`crates/paperust-formats/src/fb2/mod.rs` and `fb2_binary.rs`, `html/images.rs` and `add_image` in
`html/chapter.rs`.

**Do.** C++ skips FB2 images ("Skip images in v1"), so there is no golden: this is
an extension. `<image l:href="#id">` in the body: find `<binary id="id">` (they are at the end of the file; the offset
index is one pass on opening, no more than `MAX_SECTIONS` entries), decode base64
as a stream into a temporary file, convert as in EPUB, place with the same `add_image`.
FB2 in a zip: the same through a second entry reader.

**Acceptance.** A book with images in `tools/gen_books.py`; pages without images match
the C++ golden up to the first image; the same pages for any batch size; broken base64 gives
a placeholder without a panic.

---

### I5. Book cover — S

**Do.** `paperust_formats::cover(source) -> Option<impl Read>` for EPUB (from the OPF) and FB2
(`coverpage`); a thumbnail cache in the book's cache folder. It is used in U2 and U3.

**Done differently.** Instead of `cover(source) -> Option<impl Read>` there is
`paperust_formats::cover::{book_cover, book_thumbnail}`: the files `cover.bmp` and `thumb.bmp` in
the book's working folder, as in C++ (`generateCoverBmp`, `home_thumbnail`); an image next to the book
works for all formats.

---

### R1. Page margins in settings — S

**Read.** `crates/paperust-app/src/settings.rs`, `reader.rs` (the `MARGIN_*` constants).

**Do.** A `Margins` setting: `Narrow`, `Normal`, `Wide` → side margins 4, 8, 16; do not change the top and
bottom ones. The margins are part of `RenderConfig` (the width of the text area), so the cache
is rebuilt by itself.

**Acceptance.** A test in `settings.rs`; a test in `shell.rs`: after the margins change the book is open at the same
place in the chapter (the sample is `changing_the_font_size_keeps_the_place_in_the_chapter`).
Update `docs/NAVIGATION.md` (the settings table) and the `SETTINGS` array in `docs/navigation.html`.

---

### R2. Step repeat on hold in lists — S

**Read.** `crates/paperust-platform/src/input.rs` (`ButtonTracker`), `shell.rs` (`handle`).

**Do.** A new event `InputEvent::Repeat(Button)`: after a long press, every 150 ms
while the button is held. In lists `Repeat(Up|Down)` moves the selection; in a book it is not used
(there a hold is a chapter jump). The redraw is a fast one.

**Acceptance.** `ButtonTracker` tests (timings), a `shell` test. Simulator: the script step
`down-repeat:5`. The navigation documents are updated.

**Pitfalls.** Power does not repeat. The event queue on the device must not pile up repeats while
a redraw is running: the tracker gives the next `Repeat` only if the previous one was given at least 150 ms
ago; this already holds if it counts from time, not from the number of calls.

---

### R3. Bookmarks — S

**Read.** `src/content/BookmarkManager.cpp` and the tests `test/unit/bookmark`, `crates/paperust-app/src/library.rs` (`BookFiles`,
`Position`, atomic write).

**Do.** `bookmarks.txt` in the book's cache folder: lines `chapter<TAB>fraction<TAB>page<TAB>first words`;
up to 50 bookmarks. In the book menu: a row `Add bookmark` / `Remove bookmark` and a bookmarks section before
the chapters. The jump is like a jump to a chapter, but by `Position` (after a settings change, by chapter and fraction).

**Acceptance.** Tests of the store and of `shell`: set one, leave, come back, change the font, jump:
the page contains the same first words. The navigation documents are updated.

---

### R4. Go to a page and by percent — S

**Do.** A menu row `Go to…` → a screen with a 0–100 % scale in 5 % steps (a `ListState` list);
the choice lays the book out up to the needed place with a message, as on a settings change
(`State::Reopening`: generalize it to "long work with a message").

**Acceptance.** A `shell` test on a book of three chapters. The navigation documents are updated.

---

### R5. Smoothed text (gray pass) — O

**Read.** `lib/GfxRenderer/src/GfxRenderer.cpp` (the gray modes), `src/states/ReaderState.cpp`
(search for `grayscale`, `antialias`), `crates/paperust-gfx` (the `GrayLsb`, `GrayMsb` modes already exist),
`crates/paperust-epd/src/uc8279_x4pro.rs` (the gray tables).

**Do.** `Action::RefreshGray`: the application draws the page three times (black and white, the low and the high
gray bits), the platform gives the three buffers to the driver in the C++ order. A setting `Text smoothing: On/Off`.

**Acceptance.** The panel command sequence for a gray frame matches the golden of
`just oracle epd-trace` (add a gray frame scenario to `tools/oracle/epd_trace.cpp`).
The owner checks on the device.

---

### R6. Screen orientation — O

**Do.** An `Orientation` setting (the 4 values of `Renderer::Orientation`); the text area and
`RenderConfig` come from the logical dimensions; touch zones are already computed through `from_panel`.
`shell` tests for the landscape orientation; simulator scenes.

---

### R7. Russian labels and the string table — S

**Read.** `lib/I18n` in C++, all string literals in `crates/paperust-app/src/*.rs`.

**Do.** A module `strings.rs`: an enum of keys and two tables (`en`, `ru`); a `Language`
setting; no UI literal outside the table. Check that the built-in UI font
has Cyrillic (it does: file names are already drawn).

**Acceptance.** Test: every key has both strings; every string fits into 480 pixels in the UI
font (the test measures `text_width`). Navigation documents: labels in both languages.

---

### R8. Thai and Arabic shapers — O

**Read.** `lib/ThaiShaper`, `lib/ArabicShaper`, their tests, the call sites in `ParsedText.cpp` and
`GfxRenderer.cpp`.

**Do.** A port into `paperust-text` with the C++ tests; hooked into layout and drawing in the same places
as in C++. Golden: add strings to `tools/oracle/text` and a book to `gen_books.py`.

---

### R9. External fonts from the card — O

**Read.** `lib/ExternalFont`, `lib/EpdFont` (the streaming glyph cache), `crates/paperust-fonts`.

**Do.** Reading `.epdfont` from the card with a glyph cache of bounded size (on the S3, up to 2 MB);
a `Font` setting with a list from `/fonts`. A broken font file is an error, not a panic (a fuzz target).

---

### D1. Recent books list — S

**Read.** `src/content/RecentBooksStore.cpp`, the tests `test/unit/recent`, `library.rs` (`LastBook`).

**Do.** `/.config/paperust/recent.txt`: up to 20 records `path<TAB>archive entry<TAB>title<TAB>page<TAB>total`;
it is updated on opening and on leaving a book. A row `Recent` comes first in the root of the Library →
the list; a book that is no longer on the card is removed from the list when it is shown.

**Acceptance.** Tests of the store (order, eviction, broken lines are ignored) and of `shell`.
The navigation documents are updated.

---

### D2. Reading statistics — S

**Read.** `src/content/ReadingStatsStore.cpp`, the tests `test/unit/readingstats`.

**Do.** Counters per book: pages turned, reading time (the sum of intervals between
page turns, each no longer than 5 minutes). Time comes in as the `now_ms` parameter of
`Shell::handle`, **not** `Instant::now()`; for this `Shell::handle` takes `now_ms: u64`
(change the firmware, the simulator and the tests). A `Statistics` screen in the book menu.

---

### D3. Auto-sleep on inactivity — X

An inactivity timer → the same path as `Power⏵`. It touches `firmware/.../main.rs` and power;
it can be checked only on the device (sleep, wake, saving the position, no false sleep
during layout).

Done (2026-12-14): the `Auto sleep` setting (5/10/15/30 min, never; 10 min by default, as in C++, migrated from `settings.bin`), `Shell::idle_sleep` and the call in the firmware main loop; see PLAN, section 8, the entry on auto-sleep (D3). What remains is the check on the device by the owner.

---

### U1. UI crate: elements and themes, scene comparison — O

**Read.** `src/ui/Elements.cpp` (842 lines), `tools/screens` in C++ (43 scenes, the
`--check` mode), `tools/oracle/oracle.sh` (the `screens` command), `crates/paperust-ui/src/list.rs`.

**Do.** `crates/paperust-ui`: the elements from `Elements.cpp` (title, list row, button,
progress bar, battery icon, popup message) as free functions
`draw_*(renderer, theme, &view)`; a theme structure. A binary or a test that draws the same element
scenes as `tools/screens` and compares them with the C++ PGM pixel by pixel.

**Acceptance.** The element scenes (not whole screens) match pixel by pixel; the list of mismatched
scenes is empty, or each one is described in the report with the cause.

**Out of scope.** Moving the existing `paperust-app` screens to the new UI is a separate step in U2.

---

### U2. Home screen — O

**Read.** `src/states/HomeState.cpp`, `src/ui/HomeView.h`, the `home*` scenes in `tools/screens`.

**Do.** A `Home` screen: the current book with its cover and progress, the items `Library`, `Recent`,
`Settings`. A start without a last book leads to `Home`, not to the Library. The scenes match C++.
The navigation documents are updated (a new root of the tree).

---

### U3. Sleep screen with the cover — S

Instead of the text "Sleeping", the cover of the open book on the full screen (a setting `Sleep screen: Cover / Text`).
Read `src/states/SleepState.cpp`. The check on the device is done by the owner.

---

### U4. On-screen keyboard — S

**Read.** `src/ui` (search for `Keyboard`), the keyboard scenes in `tools/screens`.

**Do.** A widget in `paperust-ui`: layouts Latin / digits / symbols, input by touch and
by buttons (Up/Down move over the keys, Power presses). It returns a string of up to 64 characters.

---

### H1. CW2017 battery gauge — O

**Read.** `lib/BatteryMonitor/Cw2017Backend.cpp`, `Cw2017Policy.h`, the tests `test/unit/hal/Cw2017*`,
`firmware/paperust-fw/src/touch.rs` (the shared I2C bus: SDA 39, SCL 38; the gauge address is 0x63),
`crates/paperust-platform/src/touch.rs` (now paperust-drivers; the sample: the `RegisterBus` trait, a mock, tests).

**Do.** `paperust-platform::battery`: the CW2017 driver (now `paperust_drivers::cw2017`) over a bus trait with 8-bit registers,
the policy from `Cw2017Policy.h`, the C++ tests ported. In the firmware the I2C bus is shared between the touch controller and
the gauge (one input thread polls both: the gauge once every 30 s). The percentage goes to the book footer and
to the log.

**Acceptance.** Tests on the PC; the firmware build. The owner checks on the device
(the value is plausible, touch is not broken).

**Pitfalls.** Writing the battery profile into the gauge (`kCw2017BatteryProfile`): **do not do it** without
the owner: it is a write into the gauge's non-volatile memory. Read only.

---

### H2. Front light — X

GPIO 8 and 9, PWM; `src/hal/FrontLight.cpp`. The pin holds during sleep are already in `power.rs`. Only with
the device.

Done (2026-12-14): brightness, warmth, timer and fade in settings, rows in the book menu, switching off on inactivity, LEDC in the firmware; see PLAN, section 8, the entry on the front light (H2). What remains is the check on the device by the owner.

### H3. Check of the second panel driver and exFAT — X

`uc8179_x4pro.rs` is not checked on hardware; exFAT is switched off in ESP-IDF. It needs a device with the other
panel and an exFAT card.

---

### N1. Wi-Fi network store — S

**Read.** `src/network/WifiCredentialStore.cpp` and its tests.

**Do.** `/.config/paperust/wifi.txt`: up to 8 networks, name and password in base64 (the owner's decision of 2026-12-13:
masking, not encryption); atomic write; migration from the C++ `wifi.bin`, if it exists (dropped by D2). Do not print passwords to the log. The network list screen and password
entry with the U4 keyboard: logic and simulator only; the radio is N3.

---

### N2. Web server core and file name validation — O

**Read.** `src/network/PapyrixWebServer.cpp` (14 routes), `WebFileNameValidation.cpp`,
`UploadState.h`, the tests `test/unit/webserver` and `test/unit/network`, the script `WebServerSmoke.py`
(find it: `find ../papyrix-reader -name WebServerSmoke.py`).

**Do.** A crate `crates/paperust-net`: routes as pure functions
`handle(request, &mut storage) -> Response` over a transport trait; validation of names and paths
(no `..`, absolute paths, hidden and service folders; lengths and characters as in C++);
file upload as a stream into a temporary file with a rename. In the simulator the transport is on
`std::net::TcpListener`, `127.0.0.1` only.

**Acceptance.** The ported C++ tests; `WebServerSmoke.py` passes against the simulator; separate
tests for directory traversal (`..%2f`, `%2e%2e`, backslash, null byte, a name 10 000 long).

**Pitfalls.** The server has no password and no TLS (as in C++): it listens only while the network screen is open.
Nothing outside the card root and nothing from `/.config/paperust`.

---

### N3. Wi-Fi and web server on the device — X

`esp-idf-svc` Wi-Fi and an HTTP server on top of N2. It changes `sdkconfig`, memory, radio power.
Part 1 is done (2026-12-14): the file transfer screen in `paperust-app` and the API for the platform (`NetRequest`/`NetEvent`, `serving`; with N5, `service`, `forget_deleted`); the simulator answers at once. Part 2 is done (2026-12-14): `Join Network`: network scan (`NetRequest::Scan`/`NetEvent::ScanDone`, non-blocking in the firmware), password entry with the on-screen keyboard and the question about saving. What remains: the QR code; the screen has not been checked on hardware.

### N4. Firmware update — X

**Read.** `src/core/FirmwareUpdater.cpp`, `docs/FIRMWARE_UPDATE.md`, `tools/otadata.py`.
The image check (magic, chip, checksum, SHA-256, the tag `PAPYRIX-BOARD-V1:x4pro;`) is written and
tested on the PC as a pure function; this part can be given to **O**. Writing to flash,
switching the slot and confirming the boot are only for the owner with the device: a mistake leaves
the device without working firmware. The image check is ported (2026-12-14): `paperust_platform::firmware::verify_image` (streaming, with the C++ tests and a check of real images); what remained was hooking it to the SD card and the web server, and writing the slot and `otadata`, which is for the owner. Part 2 is written (2026-12-14, with the owner's permission; the owner checks on the device): a `Firmware update` row in settings and `/force_update.bin` at start, writing through `EspOta` with a check of the same bytes (`write_update`), the boot slot is set only after the full check, the boot is confirmed after the first screen, the simulator only checks. What remains: the owner's check on an X4 Pro by the list in PLAN, section 8 (N4, part 2); whether to enable rollback in the bootloader is the owner's decision.

### N5. Calibre — O

A port of `lib/Calibre` (the protocol is pure C, 2 000 lines) into `paperust-net` with tests on recorded
exchanges; the transport is a trait. Connecting to Wi-Fi comes after N3. The core is ported (2026-12-13): `paperust_net::calibre`. Part 2 is done (2026-12-14): a `Calibre Sync` row in `Apps`, connecting through the same Wi-Fi screens (without the hotspot), the Calibre screen, `Shell::service()` instead of `serving()` and `NetEvent::Calibre`; sockets and writing to the card are in `paperust_net::calibre::net` (a thread per session, shared by the firmware and the simulator), a test with a fake Calibre on localhost. The Calibre password in settings and the permanent uuid are done (2026-12-14). What remains: a check with a real Calibre and on hardware.

### N6. LocalSend and IPP printer — O

The cores `lib/Localsend`, `lib/Ipp` are pure; a port with the C++ tests (`test/unit/localsend`, `ipp`). The cores are ported (2026-12-13): `paperust_net::localsend`, `paperust_net::ipp`. LocalSend is connected to the network (2026-12-14): a `LocalSend` row in `Apps` after `Calibre Sync`, the same Wi-Fi screens with the hotspot, the LocalSend screen, `Service::LocalSend` and `NetEvent::LocalSend`; the sockets are in `paperust_net::localsend::net` (multicast announcements and HTTP on 53317 in its own thread, shared by the firmware and the simulator), files go to `/received` through a temporary file; a test with a fake sender on localhost. The printer is connected to the network (2026-12-14): a `Printer` row after `LocalSend`, the same Wi-Fi screens with the hotspot, the printer screen with a view of the printouts, `Service::Printer` and `NetEvent::Printer`; the socket and the writing of pages are in `paperust_net::ipp::net` (a page is a 1-bit BMP in `/printouts` through a temporary file, with a free space check), the announcement is an own mDNS responder `paperust_net::mdns` (`_ipp._tcp` with the `_universal` subtype); a test with a fake client on localhost. What remains: a check with the real LocalSend and print clients (macOS/iOS/CUPS) and on hardware.

---

### A1. Mini-app framework and 2048 — S

**Read.** `src/apps/MiniApp.h`, `AppRegistry.cpp`, `Game2048*.cpp`, `LightsOut*.cpp`,
`Sokoban*.cpp`, `lib/GoGame`, the tests `test/unit/go` and of the games.

**Do.** A trait `MiniApp { handle(event) , draw(renderer) }` in `paperust-app`, a launcher screen and
2048 as a demonstration and a sample for other apps. The logic is pure, the C++ tests are ported.
Saves go to `/.config/paperust/apps/<name>.txt`.

### A3. Games Lights Out, Sokoban, Go — S, far backlog

The owner's decision (2026-12-13): do not port the other games until everything else is done.
The sample is 2048 (`crates/paperust-app/src/apps/game2048.rs`). Read `LightsOut*.cpp`,
`Sokoban*.cpp`, `lib/GoGame`, the tests `test/unit/go` and of the games; one game per commit.

### N7. Hotspot password and access code on screen — S, backlog

The owner's decision (2026-12-14): to the backlog. Now the `Paperust` hotspot is open and the web server
has no password, as in C++ (N2, N3). The task: a WPA2 password for the hotspot (included in the `WIFI:` QR code) and
an access code for the web server, shown on the server screen.

### A2. Clock — X

Sleep with a timer wake (`ClockPower.cpp`, `ClockStandby.cpp`) is power; only with the device.

Done (2026-12-13, at the owner's request): time, date and day of the week during sleep on external power, without deep sleep; see PLAN, section 8, the entry on the clock during sleep on external power. What remains: sleep with a timer wake on battery, other clock faces, the clock app.

Done (2026-12-14): network time: a `Sync time` item in settings after the time zone, station only, the SNTP client `paperust_net::sntp`, a write to the BM8563; see PLAN, section 8, the entry on network time (A2, part 2). C++ has no background sync after other connections, so none was made. Not checked on hardware.

Done (2026-12-14, the owner checks on the device): the clock in deep sleep on battery with a timer wake every minute: the `Clock on battery` setting (`Power saving`, migration of `powerMode` from `clock.txt`), the frame in RTC memory, a short wake path without the card and the shell, simulation in the simulator; see PLAN, section 8, the entry on the deep-sleep clock (A2, part 3). What remains: the check on an X4 Pro by the list there, NTP on a timer, other clock faces, the clock app.

---

### C1. ESP32-C3 boards: panel drivers — O

**Read.** `lib/EInkDisplay` (UC8253, UC8279, SSD1677 for X3/X4), `crates/paperust-epd`
(how the X4 Pro drivers and their comparison are made), `tools/oracle/epd_trace.cpp`.

**Do.** Drivers over `Bus`, scenarios in `epd_trace.cpp` for these panels, comparison of
the command sequences byte for byte. A panel probe for the C3.

**Acceptance.** The traces match. It is not checked on hardware (no boards at hand); say so
in the report.

### C2. `xteink-c3` image and memory measurements — X

The `riscv32imc-esp-espidf` target, a shared SPI bus for the display and the card, ADC buttons, 380 KB of RAM. It needs
decisions on the feature set (decision 5 in `PLAN.md`).

Done, part 1 (2026-12-14, the owner checks on the device): `just fw xteink-c3` builds
an image for the X3 and the X4 (board selection in NVS and over I2C, verified against the panel, buttons on the ADC, a shared
SPI bus for the panel and the card, the C1 drivers, sleep, Wi-Fi on request, update); `just heap` is heap measurement
under valgrind massif; see PLAN, section 8, the entry on the xteink-c3 image (C2, part 1).

Done, part 2 (2026-12-14, without a check on the device): battery (ADC on GPIO0 on the X4 with
smoothing, BQ27220 on the X3), the DS3231 clock on the X3 (time sync writes it, the clock on external power,
the deep-sleep clock of A2), external power (GPIO20 on the X4, charge current on the X3, USB Serial/JTAG),
the X4 latch is high during sleep on external power, cold start from USB; see PLAN, section 8, the entry on the
xteink-c3 image (C2, part 2); the list of the owner's checks is there too. The write of the 650 mAh capacity into the BQ27220
(`serviceDesignCapacity`) was ported on 2026-12-15 by the owner's decision. What remains: decision 5 by
the measurements (a book with PNG images after the streaming PNG change is 140.5 KiB on top of the frame) and a check on the X3 and
the X4.

Exclusive reading and network modes (2026-12-19, architecture review D8, stage 4 step 3, without a
check on the device): on the C3 the open book is closed while the radio is on and opens again on its
place after it, and one network service runs at a time. On the device, the log should show the heap
with the book closed before `before the radio`, and `without the radio` before `with a book open`.

Boards as data, `esp_sys_ext` and the split of `xteink_c3_power` (2026-12-19, architecture
review P6, P7, P9, stage 4 step 4, without a check on the device): the image's features name the
chip family (`esp32c3`), the pins and the power policy of the X3 and the X4 are descriptors in
paperust-platform, and every `unsafe` is in `esp_sys_ext`. The GPIO sequences are meant to be the
same; the device checks are listed in the review, stage 4 step 4.

---

### M1. `paperust-migrate` converter — O

Replaced (2026-12-16): D2 of [ARCHITECTURE_REVIEW.md](ARCHITECTURE_REVIEW.md) removes
`paperust-migrate`; the reader imports the PapyriX settings once on the first start
(`app/src/import.rs`), and since 2026-12-16 the Wi-Fi networks too, with a question whether to
erase the PapyriX files read. The task below is kept as history.

**Read.** section 3.3 in `PLAN.md`, `src/core/SettingsSerialization.cpp`, `src/content/*Store*`,
`ProgressManager.cpp`, `BookmarkManager.cpp`.

**Do.** `bins/paperust-migrate`: it reads `/.papyrix` from the card (or a copy of it) and writes
`/.config/paperust`; `--dry-run` prints what will be migrated. It deletes and changes nothing in
`/.papyrix`. Reading progress is migrated as "chapter and fraction"; page numbers are not migrated.

**Acceptance.** Tests on binary files created by C++ (add a generator to `tools/oracle`).
A run on a copy of a real card is for the owner.

## 6. What an executor must never do

- flash the device, change boot slots, write to flash partitions;
- change the power and sleep sequences (`power.rs`), the panel waveform tables (`lut.rs`),
  or panel drivers that are already verified;
- edit goldens in `testdata/golden` by hand to make a test pass (a golden changes only by
  regeneration from C++ and with an explanation in the report);
- weaken checks: `#[allow(...)]`, `#[ignore]`, deleting a failing test, widening tolerances;
- send anything to the network, except dependency downloads by the build;
- `git push`, branches, rewriting history that is already pushed.

## 7. Prompt template for an executor

```text
You work in the paperust repository (a port of e-reader firmware from C++ to Rust).
The C++ original is in ../papyrix-reader, read-only.

Read docs/TASKS.md: sections 2 (the rules), 3 (the code map), 6 and the card of task <ID>.
Then read the files from the card's "Read" item, in full, before writing code.

Do task <ID>. Requirements:
- the exit criterion is the card's "Acceptance" item and a clean `nix develop -c just check`;
- one commit in the local main, without a push;
- if a condition from section 2.4 is met, stop and describe what you found;
- at the end give a report by section 2.5 and mark the task in the table of section 4.
```

For **O** tasks add: "Before the code, write a plan of 5–10 lines: which C++ functions you port,
into which modules, with which tests you compare", and check the plan before the run.

After any task is handed in, a fresh-eyes review: a separate run with the prompt "check
the last commit: conformance to card <ID>, memory limits on file data, no
panics, whether tests were weakened", and a run of `just check` by the reviewer itself.
