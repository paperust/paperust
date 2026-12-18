//! The place and the bookmarks a book kept before they were positions in the source: a page,
//! the chapter and the distance into it, and for a bookmark the first words of its page.
//!
//! They are converted once, when the book opens with this firmware. The page store of that
//! firmware has an older format, so the book is laid out again, with the same pages as before:
//! a page number holds if the old pages were laid out with the current settings (the fingerprint
//! of the book's `cache.txt`, read before the pages are made again; for a bookmark, the layout
//! named in its file). Otherwise the chapter and the distance into it give the page, as that
//! firmware did, and a bookmark looks for its words on the pages near it. The start of the page
//! found is the position saved from then on. This is the only use of the search for words; it
//! goes with this conversion.

use paperust_doc::SourcePos;

use super::{PAGE_LABEL_PREFIX, Reader, cache_error};
use crate::error::AppError;
use crate::library::{Bookmark, LegacyBookmark, LegacyPosition, MAX_BOOKMARK_LABEL_BYTES};

/// Pages on either side of the guessed page where a bookmark made in another layout looks for
/// its first words, and how many of them must match.
const BOOKMARK_SEARCH_PAGES: usize = 2;
const BOOKMARK_MATCH_WORDS: usize = 3;

/// What a book kept in the form before the positions.
#[derive(Default)]
pub(super) struct Legacy {
    pub(super) position: Option<LegacyPosition>,
    pub(super) bookmarks: Vec<LegacyBookmark>,
    /// The cached pages were laid out with the current settings: the saved page is exact.
    pub(super) same_layout: bool,
}

/// Converts the place and the bookmarks once the pages laid out reach them, and saves them as
/// positions. Returns the position to open at (none if no place was saved), or the work back
/// when the book must be laid out further first.
pub(super) fn convert(reader: &mut Reader, legacy: Legacy) -> Result<Result<Option<SourcePos>, Legacy>, AppError> {
    let position = match legacy.position {
        Some(LegacyPosition { page, chapter }) => match locate(reader, page, chapter, legacy.same_layout, 0) {
            Some(found) => Some(found),
            None => return Ok(Err(legacy)),
        },
        None => None,
    };
    let mut guesses = Vec::with_capacity(legacy.bookmarks.len());
    for bookmark in &legacy.bookmarks {
        let margin = if bookmark.exact { 0 } else { BOOKMARK_SEARCH_PAGES };
        match locate(reader, bookmark.page, bookmark.chapter, bookmark.exact, margin) {
            Some(guess) => guesses.push(guess),
            None => return Ok(Err(legacy)),
        }
    }
    if reader.store.is_empty() {
        // A book without pages does not open; its files stay as they are.
        return Ok(Ok(None));
    }

    let mut bookmarks = Vec::with_capacity(guesses.len());
    for (bookmark, guess) in legacy.bookmarks.iter().zip(guesses) {
        let page = if bookmark.exact { guess } else { find_words_near(reader, guess, &bookmark.label)? };
        let pos = reader.store.start(page).map_err(cache_error)?;
        bookmarks.push(Bookmark { pos, label: bookmark.label.clone() });
    }
    bookmarks.sort_by_key(|bookmark| bookmark.pos);
    bookmarks.dedup_by_key(|bookmark| bookmark.pos);
    // A failed write only means the conversion is made again next time.
    let _ = reader.files.write_bookmarks(&bookmarks);
    reader.set_bookmarks(bookmarks);

    let Some(page) = position else { return Ok(Ok(None)) };
    let pos = reader.store.start(page).map_err(cache_error)?;
    // A failed write only means the conversion is made again next time.
    let _ = reader.files.write_position(pos);
    Ok(Ok(Some(pos)))
}

