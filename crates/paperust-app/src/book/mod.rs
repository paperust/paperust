//! A book opened for reading: the events of its format (paperust-formats) laid out by the
//! paginator (paperust-layout), with its pictures converted for the page ([`PageImages`]) and,
//! for an EPUB book, the chapters of its table of contents.
//!
//! The formats only emit events and the layout only lays them out; this module pairs the two
//! with the reader's settings and folders, so that neither library depends on the other.

mod config;
pub mod cover;
mod images;

use std::io;
use std::path::Path;

use paperust_doc::ImageSink;
use paperust_formats::{BookEvents, BookSource, Chapters, EpubBook, OpenBook};
use paperust_layout::{
    ContentParser, LongBlocks, MAX_SECTION_TITLE_BYTES, MAX_SECTIONS, Page, Paginated, Paginator, Placed, Section,
    TextMeasure,
};

// The limits of formats on chapters and their titles fit those of the paginator, which this
// module relies on: every entry of a table of contents can become a chapter, and a Markdown title
// is not cut again.
const _: () = assert!(paperust_formats::epub::MAX_TOC_ENTRIES <= MAX_SECTIONS);
const _: () = assert!(paperust_formats::MAX_MARKDOWN_TITLE_BYTES <= MAX_SECTION_TITLE_BYTES);

pub use config::RenderConfig;
pub use images::{PageImages, bmp_path};

/// The folder of a book's working folder that holds its pictures, converted for the page.
pub const IMAGES_DIR: &str = "images";

/// Opens the book at `source` for the layout `config`: the parser that lays it out in batches.
///
/// The working folder `work_dir` takes the archive entries a format must unpack (see
/// [`paperust_formats::open`]) and, with `show_images`, the pictures of an FB2 or EPUB book,
/// converted for the page into its [`IMAGES_DIR`] folder.
pub fn open(source: &BookSource, config: RenderConfig, work_dir: &Path) -> io::Result<Box<dyn ContentParser>> {
    let pictures = config.show_images && source.format().is_some_and(|format| format.has_pictures());
    let images = pictures.then(|| work_dir.join(IMAGES_DIR));
    let sink = images.clone().map(|dir| {
        Box::new(PageImages::new(dir, (config.viewport_width, config.viewport_height))) as Box<dyn ImageSink>
    });
    let OpenBook { events, rules } = paperust_formats::open(source, work_dir, sink)?;
    let long_blocks = match rules.long_blocks {
        paperust_formats::LongBlocks::Cut => LongBlocks::Cut,
        paperust_formats::LongBlocks::KeepLastLine => LongBlocks::KeepLastLine,
        paperust_formats::LongBlocks::MovingMark => LongBlocks::MovingMark,
        paperust_formats::LongBlocks::MarkAtSoftBreak => LongBlocks::MarkAtSoftBreak,
    };
    let mut book = Paginated::new(events, config.layout()).with_long_blocks(long_blocks);
    if rules.html_blocks {
        book = book.with_html_blocks();
    }
    if let Some(dir) = images {
        book = book.with_image_names(move |handle| bmp_path(&dir, handle.0).to_string_lossy().into_owned());
    }
    Ok(Box::new(Book { book, toc: None }))
}

/// The pages of a book: its events laid out by the paginator.
struct Book {
    book: Paginated<Box<dyn BookEvents>>,
    /// The chapters of an EPUB book, once its table of contents is known.
    toc: Option<Box<TocChapters>>,
}

impl ContentParser for Book {
    fn parse_pages(
        &mut self,
        measure: &dyn TextMeasure,
        on_page: &mut dyn FnMut(Page),
        max_pages: u32,
        should_abort: &mut dyn FnMut() -> bool,
    ) -> bool {
        // CSS lengths in em are lengths in lines of the font.
        let width = self.book.paginator().settings().viewport_width;
        let em = u16::try_from(measure.line_height().max(0)).unwrap_or(u16::MAX);
        self.book.source_mut().set_em(em, width);
        let ok = self.book.parse_pages(measure, on_page, max_pages, should_abort);
        if let Chapters::Toc(Some(epub)) = self.book.source().chapters() {
            let finished = !self.book.has_more_content();
            self.toc.get_or_insert_default().update(epub, self.book.paginator(), finished);
        }
        ok
    }

