#![no_main]

use std::ops::Range;

use libfuzzer_sys::fuzz_target;
use paperust_text::search::{Folded, Query, SPACE, find_all, fold};

/// The matches of `query` in `text` by a plain search of the folded text: the code points
/// folded one by one, white space collapsed, the query compared at every place, from the left
/// and not overlapping. Of two matches that end in one code point (the second unit of `ß` or
/// `ﬁ`), the matcher gives the first.
fn naive(query: &Query, text: &str) -> Vec<Range<usize>> {
    let mut units: Vec<(u32, Range<usize>)> = Vec::new();
    for (at, c) in text.char_indices() {
        let folded = fold(u32::from(c));
        if folded == Folded::Space && units.last().is_some_and(|(unit, _)| *unit == SPACE) {
            continue;
        }
        units.extend(folded.units().iter().map(|unit| (*unit, at..at + c.len_utf8())));
    }
    let needle = query.units();
    let (mut found, mut index) = (Vec::new(), 0);
    while index + needle.len() <= units.len() {
        if units[index..index + needle.len()].iter().map(|(unit, _)| *unit).eq(needle.iter().copied()) {
            let range = units[index].1.start..units[index + needle.len() - 1].1.end;
            if found.last().is_none_or(|last: &Range<usize>| last.end != range.end) {
                found.push(range);
            }
            index += needle.len();
        } else {
            index += 1;
        }
    }
    found
}

// A query (the first byte gives its length) and a text, both hostile: the matches are ranges of
// the text in order, and, for valid UTF-8, those of a plain search of the folded text.
fuzz_target!(|data: &[u8]| {
    let Some((&length, rest)) = data.split_first() else { return };
    let (needle, text) = rest.split_at(usize::from(length).min(rest.len()));
    let Some(query) = Query::new(needle) else { return };
    assert!(!query.units().is_empty() && query.units().len() <= paperust_text::search::MAX_QUERY_UNITS);
    let found = find_all(&query, text);
    let mut end = 0;
    for range in &found {
        assert!(end <= range.start && range.start < range.end && range.end <= text.len(), "{found:?}");
        end = range.end;
    }
    if let (Ok(needle), Ok(text)) = (std::str::from_utf8(needle), std::str::from_utf8(text)) {
        assert_eq!(found, naive(&query, text), "{needle:?} in {text:?}");
    }
});
