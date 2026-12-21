//! Search in a book (G4): its text in reading order, read from the events of a second source of
//! the book, through the matcher of paperust-text ([`paperust_text::search`]).
//!
//! The text searched is the text of the pages: the words of the runs, a run going on the word
//! before it only when it is glued to it, every other event of the flow (a block, a line break,
//! a picture, a page break, the next file of the book) a space between words. So a query matches
//! across lines, pages and the hyphenation of the layout, which the events do not have, and soft
//! hyphens, zero-width characters and runs of white space do not stop it. The bodies of notes
//! that a format leaves out of the flow are not searched (they show only in their popup), nor
//! are the words a source makes for markup (the placeholder of a picture, which the page shows
//! as the picture).
//!
//! A match is kept with where it starts ([`SourcePos`]: the page that holds it shows it, in any
//! layout), how far into the book it is, and a piece of the text around it for the list of
//! results: [`SNIPPET_CONTEXT`] characters on either side, within a window of the last
//! [`WINDOW`] characters, all of it in one string of the results ([`Hits`]).
//!
//! The search goes in steps of a number of events ([`BookSearch::step`]), so that its caller can
//! show how far it got and stop for input. Its state is kept apart from the source it reads
//! ([`SearchScan`]), which can be dropped between steps and opened again: it skips the events
//! read before ([`Resume`]).

use std::io;
use std::ops::Range;
use std::path::Path;

use paperust_doc::{Event, SourcePos};
use paperust_formats::{BookEvents, BookSource, OpenBook};
use paperust_text::Codepoints;
use paperust_text::search::{Folded, Found, Matcher, Query, fold};

use super::{BookLimits, RenderConfig};

/// The characters of the text shown on either side of a match in its piece of text.
pub const SNIPPET_CONTEXT: usize = 24;
/// The characters of the text kept to cut the pieces of text from: a match of the longest query
/// (64 units, at most 64 characters) and its context on either side.
const WINDOW: usize = 128;
/// The bytes of a piece of text, the match in it at most a query's characters: a bound on what
/// a match costs in memory, whatever the text.
pub const MAX_SNIPPET_BYTES: usize = 4 * (2 * SNIPPET_CONTEXT + 64);
/// The bytes of the pieces of text a search may keep for each match it keeps
/// ([`Hits::with_budget`]): a piece of Latin text takes about 80, of Cyrillic about 150, so a
/// search keeps fewer matches of a text of more bytes a character rather than more memory.
pub const TEXT_PER_HIT: usize = 128;

/// Where a search goes on in the events of a source opened again: after the event at `pos`
/// that was the `count`-th at that position, or within it, after `offset` bytes of its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Resume {
    pub pos: SourcePos,
    pub count: u32,
    pub offset: u32,
}

/// The events of the book for a search: a second source, beside the reader's, without pictures.
pub struct SearchScan {
    events: Box<dyn BookEvents>,
    /// The events read before, still to skip.
    skip: Option<Resume>,
    /// Events at the position of the last one, while skipping.
    seen: Resume,
}

impl SearchScan {
    /// The events of the book at `source` with `config`'s rules of style sheets, from the start,
    /// or after `resume`: from the start of its file if the source can start there, skipping the
    /// events up to it.
    pub fn open(
        source: &BookSource,
        config: &RenderConfig,
        work_dir: &Path,
        limits: BookLimits,
        resume: Option<Resume>,
    ) -> io::Result<Self> {
        let OpenBook { mut events, .. } = paperust_formats::open_again(source, work_dir, None, limits.zip)?;
        events.set_css_rules(config.css);
        if let Some(resume) = resume {
            // A source of one file, or one that cannot start at a file, is read from its start.
            let _ = events.seek_part(resume.pos.spine);
        }
        Ok(Self { events, skip: resume, seen: Resume::default() })
    }
}

/// A match of a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// Where its first character is.
    pub pos: SourcePos,
    /// How far into the book, in percent of its bytes.
    pub percent: u8,
    /// Its piece of text in [`Hits::text`], and the match within that piece.
    snippet: (u32, u32),
    mark: (u16, u16),
}

/// The matches of a search, with their pieces of text in one string of at most a budget of
/// bytes.
#[derive(Debug)]
pub struct Hits {
    text: String,
    hits: Vec<Hit>,
    budget: usize,
}

