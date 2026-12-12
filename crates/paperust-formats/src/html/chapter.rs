//! One HTML or XHTML document laid out into pages: a chapter of an EPUB book, or a whole
//! `.html` file.
//!
//! Port of `ChapterHtmlSlimParser` of the C++ firmware, for documents without style sheets and
//! without images; CSS and pictures come later. What it keeps from the C++ parser:
//!
//! - `p`, `div`, `li`, `blockquote`, `pre`, `br` and a few more start a new block; the block is
//!   laid out when the next one starts, so text after `</p>` joins the paragraph before it;
//! - headings are bold and centred; `b`, `strong` are bold; `i`, `em`, `code`, `tt`, `kbd`,
//!   `samp` are italic;
//! - list items get `•` or `1.` in front;
//! - `head`, tables, hidden elements, page-break markers and hidden anchors are left out; a
//!   table becomes `[Table omitted]`, an image `[Image]` or `[Image: alt text]`;
//! - `pre` keeps line breaks and spaces;
//! - the five XML entities, numeric references and the HTML entities of `htmlEntities.cpp`.
//!
//! Where it differs on purpose:
//!
//! - a paragraph longer than the layout window is laid out by complete lines (as the FB2 parser
//!   does), where the C++ parser cuts it at 750 words wherever the read buffer ends, so pages do
//!   not depend on read or batch sizes;
//! - elements nested deeper than 100 levels are read as plain text, where the C++ parser stops
//!   reading the chapter; a markup error ends the chapter with the text read so far, where the
//!   C++ parser also drops the page being filled.

use std::cell::Cell;
use std::io::BufReader;
use std::path::PathBuf;

use paperust_fonts::Style;
use paperust_hyphen::Hyphenator;
use paperust_layout::{
    BlockStyle, ContentParser, LayoutContext, MAX_SECTIONS, MAX_WORDS_PER_BLOCK, Page, PageElement, ParsedText,
    RenderConfig, Section, TextLine, TextMeasure,
};
use paperust_text::normalize_nfc;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::{Html5Normalizer, lookup_entity};
use crate::source::{EventLimit, Utf8Source, open_book_source, skip_text};

/// A run of this many bytes without whitespace is cut into separate words.
const MAX_WORD_BYTES: usize = 200;
/// Elements nested deeper than this are read as plain text.
const MAX_DEPTH: usize = 100;
/// `should_abort` is polled once per this many XML events.
const EVENTS_PER_ABORT_CHECK: u32 = 256;
const NO_DEPTH: i32 = i32::MAX;
/// Largest XML event (a tag or a run of text between tags) the parser accepts.
const MAX_EVENT_BYTES: usize = 128 * 1024;
/// Longest alternative text of an image kept for its placeholder.
const MAX_ALT_BYTES: usize = 160;
/// Longest element id looked at.
const MAX_ID_BYTES: usize = 256;
/// Most ids waiting at once for their first content, as in the C++ parser; beyond, the waiting
/// ids take the page where they were seen.
const MAX_PENDING_ANCHORS: usize = 32;
/// Most spaces of `pre` text kept in front of a word; more than a line's worth only makes a
/// longer run of no-break spaces.
const MAX_PRE_SPACES: usize = MAX_WORD_BYTES / 2;

const HEADER_TAGS: [&[u8]; 6] = [b"h1", b"h2", b"h3", b"h4", b"h5", b"h6"];
const BLOCK_TAGS: [&[u8]; 9] =
    [b"p", b"li", b"div", b"br", b"blockquote", b"question", b"answer", b"quotation", b"pre"];
const BOLD_TAGS: [&[u8]; 2] = [b"b", b"strong"];
/// Monospace tags are italic: there is no monospace font.
const ITALIC_TAGS: [&[u8]; 6] = [b"i", b"em", b"code", b"tt", b"kbd", b"samp"];

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\r' | b'\n' | b'\t')
}

/// Image types the reader can convert, by the extension of the file name.
fn is_supported_image(src: &[u8]) -> bool {
    let Some(dot) = src.iter().rposition(|byte| *byte == b'.') else { return false };
    let extension = &src[dot + 1..];
    [b"jpg" as &[u8], b"jpeg", b"png", b"bmp"].iter().any(|known| known.eq_ignore_ascii_case(extension))
}

/// The text of an entity or character reference (`amp`, `#1040`, `nbsp`), if it is known.
pub(crate) fn reference_text(name: &[u8]) -> Option<String> {
    let simple = match name {
        b"lt" => Some('<'),
        b"gt" => Some('>'),
        b"amp" => Some('&'),
        b"apos" => Some('\''),
        b"quot" => Some('"'),
        _ => None,
    };
    if let Some(ch) = simple {
        return Some(ch.to_string());
    }
    if let Some(number) = name.strip_prefix(b"#") {
        let number = std::str::from_utf8(number).ok()?;
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).map(String::from);
    }
    lookup_entity(std::str::from_utf8(name).ok()?).map(str::to_string)
}

