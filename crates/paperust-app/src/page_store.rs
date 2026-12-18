//! Pages of a book kept on the card, so that only the page on screen is in memory.
//!
//! The pages of a book are in a folder of its own, one file per part of the book: the pages of
//! one file of the source ([`SourcePos::spine`]: a document of the spine of an EPUB book; a book
//! of one file has one part). A part file is named by the number of its first page in the book
//! and its spine, `<first>-<spine>`, with the extension `new` while its pages are laid out and
//! `bin` once all of them are and its index is written. So the listing of the folder gives every
//! part with its first page, and [`PageStore::open`] reads at most two files to check them.
//! Whether the pages still match the book and the layout settings is decided by the caller's
//! [`PagesKey`], which every file carries.
//!
//! A part file (format 3; all numbers little-endian):
//! - a 40-byte header: the magic `PRPG`, the u16 format version, the u8 format of the book, a
//!   zero byte, the u16 spine of the part, two zero bytes, the u32 layout version, the u32 parser
//!   version, the u64 key of the layout settings and the font, the u64 fingerprint of the book
//!   file ([`PagesKey`]) and the u32 number of the part's first page in the book. A file of
//!   another format, book, layout or place does not open;
//! - a record per page, appended as the part is laid out: a u32 length, the u32 FNV-1a hash of
//!   the rest of the record (a damaged page does not read, and a power loss in the middle of an
//!   index is not taken for pages), then the start of the page
//!   ([`Page::start`], u16 spine and u32 byte), u16 count of elements, u16 count of words, the
//!   elements, the words and the arena. A line is u8 kind 0, i16 x, i16 y, u8 block style and the
//!   u16 count of its words, which come in the order of the lines; a picture is u8 kind 1, i16 x,
//!   i16 y, u16 width, u16 height and the u16 length of its path. A word is its u16 x and a u16 of
//!   its font style (the two high bits) and the length of its text. The arena holds the text of
//!   every word, then the path of every picture, one after the other, so a page is read with one
//!   allocation and drawn from the bytes as they are ([`PageView`]);
//! - once the part is laid out to its end: the index, for every page the u32 offset of its record
//!   and its start (six bytes, as in the record); the anchors of the part, a u64 hash of an id and
//!   the u32 page of the part it is on each ([`PageStore::finish`]); and a 16-byte trailer, the
//!   u32 offset of the index, u32 count of pages, u32 count of anchors and the magic `PRPX`.
//!
//! A part costs 12 bytes of memory, and the offsets of the records of a part without an index four
//! bytes a page; the index of a part with one is read where a page is needed, and the start of a
//! page is read from it alone, six bytes, to find the page that holds a position
//! ([`PageStore::page_holding`]). At most one part file is open between calls.
//!
//! Durability, as for the other files of the card (D7): the records of a part are appended to its
//! `new` file and synced after every batch ([`PageStore::sync`]); a record that a power loss cut
//! short is dropped when the file is opened again. The index is appended and synced before the
//! file is renamed to `bin`, so a `bin` file is whole. A part left without its index by a power
//! loss is a `new` file again and gets its index once its pages are laid out again.
//!
//! Format 3 (page cache v2) replaced the one `pages.bin` of format 2: the arena with the words
//! as spans (format 2 had each word with its text, and gave each its own allocation), the index
//! (format 2 found its records by walking the file, a seek per page) and the files per part, and
//! a header that names what the pages depend on field by field.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use paperust_doc::SourcePos;
use paperust_fonts::Style;
use paperust_layout::{BlockStyle, Page, PageElement};

use crate::book::DoneParts;

const BLOCK_STYLES: [BlockStyle; 4] = [BlockStyle::Justified, BlockStyle::Left, BlockStyle::Center, BlockStyle::Right];
const FONT_STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];
const MAGIC: &[u8; 4] = b"PRPG";
const TRAILER_MAGIC: &[u8; 4] = b"PRPX";
/// Changes with the header, the record or the index.
pub const FORMAT_VERSION: u16 = 3;
const HEADER_LEN: u32 = 40;
const TRAILER_LEN: u32 = 16;
/// An entry of the index: the offset of a record and the start of its page.
const INDEX_ENTRY_LEN: u32 = 4 + START_LEN as u32;
const ANCHOR_LEN: u32 = 12;
const START_LEN: usize = 6;
/// The start of the page and its two counts.
const PAGE_HEAD_LEN: usize = START_LEN + 4;
/// The length and the hash before the page of a record.
const RECORD_HEAD: u32 = 8;
const LINE_LEN: usize = 8;
const IMAGE_LEN: usize = 11;
const WORD_LEN: usize = 4;
const KIND_LINE: u8 = 0;
const KIND_IMAGE: u8 = 1;
/// The longest text of a word: the low bits of its second field.
const MAX_WORD_BYTES: usize = 0x3fff;
/// Index entries read and written at a time when a part gets its index.
const INDEX_CHUNK: usize = 64;
/// The extension of a part laid out to its end, with its index, and of one still laid out.
const DONE: &str = "bin";
const GROWING: &str = "new";

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn not_found() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "no such page")
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// 32-bit FNV-1a: the check of a record.
fn check(bytes: &[u8]) -> u32 {
    fnv32(FNV32_START, bytes)
}

const FNV32_START: u32 = 0x811c_9dc5;

/// 32-bit FNV-1a, going on from `hash` over `bytes`.
fn fnv32(hash: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(hash, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193))
}

fn start_at(bytes: &[u8], at: usize) -> Option<SourcePos> {
    Some(SourcePos::new(u16_at(bytes, at)?, u32_at(bytes, at + 2)?))
}

/// What the pages of a book depend on, as every page file states it in its header: pages of
/// another book file, other settings or another version of the layout or the parsers do not
/// open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagesKey {
    /// The format of the book (a version of one parser can then change only its own pages).
    pub book_format: u8,
    /// [`paperust_layout::LAYOUT_VERSION`] and [`paperust_formats::PARSER_VERSION`].
    pub layout: u32,
    pub parser: u32,
    /// The layout settings and the font ([`crate::book::RenderConfig::cache_key`]).
    pub settings: u64,
    /// The book file: its size and time of modification.
    pub source: u64,
}

impl PagesKey {
    fn header(&self, spine: u16, first: u32) -> [u8; HEADER_LEN as usize] {
        let mut header = [0; HEADER_LEN as usize];
        header[..4].copy_from_slice(MAGIC);
        header[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        header[6] = self.book_format;
        header[8..10].copy_from_slice(&spine.to_le_bytes());
        header[12..16].copy_from_slice(&self.layout.to_le_bytes());
        header[16..20].copy_from_slice(&self.parser.to_le_bytes());
        header[20..28].copy_from_slice(&self.settings.to_le_bytes());
        header[28..36].copy_from_slice(&self.source.to_le_bytes());
        header[36..40].copy_from_slice(&first.to_le_bytes());
        header
    }

    /// Reads the header of a part file and checks that it is the header of this part.
    fn check(&self, file: &mut File, spine: u16, first: u32) -> io::Result<()> {
        let mut header = [0; HEADER_LEN as usize];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut header).map_err(|_| invalid("page file without a header"))?;
        if header[..6] != self.header(spine, first)[..6] {
            return Err(invalid("not a page file of this format"));
        }
        if header != self.header(spine, first) {
            return Err(invalid("pages of another book, layout or place"));
        }
        Ok(())
    }
}

/// The pages of one part of the book in one file.
#[derive(Debug)]
struct Part {
    /// The number of its first page in the book.
    first: u32,
    count: u32,
    spine: u16,
    /// Laid out to its end, with its index.
    done: bool,
}