impl Default for Hits {
    /// Matches without a budget for their text.
    fn default() -> Self {
        Self::with_budget(usize::MAX)
    }
}

impl Hits {
    /// Matches whose pieces of text take at most `budget` bytes: a search stops as full
    /// ([`Step::Full`]) before the next match could pass them.
    pub fn with_budget(budget: usize) -> Self {
        Self { text: String::new(), hits: Vec::new(), budget }
    }

    pub fn len(&self) -> usize {
        self.hits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<&Hit> {
        self.hits.get(index)
    }

    /// The piece of text of a match, and where the match is in it.
    pub fn snippet(&self, hit: &Hit) -> (&str, Range<usize>) {
        let (start, end) = (hit.snippet.0 as usize, hit.snippet.1 as usize);
        let snippet = self.text.get(start..end).unwrap_or_default();
        let mark = usize::from(hit.mark.0).min(snippet.len())..usize::from(hit.mark.1).min(snippet.len());
        (snippet, mark)
    }

    /// Forgets every match, for the next ones.
    pub fn clear(&mut self) {
        self.text.clear();
        self.hits.clear();
    }

    /// The bytes the matches take, for tests of their bound.
    pub fn bytes(&self) -> usize {
        self.text.capacity() + self.hits.capacity() * std::mem::size_of::<Hit>()
    }
}

/// A character of the text with its place: the order of the characters, then the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Tag {
    index: u64,
    pos: SourcePos,
}

/// A match whose piece of text waits for the characters after it.
#[derive(Debug, Clone, Copy)]
struct Pending {
    first: Tag,
    last: Tag,
    percent: u8,
}

/// How a step of a search ended ([`BookSearch::step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// More to read.
    Going,
    /// The matches kept reach the most there may be: the search stops here, and can go on later
    /// with the next ones.
    Full,
    /// The end of the book.
    Done,
}

/// A search of a book: what it looks for and where it got, apart from the source it reads.
#[derive(Debug)]
pub struct BookSearch {
    matcher: Matcher<Tag>,
    /// The last [`WINDOW`] characters of the text, white space as one space.
    window: [char; WINDOW],
    /// The characters of the text so far.
    count: u64,
    pending: Vec<Pending>,
    /// The last event read.
    last: Resume,
    /// A word of a run is open: the next run goes on it only if glued to it.
    word_open: bool,
    /// Inside a note body this deep: its words are not of the flow.
    in_note: u32,
    /// The file of the book of the last event.
    spine: Option<u16>,
    done: bool,
    progress: (u64, u64),
}

impl BookSearch {
    pub fn new(query: &Query) -> Self {
        Self {
            matcher: Matcher::new(query),
            window: [' '; WINDOW],
            count: 0,
            pending: Vec::new(),
            last: Resume::default(),
            word_open: false,
            in_note: 0,
            spine: None,
            done: false,
            progress: (0, 1),
        }
    }

    /// Where the search goes on, for a source opened again ([`SearchScan::open`]).
    pub fn resume(&self) -> Option<Resume> {
        (self.last != Resume::default() || self.count > 0).then_some(self.last)
    }

    /// The end of the book was reached.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// How much of the book was read, as parts of a whole.
    pub fn progress(&self) -> (u64, u64) {
        if self.done { (1, 1) } else { self.progress }
    }