    fn has_more_content(&self) -> bool {
        // A book whose package cannot be read has no pages.
        self.book.has_more_content() && !self.book.source().is_broken()
    }

    fn progress(&self) -> (u64, u64) {
        self.book.progress()
    }

    fn sections(&self) -> &[Section] {
        match self.book.source().chapters() {
            Chapters::Events => self.book.sections(),
            Chapters::Toc(_) => self.toc.as_ref().map_or(&[], |toc| &toc.sections),
        }
    }
}

/// The chapters of an EPUB book: the entries of its table of contents, in its order, each given
/// out once its page is known. An entry that points at a document starts on the document's first
/// page, one with a fragment on the page of the element with that id, or on the document's first
/// page if the document has no such element (or an earlier entry has the same fragment). An entry
/// that points outside the spine is left out; one with a fragment in a document missing from the
/// archive starts where that document would. A book without a table of contents has a chapter
/// for every document of the spine. No chapter starts past the last page of a finished book.
/// Each chapter has the position of its first word or picture with its page ([`Placed`]).
#[derive(Default)]
struct TocChapters {
    /// Entries of the table of contents already given out as sections.
    entries_done: usize,
    sections: Vec<Section>,
}

impl TocChapters {
    /// The first page of the document `spine`, once the paginator reached it or went past it.
    fn document_start(paginator: &Paginator, spine: u16, finished: bool) -> Option<Placed> {
        // A document without events (missing, unreadable) starts where the next one does, and
        // one after the last on the last page.
        paginator.part_start(spine).or_else(|| {
            finished
                .then(|| Placed { page: paginator.page_count().saturating_sub(1), pos: paginator.last_page_start() })
        })
    }

    /// Gives out the entries of the table of contents whose pages are known, in their order.
    fn update(&mut self, book: &EpubBook, paginator: &Paginator, finished: bool) {
        let spine_len = book.spine().len();
        let toc = book.toc();
        if toc.is_empty() {
            // Without a table of contents every document of the spine is a chapter.
            while self.sections.len() < MAX_SECTIONS && self.sections.len() < spine_len {
                let spine = self.sections.len() as u16;
                let Some(Placed { page, pos }) = Self::document_start(paginator, spine, finished) else { break };
                self.sections.push(Section { page, pos, title: String::new() });
            }
            return;
        }
        while self.entries_done < toc.len() && self.sections.len() < MAX_SECTIONS {
            let entry = &toc[self.entries_done];
            let Some(spine) = book.spine().iter().position(|path| *path == entry.href) else {
                // An entry outside the spine leads nowhere.
                self.entries_done += 1;
                continue;
            };
            let spine = spine as u16;
            let start = match &entry.fragment {
                None => Self::document_start(paginator, spine, finished),
                // An id is known once its document is laid out to its end; a document missing
                // from the archive never is, and its entries take where it would start.
                Some(_) if !book.has_document(spine) => Self::document_start(paginator, spine, finished),
                Some(_) if !finished && paginator.parts_done() <= spine => None,
                Some(fragment) => {
                    let earlier = toc[..self.entries_done]
                        .iter()
                        .any(|other| other.href == entry.href && other.fragment.as_ref() == Some(fragment));
                    let anchor = if earlier { None } else { paginator.anchor(spine, fragment) };
                    anchor.or_else(|| Self::document_start(paginator, spine, true))
                }
            };
            let Some(Placed { mut page, pos }) = start else { break };
            if finished {
                // No chapter starts past the last page (an anchor bound to the empty end of a
                // book).
                page = page.min(paginator.page_count().saturating_sub(1));
            }
            self.sections.push(Section { page, pos, title: entry.title.clone() });
            self.entries_done += 1;
        }
    }
}