impl Part {
    fn name(&self) -> String {
        part_name(self.first, self.spine, self.done)
    }
}

fn part_name(first: u32, spine: u16, done: bool) -> String {
    format!("{first}-{spine}.{}", if done { DONE } else { GROWING })
}

/// The first page, the spine and whether the part is laid out to its end, from a file name.
fn parse_name(name: &str) -> Option<(u32, u16, bool)> {
    let (stem, extension) = name.rsplit_once('.')?;
    let (first, spine) = stem.split_once('-')?;
    let plain = |digits: &str| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !plain(first) || !plain(spine) {
        return None;
    }
    let done = match extension {
        DONE => true,
        GROWING => false,
        _ => return None,
    };
    Some((first.parse().ok()?, spine.parse().ok()?, done))
}

/// The part file open for reading or appending.
struct OpenPart {
    part: usize,
    file: File,
    /// Where the index starts, in a part that has one, and the count of its anchors.
    index_at: u32,
    anchors: u32,
    /// Written since it was last synced.
    written: bool,
}

impl OpenPart {
    fn close(mut self) -> io::Result<()> {
        if self.written {
            self.file.sync_all()?;
            self.written = false;
        }
        Ok(())
    }
}

/// The pages of a book in the files of its parts, with random access by page number.
pub struct PageStore {
    dir: PathBuf,
    key: PagesKey,
    parts: Vec<Part>,
    /// The offset of every record and the end of the last, of each part without an index: the
    /// parts at the end of `parts`, as parts get their index in order.
    growing: Vec<Vec<u32>>,
    /// At most one file stays open: a FAT file open on the device holds a buffer.
    open: RefCell<Option<OpenPart>>,
}

impl PageStore {
    /// Creates an empty store for the pages `key` in the folder `dir`, removing every file in it.
    pub fn create(dir: &Path, key: PagesKey) -> io::Result<Self> {
        clear_dir(dir)?;
        fs::create_dir_all(dir)?;
        Ok(Self { dir: dir.to_path_buf(), key, parts: Vec::new(), growing: Vec::new(), open: RefCell::new(None) })
    }