    /// Reads at most `budget` events of `scan`, adding the matches found to `hits` up to `cap`
    /// of them. A match whose text after it is not read yet is added once it is, at the end of
    /// the book, or by [`BookSearch::flush`]. After [`Step::Full`] the search goes on only with
    /// the source opened again ([`BookSearch::resume`]): it may have stopped within an event.
    pub fn step(&mut self, scan: &mut SearchScan, budget: usize, hits: &mut Hits, cap: usize) -> io::Result<Step> {
        if self.done {
            return Ok(Step::Done);
        }
        for _ in 0..budget {
            if self.is_full(hits, cap) {
                self.flush(hits);
                return Ok(Step::Full);
            }
            let progress = scan.events.progress();
            let Some(located) = scan.events.next_event()? else {
                self.done = true;
                self.flush(hits);
                return Ok(Step::Done);
            };
            let pos = located.pos;
            // The count of events at this position, which a source opened again skips to.
            let count = if pos == scan.seen.pos { scan.seen.count.saturating_add(1) } else { 1 };
            scan.seen = Resume { pos, count, offset: 0 };
            // The text of the event read before from here on.
            let mut from = 0;
            if let Some(skip) = scan.skip {
                let here = (pos, count);
                if here < (skip.pos, skip.count) || (here == (skip.pos, skip.count) && skip.offset == 0) {
                    continue;
                }
                if here == (skip.pos, skip.count) {
                    from = skip.offset as usize;
                }
                scan.skip = None;
            }
            self.last = scan.seen;
            self.progress = (progress.done, progress.total.max(1));
            let percent = (progress.done.min(progress.total).saturating_mul(100) / progress.total.max(1)) as u8;
            if self.spine.is_some_and(|spine| spine != pos.spine) {
                self.gap(pos, hits);
            }
            self.spine = Some(pos.spine);
            match located.event {
                Event::NoteStart(_) => self.in_note += 1,
                Event::NoteEnd => self.in_note = self.in_note.saturating_sub(1),
                _ if self.in_note > 0 => {}
                Event::Run { text, glue, .. } => {
                    if self.word_open && !glue && from == 0 {
                        self.gap(pos, hits);
                    }
                    let mut codepoints = Codepoints::new(text.get(from..).unwrap_or_default());
                    let mut offset = from;
                    while let Some(cp) = codepoints.next() {
                        let at = SourcePos::new(pos.spine, pos.byte.saturating_add(offset as u32));
                        self.push(cp, at, percent, hits);
                        offset = text.len() - codepoints.rest().len();
                        if offset < text.len() && self.is_full(hits, cap) {
                            // Full within the run: the rest of it is read when the search goes on.
                            self.last.offset = offset as u32;
                            self.flush(hits);
                            return Ok(Step::Full);
                        }
                    }
                    self.word_open = !text.is_empty();
                }
                Event::BlockStart(_)
                | Event::BlockEnd
                | Event::LineBreak
                | Event::SoftBreak
                | Event::EmptyLine
                | Event::PageBreak
                | Event::Image(_)
                | Event::Marker { .. }
                | Event::ChapterStart => self.gap(pos, hits),
                _ => {}
            }
        }
        Ok(Step::Going)
    }

    /// The matches kept and waiting reach `cap`, or one more could pass the budget of their text.
    fn is_full(&self, hits: &Hits, cap: usize) -> bool {
        let kept = hits.len() + self.pending.len();
        let text = hits.text.len().saturating_add((self.pending.len() + 1) * MAX_SNIPPET_BYTES);
        kept >= cap.max(1) || (kept > 0 && text > hits.budget)
    }