/// An attribute value with its references expanded, cut to `limit` bytes.
pub(crate) fn attribute_text(raw: &[u8], limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(&byte) = rest.first() {
        if out.len() >= limit {
            break;
        }
        if byte == b'&'
            && let Some(end) = rest.iter().take(34).position(|byte| *byte == b';')
            && let Some(text) = reference_text(&rest[1..end])
        {
            out.extend_from_slice(text.as_bytes());
            rest = &rest[end + 1..];
            continue;
        }
        out.push(byte);
        rest = &rest[1..];
    }
    out.truncate(limit);
    // Do not leave half a character at the cut.
    while out.last().is_some_and(|byte| byte & 0xC0 == 0x80) {
        out.pop();
    }
    if out.last().is_some_and(|byte| *byte >= 0xC0) {
        out.pop();
    }
    out
}

/// The attributes the parser looks at.
#[derive(Default)]
struct Attributes {
    hidden: bool,
    src: Vec<u8>,
    alt: Vec<u8>,
    dir: Vec<u8>,
    page_break: bool,
    aria_hidden: bool,
    id: Vec<u8>,
}

fn read_attributes(element: &BytesStart) -> Attributes {
    let mut found = Attributes::default();
    for attribute in element.attributes().with_checks(false).flatten() {
        let value: &[u8] = attribute.value.as_bytes();
        match attribute.key.as_ref().as_bytes() {
            b"hidden" => found.hidden = true,
            b"src" => found.src = value.to_vec(),
            b"alt" => found.alt = attribute_text(value, MAX_ALT_BYTES),
            b"dir" => found.dir = value.to_vec(),
            b"role" if value == b"doc-pagebreak" => found.page_break = true,
            b"epub:type" if value == b"pagebreak" => found.page_break = true,
            b"aria-hidden" if value == b"true" => found.aria_hidden = true,
            b"id" if value.len() <= MAX_ID_BYTES => found.id = value.to_vec(),
            _ => {}
        }
    }
    found
}

/// The title of a heading, on its way into the table of contents.
enum Title {
    None,
    /// The heading's block has no line on a page yet. `pending` while the block itself waits to
    /// be created after a batch boundary.
    Waiting {
        section: Section,
        pending: bool,
    },
    /// The heading starts a section of the list; more title words may follow.
    Placed(usize),
}

/// An id that waits for the page of its first content.
struct PendingAnchor {
    /// Index into the wanted ids.
    wanted: usize,
    /// Source index of the first word after the id, once that word is in a block.
    source: Option<u32>,
    /// The page where the id was seen, used when too many ids wait.
    fallback_page: u32,
}

/// What one `parse_pages` call works with.
struct Batch<'a> {
    measure: &'a dyn TextMeasure,
    on_page: &'a mut dyn FnMut(Page),
    should_abort: &'a mut dyn FnMut() -> bool,
    max_pages: u32,
    pages_created: u32,
    /// The page limit of the batch is reached; the parser stops after the current XML event.
    stop_requested: bool,
}

type HtmlReader = Reader<EventLimit<BufReader<Html5Normalizer<Utf8Source>>>>;

/// Resumable parser of one HTML document.
pub struct HtmlChapterParser {
    path: PathBuf,
    /// Name of the document inside the zip archive at `path`, if it is in an archive.
    entry: Option<String>,
    config: RenderConfig,
    hyphenator: Hyphenator,
    /// Headings become the sections of the document.
    header_sections: bool,
    reader: Option<HtmlReader>,
    file_size: u64,
    consumed: u64,
    has_more: bool,

    // Position in the document.
    depth: i32,
    skip_until_depth: i32,
    preformatted_until_depth: i32,
    rtl_until_depth: i32,
    /// Direction of the next block.
    pending_rtl: bool,
    /// Bold and italic of the elements open at each depth; slot zero is the document.
    bold_at: [bool; MAX_DEPTH + 2],
    italic_at: [bool; MAX_DEPTH + 2],
    /// Spaces of `pre` text waiting to be put in front of the next word.
    pre_spaces: usize,
    /// Alignment of the open blocks with the depth of their element; the first entry is the
    /// document's. Entries end with their depth, whatever the closing tag says, so mismatched
    /// tags cannot make the list grow.
    alignments: Vec<(i32, BlockStyle)>,
    /// Open lists: their depth, whether they are numbered, and the last number.
    lists: Vec<(i32, bool, u32)>,
    /// Depth of the heading being read.
    header_depth: i32,
    title: Title,

