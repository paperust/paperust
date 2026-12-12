//! The interface between book formats and the reader.

use crate::measure::TextMeasure;
use crate::page::Page;

/// A parser that turns a book into pages, a batch at a time.
pub trait ContentParser {
    /// Parses up to `max_pages` pages (0 means no limit) and hands each to `on_page`.
    ///
    /// Returns false if the book cannot be read or `should_abort` stopped the work. After a
    /// successful call [`ContentParser::has_more_content`] tells whether to call again.
    fn parse_pages(
        &mut self,
        measure: &dyn TextMeasure,
        on_page: &mut dyn FnMut(Page),
        max_pages: u32,
        should_abort: &mut dyn FnMut() -> bool,
    ) -> bool;

    /// True while the book has content that is not on an emitted page yet.
    fn has_more_content(&self) -> bool;

    /// Bytes of the source consumed so far and its size, for progress estimates.
    fn progress(&self) -> (u64, u64);

    /// The page on which every chapter seen so far starts, in ascending order. Pages count
    /// from the start of the book, whatever batch produced them. Empty for formats without
    /// chapters.
    fn section_pages(&self) -> &[u32] {
        &[]
    }
}