    /// Opens the pages `key` laid out before in the folder `dir`: the parts that follow each
    /// other from the first page on, every one with its index but the last, which can be still
    /// laid out (its records are found by walking the file; one cut short by a power loss is
    /// dropped). Other files of the folder are removed. A first or last part of another format
    /// or key is refused as invalid data; the parts between are checked when they are read.
    pub fn open(dir: &Path, key: PagesKey) -> io::Result<Self> {
        let mut found = Vec::new();
        let mut stale = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            match entry.file_name().to_str().and_then(parse_name) {
                Some(part) => found.push(part),
                None => stale.push(entry.path()),
            }
        }
        // By first page; of two files of one part the one laid out to its end. An insertion sort:
        // FAT lists the files in the order they were made, which is this one, and a sort of the
        // standard library would add kilobytes to the C3 image.
        let order = |&(first, spine, done): &(u32, u16, bool)| (first, spine, !done);
        for sorted in 1..found.len() {
            let mut at = sorted;
            while at > 0 && order(&found[at - 1]) > order(&found[at]) {
                found.swap(at - 1, at);
                at -= 1;
            }
        }
        let mut store =
            Self { dir: dir.to_path_buf(), key, parts: Vec::new(), growing: Vec::new(), open: RefCell::new(None) };
        let mut found = found.into_iter();
        for (first, spine, done) in found.by_ref() {
            let follows = match store.parts.last_mut() {
                None => first == 0,
                // A part without its index is the last; parts never go back.
                Some(last) if last.done && first > last.first && spine > last.spine => {
                    last.count = first - last.first;
                    true
                }
                Some(_) => false,
            };
            if !follows {
                stale.push(dir.join(part_name(first, spine, done)));
                break;
            }
            if done {
                store.parts.push(Part { first, count: 0, spine, done: true });
                continue;
            }
            let path = dir.join(part_name(first, spine, false));
            let offsets = walk(&path, &key, spine, first)?;
            if offsets.len() < 2 {
                // A part without a page is no part.
                stale.push(path);
                break;
            }
            let count = (offsets.len() - 1) as u32;
            store.parts.push(Part { first, count, spine, done: false });
            store.growing.push(offsets);
            break;
        }
        stale.extend(found.map(|(first, spine, done)| dir.join(part_name(first, spine, done))));
        for path in stale {
            remove(&path)?;
        }
        // The count of the last part laid out to its end is in its trailer; the file is checked
        // when it opens, and so is the first part.
        if let Some(last) = store.parts.last_mut()
            && last.done
        {
            last.count = read_trailer(&mut File::open(dir.join(last.name()))?)?.1;
            store.with_file(store.parts.len() - 1, |_| Ok(()))?;
        }
        if !store.parts.is_empty() {
            store.with_file(0, |_| Ok(()))?;
        }
        Ok(store)
    }

    /// Number of pages stored.
    pub fn len(&self) -> usize {
        self.parts.last().map_or(0, |part| part.first as usize + part.count as usize)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Where a layout that stopped goes on: at the file of the source after the last part with
    /// an index, on the page after it, with the pages of the part after it (laid out, but not to
    /// its end) to skip. `None` without such a part: the layout starts at the first page.
    pub fn resume(&self) -> Option<(u16, u32, usize)> {
        let done = self.parts.iter().take_while(|part| part.done).last()?;
        let first = done.first + done.count;
        Some((done.spine.checked_add(1)?, first, self.len() - first as usize))
    }

    /// The parts with an index, as the chapters of the table of contents need them when the
    /// layout resumes after them ([`PageStore::resume`]): their first pages and their anchors.
    pub fn done_parts(&self) -> io::Result<DoneParts> {
        let mut done = DoneParts::default();
        for (index, part) in self.parts.iter().enumerate().take_while(|(_, part)| part.done) {
            done.starts.push((part.spine, part.first));
            let anchors = self.with_file(index, |open| {
                let mut bytes = vec![0; (open.anchors * ANCHOR_LEN) as usize];
                let at = u64::from(open.index_at) + u64::from(part.count) * u64::from(INDEX_ENTRY_LEN);
                open.file.seek(SeekFrom::Start(at))?;
                open.file.read_exact(&mut bytes)?;
                Ok(bytes)
            })?;
            for anchor in anchors.as_chunks::<{ ANCHOR_LEN as usize }>().0 {
                let id = u64::from_le_bytes(*anchor.first_chunk().unwrap_or(&[0; 8]));
                let page = u32::from_le_bytes([anchor[8], anchor[9], anchor[10], anchor[11]]);
                done.anchors.push((part.spine, id, part.first.saturating_add(page)));
            }
        }
        Ok(done)
    }

    /// Whether every part has its index ([`PageStore::finish`]).
    pub fn is_finished(&self) -> bool {
        self.growing.is_empty()
    }

    fn path(&self, part: &Part) -> PathBuf {
        self.dir.join(part.name())
    }

    /// The part that holds the page `index`, and the page's number in it.
    fn locate(&self, index: usize) -> io::Result<(usize, u32)> {
        if index >= self.len() {
            return Err(not_found());
        }
        let index = index as u32;
        // The first part starts at page 0.
        let part = self.parts.partition_point(|part| part.first <= index).checked_sub(1).ok_or_else(not_found)?;
        Ok((part, index - self.parts[part].first))
    }

    /// Runs `work` on the file of `part`, opening it first if another one is open.
    fn with_file<T>(&self, part: usize, work: impl FnOnce(&mut OpenPart) -> io::Result<T>) -> io::Result<T> {
        let mut open = self.open.borrow_mut();
        if open.as_ref().is_none_or(|open| open.part != part) {
            if let Some(other) = open.take() {
                other.close()?;
            }
            *open = Some(self.open_part(part)?);
        }
        match open.as_mut() {
            Some(open) => work(open),
            None => Err(not_found()),
        }
    }

    /// The offsets of the records of a part without an index, and the end of the last.
    fn offsets(&self, part: usize) -> Option<&[u32]> {
        let growing = part.checked_sub(self.parts.len() - self.growing.len())?;
        self.growing.get(growing).map(Vec::as_slice)
    }

    /// Opens the file of a part. A part with an index has its header and trailer checked.
    fn open_part(&self, index: usize) -> io::Result<OpenPart> {
        let part = &self.parts[index];
        let path = self.path(part);
        if !part.done {
            // Checked when it was made or walked.
            let file = File::options().read(true).write(true).open(path)?;
            return Ok(OpenPart { part: index, file, index_at: 0, anchors: 0, written: false });
        }
        let mut file = File::open(path)?;
        self.key.check(&mut file, part.spine, part.first)?;
        let (index_at, count, anchors) = read_trailer(&mut file)?;
        if count != part.count {
            return Err(invalid("a page file of another length than its place"));
        }
        Ok(OpenPart { part: index, file, index_at, anchors, written: false })
    }

    /// Where the record of a page starts and ends in the file of its part.
    fn record(&self, part: usize, page: u32) -> io::Result<(u32, u32)> {
        let range = match self.offsets(part) {
            Some(offsets) => {
                let at = page as usize;
                offsets.get(at).zip(offsets.get(at + 1)).map(|(start, end)| (*start, *end)).ok_or_else(not_found)?
            }
            None => {
                let last = page + 1 == self.parts[part].count;
                self.with_file(part, |open| {
                    // The entry of the page and the offset of the next record, or the index.
                    let mut entry = [0; INDEX_ENTRY_LEN as usize + 4];
                    let length = if last { INDEX_ENTRY_LEN as usize } else { entry.len() };
                    open.file.seek(SeekFrom::Start(u64::from(open.index_at) + u64::from(page * INDEX_ENTRY_LEN)))?;
                    open.file.read_exact(&mut entry[..length])?;
                    let end = if last { open.index_at } else { u32_at(&entry, INDEX_ENTRY_LEN as usize).unwrap_or(0) };
                    if end > open.index_at {
                        return Err(invalid("a page record past the index"));
                    }
                    Ok((u32_at(&entry, 0).unwrap_or(0), end))
                })?
            }
        };
        if range.0 < HEADER_LEN || range.1 < range.0.saturating_add(RECORD_HEAD + PAGE_HEAD_LEN as u32) {
            return Err(invalid("a page record out of place"));
        }
        Ok(range)
    }

    /// Where the page `index` starts in the source ([`Page::start`]): from the index of its part,
    /// or from its record.
    pub fn start(&self, index: usize) -> io::Result<SourcePos> {
        let (part, page) = self.locate(index)?;
        let at = match self.offsets(part) {
            Some(offsets) => offsets.get(page as usize).map(|offset| u64::from(*offset + RECORD_HEAD)),
            None => None,
        };
        self.with_file(part, |open| {
            let at = at.unwrap_or(u64::from(open.index_at) + u64::from(page * INDEX_ENTRY_LEN) + 4);
            let mut bytes = [0; START_LEN];
            open.file.seek(SeekFrom::Start(at))?;
            open.file.read_exact(&mut bytes)?;
            start_at(&bytes, 0).ok_or_else(not_found)
        })
    }

    /// The page that holds the word at `pos`, among the pages stored: the last that starts at
    /// or before it (the first page if none does), by binary search over the starts, which never
    /// go back. Only the part of the position's file is searched: every page of a part is of its
    /// file. `None` without pages. While the book is not laid out to its end, a later page can
    /// hold it too, unless the last page stored starts after it.
    pub fn page_holding(&self, pos: SourcePos) -> io::Result<Option<usize>> {
        let Some(part) = self.parts.partition_point(|part| part.spine <= pos.spine).checked_sub(1) else {
            return Ok((!self.is_empty()).then_some(0));
        };
        let (first, count) = (self.parts[part].first as usize, self.parts[part].count as usize);
        // The first page of the part that starts after `pos` is in `low..=high`.
        let (mut low, mut high) = (first, first + count);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.start(middle)? <= pos {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        Ok(Some(low.saturating_sub(1)))
    }

    /// Reads the page `index` into `page`, whose bytes are reused.
    pub fn load(&self, index: usize, page: &mut PageBuf) -> io::Result<()> {
        let (part, number) = self.locate(index)?;
        let (start, end) = self.record(part, number)?;
        let hash = self.with_file(part, |open| {
            let mut head = [0; RECORD_HEAD as usize];
            open.file.seek(SeekFrom::Start(u64::from(start)))?;
            open.file.read_exact(&mut head)?;
            let length = u32_at(&head, 0).unwrap_or(0);
            if u64::from(length) + u64::from(RECORD_HEAD) != u64::from(end - start) {
                return Err(invalid("page record length does not match the index"));
            }
            page.bytes.clear();
            page.bytes.resize(length as usize, 0);
            open.file.read_exact(&mut page.bytes)?;
            Ok(u32_at(&head, 4).unwrap_or(0))
        })?;
        if check(&page.bytes) != hash {
            return Err(invalid("page record is damaged"));
        }
        page.parse()
    }

    /// Appends a page. A page of a later file of the source starts a new part; the part before
    /// it waits for its index ([`PageStore::finish`]).
    pub fn append(&mut self, page: &Page) -> io::Result<()> {
        let spine = page.start.spine;
        let new_part = match self.parts.last() {
            None => true,
            Some(last) if last.done => {
                return Err(invalid("a page after the last part was laid out to its end"));
            }
            Some(last) => spine > last.spine,
        };
        if new_part {
            let first = u32::try_from(self.len()).map_err(|_| invalid("too many pages"))?;
            let part = Part { first, count: 0, spine, done: false };
            let mut file = File::options().read(true).write(true).create(true).truncate(true).open(self.path(&part))?;
            file.write_all(&self.key.header(spine, first))?;
            let mut open = self.open.borrow_mut();
            if let Some(other) = open.take() {
                other.close()?;
            }
            *open = Some(OpenPart { part: self.parts.len(), file, index_at: 0, anchors: 0, written: true });
            drop(open);
            self.parts.push(part);
            // Mostly one part grows at a time.
            self.growing.reserve_exact(1);
            self.growing.push(vec![HEADER_LEN]);
        }
        let index = self.parts.len() - 1;
        let end = match self.growing.last() {
            Some(offsets) => offsets.last().copied().unwrap_or(HEADER_LEN),
            None => return Err(invalid("the part is laid out to its end")),
        };
        let record = self.with_file(index, |open| {
            open.written = true;
            open.file.seek(SeekFrom::Start(u64::from(end)))?;
            write_record(page, &mut open.file)
        })?;
        let new_end = end.checked_add(record).ok_or_else(|| invalid("page file too large"))?;
        if let Some(offsets) = self.growing.last_mut() {
            offsets.push(new_end);
        }
        self.parts[index].count += 1;
        Ok(())
    }

    /// Makes the appended pages durable. A FAT file that stays open keeps its size in memory:
    /// without this, pages appended since the last sync are lost when the device sleeps or
    /// loses power. A part file that another one replaced as the open file was synced then.
    pub fn sync(&mut self) -> io::Result<()> {
        if let Some(open) = self.open.borrow_mut().as_mut()
            && open.written
        {
            open.file.sync_all()?;
            open.written = false;
        }
        Ok(())
    }

    /// Writes the index of every part that is laid out to its end, which is every part before
    /// the last, and the last too with `all` (the book is laid out to its end), and renames it to
    /// a part with an index. `anchors` gives the anchors of a part by its spine: the
    /// [`crate::book::anchor_id`] of each and its page in the book.
    pub fn finish(&mut self, all: bool, anchors: &mut dyn FnMut(u16) -> Vec<(u64, u32)>) -> io::Result<()> {
        let last = if all { self.parts.len() } else { self.parts.len().saturating_sub(1) };
        for index in 0..last {
            let part = &self.parts[index];
            if !part.done {
                // Kept by the page in the part.
                let anchors: Vec<(u64, u32)> = anchors(part.spine)
                    .into_iter()
                    .map(|(id, page)| (id, page.saturating_sub(part.first).min(part.count.saturating_sub(1))))
                    .collect();
                self.finish_part(index, &anchors)?;
            }
        }
        Ok(())
    }

    fn finish_part(&mut self, index: usize, anchors: &[(u64, u32)]) -> io::Result<()> {
        // The first part without an index: they get theirs in order.
        let Some(offsets) = self.offsets(index).filter(|_| index + self.growing.len() == self.parts.len()) else {
            return Ok(());
        };
        let records = &offsets[..offsets.len() - 1];
        let index_at = offsets[offsets.len() - 1];
        self.with_file(index, |open| {
            let file = &mut open.file;
            let mut position = u64::from(index_at);
            let mut chunk = Vec::with_capacity(INDEX_CHUNK * INDEX_ENTRY_LEN as usize);
            for (number, offset) in records.iter().enumerate() {
                let mut start = [0; START_LEN];
                file.seek(SeekFrom::Start(u64::from(*offset + RECORD_HEAD)))?;
                file.read_exact(&mut start)?;
                chunk.extend(offset.to_le_bytes());
                chunk.extend(start);
                if (number + 1) % INDEX_CHUNK == 0 || number + 1 == records.len() {
                    file.seek(SeekFrom::Start(position))?;
                    file.write_all(&chunk)?;
                    position += chunk.len() as u64;
                    chunk.clear();
                }
            }
            for (id, page) in anchors {
                chunk.extend(id.to_le_bytes());
                chunk.extend(page.to_le_bytes());
            }
            let anchor_count = u32::try_from(anchors.len()).map_err(|_| invalid("too many anchors"))?;
            chunk.extend(index_at.to_le_bytes());
            chunk.extend((records.len() as u32).to_le_bytes());
            chunk.extend(anchor_count.to_le_bytes());
            chunk.extend(TRAILER_MAGIC);
            file.seek(SeekFrom::Start(position))?;
            file.write_all(&chunk)?;
            file.set_len(position + chunk.len() as u64)?;
            file.sync_all()?;
            open.written = false;
            Ok(())
        })?;
        // Closed before the rename.
        drop(self.open.borrow_mut().take());
        let growing = self.path(&self.parts[index]);
        self.parts[index].done = true;
        self.growing.remove(0);
        let done = self.path(&self.parts[index]);
        remove(&done)?;
        fs::rename(growing, done)
    }
}

/// The offset of the index of a part file with one, the count of its pages and of its anchors,
/// from its trailer, which must fit the file.
fn read_trailer(file: &mut File) -> io::Result<(u32, u32, u32)> {
    let size = file.metadata()?.len();
    if size < u64::from(HEADER_LEN + TRAILER_LEN) {
        return Err(invalid("page file without its index"));
    }
    let mut trailer = [0; TRAILER_LEN as usize];
    file.seek(SeekFrom::Start(size - u64::from(TRAILER_LEN)))?;
    file.read_exact(&mut trailer)?;
    let field = |at| u32_at(&trailer, at).unwrap_or(0);
    let (index_at, count, anchors) = (field(0), field(4), field(8));
    let end = u64::from(index_at)
        + u64::from(count) * u64::from(INDEX_ENTRY_LEN)
        + u64::from(anchors) * u64::from(ANCHOR_LEN)
        + u64::from(TRAILER_LEN);
    if &trailer[12..] != TRAILER_MAGIC || count == 0 || index_at < HEADER_LEN || end != size {
        return Err(invalid("the index of a page file does not fit it"));
    }
    Ok((index_at, count, anchors))
}

/// Removes a file; one that is not there is removed already.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes every file of a folder, if it is there.
fn clear_dir(dir: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// The offsets of the records of a part file without an index, and the end of the last, found
/// by walking the file. A record cut short by a power loss during an append, or one too short to
/// hold a page, is dropped with what follows it, and so is every record at the end whose hash
/// does not fit: records are synced before anything follows them, so what does not fit at the end
/// is what a power loss left of an append or of the index.
fn walk(path: &Path, key: &PagesKey, spine: u16, first: u32) -> io::Result<Vec<u32>> {
    let mut file = File::options().read(true).write(true).open(path)?;
    key.check(&mut file, spine, first)?;
    let size = file.metadata()?.len().min(u64::from(u32::MAX));
    let mut offsets = vec![HEADER_LEN];
    let mut position = u64::from(HEADER_LEN);
    while position + u64::from(RECORD_HEAD) <= size {
        let mut head = [0; RECORD_HEAD as usize];
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(&mut head)?;
        let length = u32_at(&head, 0).unwrap_or(0);
        let end = position + u64::from(RECORD_HEAD) + u64::from(length);
        if end > size || (length as usize) < PAGE_HEAD_LEN {
            break;
        }
        offsets.push(end as u32);
        position = end;
    }
    let mut record = Vec::new();
    while let [.., start, end] = offsets[..] {
        let mut head = [0; RECORD_HEAD as usize];
        file.seek(SeekFrom::Start(u64::from(start)))?;
        file.read_exact(&mut head)?;
        record.clear();
        record.resize((end - start - RECORD_HEAD) as usize, 0);
        file.read_exact(&mut record)?;
        if u32_at(&head, 4) == Some(check(&record)) {
            break;
        }
        offsets.pop();
    }
    let end = offsets.last().copied().map_or(u64::from(HEADER_LEN), u64::from);
    if end < file.metadata()?.len() {
        file.set_len(end)?;
        file.sync_all()?;
    }
    Ok(offsets)
}

/// Puts the payload of a page's record out in pieces: the start, the counts, the elements, the
/// words as spans, then the arena of their texts and of the picture paths.
fn emit(page: &Page, put: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let count = |len: usize| u16::try_from(len).map_err(|_| invalid("too many items for a page record"));
    let words = page.lines().map(|(line, ..)| line.words.len()).sum();
    put(&page.start.spine.to_le_bytes())?;
    put(&page.start.byte.to_le_bytes())?;
    put(&count(page.elements.len())?.to_le_bytes())?;
    put(&count(words)?.to_le_bytes())?;
    for element in &page.elements {
        match element {
            PageElement::Line { line, x, y } => {
                let [x, y] = [x.to_le_bytes(), y.to_le_bytes()];
                let style = BLOCK_STYLES.iter().position(|style| *style == line.style).unwrap_or(0) as u8;
                let [w0, w1] = count(line.words.len())?.to_le_bytes();
                put(&[KIND_LINE, x[0], x[1], y[0], y[1], style, w0, w1])?;
            }
            PageElement::Image { path, x, y, width, height } => {
                let ([x, y], [w, h]) =
                    ([x, y].map(|value| value.to_le_bytes()), [width, height].map(|value| value.to_le_bytes()));
                let [p0, p1] = count(path.len())?.to_le_bytes();
                put(&[KIND_IMAGE, x[0], x[1], y[0], y[1], w[0], w[1], h[0], h[1], p0, p1])?;
            }
        }
    }
    for (line, ..) in page.lines() {
        for word in &line.words {
            if word.text.len() > MAX_WORD_BYTES {
                return Err(invalid("a word too long for a page record"));
            }
            let style = FONT_STYLES.iter().position(|style| *style == word.style).unwrap_or(0) as u16;
            let [x0, x1] = word.x.to_le_bytes();
            let [l0, l1] = (style << 14 | word.text.len() as u16).to_le_bytes();
            put(&[x0, x1, l0, l1])?;
        }
    }
    for (line, ..) in page.lines() {
        for word in &line.words {
            put(&word.text)?;
        }
    }
    for element in &page.elements {
        if let PageElement::Image { path, .. } = element {
            put(path.as_bytes())?;
        }
    }
    Ok(())
}

/// Writes the record of a page to `out`, its length and hash first, without building it in
/// memory: one pass over the page measures and hashes the payload, a second writes it through a
/// small buffer on the stack. Returns the length of the record.
fn write_record(page: &Page, out: &mut dyn Write) -> io::Result<u32> {
    let (mut length, mut hash) = (0usize, FNV32_START);
    emit(page, &mut |bytes| {
        length += bytes.len();
        hash = fnv32(hash, bytes);
        Ok(())
    })?;
    let length = u32::try_from(length).map_err(|_| invalid("page record too large"))?;
    let mut buffer = [0; 256];
    buffer[..4].copy_from_slice(&length.to_le_bytes());
    buffer[4..8].copy_from_slice(&hash.to_le_bytes());
    let mut filled = RECORD_HEAD as usize;
    emit(page, &mut |mut bytes| {
        while !bytes.is_empty() {
            if filled == buffer.len() {
                out.write_all(&buffer)?;
                filled = 0;
            }
            let take = bytes.len().min(buffer.len() - filled);
            buffer[filled..filled + take].copy_from_slice(&bytes[..take]);
            (filled, bytes) = (filled + take, &bytes[take..]);
        }
        Ok(())
    })?;
    out.write_all(&buffer[..filled])?;
    length.checked_add(RECORD_HEAD).ok_or_else(|| invalid("page record too large"))
}

/// The record of a page in memory, as [`write_record`] writes it.
#[cfg(test)]
fn encode(page: &Page, out: &mut Vec<u8>) -> io::Result<()> {
    out.clear();
    write_record(page, out).map(drop)
}

/// Reads page files made of `data` as the reader reads its cache, for the fuzz target
/// `book_pages`: a damaged file (a card pulled, a bad sector) must be an error, never a panic, a
/// hang or a large allocation. The first byte chooses the file: bit 0 a part with an index
/// (`.bin`) or one that grows (`.new`); bit 1 the header of the key put before the rest; bit 2
/// the hashes of the records set right, so that the input reaches the parser of the records; bit
/// 3 a whole part before it, of pages of every kind; bit 4 the rest as one page record.
#[doc(hidden)]
pub fn read_page_files(dir: &Path, data: &[u8]) {
    let Some((&mode, rest)) = data.split_first() else { return };
    let key = PagesKey { book_format: 5, layout: 1, parser: 1, settings: 2, source: 3 };
    if mode & 16 != 0 {
        let mut page = PageBuf { bytes: rest.to_vec(), ..PageBuf::default() };
        if page.parse().is_ok() {
            let view = page.view();
            let _ = (view.elements().count(), view.words().map(|word| word.text.len()).sum::<usize>());
        }
        return;
    }
    let _ = clear_dir(dir);
    let _ = std::fs::create_dir_all(dir);
    let (mut first, mut spine) = (0, 0);
    if mode & 8 != 0 {
        let Ok(mut store) = PageStore::create(dir, key) else { return };
        let word = |text: &str, x| paperust_layout::LineWord { text: text.as_bytes().to_vec(), x, style: Style::Bold };
        let elements = vec![
            PageElement::Line {
                line: paperust_layout::TextLine {
                    words: vec![word("слово", 3), word("word", 40)],
                    style: BlockStyle::Center,
                },
                x: 1,
                y: 2,
            },
            PageElement::Image { x: 4, y: 5, width: 6, height: 7, path: "images/0.bmp".into() },
        ];
        let page = Page { elements, start: SourcePos { spine: 0, byte: 9 } };
        let appended =
            (0..3).try_for_each(|_| store.append(&page)).and_then(|()| store.finish(true, &mut |_| vec![(1, 2)]));
        if appended.is_err() {
            return;
        }
        (first, spine) = (3, 1);
    }
    let mut file = Vec::new();
    if mode & 2 != 0 {
        file.extend(key.header(spine, first));
    }
    file.extend(rest);
    if mode & 4 != 0 {
        let mut at = if mode & 2 != 0 { HEADER_LEN as usize } else { 0 };
        while let Some(length) = u32_at(&file, at).and_then(|length| usize::try_from(length).ok()) {
            let payload = at + RECORD_HEAD as usize;
            let Some(bytes) = file.get(payload..payload.saturating_add(length)) else { break };
            let hash = check(bytes);
            file[at + 4..at + 8].copy_from_slice(&hash.to_le_bytes());
            at = payload + length;
        }
    }
    if std::fs::write(dir.join(part_name(first, spine, mode & 1 != 0)), &file).is_err() {
        return;
    }
    let Ok(store) = PageStore::open(dir, key) else { return };
    let mut page = PageBuf::default();
    for index in 0..store.len().min(1000) {
        if store.load(index, &mut page).is_ok() {
            let _ = page.view().words().count();
        }
        let _ = store.start(index);
    }
    let _ = store.page_holding(SourcePos { spine: 1, byte: 100 });
    let _ = (store.resume(), store.done_parts(), store.is_finished());
}

/// A page read from the store: the bytes of its record, checked, kept to be read again.
#[derive(Debug, Default)]
pub struct PageBuf {
    bytes: Vec<u8>,
    /// Where the words, their texts and the paths of the pictures start.
    words_at: usize,
    arena_at: usize,
    paths_at: usize,
}

impl PageBuf {
    /// Checks the record: its counts, the kinds and styles, that the texts and paths fill the
    /// arena exactly and that the paths are UTF-8.
    fn parse(&mut self) -> io::Result<()> {
        let truncated = || invalid("page record is truncated");
        let bytes = &self.bytes;
        let (elements, words) = (u16_at(bytes, 6).ok_or_else(truncated)?, u16_at(bytes, 8).ok_or_else(truncated)?);
        let (mut at, mut line_words, mut path_bytes) = (PAGE_HEAD_LEN, 0usize, 0usize);
        for _ in 0..elements {
            match bytes.get(at) {
                Some(&KIND_LINE) => {
                    let line = bytes.get(at..at + LINE_LEN).ok_or_else(truncated)?;
                    if usize::from(line[5]) >= BLOCK_STYLES.len() {
                        return Err(invalid("unknown block style"));
                    }
                    line_words += usize::from(u16_at(line, 6).unwrap_or(0));
                    at += LINE_LEN;
                }
                Some(&KIND_IMAGE) => {
                    let image = bytes.get(at..at + IMAGE_LEN).ok_or_else(truncated)?;
                    path_bytes += usize::from(u16_at(image, 9).unwrap_or(0));
                    at += IMAGE_LEN;
                }
                Some(_) => return Err(invalid("unknown page element")),
                None => return Err(truncated()),
            }
        }
        if line_words != usize::from(words) {
            return Err(invalid("the lines do not have the words of the page"));
        }
        let arena_at = at + WORD_LEN * usize::from(words);
        let table = bytes.get(at..arena_at).ok_or_else(truncated)?;
        let text: usize = table.as_chunks::<WORD_LEN>().0.iter().map(word_length).sum();
        if bytes.len() != arena_at + text + path_bytes {
            return Err(invalid("the texts do not fill the page record"));
        }
        (self.words_at, self.arena_at, self.paths_at) = (at, arena_at, arena_at + text);
        // The elements end early only at a path that is not UTF-8.
        if self.view().elements().count() != usize::from(elements) {
            return Err(invalid("picture path is not UTF-8"));
        }
        Ok(())
    }

    /// The page as it is read.
    pub fn view(&self) -> PageView<'_> {
        PageView { bytes: &self.bytes, words_at: self.words_at, arena_at: self.arena_at, paths_at: self.paths_at }
    }
}

/// The length of a word's text, from its entry.
fn word_length(entry: &[u8; WORD_LEN]) -> usize {
    usize::from(u16::from_le_bytes([entry[2], entry[3]])) & MAX_WORD_BYTES
}

/// A page of the store, read from the bytes of its record without copying them.
#[derive(Clone, Copy)]
pub struct PageView<'a> {
    bytes: &'a [u8],
    words_at: usize,
    arena_at: usize,
    paths_at: usize,
}

