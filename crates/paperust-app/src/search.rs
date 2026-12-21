//! A search in the open book (G4): what it looks for, the matches kept and where it got
//! ([`crate::book::search`]), and the queries searched for last. The screens and the steps of
//! the search are in [`crate::screens::search`].
//!
//! A search belongs to its book, in memory only: closing the book (also for the radio on the X3
//! and X4), a restart or sleep forgets it. It keeps at most [`paperust_platform::Limits::search_hits`]
//! matches at once, within [`TEXT_PER_HIT`] bytes of text each, both reserved with the first
//! match of a batch (12,800 bytes of text and 2,400 of matches on the C3); past them it stops,
//! and goes on with the next ones in their place. Its second source of the book stays open
//! across batches and stops for input; on a small heap only while the screen of the search is on
//! top, so the layout never reads the book beside it ([`crate::shell::Shell`]).

use paperust_formats::BookSource;
use paperust_text::search::Query;

use crate::book::search::{BookSearch, Hits, SearchScan, TEXT_PER_HIT};

/// The queries kept to search for again, the last first, in memory only.
pub(crate) const MAX_RECENT_QUERIES: usize = 5;

pub(crate) struct Search {
    /// The book searched.
    pub(crate) source: BookSource,
    /// The query as it was typed.
    pub(crate) text: String,
    pub(crate) query: Query,
    pub(crate) book: BookSearch,
    /// The events of the book, while the search reads them and between its steps.
    pub(crate) scan: Option<Box<SearchScan>>,
    /// The matches kept.
    pub(crate) hits: Hits,
    /// The matches found before those kept, which made room for them.
    pub(crate) before: usize,
    /// The match shown last, among those kept.
    pub(crate) current: Option<usize>,
    /// The search stopped at the most matches it keeps: going on, it starts the next ones.
    pub(crate) full: bool,
}

impl Search {
    /// A search of `query` in the book at `source` that keeps at most `cap` matches at once,
    /// with [`TEXT_PER_HIT`] bytes of their text each.
    pub(crate) fn new(source: BookSource, text: String, query: Query, cap: usize) -> Self {
        let book = BookSearch::new(&query);
        let hits = Hits::with_limits(cap, cap.saturating_mul(TEXT_PER_HIT));
        Self { source, text, query, book, scan: None, hits, before: 0, current: None, full: false }
    }

    /// The search can find more matches: it has not reached the end of the book, or it stopped
    /// at the most it keeps.
    pub(crate) fn has_more(&self) -> bool {
        !self.book.is_done() || self.full
    }

    /// The match after the one shown (the first without one) is kept, or more may be found.
    pub(crate) fn has_next(&self) -> bool {
        let next = self.current.map_or(0, |current| current + 1);
        next < self.hits.len() || self.has_more()
    }

    /// The match before the one shown is kept.
    pub(crate) fn has_previous(&self) -> bool {
        self.current.is_some_and(|current| current > 0)
    }
}

/// Puts `text` first among the recent queries, once, without white space at either end,
/// keeping [`MAX_RECENT_QUERIES`].
pub(crate) fn remember_query(recent: &mut Vec<String>, text: &str) {
    let text = text.trim();
    recent.retain(|known| known != text);
    recent.insert(0, text.to_string());
    recent.truncate(MAX_RECENT_QUERIES);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_queries_are_kept_once_the_last_first() {
        let mut recent = Vec::new();
        for text in ["a", "b", " a ", "c", "d", "e", "f"] {
            remember_query(&mut recent, text);
        }
        assert_eq!(recent, ["f", "e", "d", "c", "a"]);
    }
}