    // Content being built.
    word: Vec<u8>,
    word_bold: bool,
    word_italic: bool,
    block: Option<ParsedText>,
    /// The next block ends a line, not a paragraph: no paragraph spacing after the current one.
    skip_paragraph_spacing: bool,
    /// A block that the page limit kept from starting, with what goes first in it.
    pending_block: Option<BlockStyle>,
    pending_list_marker: Option<Vec<u8>>,
    pending_placeholder: Option<Vec<u8>>,
    page: Page,
    next_y: i32,
    pending_spacing: i32,
    /// Whether the block interrupted by the page limit was at the end of its paragraph.
    pending_ends_paragraph: bool,
    /// Text of the XML event that the page limit interrupted.
    pending_text: Vec<u8>,
    /// Block size at which the words collected so far are laid out in the middle of a paragraph.
    long_paragraph_mark: usize,
    pages_total: u32,
    sections: Vec<Section>,
    /// Element ids whose pages are wanted (targets of the table of contents), and their pages.
    wanted_anchors: Vec<String>,
    anchor_pages: Vec<Option<u32>>,
    pending_anchors: Vec<PendingAnchor>,
}

impl HtmlChapterParser {
    /// A parser for the document at `path`, or the file `entry` of the zip archive at `path`.
    pub fn new(path: impl Into<PathBuf>, entry: Option<String>, config: RenderConfig, hyphenator: Hyphenator) -> Self {
        let mut alignments = Vec::with_capacity(8);
        alignments.push((-1, config.paragraph_alignment));
        Self {
            path: path.into(),
            entry,
            config,
            hyphenator,
            header_sections: false,
            reader: None,
            file_size: 0,
            consumed: 0,
            has_more: true,
            depth: 0,
            skip_until_depth: NO_DEPTH,
            preformatted_until_depth: NO_DEPTH,
            rtl_until_depth: NO_DEPTH,
            pending_rtl: false,
            bold_at: [false; MAX_DEPTH + 2],
            italic_at: [false; MAX_DEPTH + 2],
            pre_spaces: 0,
            alignments,
            lists: Vec::new(),
            header_depth: NO_DEPTH,
            title: Title::None,
            word: Vec::new(),
            word_bold: false,
            word_italic: false,
            block: None,
            skip_paragraph_spacing: false,
            pending_block: None,
            pending_list_marker: None,
            pending_placeholder: None,
            page: Page::default(),
            next_y: 0,
            pending_spacing: 0,
            pending_ends_paragraph: true,
            pending_text: Vec::new(),
            long_paragraph_mark: MAX_WORDS_PER_BLOCK,
            pages_total: 0,
            sections: Vec::new(),
            wanted_anchors: Vec::new(),
            anchor_pages: Vec::new(),
            pending_anchors: Vec::new(),
        }
    }

    /// Asks for the pages of these element ids, as [`Self::anchor_page`] gives them. An id
    /// takes the page of the first content that follows it, as in the C++ parser.
    pub fn with_anchors(mut self, ids: Vec<String>) -> Self {
        self.anchor_pages = vec![None; ids.len()];
        self.wanted_anchors = ids;
        self
    }

    /// The page, counted from the start of the document, of the id at `index` in the list given
    /// to [`Self::with_anchors`]; known once its content is on a page or the document is read.
    pub fn anchor_page(&self, index: usize) -> Option<u32> {
        self.anchor_pages.get(index).copied().flatten()
    }

    /// Notes an element id; its page is that of the next content placed.
    fn defer_anchor(&mut self, id: &[u8]) {
        if id.is_empty() {
            return;
        }
        let Some(wanted) = self.wanted_anchors.iter().position(|known| known.as_bytes() == id) else { return };
        if self.anchor_pages[wanted].is_some() || self.pending_anchors.iter().any(|pending| pending.wanted == wanted) {
            return;
        }
        if self.pending_anchors.len() >= MAX_PENDING_ANCHORS {
            for pending in std::mem::take(&mut self.pending_anchors) {
                self.anchor_pages[pending.wanted] = Some(pending.fallback_page);
            }
        }
        self.pending_anchors.push(PendingAnchor { wanted, source: None, fallback_page: self.pages_total });
    }

    /// The word about to join the block is the first content of every id still waiting for one.
    fn note_anchor_word(&mut self) {
        if self.pending_anchors.is_empty() {
            return;
        }
        let Some(source) = self.block.as_ref().map(ParsedText::source_word_count) else { return };
        for pending in &mut self.pending_anchors {
            pending.source.get_or_insert(source);
        }
    }