impl<'a> PageView<'a> {
    /// Where the page starts in the source.
    #[cfg(test)]
    pub fn start(&self) -> SourcePos {
        start_at(self.bytes, 0).unwrap_or_default()
    }

    /// The lines and pictures of the page.
    pub fn elements(&self) -> Elements<'a> {
        let left = u16_at(self.bytes, 6).unwrap_or(0);
        Elements {
            bytes: self.bytes,
            left,
            at: PAGE_HEAD_LEN,
            word: self.words_at,
            text: self.arena_at,
            path: self.paths_at,
        }
    }

    /// The words of the lines of the page, in order.
    pub fn words(&self) -> impl Iterator<Item = Word<'a>> + use<'a> {
        self.elements()
            .flat_map(|element| match element {
                Element::Line { words, .. } => Some(words),
                Element::Image { .. } => None,
            })
            .flatten()
    }

    /// The block styles of the lines, which the page does not need to be drawn.
    #[cfg(test)]
    fn line_styles(&self) -> Vec<BlockStyle> {
        let (mut at, mut styles) = (PAGE_HEAD_LEN, Vec::new());
        for _ in 0..u16_at(self.bytes, 6).unwrap_or(0) {
            if self.bytes[at] == KIND_LINE {
                styles.push(BLOCK_STYLES[usize::from(self.bytes[at + 5])]);
                at += LINE_LEN;
            } else {
                at += IMAGE_LEN;
            }
        }
        styles
    }

    /// The page as the layout made it.
    #[cfg(test)]
    pub fn to_page(self) -> Page {
        use paperust_layout::{LineWord, TextLine};
        let mut styles = self.line_styles().into_iter();
        let elements = self
            .elements()
            .map(|element| match element {
                Element::Line { x, y, words } => {
                    let style = styles.next().expect("a style per line");
                    let words = words.map(|word| LineWord { text: word.text.to_vec(), x: word.x, style: word.style });
                    PageElement::Line { line: TextLine { words: words.collect(), style }, x, y }
                }
                Element::Image { x, y, width, height, path } => {
                    PageElement::Image { path: path.to_string(), x, y, width, height }
                }
            })
            .collect();
        Page { elements, start: self.start() }
    }
}