/// The page of this layout that a saved page stands for, once the pages laid out reach it and
/// `margin` pages after it: the page itself if it is `exact`, otherwise the same distance into
/// its chapter, or the page if the book has no such chapter now.
fn locate(reader: &Reader, page: usize, chapter: Option<(usize, u32)>, exact: bool, margin: usize) -> Option<usize> {
    let guess = match chapter {
        Some((chapter, permille)) if !exact => {
            // The length of the chapter: laid out to its end.
            if !reader.complete && reader.sections.len() <= chapter.saturating_add(1) {
                return None;
            }
            let permille = permille.min(1000) as usize;
            section_range(reader, chapter)
                .map_or(page, |(start, end)| start + ((end - start).saturating_mul(permille) + 500) / 1000)
        }
        _ => page,
    };
    if !reader.complete && reader.store.len() <= guess.saturating_add(margin) {
        return None;
    }
    Some(guess.min(reader.store.len().saturating_sub(1)))
}

/// First page of a chapter and the page after its last one, once that is known: the start of
/// the next chapter, or the end of a book that is laid out completely.
fn section_range(reader: &Reader, index: usize) -> Option<(usize, usize)> {
    let start = reader.sections.get(index)?.page as usize;
    let end = match reader.sections.get(index + 1) {
        Some(next) => next.page as usize,
        None if reader.complete => reader.store.len(),
        None => return None,
    };
    (end > start).then_some((start, end))
}

/// Whether a word of a page is a word of a label. Either can be a piece of a hyphenated word,
/// ending in a hyphen, and the last word of a label can be cut at its length limit.
fn same_word(page_word: &str, label_word: &str, last: bool) -> bool {
    let (page_stem, label_stem) = (page_word.trim_end_matches('-'), label_word.trim_end_matches('-'));
    if page_stem.is_empty() || label_stem.is_empty() {
        return false;
    }
    page_stem == label_stem
        || ((last || label_word.ends_with('-')) && page_stem.starts_with(label_stem))
        || (page_word.ends_with('-') && label_stem.starts_with(page_stem))
}

/// The page near `guess` that holds the start of a label: the place in the chapter is only as
/// exact as a page, and a word at the very start of a page can move to its neighbour. The guess
/// stays when no page near it has the words.
fn find_words_near(reader: &mut Reader, guess: usize, label: &str) -> Result<usize, AppError> {
    if label.starts_with(PAGE_LABEL_PREFIX) {
        return Ok(guess);
    }
    let all: Vec<&str> = label.split(' ').filter(|word| !word.is_empty()).collect();
    // The first word can be the tail of a word hyphenated on the page before; in another layout
    // it is whole, so the words after it are tried too.
    let attempts: Vec<&[&str]> = [all.get(..), all.get(1..)]
        .into_iter()
        .flatten()
        .filter(|words| !words.is_empty())
        .map(|words| &words[..words.len().min(BOOKMARK_MATCH_WORDS)])
        .collect();
    let cut = label.len() >= MAX_BOOKMARK_LABEL_BYTES;
    let mut candidates: Vec<usize> = (guess.saturating_sub(BOOKMARK_SEARCH_PAGES)..=guess + BOOKMARK_SEARCH_PAGES)
        .filter(|page| *page < reader.store.len())
        .collect();
    candidates.sort_by_key(|page| page.abs_diff(guess));
    for wanted in attempts {
        // A label cut at its limit can end in a part of a word; any label's last word can be the
        // last on the page, hyphenated.
        let last = wanted.len() - 1;
        let is_last = |index: usize| index == last && (cut || index + 1 == all.len());
        for page in &candidates {
            let words = reader.page_words(*page, usize::MAX)?;
            // The words in a row, as far as the page goes.
            let holds = (0..words.len()).any(|start| {
                words[start..]
                    .iter()
                    .zip(wanted)
                    .enumerate()
                    .all(|(index, (word, wanted))| same_word(word, wanted, is_last(index)))
            });
            if holds {
                return Ok(*page);
            }
        }
    }
    Ok(guess)
}

#[cfg(test)]
mod tests {
    use super::same_word;

    #[test]
    fn words_match_across_hyphenation_and_the_label_limit() {
        assert!(same_word("слово,", "слово,", false));
        assert!(!same_word("слово", "слова", false));
        // A label cut at its limit.
        assert!(same_word("Петербурга", "Петер", true));
        assert!(!same_word("Петербурга", "Петер", false));
        // Hyphenated on one side or the other.
        assert!(same_word("inter-", "interesting", false));
        assert!(same_word("interesting", "inter-", false));
        assert!(!same_word("-", "-", true));
    }
}