    /// A placed line gives its page to the ids whose first word is in it.
    fn bind_anchors_in_line(&mut self, line: &TextLine) {
        let page = self.pages_total;
        let anchor_pages = &mut self.anchor_pages;
        self.pending_anchors.retain(|pending| match pending.source {
            Some(source) if (line.source_first..=line.source_last).contains(&source) => {
                anchor_pages[pending.wanted] = Some(page);
                false
            }
            _ => true,
        });
    }

    /// Makes every heading a section, with the heading's text as its title. For a document
    /// that is a whole book; an EPUB book takes its sections from its table of contents.
    pub fn with_header_sections(mut self) -> Self {
        self.header_sections = true;
        self
    }

    fn slot(depth: i32) -> usize {
        (depth.max(0) as usize).min(MAX_DEPTH + 1)
    }

    fn bold(&self) -> bool {
        self.bold_at[Self::slot(self.depth)]
    }

    fn italic(&self) -> bool {
        self.italic_at[Self::slot(self.depth)]
    }

    fn line_height(&self, batch: &Batch) -> i32 {
        self.config.line_height(batch.measure.line_height())
    }

    fn new_block(&self, style: BlockStyle) -> ParsedText {
        ParsedText::new(style, self.config.indent_level, self.config.hyphenation, self.pending_rtl)
    }

    /// Moves the collected word into the current block.
    fn flush_word(&mut self) {
        if self.word.is_empty() {
            return;
        }
        let mut word = std::mem::take(&mut self.word);
        if self.block.is_none() {
            return;
        }
        normalize_nfc(&mut word);
        if self.header_depth != NO_DEPTH {
            match &mut self.title {
                Title::Waiting { section, .. } => section.push_title_word(&word),
                Title::Placed(index) => {
                    if let Some(section) = self.sections.get_mut(*index) {
                        section.push_title_word(&word);
                    }
                }
                Title::None => {}
            }
        }
        let style = match (self.word_bold, self.word_italic) {
            (true, true) => Style::BoldItalic,
            (true, false) => Style::Bold,
            (false, true) => Style::Italic,
            (false, false) => Style::Regular,
        };
        self.note_anchor_word();
        if let Some(block) = self.block.as_mut() {
            block.add_word(word, style);
        }
    }

    /// Like [`Self::flush_word`], and lays out the complete lines of the block when it has grown
    /// to the size limit, so no markup can make a block grow without bound.
    fn flush_word_bounded(&mut self, batch: &mut Batch) {
        self.flush_word();
        if !batch.stop_requested && self.block.as_ref().is_some_and(|block| block.len() >= self.long_paragraph_mark) {
            self.layout_block(batch, false);
        }
    }

    /// Adds a word that does not come from the text (a list marker, a placeholder).
    fn add_whole_word(&mut self, word: Vec<u8>, style: Style) {
        self.note_anchor_word();
        if let Some(block) = self.block.as_mut() {
            block.add_word(word, style);
        }
    }

    /// Ends the current block and starts one with `style`. The current block is laid out, unless
    /// it is empty: then it is reused. When the page limit stops the layout, the new block waits
    /// in `pending_block` for the next batch.
    fn start_new_block(&mut self, style: BlockStyle, batch: &mut Batch) {
        self.flush_word();
        if let Some(block) = self.block.as_mut() {
            if block.is_empty() {
                block.set_style(style);
                block.set_rtl(self.pending_rtl);
                self.drop_unplaced_title();
                return;
            }
            if !batch.stop_requested {
                self.layout_block(batch, true);
            }
            if batch.stop_requested {
                self.pending_block = Some(style);
                return;
            }
            self.drop_unplaced_title();
        }
        self.block = Some(self.new_block(style));
        self.long_paragraph_mark = MAX_WORDS_PER_BLOCK;
    }

    /// A heading whose block ended without a line on a page has no section.
    fn drop_unplaced_title(&mut self) {
        if matches!(self.title, Title::Waiting { pending: false, .. }) {
            self.title = Title::None;
        }
    }

    /// Creates the block that the page limit kept from starting.
    fn start_pending_block(&mut self) {
        let Some(style) = self.pending_block.take() else { return };
        self.block = Some(self.new_block(style));
        self.long_paragraph_mark = MAX_WORDS_PER_BLOCK;
        if let Title::Waiting { pending, .. } = &mut self.title {
            *pending = false;
        }
        if let Some(marker) = self.pending_list_marker.take() {
            self.add_whole_word(marker, Style::Regular);
        }
        if let Some(placeholder) = self.pending_placeholder.take() {
            self.add_whole_word(placeholder, Style::Italic);
        }
    }