/// An element of a page.
pub enum Element<'a> {
    Line {
        x: i16,
        y: i16,
        words: Words<'a>,
    },
    /// A picture converted for the panel: the BMP file at `path`, drawn at its own size.
    Image {
        x: i16,
        y: i16,
        width: u16,
        height: u16,
        path: &'a str,
    },
}

/// A word of a line and its horizontal position in the line.
pub struct Word<'a> {
    pub text: &'a [u8],
    pub x: u16,
    pub style: Style,
}

/// The elements of a page, in order.
pub struct Elements<'a> {
    bytes: &'a [u8],
    left: u16,
    /// Where the next element is, its first word, its first text and its path.
    at: usize,
    word: usize,
    text: usize,
    path: usize,
}

impl<'a> Iterator for Elements<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Element<'a>> {
        self.left = self.left.checked_sub(1)?;
        let bytes = self.bytes;
        let kind = *bytes.get(self.at)?;
        let (x, y) = (u16_at(bytes, self.at + 1)? as i16, u16_at(bytes, self.at + 3)? as i16);
        if kind == KIND_LINE {
            let count = usize::from(u16_at(bytes, self.at + 6)?);
            let table = bytes.get(self.word..self.word + count * WORD_LEN)?;
            let length: usize = table.as_chunks::<WORD_LEN>().0.iter().map(word_length).sum();
            let arena = bytes.get(self.text..self.text + length)?;
            (self.at, self.word, self.text) = (self.at + LINE_LEN, self.word + table.len(), self.text + length);
            return Some(Element::Line { x, y, words: Words { table, arena } });
        }
        let (width, height) = (u16_at(bytes, self.at + 5)?, u16_at(bytes, self.at + 7)?);
        let length = usize::from(u16_at(bytes, self.at + 9)?);
        let path = std::str::from_utf8(bytes.get(self.path..self.path + length)?).ok()?;
        (self.at, self.path) = (self.at + IMAGE_LEN, self.path + length);
        Some(Element::Image { x, y, width, height, path })
    }
}