    /// A character of the text at `at`.
    fn push(&mut self, cp: u32, at: SourcePos, percent: u8, hits: &mut Hits) {
        let shown = match fold(cp) {
            Folded::Ignored => None,
            Folded::Space if self.last_char() == Some(' ') => None,
            Folded::Space => Some(' '),
            Folded::Units(..) => Some(char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER)),
        };
        let tag = Tag { index: self.count, pos: at };
        if let Some(Found { first, last }) = self.matcher.push(cp, tag) {
            self.pending.push(Pending { first, last, percent });
        }
        if let Some(shown) = shown {
            self.window[(self.count % WINDOW as u64) as usize] = shown;
            self.count += 1;
        }
        self.finish_ready(hits);
    }

    /// The space between two words that the text has no character for.
    fn gap(&mut self, at: SourcePos, hits: &mut Hits) {
        self.word_open = false;
        let tag = Tag { index: self.count, pos: at };
        if let Some(Found { first, last }) = self.matcher.space(tag) {
            // A query never ends with a space; kept for safety.
            self.pending.push(Pending { first, last, percent: 0 });
        }
        if self.last_char().is_some_and(|last| last != ' ') {
            self.window[(self.count % WINDOW as u64) as usize] = ' ';
            self.count += 1;
        }
        self.finish_ready(hits);
    }

    fn last_char(&self) -> Option<char> {
        let last = self.count.checked_sub(1)?;
        Some(self.window[(last % WINDOW as u64) as usize])
    }

    /// Adds the matches whose context after them is read.
    fn finish_ready(&mut self, hits: &mut Hits) {
        while let Some(pending) = self.pending.first().copied() {
            if self.count <= pending.last.index + SNIPPET_CONTEXT as u64 {
                break;
            }
            self.pending.remove(0);
            self.finish(pending, hits);
        }
    }

    /// Adds the matches found so far to `hits`, with what is read of the text after them: when
    /// the search stops for a while or ends.
    pub fn flush(&mut self, hits: &mut Hits) {
        for pending in std::mem::take(&mut self.pending) {
            self.finish(pending, hits);
        }
    }

    /// Adds a match with its piece of text, cut at a space on either side if one is near.
    fn finish(&self, pending: Pending, hits: &mut Hits) {
        let oldest = self.count.saturating_sub(WINDOW as u64);
        let first = pending.first.index.max(oldest);
        let last = (pending.last.index + 1).min(self.count).max(first);
        let char_at = |index: u64| self.window[(index % WINDOW as u64) as usize];
        let mut start = first.saturating_sub(SNIPPET_CONTEXT as u64).max(oldest);
        let mut end = (last + SNIPPET_CONTEXT as u64).min(self.count);
        // Whole words: from after the first space of the context before, to the last space of
        // the context after, when there is one.
        if start > oldest.max(1)
            && char_at(start - 1) != ' '
            && let Some(space) = (start..first).find(|&index| char_at(index) == ' ')
        {
            start = space + 1;
        }
        if end < self.count
            && let Some(space) = (last..end).rev().find(|&index| char_at(index) == ' ')
        {
            end = space;
        }
        // No white space at either end.
        while start < first && char_at(start) == ' ' {
            start += 1;
        }
        while end > last && char_at(end - 1) == ' ' {
            end -= 1;
        }
        let begin = hits.text.len();
        let mut mark = (0u16, 0u16);
        for index in start..end {
            if index == first {
                mark.0 = (hits.text.len() - begin) as u16;
            }
            if index == last {
                mark.1 = (hits.text.len() - begin) as u16;
            }
            if hits.text.len() - begin + 4 > MAX_SNIPPET_BYTES {
                break;
            }
            hits.text.push(char_at(index));
        }
        let length = (hits.text.len() - begin) as u16;
        if last >= end || mark.1 == 0 {
            mark.1 = length;
        }
        mark.0 = mark.0.min(mark.1);
        let snippet = (begin as u32, hits.text.len() as u32);
        hits.hits.push(Hit { pos: pending.first.pos, percent: pending.percent, snippet, mark });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use paperust_doc::{EventSource, InlineStyle, Located, Progress};

    /// A source of scripted events.
    struct Script {
        events: Vec<(SourcePos, Event<'static>)>,
        next: usize,
    }

    impl EventSource for Script {
        fn next_event(&mut self) -> io::Result<Option<Located<'_>>> {
            let event = self.events.get(self.next).map(|(pos, event)| Located { pos: *pos, event: *event });
            self.next += 1;
            Ok(event)
        }

        fn progress(&self) -> Progress {
            Progress { done: self.next as u64, total: self.events.len() as u64 }
        }
    }

    impl BookEvents for Script {}

    fn run(byte: u32, text: &'static str, glue: bool) -> (SourcePos, Event<'static>) {
        (SourcePos::new(0, byte), Event::Run { text: text.as_bytes(), style: InlineStyle::default(), glue })
    }

    fn at(byte: u32, event: Event<'static>) -> (SourcePos, Event<'static>) {
        (SourcePos::new(0, byte), event)
    }

    fn scan(events: Vec<(SourcePos, Event<'static>)>, skip: Option<Resume>) -> SearchScan {
        SearchScan { events: Box::new(Script { events, next: 0 }), skip, seen: Resume::default() }
    }

    fn book() -> Vec<(SourcePos, Event<'static>)> {
        vec![
            at(0, Event::BlockStart(Default::default())),
            run(0, "The quick brown ", false),
            run(16, "fox", false),
            run(19, "es jump over the lazy dog.", true),
            at(45, Event::BlockEnd),
            at(46, Event::BlockStart(Default::default())),
            run(46, "A note", false),
            at(52, Event::NoteStart("n1")),
            at(52, Event::NoteEnd),
            at(53, Event::Marker { text: b"[Image: fox]", style: InlineStyle::default() }),
            run(60, "Brown\u{A0}foxes, BROWN fo\u{AD}xes!", false),
            at(90, Event::BlockEnd),
        ]
    }

    fn search(needle: &str, budget: usize, cap: usize) -> (Hits, BookSearch) {
        let query = Query::new(needle.as_bytes()).unwrap();
        let mut search = BookSearch::new(&query);
        let mut hits = Hits::default();
        let mut source = scan(book(), None);
        while search.step(&mut source, budget, &mut hits, cap).unwrap() == Step::Going {}
        (hits, search)
    }

    fn snippets(hits: &Hits) -> Vec<(u32, String)> {
        (0..hits.len())
            .map(|index| {
                let hit = hits.get(index).unwrap();
                let (text, mark) = hits.snippet(hit);
                (hit.pos.byte, format!("{}[{}]{}", &text[..mark.start], &text[mark.clone()], &text[mark.end..]))
            })
            .collect()
    }

    #[test]
    fn matches_across_runs_glue_and_white_space_with_their_places() {
        let (hits, search) = search("brown foxes", 1, 100);
        assert!(search.is_done());
        assert_eq!(
            snippets(&hits),
            [
                (10, "The quick [brown foxes] jump over the lazy dog.".to_string()),
                (60, "the lazy dog. A note [Brown foxes], BROWN foxes!".to_string()),
                (74, "A note Brown foxes, [BROWN foxes]!".to_string()),
            ]
        );
    }

    #[test]
    fn runs_not_glued_are_words_apart_and_markers_are_not_searched() {
        assert!(search("foxes jump", 1000, 100).0.len() == 1);
        assert!(search("brown fox es", 1000, 100).0.is_empty(), "the glued run goes on the word");
        assert!(search("image", 1000, 100).0.is_empty());
        assert!(search("dog. a", 1000, 100).0.len() == 1, "a block is a space");
    }

    #[test]
    fn stops_at_the_cap_and_goes_on_from_where_it_was() {
        let query = Query::new(b"brown").unwrap();
        let mut search = BookSearch::new(&query);
        let mut hits = Hits::default();
        let mut source = scan(book(), None);
        while search.step(&mut source, 1, &mut hits, 2).unwrap() == Step::Going {}
        assert_eq!(hits.len(), 2);
        let first: Vec<u32> = (0..2).map(|index| hits.get(index).unwrap().pos.byte).collect();
        assert_eq!(first, [10, 60]);
        // The source is dropped and opened again: the events read are skipped.
        let resume = search.resume();
        hits.clear();
        let mut source = scan(book(), resume);
        while search.step(&mut source, 3, &mut hits, 2).unwrap() == Step::Going {}
        assert!(search.is_done());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits.get(0).unwrap().pos.byte, 74);
    }

    #[test]
    fn snippets_stay_within_their_bound() {
        let words: &'static str = Box::leak("ж".repeat(200).into_boxed_str());
        let events = vec![run(0, words, false), run(400, words, true)];
        let query = Query::new("жжж".as_bytes()).unwrap();
        let mut search = BookSearch::new(&query);
        let mut hits = Hits::default();
        let mut source = scan(events, None);
        while search.step(&mut source, 10, &mut hits, 1000).unwrap() == Step::Going {}
        assert_eq!(hits.len(), 133);
        for index in 0..hits.len() {
            let (text, mark) = hits.snippet(hits.get(index).unwrap());
            assert!(text.len() <= MAX_SNIPPET_BYTES);
            assert!(!text[mark].is_empty());
        }
    }

    #[test]
    fn the_text_of_the_matches_stays_within_its_budget() {
        let words: &'static str = Box::leak("ж ".repeat(300).into_boxed_str());
        let query = Query::new("ж".as_bytes()).unwrap();
        let mut search = BookSearch::new(&query);
        let budget = 3 * MAX_SNIPPET_BYTES;
        let (mut hits, mut found, mut batches) = (Hits::with_budget(budget), 0, 0);
        loop {
            let mut source = scan(vec![run(0, words, false)], search.resume());
            let step = loop {
                match search.step(&mut source, 7, &mut hits, 1000).unwrap() {
                    Step::Going => {}
                    step => break step,
                }
            };
            assert!(hits.text.len() <= budget, "{} bytes", hits.text.len());
            assert!(!hits.is_empty() || step == Step::Done, "a batch full of nothing");
            found += hits.len();
            batches += 1;
            hits.clear();
            if step == Step::Done {
                break;
            }
        }
        // Every match once, in batches the budget makes.
        assert_eq!(found, 300);
        assert!(batches > 3, "{batches} batches");
    }
}