    /// Puts a word that does not come from the text into the block, or keeps it for the block
    /// that waits for the next batch.
    fn add_or_keep(&mut self, word: Vec<u8>, style: Style, list_marker: bool) {
        if self.pending_block.is_none() {
            self.add_whole_word(word, style);
        } else if list_marker {
            self.pending_list_marker = Some(word);
        } else {
            self.pending_placeholder = Some(word);
        }
    }

    /// Adds a line to the page; returns false once the batch has its pages.
    fn add_line(
        &mut self,
        line: TextLine,
        line_height: i32,
        batch_pages: &mut u32,
        max_pages: u32,
        on_page: &mut dyn FnMut(Page),
    ) -> bool {
        let mut within_limit = true;
        if self.next_y + line_height > i32::from(self.config.viewport_height) {
            on_page(std::mem::take(&mut self.page));
            *batch_pages += 1;
            self.pages_total += 1;
            self.next_y = 0;
            within_limit = max_pages == 0 || *batch_pages < max_pages;
        }
        self.bind_anchors_in_line(&line);
        self.page.elements.push(PageElement::Line { line, x: 0, y: self.next_y as i16 });
        self.next_y += line_height;
        if let Title::Waiting { pending: false, .. } = self.title {
            let Title::Waiting { mut section, .. } = std::mem::replace(&mut self.title, Title::None) else {
                unreachable!()
            };
            if self.sections.len() < MAX_SECTIONS {
                section.page = self.pages_total;
                self.sections.push(section);
                self.title = Title::Placed(self.sections.len() - 1);
            }
        }
        within_limit
    }

    /// Lays out the current block. `ends_paragraph` lays out all of it and adds the paragraph
    /// spacing; otherwise only complete lines, and the words of the last line wait for more.
    /// When the page limit stops the layout, the block keeps the words not on a page yet.
    fn layout_block(&mut self, batch: &mut Batch, ends_paragraph: bool) {
        let Some(mut block) = self.block.take() else { return };
        if block.is_empty() {
            self.block = Some(block);
            return;
        }
        let line_height = self.line_height(batch);
        let spacing = if self.skip_paragraph_spacing { 0 } else { self.config.paragraph_spacing(line_height) };
        let hyphenator = self.hyphenator;
        let context = LayoutContext {
            measure: batch.measure,
            hyphenator: &hyphenator,
            viewport_width: self.config.viewport_width,
        };
        let within_limit = Cell::new(true);
        let (max_pages, mut pages_created) = (batch.max_pages, batch.pages_created);
        let on_page = &mut *batch.on_page;
        let should_abort = &mut *batch.should_abort;
        block.layout_and_extract_lines(
            &context,
            &mut |line| {
                if within_limit.get() && !self.add_line(line, line_height, &mut pages_created, max_pages, on_page) {
                    within_limit.set(false);
                }
            },
            ends_paragraph,
            &mut || !within_limit.get() || should_abort(),
        );
        batch.pages_created = pages_created;

        if !within_limit.get() {
            batch.stop_requested = true;
            self.pending_ends_paragraph = ends_paragraph;
            if ends_paragraph && block.is_empty() {
                self.pending_spacing = spacing;
                self.skip_paragraph_spacing = false;
            }
        } else if ends_paragraph {
            self.next_y += spacing;
            self.skip_paragraph_spacing = false;
            self.long_paragraph_mark = MAX_WORDS_PER_BLOCK;
        } else {
            // The unfinished last line waits for the rest of the paragraph. The block must not
            // grow past the layout's window size, or the layout would break the paragraph there.
            let waiting = block.len();
            self.long_paragraph_mark =
                if waiting >= MAX_WORDS_PER_BLOCK { waiting + MAX_WORDS_PER_BLOCK } else { MAX_WORDS_PER_BLOCK };
        }
        self.block = Some(block);
    }