/// The words of a line.
pub struct Words<'a> {
    table: &'a [u8],
    arena: &'a [u8],
}

impl<'a> Iterator for Words<'a> {
    type Item = Word<'a>;

    fn next(&mut self) -> Option<Word<'a>> {
        let (entry, table) = self.table.split_first_chunk::<WORD_LEN>()?;
        let (text, arena) = self.arena.split_at_checked(word_length(entry))?;
        (self.table, self.arena) = (table, arena);
        let style = FONT_STYLES[usize::from(entry[3] >> 6)];
        Some(Word { text, x: u16::from_le_bytes([entry[0], entry[1]]), style })
    }
}

#[cfg(test)]
mod tests {
    use paperust_layout::{LineWord, TextLine};

    use super::*;

    /// A page of the file `spine` with a line of three words, a picture and an empty line.
    fn page(seed: u16, spine: u16) -> Page {
        let word = |text: &str, x: u16, style| LineWord { text: text.as_bytes().to_vec(), x, style };
        let line = TextLine {
            words: vec![
                word("Слово", 0, Style::Regular),
                word("bold", 60 + seed, Style::Bold),
                word("", 120, Style::BoldItalic),
            ],
            style: BlockStyle::Justified,
        };
        let last = TextLine { words: Vec::new(), style: BlockStyle::Center };
        Page {
            start: SourcePos::new(spine, u32::from(seed) * 1000 + 70_000),
            elements: vec![
                PageElement::Line { line, x: 0, y: seed as i16 },
                PageElement::Image {
                    path: format!("/книга/images/{seed}.bmp"), x: 7, y: -1, width: 300, height: 20
                },
                PageElement::Line { line: last, x: -3, y: 700 },
            ],
        }
    }