    fn on_start(&mut self, element: &BytesStart, batch: &mut Batch) {
        let depth = self.depth;
        // Too deep: the element is read as plain text.
        if depth >= MAX_DEPTH as i32 {
            self.depth += 1;
            return;
        }
        self.bold_at[Self::slot(depth + 1)] = self.bold_at[Self::slot(depth)];
        self.italic_at[Self::slot(depth + 1)] = self.italic_at[Self::slot(depth)];
        if self.skip_until_depth < depth {
            self.depth += 1;
            return;
        }
        let name = element.name();
        let name = name.as_ref().as_bytes();
        let attributes = read_attributes(element);

        let skip = attributes.hidden
            || name == b"head"
            || attributes.page_break
            || (name == b"a" && attributes.aria_hidden)
            || (name == b"img" && !attributes.src.is_empty() && !is_supported_image(&attributes.src));
        if name == b"img" && !skip {
            // Without images on pages, a picture shows as its placeholder in a block of its own.
            self.start_new_block(BlockStyle::Center, batch);
            self.defer_anchor(&attributes.id);
            let mut placeholder = b"[Image".to_vec();
            if !attributes.alt.is_empty() {
                placeholder.extend_from_slice(b": ");
                placeholder.extend_from_slice(&attributes.alt);
            }
            placeholder.push(b']');
            self.add_or_keep(placeholder, Style::Italic, false);
            self.depth += 1;
            return;
        }
        if name == b"table" && !attributes.hidden {
            self.flush_word();
            self.defer_anchor(&attributes.id);
            self.start_new_block(BlockStyle::Center, batch);
            self.add_or_keep(b"[Table omitted]".to_vec(), Style::Italic, false);
            self.skip_until_depth = depth;
            self.depth += 1;
            return;
        }
        if skip {
            if name == b"img" {
                // An image that is left out gives its id to the next visible word.
                self.defer_anchor(&attributes.id);
            } else {
                self.skip_until_depth = depth;
            }
            self.depth += 1;
            return;
        }

        if attributes.dir.eq_ignore_ascii_case(b"rtl") || attributes.dir.eq_ignore_ascii_case(b"ltr") {
            self.pending_rtl = attributes.dir.eq_ignore_ascii_case(b"rtl");
            self.rtl_until_depth = self.rtl_until_depth.min(depth);
        }

        let is_header = HEADER_TAGS.contains(&name);
        self.bold_at[Self::slot(depth + 1)] |= BOLD_TAGS.contains(&name) || is_header;
        self.italic_at[Self::slot(depth + 1)] |= ITALIC_TAGS.contains(&name);

        if is_header {
            self.alignments.push((depth, BlockStyle::Center));
            self.start_new_block(BlockStyle::Center, batch);
            if self.header_sections && self.header_depth == NO_DEPTH {
                self.header_depth = depth;
                if let Title::Waiting { section, .. } = std::mem::replace(&mut self.title, Title::None)
                    && self.sections.len() < MAX_SECTIONS
                {
                    // The heading before has lines still waiting for a page; it starts here
                    // or very near.
                    self.sections.push(Section { page: self.pages_total, ..section });
                }
                let section = Section { page: 0, title: String::new() };
                self.title = Title::Waiting { section, pending: self.pending_block.is_some() };
            }
        } else if name == b"br" {
            self.flush_word();
            let had_content = self.block.as_ref().is_some_and(|block| !block.is_empty());
            let style = self.block.as_ref().map_or(self.config.paragraph_alignment, ParsedText::style);
            if had_content {
                self.skip_paragraph_spacing = true;
            }
            self.start_new_block(style, batch);
        } else if name == b"pre" {
            self.preformatted_until_depth = self.preformatted_until_depth.min(depth);
            self.pre_spaces = 0;
            self.alignments.push((depth, BlockStyle::Left));
            self.start_new_block(BlockStyle::Left, batch);
        } else if BLOCK_TAGS.contains(&name) {
            // Without style sheets every block takes the alignment of the block around it.
            let alignment = self.alignments.last().map_or(self.config.paragraph_alignment, |(_, style)| *style);
            self.alignments.push((depth, alignment));
            self.start_new_block(alignment, batch);
            if name == b"li"
                && let Some((_, ordered, counter)) = self.lists.last_mut()
            {
                *counter += 1;
                let marker = if *ordered { format!("{counter}.").into_bytes() } else { "\u{2022}".as_bytes().to_vec() };
                self.add_or_keep(marker, Style::Regular, true);
            }
        } else if name == b"ul" || name == b"ol" {
            self.lists.push((depth, name == b"ol", 0));
        }
        // The id takes the page of the element's first content, which can come after a page break.
        self.defer_anchor(&attributes.id);
        self.depth += 1;
    }

    fn on_end(&mut self, name: &[u8], batch: &mut Batch) {
        // A closing tag with nothing open is ignored: depth never goes below the document.
        if self.depth == 0 {
            return;
        }
        if self.depth > MAX_DEPTH as i32 {
            self.depth -= 1;
            return;
        }
        let is_header = HEADER_TAGS.contains(&name);
        let header_or_block = is_header || BLOCK_TAGS.contains(&name);
        // A skipped element never opened a style, so ending it does not end the word around it.
        let closing_skipped = self.skip_until_depth < self.depth;
        if !closing_skipped && !self.word.is_empty() && (header_or_block || self.depth == 1) {
            self.flush_word_bounded(batch);
        }
        self.depth -= 1;
        if self.skip_until_depth <= self.depth {
            if self.skip_until_depth == self.depth {
                self.skip_until_depth = NO_DEPTH;
            }
            return;
        }
        if header_or_block && let Some(block) = self.block.as_mut().filter(|block| block.is_empty()) {
            block.set_style(self.config.paragraph_alignment);
        }
        if self.preformatted_until_depth == self.depth {
            self.preformatted_until_depth = NO_DEPTH;
            self.pre_spaces = 0;
        }
        if self.rtl_until_depth == self.depth {
            self.rtl_until_depth = NO_DEPTH;
            self.pending_rtl = false;
        }
        while self.alignments.len() > 1 && self.alignments.last().is_some_and(|(depth, _)| *depth >= self.depth) {
            self.alignments.pop();
        }
        while self.lists.last().is_some_and(|(depth, ..)| *depth >= self.depth) {
            self.lists.pop();
        }
        if self.header_depth == self.depth {
            // Flush the last word while it still counts as part of the title.
            self.flush_word();
            self.header_depth = NO_DEPTH;
        }
    }

    fn on_text(&mut self, text: &[u8], batch: &mut Batch) {
        if self.skip_until_depth < self.depth {
            return;
        }
        let preformatted = self.depth > self.preformatted_until_depth;
        let mut index = 0;
        while index < text.len() {
            let byte = text[index];
            if preformatted {
                match byte {
                    b'\r' => {
                        index += 1;
                        continue;
                    }
                    b'\n' => {
                        self.flush_word();
                        self.pre_spaces = 0;
                        let had_content = self.block.as_ref().is_some_and(|block| !block.is_empty());
                        if had_content {
                            self.skip_paragraph_spacing = true;
                        }
                        self.start_new_block(BlockStyle::Left, batch);
                        index += 1;
                        if batch.stop_requested {
                            self.pending_text = text[index..].to_vec();
                            return;
                        }
                        continue;
                    }
                    b' ' | b'\t' => {
                        let expansion = if byte == b'\t' { 4 } else { 1 };
                        if self.word.is_empty() {
                            self.pre_spaces = (self.pre_spaces + expansion).min(MAX_PRE_SPACES);
                        } else {
                            // One breakable space separates the words; the rest are kept as
                            // no-break spaces in front of the next word.
                            self.flush_word_bounded(batch);
                            self.pre_spaces = expansion - 1;
                        }
                        index += 1;
                        if batch.stop_requested {
                            self.pending_text = text[index..].to_vec();
                            return;
                        }
                        continue;
                    }
                    _ => {
                        if self.pre_spaces > 0 {
                            self.word_bold = self.bold();
                            self.word_italic = self.italic();
                        }
                        while self.pre_spaces > 0 {
                            if self.word.len() > MAX_WORD_BYTES - 2 {
                                self.flush_word();
                            }
                            self.word.extend_from_slice("\u{A0}".as_bytes());
                            self.pre_spaces -= 1;
                        }
                    }
                }
            } else if is_space(byte) {
                if !self.word.is_empty() {
                    self.flush_word_bounded(batch);
                    if batch.stop_requested {
                        self.pending_text = text[index + 1..].to_vec();
                        return;
                    }
                }
                index += 1;
                continue;
            }

            // A byte order mark inside the text (seen before dashes) is dropped.
            if text[index..].starts_with(&[0xEF, 0xBB, 0xBF]) {
                index += 3;
                continue;
            }
            // A change of emphasis ends the word; an empty element does not.
            if !self.word.is_empty() && (self.bold() != self.word_bold || self.italic() != self.word_italic) {
                self.flush_word();
            }
            if self.word.len() >= MAX_WORD_BYTES {
                // Cut at the last character boundary; the started character goes to the next part.
                let mut cut = self.word.len();
                while cut > 0 && self.word[cut - 1] & 0xC0 == 0x80 {
                    cut -= 1;
                }
                if cut > 0 && self.word[cut - 1] >= 0xC0 {
                    cut -= 1;
                }
                let overflow = if cut > 0 { self.word.split_off(cut) } else { Vec::new() };
                self.flush_word();
                self.word = overflow;
            }
            self.word.push(byte);
            self.word_bold = self.bold();
            self.word_italic = self.italic();
            index += 1;
        }
        // Text without spaces still must not make a block grow without bound.
        if !batch.stop_requested && self.block.as_ref().is_some_and(|block| block.len() >= self.long_paragraph_mark) {
            self.layout_block(batch, false);
        }
    }

    fn on_reference(&mut self, name: &[u8], batch: &mut Batch) {
        // Unknown references are dropped, as the C++ parser drops them.
        if let Some(text) = reference_text(name) {
            self.on_text(text.as_bytes(), batch);
        }
    }