    const KEY: PagesKey =
        PagesKey { book_format: 5, layout: 2, parser: 1, settings: 0x0123_4567_89ab_cdef, source: 77 };

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("pages")
    }

    fn load(store: &PageStore, index: usize) -> Page {
        let mut buf = PageBuf::default();
        store.load(index, &mut buf).unwrap();
        buf.view().to_page()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn no_anchors(_: u16) -> Vec<(u64, u32)> {
        Vec::new()
    }

    #[test]
    fn pages_round_trip_in_any_order() {
        let dir = temp_dir("roundtrip");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        assert!(store.is_empty());
        for seed in 0..5 {
            store.append(&page(seed, 0)).unwrap();
        }
        assert_eq!(store.len(), 5);
        for seed in [4u16, 0, 2] {
            assert_eq!(load(&store, usize::from(seed)), page(seed, 0));
        }
        // Appending after a load keeps earlier pages intact.
        store.append(&page(9, 0)).unwrap();
        assert_eq!(load(&store, 5), page(9, 0));
        assert_eq!(load(&store, 1), page(1, 0));
        let mut buf = PageBuf::default();
        assert_eq!(store.load(6, &mut buf).unwrap_err().kind(), io::ErrorKind::NotFound);
        // The same once the part has its index.
        store.finish(true, &mut no_anchors).unwrap();
        assert_eq!(names(&dir), ["0-0.bin"]);
        assert_eq!(load(&store, 5), page(9, 0));
        assert_eq!(load(&store, 0), page(0, 0));
        assert_eq!(store.start(3).unwrap(), page(3, 0).start);
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn every_file_of_the_source_is_a_part_with_its_index() {
        let dir = temp_dir("parts");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        // Parts of the spines 0, 2 (1 has no pages) and 3.
        for (seed, spine) in [(0, 0), (1, 0), (2, 2), (3, 3), (4, 3), (5, 3)] {
            store.append(&page(seed, spine)).unwrap();
        }
        store.sync().unwrap();
        assert_eq!(names(&dir), ["0-0.new", "2-2.new", "3-3.new"]);
        store.finish(false, &mut |spine| vec![(u64::from(spine) << 32 | 7, 0)]).unwrap();
        assert_eq!(names(&dir), ["0-0.bin", "2-2.bin", "3-3.new"]);
        for index in [5, 0, 3, 2, 1] {
            assert_eq!(load(&store, index), page(index as u16, [0, 0, 2, 3, 3, 3][index]));
        }
        drop(store);

        // Opened again: the parts with their indexes, and the last walked.
        let mut store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!((store.len(), store.is_finished()), (6, false));
        assert_eq!(load(&store, 2), page(2, 2));
        assert_eq!(load(&store, 4), page(4, 3));
        store.append(&page(6, 3)).unwrap();
        store.append(&page(7, 5)).unwrap();
        store.finish(true, &mut no_anchors).unwrap();
        assert!(store.is_finished());
        assert_eq!(names(&dir), ["0-0.bin", "2-2.bin", "3-3.bin", "7-5.bin"]);
        assert!(store.append(&page(8, 5)).is_err(), "the book is laid out to its end");
        drop(store);
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.len(), 8);
        let starts: Vec<SourcePos> = (0..8).map(|index| store.start(index).unwrap()).collect();
        let pages: Vec<Page> = (0..8).map(|index| load(&store, index)).collect();
        assert_eq!(starts, pages.iter().map(|page| page.start).collect::<Vec<_>>());
        assert_eq!(pages[6], page(6, 3));
        // The anchors of a part are behind its index.
        let bytes = fs::read(dir.join("2-2.bin")).unwrap();
        assert_eq!(&bytes[bytes.len() - 28..bytes.len() - 16], [7, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_page_that_holds_a_position_is_found_by_the_starts() {
        let dir = temp_dir("holding");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        assert_eq!(store.page_holding(SourcePos::START).unwrap(), None);
        // Spine 1: 71000, 72000, 73000; spine 3: 74000 to 79000, then two pages at 80000.
        for seed in 1..4 {
            store.append(&page(seed, 1)).unwrap();
        }
        for seed in 4..11 {
            store.append(&page(seed, 3)).unwrap();
        }
        store.append(&Page { start: SourcePos::new(3, 80_000), ..Page::default() }).unwrap();
        store.finish(false, &mut no_anchors).unwrap();
        let holding = |spine, byte| store.page_holding(SourcePos::new(spine, byte)).unwrap();
        assert_eq!(holding(0, 5), Some(0), "before the first start: the first page");
        assert_eq!(holding(1, 71_000), Some(0));
        assert_eq!(holding(1, 72_999), Some(1));
        assert_eq!(holding(1, 4_000_000), Some(2), "the rest of file 1");
        assert_eq!(holding(2, 0), Some(2), "a file without pages: the page before");
        assert_eq!(holding(3, 0), Some(2), "before the first page of its part");
        assert_eq!(holding(3, 74_500), Some(3));
        assert_eq!(holding(3, 80_000), Some(10), "the last of equal starts");
        assert_eq!(holding(9, 0), Some(10));
        assert_eq!(store.start(11).unwrap_err().kind(), io::ErrorKind::NotFound);
        drop(store);
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.page_holding(SourcePos::new(3, 75_500)).unwrap(), Some(4));
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn reopening_drops_a_torn_record_and_what_does_not_follow() {
        let dir = temp_dir("reopen");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        for seed in 0..4 {
            store.append(&page(seed, 0)).unwrap();
        }
        store.sync().unwrap();
        drop(store);
        let growing = dir.join("0-0.new");

        // A power loss in the middle of the fifth append.
        let mut store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.len(), 4);
        store.append(&page(4, 0)).unwrap();
        drop(store);
        let size = fs::metadata(&growing).unwrap().len();
        File::options().write(true).open(&growing).unwrap().set_len(size - 3).unwrap();
        let mut store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.len(), 4, "the torn record is dropped");
        store.append(&page(7, 0)).unwrap();
        assert_eq!(load(&store, 4), page(7, 0));
        drop(store);

        // Garbage after the records, as a power loss leaves an index half written: a record
        // length that fits, and bytes that do not hash to it.
        let size = fs::metadata(&growing).unwrap().len();
        let mut file = File::options().append(true).open(&growing).unwrap();
        file.write_all(&[20, 0, 0, 0, 1, 2, 3, 4]).unwrap();
        file.write_all(&[0; 20]).unwrap();
        file.write_all(&[10, 0, 0, 0, 1, 2, 3, 4]).unwrap();
        file.write_all(&[0; 10]).unwrap();
        drop(file);
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.len(), 5);
        assert_eq!(fs::metadata(&growing).unwrap().len(), size);
        drop(store);

        // Files that do not follow the parts before them are removed: another part being laid
        // out after one, a part after a gap, names of no part.
        fs::write(dir.join("9-4.new"), b"x").unwrap();
        fs::write(dir.join("20-9.bin"), b"x").unwrap();
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        fs::write(dir.join("-1.bin"), b"x").unwrap();
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.len(), 5);
        assert_eq!(names(&dir), ["0-0.new"]);
        drop(store);

        // A part without pages is no part.
        fs::write(&growing, KEY.header(0, 0)).unwrap();
        let store = PageStore::open(&dir, KEY).unwrap();
        assert!(store.is_empty());
        assert!(names(&dir).is_empty());
        assert!(PageStore::open(&temp_dir("missing"), KEY).is_err());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_power_loss_while_a_part_gets_its_index_keeps_its_pages() {
        let dir = temp_dir("finish");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        for seed in 0..70 {
            store.append(&page(seed, 0)).unwrap();
        }
        store.append(&page(70, 1)).unwrap();
        store.sync().unwrap();
        // Records of part 0 as they are before its index, then with all of it but the rename.
        let records = fs::read(dir.join("0-0.new")).unwrap();
        store.finish(false, &mut |_| vec![(1, 2), (3, 4)]).unwrap();
        drop(store);
        let whole = fs::read(dir.join("0-0.bin")).unwrap();
        let expected: Vec<Page> = (0..71).map(|seed| page(seed, if seed < 70 { 0 } else { 1 })).collect();
        // Every length of the file between the two: the index cut anywhere, or all of it.
        for length in (records.len()..=whole.len()).step_by(7).chain([whole.len()]) {
            let _ = fs::remove_file(dir.join("0-0.bin"));
            fs::write(dir.join("0-0.new"), &whole[..length]).unwrap();
            let mut store = PageStore::open(&dir, KEY).unwrap();
            assert_eq!(store.len(), 70, "cut at {length}: the part laid out again from here on");
            assert_eq!(fs::metadata(dir.join("0-0.new")).unwrap().len(), records.len() as u64);
            assert_eq!(load(&store, 69), expected[69]);
            assert!(!dir.join("1-1.new").exists(), "the part after it is laid out again");
            store.append(&expected[70]).unwrap();
            store.finish(true, &mut no_anchors).unwrap();
            assert_eq!((0..71).map(|index| load(&store, index)).collect::<Vec<_>>(), expected);
        }
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn another_key_format_or_a_torn_header_does_not_open() {
        let dir = temp_dir("header");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        store.append(&page(1, 0)).unwrap();
        store.append(&page(2, 1)).unwrap();
        store.finish(false, &mut no_anchors).unwrap();
        drop(store);
        let refused = |key| PageStore::open(&dir, key).err().map(|error| error.kind());
        for key in [
            PagesKey { book_format: 1, ..KEY },
            PagesKey { layout: 3, ..KEY },
            PagesKey { parser: 2, ..KEY },
            PagesKey { settings: 1, ..KEY },
            PagesKey { source: 1, ..KEY },
        ] {
            assert_eq!(refused(key), Some(io::ErrorKind::InvalidData), "{key:?}");
        }
        assert!(PageStore::open(&dir, KEY).is_ok());
        let done = dir.join("0-0.bin");
        let mut bytes = fs::read(&done).unwrap();
        bytes[4] = 2; // format version
        fs::write(&done, &bytes).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        // A power loss while the header was written.
        fs::write(dir.join("1-1.new"), &KEY.header(1, 1)[..9]).unwrap();
        bytes[4] = 3;
        fs::write(&done, &bytes).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        // A part named for another place than its header.
        fs::rename(dir.join("1-1.new"), dir.join("1-2.new")).unwrap();
        fs::write(dir.join("1-2.new"), KEY.header(1, 1)).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_damaged_index_or_page_does_not_read() {
        let dir = temp_dir("damaged");
        let mut store = PageStore::create(&dir, KEY).unwrap();
        for seed in 0..3 {
            store.append(&page(seed, 0)).unwrap();
        }
        store.append(&page(3, 1)).unwrap();
        store.finish(true, &mut no_anchors).unwrap();
        drop(store);
        let done = dir.join("0-0.bin");
        let bytes = fs::read(&done).unwrap();
        let mut buf = PageBuf::default();

        // A byte of a page.
        let mut damaged = bytes.clone();
        damaged[60] ^= 1;
        fs::write(&done, &damaged).unwrap();
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.load(0, &mut buf).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(store.load(1, &mut buf).is_ok());
        drop(store);

        // The count of the trailer: the part is not as long as the next one says.
        let mut damaged = bytes.clone();
        let count = damaged.len() - 12;
        damaged[count] = 2;
        fs::write(&done, &damaged).unwrap();
        let refused = PageStore::open(&dir, KEY).err().map(|error| error.kind());
        assert_eq!(refused, Some(io::ErrorKind::InvalidData));

        // An offset of the index.
        let mut damaged = bytes.clone();
        let index_at = u32_at(&bytes, bytes.len() - 16).unwrap() as usize;
        damaged[index_at + INDEX_ENTRY_LEN as usize] = 0;
        fs::write(&done, &damaged).unwrap();
        let store = PageStore::open(&dir, KEY).unwrap();
        assert_eq!(store.load(1, &mut buf).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(store.load(2, &mut buf).is_ok());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_page_record_is_its_counts_spans_and_arena() {
        // 6 bytes of start and 2 + 2 of counts; a line: kind, x, y, style, count; a picture:
        // kind, x, y, width, height, path length; the two words: x and style with length; the
        // arena: the texts, then the path.
        let page = Page {
            elements: vec![
                PageElement::Line {
                    line: TextLine {
                        words: vec![
                            LineWord { text: b"ab".to_vec(), x: 3, style: Style::Bold },
                            LineWord { text: b"c".to_vec(), x: 0x0102, style: Style::BoldItalic },
                        ],
                        style: BlockStyle::Left,
                    },
                    x: 1,
                    y: 2,
                },
                PageElement::Image { path: "p".to_string(), x: -1, y: 5, width: 6, height: 7 },
            ],
            start: SourcePos::new(0x0102, 0x0304_0506),
        };
        let mut record = Vec::new();
        encode(&page, &mut record).unwrap();
        let payload = [
            2, 1, 6, 5, 4, 3, 2, 0, 2, 0, //
            0, 1, 0, 2, 0, 1, 2, 0, //
            1, 0xff, 0xff, 5, 0, 6, 0, 7, 0, 1, 0, //
            3, 0, 2, 0x40, 2, 1, 1, 0xc0, //
            b'a', b'b', b'c', b'p',
        ];
        assert_eq!(record[..4], (payload.len() as u32).to_le_bytes());
        assert_eq!(record[4..8], check(&payload).to_le_bytes());
        assert_eq!(record[8..], payload);
        let mut buf = PageBuf { bytes: payload.to_vec(), ..PageBuf::default() };
        buf.parse().unwrap();
        assert_eq!(buf.view().to_page(), page);
        assert_eq!(buf.view().start(), page.start);
    }

    #[test]
    fn damaged_records_are_reported() {
        let parse = |bytes: &[u8]| PageBuf { bytes: bytes.to_vec(), ..PageBuf::default() }.parse();
        let mut record = Vec::new();
        encode(&page(1, 0), &mut record).unwrap();
        let payload = &record[RECORD_HEAD as usize..];
        assert!(parse(payload).is_ok());
        assert!(parse(&payload[..payload.len() - 1]).is_err(), "the arena cut short");
        assert!(parse(&[0, 0, 0, 0]).is_err(), "a start cut short");
        let damaged = |at: usize, value: u8| {
            let mut bytes = payload.to_vec();
            bytes[at] = value;
            parse(&bytes).is_err()
        };
        assert!(damaged(PAGE_HEAD_LEN, 9), "element kind");
        assert!(damaged(PAGE_HEAD_LEN + 5, 4), "block style");
        assert!(damaged(8, 2), "word count");
        assert!(damaged(PAGE_HEAD_LEN + 6, 2), "the words of a line");
        // The path of the picture: not UTF-8.
        let path = payload.len() - "/книга/images/1.bmp".len();
        assert!(damaged(path + 1, 0xff));
        // A page too large for a record, a word too long.
        let long = Page {
            elements: vec![PageElement::Line {
                line: TextLine {
                    words: vec![LineWord { text: vec![b'a'; MAX_WORD_BYTES + 1], x: 0, style: Style::Regular }],
                    style: BlockStyle::Left,
                },
                x: 0,
                y: 0,
            }],
            start: SourcePos::START,
        };
        assert!(encode(&long, &mut record).is_err());
    }

    #[test]
    fn damaged_page_files_of_every_kind_read_as_errors() {
        let dir = temp_dir("fuzz");
        let mut lcg = 7u64;
        for mode in 0..32u8 {
            for length in [0, 1, 7, 8, 12, 30, 100, 400] {
                let mut data = vec![mode];
                data.extend((0..length).map(|_| {
                    lcg = lcg.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    (lcg >> 56) as u8
                }));
                read_page_files(&dir, &data);
                // A record of plausible counts: some reach the parser of the records.
                data.splice(1..1, [20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 1, 0, 0, 0]);
                read_page_files(&dir, &data);
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