    fn open(&mut self) -> bool {
        let Ok(source) = open_book_source(&self.path, self.entry.as_deref()) else { return false };
        self.file_size = source.progress().1;
        let input = BufReader::new(Html5Normalizer::new(source));
        let mut reader = Reader::from_reader(EventLimit::new(input, MAX_EVENT_BYTES));
        let config = reader.config_mut();
        // An empty element is reported as a start and an end, as a SAX parser does.
        config.expand_empty_elements = true;
        // Real books have mismatched tags; keep reading instead of failing.
        config.check_end_names = false;
        config.allow_unmatched_ends = true;
        self.reader = Some(reader);
        // The document starts in a block of its own.
        self.block = Some(self.new_block(self.config.paragraph_alignment));
        true
    }

    fn update_progress(&mut self) {
        if let Some(reader) = &self.reader {
            self.consumed = reader.get_ref().inner().get_ref().get_ref().progress().0;
        }
    }

    /// The end of the document, or the end of what could be read: lays out the rest and emits
    /// the last page. The C++ parser emits the last page even when it is empty, so an empty
    /// chapter takes a page; this keeps chapter starts where the C++ firmware has them.
    fn finish(&mut self, batch: &mut Batch) -> bool {
        self.flush_word();
        if !batch.stop_requested {
            self.layout_block(batch, true);
        }
        if batch.stop_requested {
            // The last block did not fit in this batch; the next one finishes it.
            self.has_more = true;
            return true;
        }
        if matches!(self.title, Title::Waiting { .. }) {
            self.title = Title::None;
        }
        // Ids without content after them are on the last page.
        for pending in std::mem::take(&mut self.pending_anchors) {
            self.anchor_pages[pending.wanted] = Some(self.pages_total);
        }
        (batch.on_page)(std::mem::take(&mut self.page));
        self.pages_total += 1;
        self.update_progress();
        self.reader = None;
        self.block = None;
        self.has_more = false;
        true
    }
}

impl ContentParser for HtmlChapterParser {
    fn parse_pages(
        &mut self,
        measure: &dyn TextMeasure,
        on_page: &mut dyn FnMut(Page),
        max_pages: u32,
        should_abort: &mut dyn FnMut() -> bool,
    ) -> bool {
        let mut batch = Batch { measure, on_page, should_abort, max_pages, pages_created: 0, stop_requested: false };

        if self.reader.is_some() {
            // Continue a batch that the page limit stopped: finish the interrupted block first.
            self.next_y += std::mem::take(&mut self.pending_spacing);
            let ends_paragraph = std::mem::replace(&mut self.pending_ends_paragraph, true);
            self.layout_block(&mut batch, ends_paragraph);
            if batch.stop_requested {
                return true;
            }
            self.start_pending_block();
            let text = std::mem::take(&mut self.pending_text);
            self.on_text(&text, &mut batch);
            if batch.stop_requested {
                return true;
            }
            if self.reader.as_ref().is_some_and(|_| !self.has_more) {
                return self.finish(&mut batch);
            }
        } else if !self.open() {
            return false;
        }

        let mut buffer = Vec::new();
        let mut events = 0u32;
        loop {
            events += 1;
            if events.is_multiple_of(EVENTS_PER_ABORT_CHECK) && (batch.should_abort)() {
                // Stopped from outside: the document is read again from the start next time.
                self.update_progress();
                self.reader = None;
                self.has_more = true;
                return false;
            }
            buffer.clear();
            let Some(reader) = self.reader.as_mut() else { return false };
            if self.skip_until_depth < self.depth && skip_text(reader.get_mut().inner_mut()).is_err() {
                break;
            }
            reader.get_mut().refill(MAX_EVENT_BYTES);
            let event = match reader.read_event_into(&mut buffer) {
                Ok(event) => event,
                // A markup error ends the document with what was read.
                Err(_) => break,
            };
            match event {
                Event::Eof => break,
                Event::Start(element) => self.on_start(&element, &mut batch),
                Event::End(element) => self.on_end(element.name().as_ref().as_bytes(), &mut batch),
                Event::Empty(element) => {
                    self.on_start(&element, &mut batch);
                    self.on_end(element.name().as_ref().as_bytes(), &mut batch);
                }
                Event::Text(text) => self.on_text(text.as_bytes(), &mut batch),
                Event::CData(text) => self.on_text(text.as_bytes(), &mut batch),
                Event::GeneralRef(reference) => self.on_reference(reference.as_bytes(), &mut batch),
                _ => {}
            }
            if batch.stop_requested {
                self.update_progress();
                self.has_more = true;
                return true;
            }
        }
        // `has_more` false with a reader left means only the last block waits.
        self.has_more = false;
        self.finish(&mut batch)
    }

    fn has_more_content(&self) -> bool {
        self.has_more || self.reader.is_some()
    }

    fn progress(&self) -> (u64, u64) {
        (self.consumed, self.file_size)
    }

    fn sections(&self) -> &[Section] {
        &self.sections
    }
}
