//! Pages of a book kept on the card, so that only the page on screen is in memory.
//!
//! The pages of a book are in one file, `pages.bin`, appended to and never rewritten but for
//! its two commit slots. Its pages come in parts: the pages of one file of the source
//! ([`SourcePos::spine`]: a document of the spine of an EPUB book, a spine item; a book of one
//! file has one part). Whether the pages still match the book and the layout settings is decided
//! by the caller's [`PagesKey`], which the header carries.
//!
//! The file (format 4; all numbers little-endian):
//! - a 1024-byte header: the magic `PRPG`, the u16 format version, the u8 format of the book, a
//!   zero byte, the u32 layout version, the u32 parser version, the u64 key of the layout
//!   settings and the font and the u64 fingerprint of the book file ([`PagesKey`]); then commit
//!   slot A at byte 32 and slot B at byte 512, each in a 512-byte sector of its own, so that a
//!   sector torn by a power loss loses one at most. A slot is 16 bytes: the u32 offset of the
//!   last part end committed, the u32 count of pages and the u16 count of parts it ends, a u8
//!   sequence number, a u8 of flags (bit 0: the book is laid out to its end) and the u32 FNV-1a
//!   hash of the twelve bytes before it. The valid slot with the later sequence number holds,
//!   or the other one when the parts it commits do not read;
//! - records, each a u32 whose high byte is the kind of the record and whose low three bytes are
//!   the length of the rest, the u32 FNV-1a hash of the rest, then the rest:
//!   - a page (kind 0): the start of the page ([`Page::start`], u16 spine and u32 byte), u16
//!     count of elements, u16 count of words, the elements, the words and the arena. A line is
//!     u8 kind 0, i16 x, i16 y, u8 block style and the u16 count of its words, which come in the
//!     order of the lines; a picture is u8 kind 1, i16 x, i16 y, u16 width, u16 height and the
//!     u16 length of its path. A word is a u16 of its x in the low 11 bits, its size step
//!     ([`LineWord::size`], from -8 to 7) in the next four, and bit 15 set when it is drawn right
//!     to left ([`LineWord::rtl`]), and a u16 of its font style (the two high bits), its
//!     baseline ([`LineWord::baseline`]: 0 normal, 1 raised, 2 lowered) in the next two and
//!     the length of its text in the low twelve. The arena holds the text of every word, then the path
//!     of every picture, one after the other, so a page is read with one allocation and drawn
//!     from the bytes as they are ([`PageView`]). A page with references to notes or links goes
//!     on with the references: a u16 count, then for each the u16 index of its word among the
//!     words of the page, the u16 spine and the u64 hash of the id of its note
//!     ([`paperust_doc::NoteId`]); the count is 0 only when links follow. A page with links ends
//!     with them: a u16 count (not 0), then for each run of the words of one link on a line
//!     ([`paperust_layout::PageLink`]), in the order of the words and each after the one before,
//!     the u16 indexes of its first and last word among the words of the page, the u8 kind of its
//!     target (0 an id: the u16 spine and the u64 hash of the id; 1 the start of a file: the u16
//!     spine and a zero u64; 2 out of the book: the u16 index of its URL and a zero u64), 15
//!     bytes each; then the URLs of the page, each once: a u16 count, the u16 end of each in their
//!     bytes, and the bytes, UTF-8, at most [`MAX_PAGE_URL_BYTES`] (a URL past them is kept as an
//!     empty one); the count is 0 (and no URLs follow) only when the table of the page follows.
//!     A page with a table ([`paperust_layout::PageCell`]) ends with its boxes: a u16 count, then
//!     for each the i16 x, the i16 y, the u16 width and the u16 height of the box and a u8 of
//!     flags (bit 0: open at the top, [`PageCell::open_top`]; bit 1: open at the bottom), nine
//!     bytes each; then the lines
//!     that repeat words of the table ([`Page::repeats`]): a u16 count and the u16 index of each
//!     among the elements of the page, going up. A page without notes, links or a table ends with
//!     its arena;
//!   - a part end (kind 1), once a part is laid out to its end ([`PageStore::finish`]): the u16
//!     spine and the u16 count of anchors of the part, the u32 number of its first page in the
//!     book, the u32 count of its pages, the u32 offset of the part end before it (0 for none),
//!     then for every page the u32 offset of its record and its start (six bytes, as in the
//!     record), and the anchors the table of contents points at, a u64 hash of an id and the u32
//!     page of the part it is on each.
//!
//! The pages of a part are in the file in order, and the parts too, but the end of a part comes
//! after the pages of the part after it that were laid out in the same batch. The first pages
//! come from the part ends, so parts could be appended in another order than their spines.
//!
//! Durability, as for the other files of the card (D7): pages are appended and synced after
//! every batch ([`PageStore::sync`]). A part end is appended and synced, then the slot that does
//! not hold is written with the new last part end and the next sequence number, and synced: a
//! power loss leaves the slot before, or a torn slot that does not hash, which is not taken. The
//! slot, not the order of the writes, makes a part end count: a card may write sectors in any
//! order. [`PageStore::open`] follows the chain of part ends back from the slot, then walks the
//! pages after the last page of the last part by the lengths of their records, verifies the
//! last ones by their hashes backwards until one holds (what was synced before it holds too),
//! and cuts off the rest: a record cut short, and part ends after the last page that no slot
//! commits. Only damage stops the walk; any other error of the card is returned. No file is
//! renamed or removed.
//!
//! Memory: 16 bytes a part, and the offsets of the records of the parts still laid out (four
//! bytes a page); the index of a part with its end is read where a page is needed, and the start
//! of a page is read alone, six bytes, to find the page that holds a position
//! ([`PageStore::page_holding`]). The file stays open while the book is.
//!
//! Format 8 gave the pages their tables (G5), the boxes of their cells and the lines that repeat
//! words, behind the links, so that a page without one is as it was.
//!
//! Format 7 gave the pages their links (G3), behind the references to notes, so that a page
//! without one is as it was.
//!
//! Format 6 gave the pages their references to notes (G1), behind the arena, so that a page
//! without one is as it was.
//!
//! Format 5 gave the words their size step, in bits of the place that no page reaches (a page
//! is at most 2047 pixels wide); format 4 kept them zero, so its pages are laid out again.
//!
//! Format 4 (page cache v2) replaced format 2: the arena with the words as spans (format 2 had
//! each word with its text, and gave each its own allocation), the index in the part ends
//! (format 2 found its records by walking the file, a seek per page), the parts, and a header
//! that names what the pages depend on field by field. Format 3, a file per part, was not
//! released: on a FAT card every file costs a cluster and a rename can lose clusters.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use paperust_doc::{Baseline, NoteId, SourcePos};
use paperust_fonts::Style;
use paperust_layout::{BlockStyle, LinkTarget, Page, PageCell, PageElement};

use crate::book::DoneParts;

const BLOCK_STYLES: [BlockStyle; 4] = [BlockStyle::Justified, BlockStyle::Left, BlockStyle::Center, BlockStyle::Right];
const FONT_STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];
const MAGIC: &[u8; 4] = b"PRPG";
/// Changes with the header, the records or the part ends.
pub const FORMAT_VERSION: u16 = 8;
/// The key, then slot A in the first sector of the file and slot B in the second.
const KEY_LEN: usize = 32;
const SLOT_LEN: usize = 16;
const SLOTS: [u64; 2] = [KEY_LEN as u64, 512];
const HEADER_LEN: u32 = 1024;
/// The kind and length, and the hash, before the rest of a record.
const RECORD_HEAD: u32 = 8;
const KIND_PAGE: u8 = 0;
const KIND_PART_END: u8 = 1;
/// The longest page record: a dozen times the longest page of the test books in the smallest
/// face (2.6 KB). A longer length is damage, and is not allocated.
const MAX_PAGE_LEN: u32 = 32 * 1024;
/// The length field of a record: three bytes.
const MAX_RECORD_LEN: u32 = 0x00ff_ffff;
/// Spine, anchors, first page, count of pages and the part end before, of a part end.
const PART_HEAD_LEN: u32 = 16;
/// An entry of the index: the offset of a record and the start of its page.
const INDEX_ENTRY_LEN: u32 = 4 + START_LEN as u32;
const ANCHOR_LEN: u32 = 12;
const START_LEN: usize = 6;
/// The start of the page and its two counts.
const PAGE_HEAD_LEN: usize = START_LEN + 4;
const LINE_LEN: usize = 8;
const IMAGE_LEN: usize = 11;
const WORD_LEN: usize = 4;
/// A reference to a note: its word, the spine and the id of the note.
const NOTE_LEN: usize = 12;
/// A run of the words of a link: its first and last word, the kind of its target, a spine or
/// the index of a URL, and an id.
const LINK_LEN: usize = 15;
/// The box of a cell of a table: its place, its size and its flags.
const CELL_LEN: usize = 9;
/// The flags of a box open at the top and at the bottom.
const CELL_OPEN_TOP: u8 = 1;
const CELL_OPEN_BOTTOM: u8 = 2;
/// The bytes of the URLs of a page, each URL kept once: a page of a list of references stays
/// well within [`MAX_PAGE_LEN`]. A URL past them is kept as an empty one (the link still leads
/// out of the book, its address unknown).
const MAX_PAGE_URL_BYTES: usize = 4096;
const LINK_ID: u8 = 0;
const LINK_START: u8 = 1;
const LINK_OUT: u8 = 2;
const KIND_LINE: u8 = 0;
const KIND_IMAGE: u8 = 1;
/// The longest text of a word: the low bits of its second field (a word is at most
/// [`paperust_doc::MAX_RUN_BYTES`] long).
const MAX_WORD_BYTES: usize = 0x0fff;
/// Where the baseline of a word is in its second field.
const BASELINE_SHIFT: u16 = 12;
const BASELINES: [Baseline; 3] = [Baseline::Normal, Baseline::Super, Baseline::Sub];
/// Bytes hashed, read and written at a time: on the stack.
const CHUNK: usize = 256;

/// The one error of damaged or unexpected page data.
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "damaged page cache")
}

/// Whether `error` is of damaged data, which a power loss can leave, rather than of the card.
fn damaged(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof)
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

/// 32-bit FNV-1a: the check of a record and of a slot.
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

/// What the pages of a book depend on, as the page file states it in its header: pages of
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
    /// A hash of the key, for the files that go with the pages ([`crate::note_index`]).
    pub fn fingerprint(&self) -> u64 {
        crate::library::fnv1a64(&self.bytes())
    }

    fn bytes(&self) -> [u8; KEY_LEN] {
        let mut key = [0; KEY_LEN];
        key[..4].copy_from_slice(MAGIC);
        key[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        key[6] = self.book_format;
        key[8..12].copy_from_slice(&self.layout.to_le_bytes());
        key[12..16].copy_from_slice(&self.parser.to_le_bytes());
        key[16..24].copy_from_slice(&self.settings.to_le_bytes());
        key[24..32].copy_from_slice(&self.source.to_le_bytes());
        key
    }
}

/// A commit slot: the parts laid out to their end, as far as the file holds them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Slot {
    /// The offset of the last part end, 0 without one.
    last: u32,
    pages: u32,
    parts: u16,
    sequence: u8,
    /// The book is laid out to its end: every part has ended.
    complete: bool,
}

impl Slot {
    fn bytes(&self) -> [u8; SLOT_LEN] {
        let mut slot = [0; SLOT_LEN];
        slot[..4].copy_from_slice(&self.last.to_le_bytes());
        slot[4..8].copy_from_slice(&self.pages.to_le_bytes());
        slot[8..10].copy_from_slice(&self.parts.to_le_bytes());
        slot[10] = self.sequence;
        slot[11] = u8::from(self.complete);
        let hash = check(&slot[..12]);
        slot[12..].copy_from_slice(&hash.to_le_bytes());
        slot
    }

    fn read(bytes: &[u8; SLOT_LEN]) -> Option<Self> {
        (u32_at(bytes, 12)? == check(&bytes[..12]) && bytes[11] <= 1).then(|| Self {
            last: u32_at(bytes, 0).unwrap_or(0),
            pages: u32_at(bytes, 4).unwrap_or(0),
            parts: u16_at(bytes, 8).unwrap_or(0),
            sequence: bytes[10],
            complete: bytes[11] == 1,
        })
    }

    /// Later than `other`, with sequence numbers that wrap: the two slots are a step apart.
    fn after(&self, other: &Self) -> bool {
        (self.sequence.wrapping_sub(other.sequence) as i8) > 0
    }
}

/// The pages of one part of the book.
#[derive(Debug, Clone, Copy)]
struct Part {
    /// The number of its first page in the book.
    first: u32,
    count: u32,
    /// The offset of its end, 0 while it is laid out.
    end: u32,
    spine: u16,
    anchors: u16,
}

impl Part {
    fn done(&self) -> bool {
        self.end != 0
    }
}

/// The kind and length of the record at `at`, which must end within `size`.
fn record_head(mut file: &File, at: u32, size: u32) -> io::Result<(u8, u32, u32)> {
    let mut head = [0; RECORD_HEAD as usize];
    file.seek(SeekFrom::Start(u64::from(at)))?;
    file.read_exact(&mut head)?;
    let field = u32_at(&head, 0).unwrap_or(0);
    let (kind, length) = ((field >> 24) as u8, field & MAX_RECORD_LEN);
    let fits = u64::from(at) + u64::from(RECORD_HEAD) + u64::from(length) <= u64::from(size);
    let sized = match kind {
        KIND_PAGE => (PAGE_HEAD_LEN as u32..=MAX_PAGE_LEN).contains(&length),
        KIND_PART_END => length >= PART_HEAD_LEN,
        _ => false,
    };
    if !fits || !sized {
        return Err(invalid());
    }
    Ok((kind, length, u32_at(&head, 4).unwrap_or(0)))
}

/// Whether the rest of the record at `at` hashes to its hash: read in pieces, never allocated.
fn record_holds(mut file: &File, at: u32, length: u32, hash: u32) -> io::Result<bool> {
    file.seek(SeekFrom::Start(u64::from(at) + u64::from(RECORD_HEAD)))?;
    let (mut left, mut sum, mut chunk) = (length as usize, FNV32_START, [0; CHUNK]);
    while left > 0 {
        let take = left.min(CHUNK);
        file.read_exact(&mut chunk[..take])?;
        sum = fnv32(sum, &chunk[..take]);
        left -= take;
    }
    Ok(sum == hash)
}

/// The parts `slot` commits, from the chain of their ends.
fn read_parts(file: &File, size: u32, slot: &Slot) -> io::Result<Vec<Part>> {
    let mut parts = Vec::new();
    parts.reserve_exact(usize::from(slot.parts));
    let mut at = slot.last;
    while at != 0 {
        if parts.len() == usize::from(slot.parts) || at < HEADER_LEN {
            return Err(invalid());
        }
        let (kind, length, hash) = record_head(file, at, size)?;
        if kind != KIND_PART_END || !record_holds(file, at, length, hash)? {
            return Err(invalid());
        }
        let mut head = [0; PART_HEAD_LEN as usize];
        let mut reader = file;
        reader.seek(SeekFrom::Start(u64::from(at + RECORD_HEAD)))?;
        reader.read_exact(&mut head)?;
        let field = |at| u32_at(&head, at).unwrap_or(0);
        let part = Part {
            spine: u16_at(&head, 0).unwrap_or(0),
            anchors: u16_at(&head, 2).unwrap_or(0),
            first: field(4),
            count: field(8),
            end: at,
        };
        let entries = u64::from(part.count) * u64::from(INDEX_ENTRY_LEN);
        let anchors = u64::from(part.anchors) * u64::from(ANCHOR_LEN);
        if part.count == 0 || u64::from(PART_HEAD_LEN) + entries + anchors != u64::from(length) {
            return Err(invalid());
        }
        parts.push(part);
        // The chain goes back in the file.
        let before = field(12);
        if before >= at {
            return Err(invalid());
        }
        at = before;
    }
    parts.reverse();
    // From the first page on, one after the other, a part to a file.
    let mut pages = 0u32;
    for (index, part) in parts.iter().enumerate() {
        let follows = index == 0 || part.spine > parts[index - 1].spine;
        if part.first != pages || !follows {
            return Err(invalid());
        }
        pages = pages.checked_add(part.count).ok_or_else(invalid)?;
    }
    if parts.len() != usize::from(slot.parts) || pages != slot.pages {
        return Err(invalid());
    }
    Ok(parts)
}

/// The pages of a book in its page file, with random access by page number.
pub struct PageStore {
    file: File,
    /// Where the next record goes: the end of the file.
    size: u32,
    /// The slot that holds, and which of the two it is.
    slot: Slot,
    slot_index: usize,
    parts: Vec<Part>,
    /// The offset of every record of each part still laid out: the parts at the end of
    /// `parts`, as parts end in order.
    growing: Vec<Vec<u32>>,
    /// Written since it was last synced.
    written: bool,
}

impl PageStore {
    /// Creates an empty page file for the pages `key` at `path`, over any file there, and its
    /// folder.
    pub fn create(path: &Path, key: PagesKey) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
        let slot = Slot::default();
        let mut sector = [0; CHUNK];
        sector[..KEY_LEN].copy_from_slice(&key.bytes());
        sector[KEY_LEN..KEY_LEN + SLOT_LEN].copy_from_slice(&slot.bytes());
        file.write_all(&sector)?;
        // Slot B, zero until the first commit, which does not hash.
        sector.fill(0);
        for _ in 1..HEADER_LEN as usize / CHUNK {
            file.write_all(&sector)?;
        }
        Ok(Self { file, size: HEADER_LEN, slot, slot_index: 0, parts: Vec::new(), growing: Vec::new(), written: true })
    }

    /// Opens the pages `key` laid out before at `path`: the parts the slot that holds commits,
    /// by the chain of their ends (those of the other slot when they do not read), then the
    /// pages after them, walked; what a power loss cut short is cut off. A file of another
    /// format or key, or whose committed parts do not read, is refused as invalid data.
    pub fn open(path: &Path, key: PagesKey) -> io::Result<Self> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let size = u32::try_from(file.metadata()?.len()).map_err(|_| invalid())?;
        if size < HEADER_LEN {
            return Err(invalid());
        }
        let mut head = [0; KEY_LEN];
        file.read_exact(&mut head)?;
        if head != key.bytes() {
            return Err(invalid());
        }
        let mut slots = [None; 2];
        for (slot, at) in slots.iter_mut().zip(SLOTS) {
            let mut bytes = [0; SLOT_LEN];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut bytes)?;
            *slot = Slot::read(&bytes);
        }
        // The later slot first.
        let order = match slots {
            [Some(a), Some(b)] if b.after(&a) => [1, 0],
            [None, _] => [1, 0],
            _ => [0, 1],
        };
        for slot_index in order {
            let Some(slot) = slots[slot_index] else { continue };
            let parts = match read_parts(&file, size, &slot) {
                Ok(parts) => parts,
                Err(error) if damaged(&error) => continue,
                Err(error) => return Err(error),
            };
            let mut store = Self { file, size, slot, slot_index, parts, growing: Vec::new(), written: false };
            store.walk()?;
            return Ok(store);
        }
        // A slot is written whole before any page: a torn header is no cache.
        Err(invalid())
    }

    /// The pages after the parts that ended: walked by the lengths of their records from the
    /// end of the last page of the last part that ended and counted, then verified from the
    /// last one back; what does not hold is cut off, with the part ends after the last page that
    /// no slot commits. A book laid out to its end has nothing after its last part end.
    fn walk(&mut self) -> io::Result<()> {
        let committed = match self.slot.last {
            0 => HEADER_LEN,
            last => last + RECORD_HEAD + record_head(&self.file, last, self.size)?.1,
        };
        let mut at = match self.parts.last() {
            _ if self.slot.complete => committed,
            None => HEADER_LEN,
            Some(last) => {
                let (record, _) = self.entry(last, last.count - 1)?;
                record + RECORD_HEAD + record_head(&self.file, record, self.size)?.1
            }
        };
        while !self.slot.complete {
            let (kind, length, _) = match record_head(&self.file, at, self.size) {
                Ok(head) => head,
                Err(error) if damaged(&error) => break,
                Err(error) => return Err(error),
            };
            if kind == KIND_PAGE {
                let mut bytes = [0; 2];
                (&self.file).read_exact(&mut bytes)?;
                // A page of a part that ended, or of a file before: not a page of this book.
                if self.new_part(u16::from_le_bytes(bytes)).is_err() {
                    break;
                }
                self.add_page(u16::from_le_bytes(bytes), at)?;
            }
            at += RECORD_HEAD + length;
        }
        // The last pages back to one that holds: what a power loss left half written. The file
        // ends with that page or with the committed part end, whichever is later.
        let mut end = committed;
        while let Some(record) = self.growing.last().and_then(|offsets| offsets.last()).copied() {
            let (_, length, hash) = record_head(&self.file, record, self.size)?;
            if record_holds(&self.file, record, length, hash)? {
                end = end.max(record + RECORD_HEAD + length);
                break;
            }
            // A page synced before the last commit is damage, not a power loss.
            if record < committed {
                return Err(invalid());
            }
            self.pop_page();
        }
        if end < self.size {
            self.file.set_len(u64::from(end))?;
            self.file.sync_all()?;
            self.size = end;
        }
        Ok(())
    }

    /// Whether a page of the file `spine` starts a part after the last one: otherwise it is of
    /// the last part, which is still laid out. A page of a part that ended or of a file before
    /// is invalid, as is any page of a book laid out to its end.
    fn new_part(&self, spine: u16) -> io::Result<bool> {
        match self.parts.last() {
            _ if self.slot.complete => Err(invalid()),
            None => Ok(true),
            Some(last) if last.spine == spine && !last.done() => Ok(false),
            Some(last) if spine > last.spine => Ok(true),
            Some(_) => Err(invalid()),
        }
    }

    /// Counts the page whose record is at `record` in the part of `spine` ([`Self::new_part`]).
    fn add_page(&mut self, spine: u16, record: u32) -> io::Result<()> {
        if self.new_part(spine)? {
            let first = u32::try_from(self.len()).map_err(|_| invalid())?;
            // A book of hundreds of documents: grow by a quarter, not double.
            if self.parts.len() == self.parts.capacity() {
                self.parts.reserve_exact(self.parts.len() / 4 + 4);
            }
            self.parts.push(Part { first, count: 0, end: 0, spine, anchors: 0 });
            // Mostly one part is laid out at a time.
            self.growing.reserve_exact(1);
            self.growing.push(Vec::new());
        }
        if let (Some(part), Some(offsets)) = (self.parts.last_mut(), self.growing.last_mut()) {
            part.count += 1;
            offsets.push(record);
        }
        Ok(())
    }

    /// Forgets the last page, which is of a part still laid out, and its part with it if it was
    /// the only one.
    fn pop_page(&mut self) {
        if let (Some(part), Some(offsets)) = (self.parts.last_mut(), self.growing.last_mut()) {
            offsets.pop();
            part.count -= 1;
            if offsets.is_empty() {
                self.parts.pop();
                self.growing.pop();
            }
        }
    }

    pub fn len(&self) -> usize {
        self.parts.last().map_or(0, |part| (part.first + part.count) as usize)
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Where a layout that stopped goes on: at the file of the source after the last part that
    /// ended, on the page after it, with the pages of the parts after it (laid out, but not to
    /// their end) to skip. `None` without such a part: the layout starts at the first page.
    pub fn resume(&self) -> Option<(u16, u32, usize)> {
        let done = self.parts.iter().take_while(|part| part.done()).last()?;
        let first = done.first + done.count;
        Some((done.spine.checked_add(1)?, first, self.len() - first as usize))
    }

    /// The parts that ended, as the chapters of the table of contents need them when the layout
    /// resumes after them ([`PageStore::resume`]): their first pages, and the anchors of those
    /// that have any.
    pub fn done_parts(&self) -> io::Result<DoneParts> {
        let done = &self.parts[..self.parts.len() - self.growing.len()];
        let mut parts = DoneParts::default();
        parts.starts.reserve_exact(done.len());
        parts.anchors.reserve_exact(done.iter().map(|part| usize::from(part.anchors)).sum());
        for part in done {
            parts.starts.push((part.spine, part.first));
            if part.anchors == 0 {
                continue;
            }
            let entries = u64::from(part.count) * u64::from(INDEX_ENTRY_LEN);
            let at = u64::from(part.end + RECORD_HEAD + PART_HEAD_LEN) + entries;
            (&self.file).seek(SeekFrom::Start(at))?;
            let mut chunk = [0; ANCHOR_LEN as usize * 20];
            let mut left = usize::from(part.anchors);
            while left > 0 {
                let take = left.min(20);
                let bytes = &mut chunk[..take * ANCHOR_LEN as usize];
                (&self.file).read_exact(bytes)?;
                for anchor in bytes.as_chunks::<{ ANCHOR_LEN as usize }>().0 {
                    let id = u64::from_le_bytes(*anchor.first_chunk().unwrap_or(&[0; 8]));
                    let page = u32::from_le_bytes([anchor[8], anchor[9], anchor[10], anchor[11]]);
                    parts.anchors.push((part.spine, id, part.first.saturating_add(page)));
                }
                left -= take;
            }
        }
        Ok(parts)
    }

    /// Whether the book is laid out to its end: the commit of its last part says so
    /// ([`PageStore::finish`] with `all`).
    pub fn is_finished(&self) -> bool {
        self.slot.complete
    }

    /// The part of the page `index`, and the number of the page in it.
    fn locate(&self, index: usize) -> io::Result<(usize, u32)> {
        let part =
            self.parts.partition_point(|part| part.first as usize <= index).checked_sub(1).ok_or_else(not_found)?;
        let page = (index - self.parts[part].first as usize) as u32;
        if page >= self.parts[part].count {
            return Err(not_found());
        }
        Ok((part, page))
    }

    /// The offsets of the records of a part still laid out.
    fn offsets(&self, part: usize) -> Option<&[u32]> {
        let growing = part.checked_sub(self.parts.len() - self.growing.len())?;
        self.growing.get(growing).map(Vec::as_slice)
    }

    /// The entry of a page in the index of a part that ended: the offset of its record and its
    /// start.
    fn entry(&self, part: &Part, page: u32) -> io::Result<(u32, SourcePos)> {
        let mut entry = [0; INDEX_ENTRY_LEN as usize];
        let at = u64::from(part.end + RECORD_HEAD + PART_HEAD_LEN) + u64::from(page) * u64::from(INDEX_ENTRY_LEN);
        (&self.file).seek(SeekFrom::Start(at))?;
        (&self.file).read_exact(&mut entry)?;
        let record = u32_at(&entry, 0).unwrap_or(0);
        if record < HEADER_LEN || record >= part.end {
            return Err(invalid());
        }
        Ok((record, start_at(&entry, 4).unwrap_or_default()))
    }

    /// The offset of the record of a page.
    fn record(&self, part: usize, page: u32) -> io::Result<u32> {
        match self.offsets(part) {
            Some(offsets) => offsets.get(page as usize).copied().ok_or_else(not_found),
            None => Ok(self.entry(&self.parts[part], page)?.0),
        }
    }

    /// Where the page `index` starts in the source ([`Page::start`]): from the index of its part,
    /// or from its record.
    pub fn start(&self, index: usize) -> io::Result<SourcePos> {
        let (part, page) = self.locate(index)?;
        let Some(offsets) = self.offsets(part) else {
            return Ok(self.entry(&self.parts[part], page)?.1);
        };
        let record = offsets.get(page as usize).copied().ok_or_else(not_found)?;
        let mut bytes = [0; START_LEN];
        (&self.file).seek(SeekFrom::Start(u64::from(record + RECORD_HEAD)))?;
        (&self.file).read_exact(&mut bytes)?;
        start_at(&bytes, 0).ok_or_else(not_found)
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
        let record = self.record(part, number)?;
        let (kind, length, hash) = record_head(&self.file, record, self.size)?;
        if kind != KIND_PAGE {
            return Err(invalid());
        }
        page.bytes.clear();
        // A length the card does not hold memory for is of damage too.
        page.bytes.try_reserve_exact(length as usize).map_err(|_| invalid())?;
        page.bytes.resize(length as usize, 0);
        (&self.file).read_exact(&mut page.bytes)?;
        if check(&page.bytes) != hash {
            return Err(invalid());
        }
        page.parse()
    }

    /// Appends a page. A page of a later file of the source starts a new part; the part before
    /// it waits for its end ([`PageStore::finish`]).
    pub fn append(&mut self, page: &Page) -> io::Result<()> {
        let at = self.size;
        // Checked before anything is written: a page that cannot follow, or a file too long.
        self.new_part(page.start.spine)?;
        let (length, hash) = measure(page)?;
        let size = at.checked_add(RECORD_HEAD + length).ok_or_else(invalid)?;
        self.written = true;
        self.file.seek(SeekFrom::Start(u64::from(at)))?;
        write_measured(page, length, hash, &mut self.file)?;
        self.add_page(page.start.spine, at)?;
        self.size = size;
        Ok(())
    }

    /// Makes the appended pages durable. A FAT file that stays open keeps its size in memory:
    /// without this, pages appended since the last sync are lost when the device sleeps or
    /// loses power.
    pub fn sync(&mut self) -> io::Result<()> {
        if self.written {
            self.file.sync_all()?;
            self.written = false;
        }
        Ok(())
    }

    /// Ends every part that is laid out to its end, which is every part still laid out but the
    /// last, and the last too with `all` (the book is laid out to its end): appends the end of
    /// each, syncs, and commits them in the slot that does not hold. `anchors` gives the anchors
    /// of a part by its spine: the [`crate::book::anchor_id`] of each and its page in the book.
    pub fn finish(&mut self, all: bool, anchors: &mut dyn FnMut(u16) -> Vec<(u64, u32)>) -> io::Result<()> {
        let ending = self.growing.len() - usize::from(!all && !self.growing.is_empty());
        if ending == 0 && (!all || self.slot.complete) {
            return Ok(());
        }
        for _ in 0..ending {
            let index = self.parts.len() - self.growing.len();
            let part = self.parts[index];
            // Kept by the page in the part.
            let mut anchors = anchors(part.spine);
            anchors.truncate(usize::from(u16::MAX));
            for (_, page) in &mut anchors {
                *page = page.saturating_sub(part.first).min(part.count.saturating_sub(1));
            }
            let before = index.checked_sub(1).map_or(0, |before| self.parts[before].end);
            let end = self.write_part_end(&part, before, &anchors)?;
            self.parts[index].end = end;
            self.parts[index].anchors = anchors.len() as u16;
            self.growing.remove(0);
        }
        self.file.sync_all()?;
        let done = &self.parts[..self.parts.len() - self.growing.len()];
        let last = done.last().map_or(0, |part| part.end);
        let pages = done.last().map_or(0, |part| part.first + part.count);
        let parts = u16::try_from(done.len()).map_err(|_| invalid())?;
        let sequence = self.slot.sequence.wrapping_add(1);
        let slot = Slot { last, pages, parts, sequence, complete: all };
        let slot_index = 1 - self.slot_index;
        self.file.seek(SeekFrom::Start(SLOTS[slot_index]))?;
        self.file.write_all(&slot.bytes())?;
        self.file.sync_all()?;
        (self.slot, self.slot_index, self.written) = (slot, slot_index, false);
        Ok(())
    }

    /// Appends the end of `part`, the first part still laid out, after the part end `before`:
    /// its head, its index from the starts of its records, and its anchors. The record head goes
    /// last as its hash is known only then; what makes the part end count is the slot.
    fn write_part_end(&mut self, part: &Part, before: u32, anchors: &[(u64, u32)]) -> io::Result<u32> {
        let at = self.size;
        let entries = u64::from(part.count) * u64::from(INDEX_ENTRY_LEN);
        let length = u64::from(PART_HEAD_LEN) + entries + anchors.len() as u64 * u64::from(ANCHOR_LEN);
        let length = u32::try_from(length).ok().filter(|length| *length <= MAX_RECORD_LEN).ok_or_else(invalid)?;
        let end = at.checked_add(RECORD_HEAD + length).ok_or_else(invalid)?;
        let mut position = u64::from(at + RECORD_HEAD);
        let mut hash = FNV32_START;
        let mut chunk = [0; CHUNK];
        let mut filled = 0;
        let mut put = |file: &mut File, bytes: &[u8], filled: &mut usize, last: bool| -> io::Result<()> {
            if *filled + bytes.len() > CHUNK || last {
                hash = fnv32(hash, &chunk[..*filled]);
                file.seek(SeekFrom::Start(position))?;
                file.write_all(&chunk[..*filled])?;
                position += *filled as u64;
                *filled = 0;
            }
            chunk[*filled..*filled + bytes.len()].copy_from_slice(bytes);
            *filled += bytes.len();
            Ok(())
        };
        let mut head = [0; PART_HEAD_LEN as usize];
        head[..2].copy_from_slice(&part.spine.to_le_bytes());
        head[2..4].copy_from_slice(&(anchors.len() as u16).to_le_bytes());
        head[4..8].copy_from_slice(&part.first.to_le_bytes());
        head[8..12].copy_from_slice(&part.count.to_le_bytes());
        head[12..16].copy_from_slice(&before.to_le_bytes());
        put(&mut self.file, &head, &mut filled, false)?;
        for &record in self.growing.first().map(Vec::as_slice).unwrap_or_default() {
            let mut entry = [0; INDEX_ENTRY_LEN as usize];
            entry[..4].copy_from_slice(&record.to_le_bytes());
            self.file.seek(SeekFrom::Start(u64::from(record + RECORD_HEAD)))?;
            self.file.read_exact(&mut entry[4..])?;
            put(&mut self.file, &entry, &mut filled, false)?;
        }
        for (id, page) in anchors {
            let mut anchor = [0; ANCHOR_LEN as usize];
            anchor[..8].copy_from_slice(&id.to_le_bytes());
            anchor[8..].copy_from_slice(&page.to_le_bytes());
            put(&mut self.file, &anchor, &mut filled, false)?;
        }
        put(&mut self.file, &[], &mut filled, true)?;
        let mut record_head = [0; RECORD_HEAD as usize];
        record_head[..4].copy_from_slice(&(u32::from(KIND_PART_END) << 24 | length).to_le_bytes());
        record_head[4..].copy_from_slice(&hash.to_le_bytes());
        self.file.seek(SeekFrom::Start(u64::from(at)))?;
        self.file.write_all(&record_head)?;
        self.written = true;
        self.size = end;
        Ok(at)
    }
}

fn emit(page: &Page, put: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let count = |len: usize| u16::try_from(len).map_err(|_| invalid());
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
                return Err(invalid());
            }
            let style = FONT_STYLES.iter().position(|style| *style == word.style).unwrap_or(0) as u16;
            let size = (u16::from(word.size.clamp(-8, 7) as u8) & 0xF) << SIZE_SHIFT;
            let [x0, x1] = (word.x.min(X_MASK) | size | if word.rtl { RTL_BIT } else { 0 }).to_le_bytes();
            let baseline = BASELINES.iter().position(|baseline| *baseline == word.baseline).unwrap_or(0) as u16;
            let [l0, l1] = (style << 14 | baseline << BASELINE_SHIFT | word.text.len() as u16).to_le_bytes();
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
    let table = !page.cells.is_empty() || !page.repeats.is_empty();
    if !page.notes.is_empty() || !page.links.is_empty() || table {
        put(&count(page.notes.len())?.to_le_bytes())?;
        // A reference names a word of the page: the words of the lines before its line count.
        // The references come in the order of the lines.
        let mut words = WordsBefore::default();
        for note in &page.notes {
            let first = words.of_line(page, note.line)?;
            put(&count(first + usize::from(note.word))?.to_le_bytes())?;
            put(&note.note.spine.to_le_bytes())?;
            put(&note.note.id.to_le_bytes())?;
        }
    }
    if page.links.is_empty() && table {
        put(&0u16.to_le_bytes())?;
    }
    if !page.links.is_empty() {
        put(&count(page.links.len())?.to_le_bytes())?;
        // The URLs of the page, each once, within `MAX_PAGE_URL_BYTES`.
        let (mut urls, mut url_bytes) = (Vec::new(), 0);
        let mut words = WordsBefore::default();
        let mut last_before = None;
        for link in &page.links {
            let first = words.of_line(page, link.line)?;
            let (run_first, run_last) = (first + usize::from(link.first), first + usize::from(link.last));
            // The runs come in the order of the words, one after the other.
            if link.first > link.last || last_before.is_some_and(|before| run_first <= before) {
                return Err(invalid());
            }
            last_before = Some(run_last);
            put(&count(run_first)?.to_le_bytes())?;
            put(&count(run_last)?.to_le_bytes())?;
            let (kind, field, id) = match &link.target {
                LinkTarget::Internal(note) => (LINK_ID, note.spine, note.id),
                LinkTarget::Start(spine) => (LINK_START, *spine, 0),
                LinkTarget::External(url) => (LINK_OUT, url_index(&mut urls, &mut url_bytes, url)?, 0),
            };
            put(&[kind])?;
            put(&field.to_le_bytes())?;
            put(&id.to_le_bytes())?;
        }
        put(&count(urls.len())?.to_le_bytes())?;
        let mut end = 0;
        for url in &urls {
            end += url.len();
            put(&count(end)?.to_le_bytes())?;
        }
        for url in &urls {
            put(url.as_bytes())?;
        }
    }
    if table {
        put(&count(page.cells.len())?.to_le_bytes())?;
        for cell in &page.cells {
            let ([x, y], [w, h]) =
                ([cell.x, cell.y].map(i16::to_le_bytes), [cell.width, cell.height].map(u16::to_le_bytes));
            let flags =
                if cell.open_top { CELL_OPEN_TOP } else { 0 } | if cell.open_bottom { CELL_OPEN_BOTTOM } else { 0 };
            put(&[x[0], x[1], y[0], y[1], w[0], w[1], h[0], h[1], flags])?;
        }
        put(&count(page.repeats.len())?.to_le_bytes())?;
        // Lines of the page, going up.
        if page.repeats.windows(2).any(|pair| pair[0] >= pair[1])
            || page.repeats.last().is_some_and(|last| usize::from(*last) >= page.elements.len())
        {
            return Err(invalid());
        }
        for line in &page.repeats {
            put(&line.to_le_bytes())?;
        }
    }
    Ok(())
}

/// The index of `url` among the URLs of a page, added if it is new, as an empty URL past
/// [`MAX_PAGE_URL_BYTES`] of them.
fn url_index<'a>(urls: &mut Vec<&'a str>, bytes: &mut usize, url: &'a str) -> io::Result<u16> {
    let url = if urls.contains(&url) || *bytes + url.len() <= MAX_PAGE_URL_BYTES { url } else { "" };
    let index = match urls.iter().position(|known| *known == url) {
        Some(index) => index,
        None => {
            *bytes += url.len();
            urls.push(url);
            urls.len() - 1
        }
    };
    u16::try_from(index).map_err(|_| invalid())
}

/// The words of the lines of a page before a line, counted line after line in their order.
#[derive(Default)]
struct WordsBefore {
    line: usize,
    words: usize,
}

impl WordsBefore {
    /// The words before the line `line`, at or after the line before.
    fn of_line(&mut self, page: &Page, line: u16) -> io::Result<usize> {
        for element in page.elements.get(self.line..usize::from(line)).ok_or_else(invalid)? {
            if let PageElement::Line { line, .. } = element {
                self.words += line.words.len();
            }
        }
        self.line = usize::from(line);
        Ok(self.words)
    }
}

/// The length and the hash of the record of a page, without building it in memory.
fn measure(page: &Page) -> io::Result<(u32, u32)> {
    let (mut length, mut hash) = (0usize, FNV32_START);
    emit(page, &mut |bytes| {
        length += bytes.len();
        hash = fnv32(hash, bytes);
        Ok(())
    })?;
    let length = u32::try_from(length).ok().filter(|length| *length <= MAX_PAGE_LEN).ok_or_else(invalid)?;
    Ok((length, hash))
}

/// Writes the record of a page to `out`, its length and hash first ([`measure`]), through a
/// small buffer on the stack.
fn write_measured(page: &Page, length: u32, hash: u32, out: &mut dyn Write) -> io::Result<()> {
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
    out.write_all(&buffer[..filled])
}

/// The record of a page in memory, as [`PageStore::append`] writes it.
#[cfg(test)]
fn encode(page: &Page, out: &mut Vec<u8>) -> io::Result<()> {
    out.clear();
    let (length, hash) = measure(page)?;
    write_measured(page, length, hash, out)
}

/// Reads a page file made of `data` as the reader reads its cache, for the fuzz target
/// `book_pages`: a damaged file (a card pulled, a bad sector) must be an error, never a panic, a
/// hang or a large allocation. The first byte chooses the file: bit 4 the rest as one page
/// record; otherwise a page file with a header, and with bit 3 parts of every kind, two ended
/// (bit 5: all), then the rest appended (bit 0) or written over it at the offset its first two
/// bytes give; bit 2 sets the hashes of the records right and bit 1 those of the slots, so that
/// the input reaches the parsers behind them.
#[doc(hidden)]
pub fn read_page_files(dir: &Path, data: &[u8]) {
    let Some((&mode, rest)) = data.split_first() else { return };
    if mode & 16 != 0 {
        let mut page = PageBuf { bytes: rest.to_vec(), ..PageBuf::default() };
        if page.parse().is_ok() {
            let view = page.view();
            let _ = (view.elements().count(), view.words().map(|word| word.text.len()).sum::<usize>());
            let _ = view.links().map(|run| run.last).max();
            let _ = (view.cells().map(|cell| cell.height).max(), view.repeats().max());
        }
        return;
    }
    let key = PagesKey { book_format: 5, layout: 1, parser: 1, settings: 2, source: 3 };
    let path = dir.join("pages.bin");
    let _ = std::fs::create_dir_all(dir);
    let Ok(mut store) = PageStore::create(&path, key) else { return };
    if mode & 8 != 0 {
        let word = |text: &str, x| paperust_layout::LineWord {
            text: text.as_bytes().to_vec(),
            x,
            style: Style::Bold,
            rtl: false,
            size: 1,
            baseline: Baseline::Super,
        };
        for spine in [0, 0, 2, 3, 3] {
            let elements = vec![
                PageElement::Line {
                    line: paperust_layout::TextLine {
                        words: vec![word("слово", 3), word("w", 40)],
                        style: BlockStyle::Center,
                    },
                    x: 1,
                    y: 2,
                },
                PageElement::Image { x: 4, y: 5, width: 6, height: 7, path: "images/0.bmp".into() },
            ];
            let notes = vec![paperust_layout::PageNote { line: 0, word: 1, note: NoteId { spine, id: 5 } }];
            let links = vec![paperust_layout::PageLink {
                line: 0,
                first: 0,
                last: 1,
                target: paperust_layout::LinkTarget::External("https://example.org".into()),
            }];
            // Every other page with a table.
            let (cells, repeats) = match spine % 2 {
                0 => (vec![PageCell { x: 1, y: 2, width: 30, height: 40, open_top: true, open_bottom: true }], vec![0]),
                _ => (Vec::new(), Vec::new()),
            };
            let page = Page { elements, start: SourcePos { spine, byte: 9 }, notes, links, cells, repeats };
            if store.append(&page).is_err() {
                return;
            }
        }
        if store.finish(mode & 32 != 0, &mut |_| vec![(1, 2)]).is_err() {
            return;
        }
    }
    drop(store);
    let Ok(mut bytes) = std::fs::read(&path) else { return };
    if mode & 1 != 0 {
        bytes.extend(rest);
    } else if let Some((at, over)) = rest.split_first_chunk::<2>() {
        let at = usize::from(u16::from_le_bytes(*at)) % (bytes.len() + 1);
        let end = (at + over.len()).min(bytes.len());
        bytes.splice(at..end, over.iter().copied());
    }
    if mode & 4 != 0 {
        let mut at = HEADER_LEN as usize;
        while let Some(field) = u32_at(&bytes, at) {
            let payload = at + RECORD_HEAD as usize;
            let Some(record) = bytes.get(payload..payload + (field & MAX_RECORD_LEN) as usize) else { break };
            let hash = check(record);
            bytes[at + 4..payload].copy_from_slice(&hash.to_le_bytes());
            at = payload + (field & MAX_RECORD_LEN) as usize;
        }
    }
    if mode & 2 != 0 {
        for at in SLOTS.map(|at| at as usize) {
            if let Some(slot) = bytes.get(at..at + 12) {
                let hash = check(slot);
                bytes[at + 12..at + 16].copy_from_slice(&hash.to_le_bytes());
            }
        }
    }
    if std::fs::write(&path, &bytes).is_err() {
        return;
    }
    let Ok(mut store) = PageStore::open(&path, key) else { return };
    let mut page = PageBuf::default();
    for index in 0..store.len().min(1000) {
        if store.load(index, &mut page).is_ok() {
            let _ = page.view().words().count();
        }
        let _ = store.start(index);
    }
    let _ = store.page_holding(SourcePos { spine: 1, byte: 100 });
    let _ = (store.resume(), store.done_parts(), store.is_finished());
    let _ = store.append(&Page { start: SourcePos { spine: 9, byte: 0 }, ..Page::default() });
    let _ = store.finish(true, &mut |_| vec![(3, 0)]);
}

/// A page read from the store: the bytes of its record, checked, kept to be read again.
#[derive(Debug, Default)]
pub struct PageBuf {
    bytes: Vec<u8>,
    /// Where the words, their texts, the paths of the pictures, the references to notes and the
    /// links start.
    words_at: usize,
    arena_at: usize,
    paths_at: usize,
    notes_at: usize,
    links_at: usize,
    /// Where the boxes of the cells start, and the lines that repeat words; the length of the
    /// record for a page without a table.
    cells_at: usize,
    repeats_at: usize,
}

impl PageBuf {
    /// Checks the record: its counts, the kinds and styles, that the texts and paths fill the
    /// arena exactly and that the paths are UTF-8.
    fn parse(&mut self) -> io::Result<()> {
        let truncated = invalid;
        let bytes = &self.bytes;
        let (elements, words) = (u16_at(bytes, 6).ok_or_else(truncated)?, u16_at(bytes, 8).ok_or_else(truncated)?);
        let (mut at, mut line_words, mut path_bytes) = (PAGE_HEAD_LEN, 0usize, 0usize);
        for _ in 0..elements {
            match bytes.get(at) {
                Some(&KIND_LINE) => {
                    let line = bytes.get(at..at + LINE_LEN).ok_or_else(truncated)?;
                    if usize::from(line[5]) >= BLOCK_STYLES.len() {
                        return Err(invalid());
                    }
                    line_words += usize::from(u16_at(line, 6).unwrap_or(0));
                    at += LINE_LEN;
                }
                Some(&KIND_IMAGE) => {
                    let image = bytes.get(at..at + IMAGE_LEN).ok_or_else(truncated)?;
                    path_bytes += usize::from(u16_at(image, 9).unwrap_or(0));
                    at += IMAGE_LEN;
                }
                Some(_) => return Err(invalid()),
                None => return Err(truncated()),
            }
        }
        if line_words != usize::from(words) {
            return Err(invalid());
        }
        let arena_at = at + WORD_LEN * usize::from(words);
        let table = bytes.get(at..arena_at).ok_or_else(truncated)?;
        let text: usize = table.as_chunks::<WORD_LEN>().0.iter().map(word_length).sum();
        let notes_at = arena_at + text + path_bytes;
        let mut links_at = notes_at;
        if bytes.len() != notes_at {
            // The references to notes, each to a word of the page.
            let count = u16_at(bytes, notes_at).ok_or_else(truncated)?;
            links_at = notes_at + 2 + NOTE_LEN * usize::from(count);
            let notes = bytes.get(notes_at + 2..links_at).ok_or_else(truncated)?;
            if notes.as_chunks::<NOTE_LEN>().0.iter().any(|note| u16::from_le_bytes([note[0], note[1]]) >= words) {
                return Err(invalid());
            }
            if count == 0 && bytes.len() == links_at {
                return Err(invalid());
            }
        }
        let mut cells_at = bytes.len();
        if bytes.len() > links_at {
            // The links, each over words of the page, and their URLs; or none, and a table.
            let count = u16_at(bytes, links_at).ok_or_else(truncated)?;
            cells_at = if count == 0 { links_at + 2 } else { Self::parse_links(bytes, links_at, count, words)? };
            if count == 0 && cells_at == bytes.len() {
                return Err(invalid());
            }
        }
        let mut repeats_at = bytes.len();
        if bytes.len() > cells_at {
            // The boxes of the cells, then the lines that repeat words, going up, and nothing
            // after them.
            let count = u16_at(bytes, cells_at).ok_or_else(truncated)?;
            repeats_at = cells_at + 2 + CELL_LEN * usize::from(count);
            let cells = bytes.get(cells_at + 2..repeats_at).ok_or_else(truncated)?;
            if cells.as_chunks::<CELL_LEN>().0.iter().any(|cell| cell[8] & !(CELL_OPEN_TOP | CELL_OPEN_BOTTOM) != 0) {
                return Err(invalid());
            }
            let repeats = usize::from(u16_at(bytes, repeats_at).ok_or_else(truncated)?);
            let lines = bytes.get(repeats_at + 2..).ok_or_else(truncated)?;
            if lines.len() != 2 * repeats || (count == 0 && repeats == 0) {
                return Err(invalid());
            }
            let mut next = 0u32;
            for line in lines.as_chunks::<2>().0 {
                let line = u16::from_le_bytes(*line);
                if u32::from(line) < next || line >= elements {
                    return Err(invalid());
                }
                next = u32::from(line) + 1;
            }
        }
        (self.words_at, self.arena_at, self.paths_at) = (at, arena_at, arena_at + text);
        (self.notes_at, self.links_at) = (notes_at, links_at);
        (self.cells_at, self.repeats_at) = (cells_at, repeats_at);
        // The elements end early only at a path that is not UTF-8.
        if self.view().elements().count() != usize::from(elements) {
            return Err(invalid());
        }
        Ok(())
    }

    /// Checks the `count` links at `links_at` of a page of `words` words, and their URLs.
    /// Returns where they end.
    fn parse_links(bytes: &[u8], links_at: usize, count: u16, words: u16) -> io::Result<usize> {
        let truncated = invalid;
        let urls_at = links_at + 2 + LINK_LEN * usize::from(count);
        let links = bytes.get(links_at + 2..urls_at).ok_or_else(truncated)?;
        // The URLs: their count, where each ends, then their bytes.
        let url_count = usize::from(u16_at(bytes, urls_at).ok_or_else(truncated)?);
        let ends_at = urls_at + 2;
        let texts_at = ends_at + 2 * url_count;
        let ends = bytes.get(ends_at..texts_at).ok_or_else(truncated)?;
        let texts = bytes.get(texts_at..).ok_or_else(truncated)?;
        let mut start = 0;
        for end in ends.as_chunks::<2>().0 {
            let end = usize::from(u16::from_le_bytes(*end));
            let url = texts.get(start..end).ok_or_else(invalid)?;
            if std::str::from_utf8(url).is_err() {
                return Err(invalid());
            }
            start = end;
        }
        let mut next = 0u32;
        for link in links.as_chunks::<LINK_LEN>().0 {
            let ([first, last, field], kind) =
                ([0, 2, 5].map(|at| u16::from_le_bytes([link[at], link[at + 1]])), link[4]);
            // Each run over words of the page, after the run before it.
            if u32::from(first) < next || first > last || last >= words || kind > LINK_OUT {
                return Err(invalid());
            }
            if kind == LINK_OUT && usize::from(field) >= url_count {
                return Err(invalid());
            }
            next = u32::from(last) + 1;
        }
        Ok(texts_at + start)
    }

    /// The page as it is read.
    pub fn view(&self) -> PageView<'_> {
        PageView {
            bytes: &self.bytes,
            words_at: self.words_at,
            arena_at: self.arena_at,
            paths_at: self.paths_at,
            notes_at: self.notes_at,
            links_at: self.links_at,
            cells_at: self.cells_at,
            repeats_at: self.repeats_at,
        }
    }

    /// A page of the layout as the store would read it, without the store: a page of a note.
    pub fn from_page(page: &Page) -> io::Result<Self> {
        let mut bytes = Vec::new();
        emit(page, &mut |piece| {
            bytes.extend_from_slice(piece);
            Ok(())
        })?;
        let mut buf = Self { bytes, ..Self::default() };
        buf.parse()?;
        Ok(buf)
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
    notes_at: usize,
    links_at: usize,
    cells_at: usize,
    repeats_at: usize,
}

/// Where a link of a page leads, read from the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// The element of an id in a file of the book.
    Internal(NoteId),
    /// The start of a file of the book.
    Start(u16),
    /// Out of the book: its URL.
    External(&'a str),
}

impl Target<'_> {
    /// The target as the layout gives it.
    pub fn to_link_target(self) -> LinkTarget {
        match self {
            Self::Internal(note) => LinkTarget::Internal(note),
            Self::Start(spine) => LinkTarget::Start(spine),
            Self::External(url) => LinkTarget::External(url.into()),
        }
    }
}

/// A run of the words of a link on a line of a page: its first and last word among the words of
/// the page, and where it leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkRun<'a> {
    pub first: u16,
    pub last: u16,
    pub target: Target<'a>,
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

    /// The links of the page, run by run in the order of the lines and their words.
    pub fn links(&self) -> impl Iterator<Item = LinkRun<'a>> + use<'a> {
        let bytes = self.bytes;
        let count = u16_at(bytes, self.links_at).map_or(0, usize::from);
        let urls_at = self.links_at + 2 + LINK_LEN * count;
        let links = bytes.get(self.links_at + 2..urls_at).unwrap_or_default();
        let url_count = u16_at(bytes, urls_at).map_or(0, usize::from);
        let texts_at = urls_at + 2 + 2 * url_count;
        // Checked by `PageBuf::parse`: the ends go up, the URLs are UTF-8 and fill the rest.
        let url = move |index: usize| {
            let end_of = |index: usize| u16_at(bytes, urls_at + 2 + 2 * index).map_or(0, usize::from);
            let start = if index == 0 { 0 } else { end_of(index - 1) };
            bytes.get(texts_at + start..texts_at + end_of(index)).and_then(|url| std::str::from_utf8(url).ok())
        };
        links.as_chunks::<LINK_LEN>().0.iter().map(move |link| {
            let field = |at: usize| u16::from_le_bytes([link[at], link[at + 1]]);
            let mut id = [0; 8];
            id.copy_from_slice(&link[7..15]);
            let target = match link[4] {
                LINK_ID => Target::Internal(NoteId { spine: field(5), id: u64::from_le_bytes(id) }),
                LINK_START => Target::Start(field(5)),
                _ => Target::External(url(usize::from(field(5))).unwrap_or_default()),
            };
            LinkRun { first: field(0), last: field(2), target }
        })
    }

    /// The references to notes of the page: the index of each word among the words of the page,
    /// and its note, in the order of the words (as the layout gives them).
    pub fn notes(&self) -> impl Iterator<Item = (u16, NoteId)> + use<'a> {
        let notes = self.bytes.get(self.notes_at + 2..self.links_at).unwrap_or_default();
        notes.as_chunks::<NOTE_LEN>().0.iter().map(|note| {
            let [w0, w1, s0, s1, id @ ..] = *note;
            (u16::from_le_bytes([w0, w1]), NoteId { spine: u16::from_le_bytes([s0, s1]), id: u64::from_le_bytes(id) })
        })
    }

    /// The boxes of the cells of the tables of the page.
    pub fn cells(&self) -> impl Iterator<Item = PageCell> + use<'a> {
        let cells = self.bytes.get(self.cells_at + 2..self.repeats_at).unwrap_or_default();
        cells.as_chunks::<CELL_LEN>().0.iter().map(|cell| {
            let [x0, x1, y0, y1, w0, w1, h0, h1, flags] = *cell;
            PageCell {
                x: i16::from_le_bytes([x0, x1]),
                y: i16::from_le_bytes([y0, y1]),
                width: u16::from_le_bytes([w0, w1]),
                height: u16::from_le_bytes([h0, h1]),
                open_top: flags & CELL_OPEN_TOP != 0,
                open_bottom: flags & CELL_OPEN_BOTTOM != 0,
            }
        })
    }

    /// The lines of the page that repeat words of a table ([`Page::repeats`]), as indexes among
    /// its elements, going up.
    pub fn repeats(&self) -> impl Iterator<Item = u16> + use<'a> {
        let lines = self.bytes.get(self.repeats_at + 2..).unwrap_or_default();
        lines.as_chunks::<2>().0.iter().map(|line| u16::from_le_bytes(*line))
    }

    /// Whether the element `index` of the page is a line that repeats words of a table.
    pub fn repeats_words(&self, index: usize) -> bool {
        self.repeats().any(|line| usize::from(line) == index)
    }

    /// The lines and pictures of the page but the lines that repeat words of a table: the text
    /// of the book on it.
    pub fn text_elements(&self) -> impl Iterator<Item = Element<'a>> + use<'a> {
        let view = *self;
        self.elements().enumerate().filter(move |(index, _)| !view.repeats_words(*index)).map(|(_, element)| element)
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
        use paperust_layout::{LineWord, PageLink, PageNote, TextLine};
        let mut styles = self.line_styles().into_iter();
        let mut notes: Vec<(u16, NoteId)> = self.notes().collect();
        let mut page_notes = Vec::new();
        let mut links: Vec<LinkRun> = self.links().collect();
        let mut page_links = Vec::new();
        let mut first = 0u16;
        let elements = self
            .elements()
            .enumerate()
            .map(|(index, element)| match element {
                Element::Line { x, y, words } => {
                    let style = styles.next().expect("a style per line");
                    let words: Vec<LineWord> = words
                        .map(|word| LineWord {
                            text: word.text.to_vec(),
                            x: word.x,
                            style: word.style,
                            rtl: word.rtl,
                            size: word.size,
                            baseline: word.baseline,
                        })
                        .collect();
                    let end = first + words.len() as u16;
                    notes.retain(|&(word, note)| {
                        let on_line = (first..end).contains(&word);
                        if on_line {
                            page_notes.push(PageNote { line: index as u16, word: word - first, note });
                        }
                        !on_line
                    });
                    links.retain(|link| {
                        let on_line = (first..end).contains(&link.first);
                        if on_line {
                            page_links.push(PageLink {
                                line: index as u16,
                                first: link.first - first,
                                last: link.last - first,
                                target: link.target.to_link_target(),
                            });
                        }
                        !on_line
                    });
                    first = end;
                    PageElement::Line { line: TextLine { words, style }, x, y }
                }
                Element::Image { x, y, width, height, path } => {
                    PageElement::Image { path: path.to_string(), x, y, width, height }
                }
            })
            .collect();
        Page {
            elements,
            start: self.start(),
            notes: page_notes,
            links: page_links,
            cells: self.cells().collect(),
            repeats: self.repeats().collect(),
        }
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
    /// Drawn right to left ([`LineWord::rtl`]).
    pub rtl: bool,
    /// The size step it is drawn at ([`LineWord::size`]).
    pub size: i8,
    /// Raised or lowered ([`LineWord::baseline`]).
    pub baseline: Baseline,
}

/// The bit of a word's `x` that says it is drawn right to left, where its size step is, and the
/// bits of the place.
const RTL_BIT: u16 = 0x8000;
const SIZE_SHIFT: u16 = 11;
const X_MASK: u16 = 0x07FF;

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
#[derive(Clone)]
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
        let x = u16::from_le_bytes([entry[0], entry[1]]);
        // The four bits of the size, sign-extended.
        let size = ((x >> SIZE_SHIFT) as u8) << 4;
        let baseline = BASELINES.get(usize::from(entry[3] >> 4 & 3)).copied().unwrap_or(Baseline::Normal);
        Some(Word { text, x: x & X_MASK, style, rtl: x & RTL_BIT != 0, size: (size as i8) >> 4, baseline })
    }
}

#[cfg(test)]
mod tests {
    use paperust_layout::{LineWord, PageLink, PageNote, TextLine};

    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// A page of the file `spine` with a line of three words, a picture and an empty line.
    fn page(seed: u16, spine: u16) -> Page {
        let word = |text: &str, x: u16, style| LineWord::new(text.as_bytes().to_vec(), x, style);
        let line = TextLine {
            words: vec![
                word("Слово", 0, Style::Regular),
                LineWord { rtl: true, ..word("שלום", 60 + seed, Style::Bold) },
                word("", 120, Style::BoldItalic),
            ],
            style: BlockStyle::Justified,
        };
        let last = TextLine { words: Vec::new(), style: BlockStyle::Center };
        Page {
            start: SourcePos::new(spine, u32::from(seed) * 1000 + 70_000),
            notes: vec![PageNote { line: 0, word: 2, note: NoteId { spine, id: u64::from(seed) << 40 | 7 } }],
            links: vec![
                PageLink { line: 0, first: 0, last: 0, target: LinkTarget::Start(spine) },
                PageLink {
                    line: 0,
                    first: 1,
                    last: 1,
                    target: LinkTarget::External(format!("https://{seed}.org").into()),
                },
                PageLink { line: 0, first: 2, last: 2, target: LinkTarget::Internal(NoteId { spine, id: 9 }) },
            ],
            elements: vec![
                PageElement::Line { line, x: 0, y: seed as i16 },
                PageElement::Image {
                    path: format!("/книга/images/{seed}.bmp"), x: 7, y: -1, width: 300, height: 20
                },
                PageElement::Line { line: last, x: -3, y: 700 },
            ],
            // Every other page with a table: two boxes, the second open at the top, and the
            // last line a repeated one.
            cells: match seed % 2 {
                0 => vec![
                    PageCell { x: -1, y: 2, width: 40 + seed, height: 30, open_top: false, open_bottom: true },
                    PageCell { x: 38, y: 2, width: 20, height: 700, open_top: true, open_bottom: false },
                ],
                _ => Vec::new(),
            },
            repeats: if seed.is_multiple_of(2) { vec![2] } else { Vec::new() },
        }
    }

    const KEY: PagesKey =
        PagesKey { book_format: 5, layout: 2, parser: 1, settings: 0x0123_4567_89ab_cdef, source: 77 };

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The bytes of the store's file, read through its own handle: FAT refuses to open a file
    /// that is open for writing (`CONFIG_FATFS_FS_LOCK`).
    fn file_bytes(store: &PageStore) -> Vec<u8> {
        use std::os::unix::fs::FileExt;
        let mut bytes = vec![0; store.file.metadata().unwrap().len() as usize];
        store.file.read_exact_at(&mut bytes, 0).unwrap();
        bytes
    }

    fn load(store: &PageStore, index: usize) -> Page {
        let mut buf = PageBuf::default();
        store.load(index, &mut buf).unwrap();
        buf.view().to_page()
    }

    fn all(store: &PageStore) -> Vec<Page> {
        (0..store.len()).map(|index| load(store, index)).collect()
    }

    fn no_anchors(_: u16) -> Vec<(u64, u32)> {
        Vec::new()
    }

    #[test]
    fn pages_round_trip_in_any_order() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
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
        // The same once the part has ended.
        store.finish(true, &mut no_anchors).unwrap();
        assert_eq!(load(&store, 5), page(9, 0));
        assert_eq!(load(&store, 0), page(0, 0));
        assert_eq!(store.start(3).unwrap(), page(3, 0).start);
        assert!(store.append(&page(10, 0)).is_err(), "the part has ended");
        drop(store);
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!((store.len(), store.is_finished()), (6, true));
        assert_eq!(load(&store, 5), page(9, 0));
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_file_of_the_source_is_a_part_with_its_index_and_anchors() {
        let dir = temp_dir("parts");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
        // Parts of the spines 0, 2 (1 has no pages) and 3.
        let spines = [0, 0, 2, 3, 3, 3];
        for (seed, spine) in spines.iter().enumerate() {
            store.append(&page(seed as u16, *spine)).unwrap();
        }
        store.sync().unwrap();
        assert_eq!(store.resume(), None);
        // Anchors by their page in the book.
        store.finish(false, &mut |spine| if spine == 2 { vec![(7, 2), (8, 99)] } else { Vec::new() }).unwrap();
        assert_eq!(store.resume(), Some((3, 3, 3)));
        let expected = |count: usize| (0..count).map(|seed| page(seed as u16, spines[seed])).collect::<Vec<_>>();
        assert_eq!(all(&store), expected(6));
        drop(store);

        // Opened again: the parts that ended from their ends, and the last walked.
        let mut store = PageStore::open(&path, KEY).unwrap();
        assert_eq!((store.len(), store.is_finished(), store.resume()), (6, false, Some((3, 3, 3))));
        let done = store.done_parts().unwrap();
        assert_eq!(done.starts, [(0, 0), (2, 2)]);
        assert_eq!(done.anchors, [(2, 7, 2), (2, 8, 2)], "the page of an anchor is within its part");
        assert_eq!(all(&store), expected(6));
        store.append(&page(6, 3)).unwrap();
        store.append(&page(7, 5)).unwrap();
        store.finish(true, &mut no_anchors).unwrap();
        assert!(store.is_finished());
        assert!(store.append(&page(8, 5)).is_err(), "the book is laid out to its end");
        assert!(store.append(&page(8, 9)).is_err(), "even in a later file");
        assert!(store.append(&page(8, 4)).is_err(), "pages do not go back");
        drop(store);
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!((store.len(), store.resume()), (8, Some((6, 8, 0))));
        let starts: Vec<SourcePos> = (0..8).map(|index| store.start(index).unwrap()).collect();
        let pages = all(&store);
        assert_eq!(starts, pages.iter().map(|page| page.start).collect::<Vec<_>>());
        assert_eq!(pages[6], page(6, 3));
        assert_eq!(pages[7], page(7, 5));
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_page_that_holds_a_position_is_found_by_the_starts() {
        let dir = temp_dir("holding");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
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
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.page_holding(SourcePos::new(3, 75_500)).unwrap(), Some(4));
        assert_eq!(store.page_holding(SourcePos::new(1, 72_500)).unwrap(), Some(1));
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reopening_drops_a_torn_record_and_what_does_not_hold() {
        let dir = temp_dir("reopen");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
        for seed in 0..4 {
            store.append(&page(seed, 0)).unwrap();
        }
        store.sync().unwrap();
        drop(store);

        // A power loss in the middle of the fifth append.
        let mut store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 4);
        store.append(&page(4, 0)).unwrap();
        drop(store);
        let size = fs::metadata(&path).unwrap().len();
        File::options().write(true).open(&path).unwrap().set_len(size - 3).unwrap();
        let mut store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 4, "the torn record is dropped");
        store.append(&page(7, 0)).unwrap();
        assert_eq!(load(&store, 4), page(7, 0));
        drop(store);

        // Garbage after the records, as a power loss leaves a part end half written: lengths
        // that fit, and bytes that do not hash to them.
        let size = fs::metadata(&path).unwrap().len();
        let mut file = File::options().append(true).open(&path).unwrap();
        file.write_all(&[20, 0, 0, 1, 1, 2, 3, 4]).unwrap();
        file.write_all(&[0; 20]).unwrap();
        file.write_all(&[10, 0, 0, 0, 1, 2, 3, 4]).unwrap();
        file.write_all(&[0; 10]).unwrap();
        drop(file);
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 5);
        assert_eq!(fs::metadata(&path).unwrap().len(), size, "cut off");
        drop(store);

        // A page record of a length beyond any page is damage, and is not read.
        let mut file = File::options().append(true).open(&path).unwrap();
        file.write_all(&(MAX_PAGE_LEN + 1).to_le_bytes()).unwrap();
        file.write_all(&[0; 4]).unwrap();
        drop(file);
        assert_eq!(PageStore::open(&path, KEY).unwrap().len(), 5);
        assert_eq!(fs::metadata(&path).unwrap().len(), size);
        assert!(PageStore::open(&dir.join("missing.bin"), KEY).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Every state a power loss can leave while pages are appended and a part ends: the file
    /// cut at every length of what was not synced, the rest of its last 512-byte sector torn,
    /// and the slot written in part or its sector torn.
    #[test]
    fn a_power_loss_at_any_byte_keeps_what_was_synced() {
        let dir = temp_dir("power");
        let path = dir.join("pages.bin");
        let expected: Vec<Page> = (0..73).map(|seed| page(seed, if seed < 70 { 0 } else { 1 + seed / 72 })).collect();
        let mut store = PageStore::create(&path, KEY).unwrap();
        for page in &expected[..69] {
            store.append(page).unwrap();
        }
        store.sync().unwrap();
        let synced = file_bytes(&store);
        for page in &expected[69..72] {
            store.append(page).unwrap();
        }
        store.sync().unwrap();
        let appended = file_bytes(&store);
        // Part 0 ends: its end is appended and synced, then slot B is written.
        store.finish(false, &mut |_| vec![(1, 2), (3, 4)]).unwrap();
        drop(store);
        let ended = fs::read(&path).unwrap();
        let slot_b = SLOTS[1] as usize;
        assert_eq!(ended[..slot_b], appended[..slot_b], "slot A is in another sector");
        assert_ne!(ended[slot_b..slot_b + SLOT_LEN], appended[slot_b..slot_b + SLOT_LEN]);
        // A sector written in part: what was written, then garbage to the end of the sector.
        let torn = |bytes: &[u8], length: usize| {
            let mut torn = bytes[..length].to_vec();
            torn.resize(length.next_multiple_of(512).min(bytes.len().max(length)), 0xa5);
            torn
        };

        // The files as opened that were laid out on: many cuts leave the same.
        let mut laid_on = std::collections::HashSet::new();
        let mut opens = |bytes: &[u8], context: &str| {
            fs::write(&path, bytes).unwrap();
            let mut store = PageStore::open(&path, KEY).unwrap_or_else(|error| panic!("{context}: {error}"));
            let pages = all(&store);
            assert_eq!(pages[..], expected[..pages.len()], "{context}");
            if !laid_on.insert(file_bytes(&store)) {
                return (pages.len(), store.resume());
            }
            // Laid out on from there, to the end.
            for page in &expected[pages.len()..] {
                store.append(page).unwrap();
            }
            store.finish(true, &mut no_anchors).unwrap();
            drop(store);
            let store = PageStore::open(&path, KEY).unwrap();
            assert_eq!(all(&store), expected, "{context}: laid out on");
            (pages.len(), store.resume())
        };
        // Pages appended after the last sync: cut at every byte, and torn.
        for length in synced.len()..=appended.len() {
            let (pages, _) = opens(&appended[..length], &format!("appended, cut at {length}"));
            assert!(pages >= 69, "cut at {length}: {pages} pages");
            let (pages, _) = opens(&torn(&appended, length), &format!("appended, torn at {length}"));
            assert!(pages >= 69, "torn at {length}: {pages} pages");
        }
        // The part end appended, cut at every byte or torn, before the slot is written: no slot
        // commits it, and it is cut off.
        let mut before_slot = ended.clone();
        before_slot[slot_b..slot_b + SLOT_LEN].copy_from_slice(&appended[slot_b..slot_b + SLOT_LEN]);
        for length in appended.len()..=ended.len() {
            for (bytes, how) in [(before_slot[..length].to_vec(), "cut"), (torn(&before_slot, length), "torn")] {
                fs::write(&path, &bytes).unwrap();
                drop(PageStore::open(&path, KEY).unwrap());
                assert_eq!(fs::metadata(&path).unwrap().len(), appended.len() as u64, "part end {how} at {length}");
                let (pages, _) = opens(&bytes, &format!("part end, {how} at {length}"));
                assert_eq!(pages, 72, "part end {how} at {length}");
            }
        }
        // The slot written in part: the part ends only with the whole slot.
        for written in 0..=SLOT_LEN {
            let mut torn = before_slot.clone();
            torn[slot_b..slot_b + written].copy_from_slice(&ended[slot_b..slot_b + written]);
            fs::write(&path, &torn).unwrap();
            let store = PageStore::open(&path, KEY).unwrap();
            let resume = store.resume();
            assert_eq!(resume, (written == SLOT_LEN).then_some((1, 70, 2)), "slot written to {written}");
            drop(store);
            opens(&torn, &format!("slot written to {written}"));
        }
        // The sector of the slot torn: slot A holds, the sector before is untouched.
        let mut torn_sector = ended.clone();
        torn_sector[slot_b..HEADER_LEN as usize].fill(0xa5);
        fs::write(&path, &torn_sector).unwrap();
        assert_eq!(PageStore::open(&path, KEY).unwrap().resume(), None);
        opens(&torn_sector, "the sector of slot B torn");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_key_format_or_a_torn_header_does_not_open() {
        let dir = temp_dir("header");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
        store.append(&page(1, 0)).unwrap();
        store.append(&page(2, 1)).unwrap();
        store.finish(false, &mut no_anchors).unwrap();
        drop(store);
        let refused = |key| PageStore::open(&path, key).err().map(|error| error.kind());
        for key in [
            PagesKey { book_format: 1, ..KEY },
            PagesKey { layout: 3, ..KEY },
            PagesKey { parser: 2, ..KEY },
            PagesKey { settings: 1, ..KEY },
            PagesKey { source: 1, ..KEY },
        ] {
            assert_eq!(refused(key), Some(io::ErrorKind::InvalidData), "{key:?}");
        }
        assert!(PageStore::open(&path, KEY).is_ok());
        let bytes = fs::read(&path).unwrap();
        let mut damaged = bytes.clone();
        damaged[4] = 2; // the format version of the cache before
        fs::write(&path, &damaged).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        // Both slots damaged; a header cut short.
        let mut damaged = bytes.clone();
        damaged[KEY_LEN] ^= 1;
        damaged[SLOTS[1] as usize] ^= 1;
        fs::write(&path, &damaged).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        fs::write(&path, &bytes[..40]).unwrap();
        assert_eq!(refused(KEY), Some(io::ErrorKind::InvalidData));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_part_end_or_page_does_not_read() {
        let dir = temp_dir("damaged");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
        for seed in 0..3 {
            store.append(&page(seed, 0)).unwrap();
        }
        store.append(&page(3, 1)).unwrap();
        store.finish(true, &mut no_anchors).unwrap();
        let ends: Vec<u32> = store.parts.iter().map(|part| part.end).collect();
        drop(store);
        let bytes = fs::read(&path).unwrap();
        let mut buf = PageBuf::default();

        // A byte of a page.
        let mut damaged = bytes.clone();
        damaged[HEADER_LEN as usize + 20] ^= 1;
        fs::write(&path, &damaged).unwrap();
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.load(0, &mut buf).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(store.load(1, &mut buf).is_ok());
        drop(store);

        // A byte of a part end the later slot commits: the slot before holds, and the pages
        // after it are walked again, to be laid out on.
        for end in ends {
            let mut damaged = bytes.clone();
            damaged[end as usize + RECORD_HEAD as usize + PART_HEAD_LEN as usize + 2] ^= 1;
            fs::write(&path, &damaged).unwrap();
            let mut store = PageStore::open(&path, KEY).unwrap();
            assert_eq!((store.len(), store.is_finished(), store.resume()), (4, false, None));
            assert_eq!(all(&store), (0..4).map(|seed| page(seed, u16::from(seed == 3))).collect::<Vec<_>>());
            store.finish(true, &mut no_anchors).unwrap();
            drop(store);
            assert!(PageStore::open(&path, KEY).unwrap().is_finished());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The later slot commits parts whose ends do not read: the earlier slot holds, with the
    /// parts it commits.
    #[test]
    fn the_earlier_slot_holds_when_the_parts_of_the_later_do_not_read() {
        let dir = temp_dir("older");
        let path = dir.join("pages.bin");
        let mut store = PageStore::create(&path, KEY).unwrap();
        let expected: Vec<Page> = (0..6).map(|seed| page(seed, seed / 2)).collect();
        for page in &expected[..3] {
            store.append(page).unwrap();
        }
        store.finish(false, &mut no_anchors).unwrap();
        for page in &expected[3..] {
            store.append(page).unwrap();
        }
        store.finish(false, &mut no_anchors).unwrap();
        let (slot, last) = (store.slot_index, store.slot.last);
        drop(store);
        let mut bytes = fs::read(&path).unwrap();
        // The last part end, which only the later slot commits.
        bytes[last as usize + RECORD_HEAD as usize + 1] ^= 1;
        fs::write(&path, &bytes).unwrap();
        let store = PageStore::open(&path, KEY).unwrap();
        assert_ne!(store.slot_index, slot);
        assert_eq!(store.resume(), Some((1, 2, 4)), "part 0 ended, the others are walked again");
        assert_eq!(all(&store), expected);
        drop(store);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_page_record_is_its_counts_spans_and_arena() {
        // 6 bytes of start and 2 + 2 of counts; a line: kind, x, y, style, count; a picture:
        // kind, x, y, width, height, path length; the five words: x (the second drawn right to
        // left, the second and last with a size step) and style with baseline (the third raised,
        // the fourth lowered) and length; the arena: the texts, then the path.
        let page = Page {
            elements: vec![
                PageElement::Line {
                    line: TextLine {
                        words: vec![
                            LineWord::new(b"ab".to_vec(), 3, Style::Bold),
                            LineWord { rtl: true, size: 2, ..LineWord::new(b"c".to_vec(), 0x0102, Style::BoldItalic) },
                            LineWord {
                                baseline: Baseline::Super,
                                ..LineWord::new(b"2".to_vec(), 0x0110, Style::Regular)
                            },
                            LineWord { baseline: Baseline::Sub, ..LineWord::new(b"3".to_vec(), 0x0120, Style::Bold) },
                            LineWord { size: -8, ..LineWord::new(b"d".to_vec(), 0x07FF, Style::Regular) },
                        ],
                        style: BlockStyle::Left,
                    },
                    x: 1,
                    y: 2,
                },
                PageElement::Image { path: "p".to_string(), x: -1, y: 5, width: 6, height: 7 },
            ],
            start: SourcePos::new(0x0102, 0x0304_0506),
            notes: vec![PageNote { line: 0, word: 2, note: NoteId { spine: 0x0708, id: 0x1122_3344_5566_7788 } }],
            links: vec![
                PageLink { line: 0, first: 0, last: 1, target: LinkTarget::External("ab".into()) },
                PageLink { line: 0, first: 3, last: 4, target: LinkTarget::Start(0x0102) },
            ],
            cells: Vec::new(),
            repeats: Vec::new(),
        };
        let mut record = Vec::new();
        encode(&page, &mut record).unwrap();
        let payload = [
            2, 1, 6, 5, 4, 3, 2, 0, 5, 0, //
            0, 1, 0, 2, 0, 1, 5, 0, //
            1, 0xff, 0xff, 5, 0, 6, 0, 7, 0, 1, 0, //
            3, 0, 2, 0x40, 2, 0x91, 1, 0xc0, 0x10, 1, 1, 0x10, 0x20, 1, 1, 0x60, 0xff, 0x47, 1, 0, //
            b'a', b'b', b'c', b'2', b'3', b'd', b'p', //
            // A reference to a note: the third word, the note's spine and id.
            1, 0, 2, 0, 8, 7, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, //
            // Two links: the first two words out of the book (the first URL), the last two to the
            // start of a file; then one URL, its end and its bytes.
            2, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
            3, 0, 4, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, //
            1, 0, 2, 0, b'a', b'b',
        ];
        assert_eq!(record[..4], (payload.len() as u32).to_le_bytes());
        assert_eq!(record[4..8], check(&payload).to_le_bytes());
        assert_eq!(record[8..], payload);
        let mut buf = PageBuf { bytes: payload.to_vec(), ..PageBuf::default() };
        buf.parse().unwrap();
        assert_eq!(buf.view().to_page(), page);
        assert_eq!(buf.view().start(), page.start);
    }

    /// A page with a table and neither notes nor links: their counts zero, the boxes, then the
    /// repeated lines; damage in them is an error.
    #[test]
    fn a_page_record_ends_with_its_table() {
        let line = |y| PageElement::Line {
            line: TextLine { words: vec![LineWord::new(b"a".to_vec(), 3, Style::Regular)], style: BlockStyle::Left },
            x: 0,
            y,
        };
        let page = Page {
            elements: vec![line(0), line(20)],
            start: SourcePos::new(1, 2),
            notes: Vec::new(),
            links: Vec::new(),
            cells: vec![
                PageCell { x: -2, y: 3, width: 0x0104, height: 5, open_top: false, open_bottom: true },
                PageCell { x: 6, y: 7, width: 8, height: 9, open_top: true, open_bottom: false },
            ],
            repeats: vec![1],
        };
        let mut record = Vec::new();
        encode(&page, &mut record).unwrap();
        let payload = [
            1, 0, 2, 0, 0, 0, 2, 0, 2, 0, //
            0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 20, 0, 1, 1, 0, //
            3, 0, 1, 0, 3, 0, 1, 0, b'a', b'a', //
            // No notes, no links.
            0, 0, 0, 0, //
            // Two boxes, then one repeated line: the second.
            2, 0, 0xfe, 0xff, 3, 0, 4, 1, 5, 0, 2, 6, 0, 7, 0, 8, 0, 9, 0, 1, //
            1, 0, 1, 0,
        ];
        assert_eq!(record[8..], payload);
        let parse = |bytes: &[u8]| {
            let mut buf = PageBuf { bytes: bytes.to_vec(), ..PageBuf::default() };
            buf.parse().map(|()| buf.view().to_page())
        };
        assert_eq!(parse(&payload).unwrap(), page);
        let damaged = |at: usize, value: u8| {
            let mut bytes = payload.to_vec();
            bytes[at] = value;
            parse(&bytes).is_err()
        };
        let cells = payload.len() - 4 - 2 * CELL_LEN - 2;
        assert!(damaged(cells - 2, 1), "a link that is not there");
        assert!(damaged(cells + 2 + CELL_LEN - 1, 4), "a flag unknown");
        assert!(damaged(payload.len() - 2, 2), "a repeated line past the elements");
        assert!(damaged(payload.len() - 4, 2), "repeated lines cut short");
        assert!(damaged(cells, 3), "boxes cut short");
        assert!(parse(&payload[..cells]).is_err(), "no table after links of none");
        let mut longer = payload.to_vec();
        longer.push(0);
        assert!(parse(&longer).is_err(), "bytes after the table");
        // Without a table, the record ends as before it.
        let plain = Page { cells: Vec::new(), repeats: Vec::new(), ..page.clone() };
        encode(&plain, &mut record).unwrap();
        assert_eq!(record[8..], payload[..cells - 4]);
    }

    /// A page of a list of references: 300 links out of the book over two lines each. Their
    /// URLs, each kept once, stop at `MAX_PAGE_URL_BYTES`; the links after keep an empty URL, so
    /// the record stays within `MAX_PAGE_LEN` and the book opens.
    #[test]
    fn a_page_of_many_urls_keeps_each_once_within_a_bound() {
        let references = |url: &dyn Fn(usize) -> String| {
            let mut page = page(1, 0);
            page.notes.clear();
            page.links.clear();
            page.elements.clear();
            for link in 0..300usize {
                for (half, words) in [(0, ["See", "the"]), (1, ["reference", "."])] {
                    let line = TextLine {
                        words: words
                            .iter()
                            .map(|word| LineWord::new(word.as_bytes().to_vec(), 0, Style::Regular))
                            .collect(),
                        style: BlockStyle::Left,
                    };
                    let (first, last) = if half == 0 { (1, 1) } else { (0, 0) };
                    let target = LinkTarget::External(url(link).into());
                    page.links.push(PageLink { line: page.elements.len() as u16, first, last, target });
                    page.elements.push(PageElement::Line { line, x: 0, y: 0 });
                }
            }
            page
        };
        let long = |link: usize| format!("https://example.org/references/{}/{link}", "x".repeat(200));
        let page = references(&long);
        let mut record = Vec::new();
        encode(&page, &mut record).unwrap();
        assert!(record.len() <= MAX_PAGE_LEN as usize, "{} bytes", record.len());
        let mut buf = PageBuf { bytes: record[RECORD_HEAD as usize..].to_vec(), ..PageBuf::default() };
        buf.parse().unwrap();
        let runs: Vec<LinkRun> = buf.view().links().collect();
        assert_eq!(runs.len(), 600);
        let kept = MAX_PAGE_URL_BYTES / long(0).len();
        for (index, run) in runs.iter().enumerate() {
            let url = if index / 2 < kept { long(index / 2) } else { String::new() };
            assert_eq!(run.target, Target::External(&url), "run {index}");
        }
        // One URL for every link: kept once, every link with it.
        let page = references(&|_| long(7));
        encode(&page, &mut record).unwrap();
        let mut buf = PageBuf { bytes: record[RECORD_HEAD as usize..].to_vec(), ..PageBuf::default() };
        buf.parse().unwrap();
        assert!(buf.view().links().all(|run| run.target == Target::External(&long(7))));
        let mut starts = page.clone();
        starts.links.iter_mut().for_each(|link| link.target = LinkTarget::Start(0));
        let mut without = Vec::new();
        encode(&starts, &mut without).unwrap();
        assert_eq!(record.len(), without.len() + 2 + long(7).len());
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
        let url = "https://1.org".len();
        let ends = payload.len() - url - 2;
        let links = ends - 2 - 3 * LINK_LEN - 2;
        let notes = links - 2 - NOTE_LEN;
        let path = notes - "/книга/images/1.bmp".len();
        assert!(damaged(path + 1, 0xff));
        // The references to notes: more than there are, a word past the words, none (with links
        // after them).
        assert!(damaged(notes, 2), "references cut short");
        assert!(damaged(notes + 2, 3), "a reference past the words");
        assert!(!damaged(notes + 2, 1), "a reference to the second word");
        assert!(parse(&payload[..links]).is_ok(), "a page without links");
        assert!(parse(&payload[..notes]).is_ok(), "a page without references or links");
        let mut without_notes = payload[..notes].to_vec();
        without_notes.extend([0, 0]);
        assert!(parse(&without_notes).is_err(), "no references and nothing after");
        without_notes.extend_from_slice(&payload[links..]);
        assert!(parse(&without_notes).is_ok(), "links without references");
        // The links: none counted, more than there are, a word past the words, a first word
        // after the last, a run not after the one before, a kind of none, a URL of none, URLs
        // more than there are, a URL past their bytes, cut short or not UTF-8.
        let second = links + 2 + LINK_LEN;
        assert!(damaged(links, 0), "no links");
        assert!(damaged(links, 4), "links cut short");
        assert!(damaged(links + 2 + 2, 3), "a link past the words");
        assert!(damaged(second, 3), "a link ending before it starts");
        assert!(damaged(second, 0), "a run over the run before");
        assert!(damaged(second + 4, 3), "a kind of target");
        assert!(damaged(second + 5, 1), "a URL past the URLs");
        assert!(damaged(ends - 2, 2), "URLs more than there are");
        assert!(damaged(ends, url as u8 + 1), "a URL past their bytes");
        assert!(damaged(ends, url as u8 - 1), "bytes after the URLs");
        assert!(damaged(payload.len() - 1, 0xff), "a URL not UTF-8");
        assert!(parse(&payload[..payload.len() - 1]).is_err(), "the URLs cut short");
        assert!(!damaged(second + LINK_LEN + 4, LINK_START), "the start of a file for an id");
        // A page too large for a record, a word too long.
        let long = Page {
            elements: vec![PageElement::Line {
                line: TextLine {
                    words: vec![LineWord::new(vec![b'a'; MAX_WORD_BYTES + 1], 0, Style::Regular)],
                    style: BlockStyle::Left,
                },
                x: 0,
                y: 0,
            }],
            start: SourcePos::START,
            notes: Vec::new(),
            links: Vec::new(),
            cells: Vec::new(),
            repeats: Vec::new(),
        };
        assert!(encode(&long, &mut record).is_err());
        // A repeated line past the elements, or two out of order.
        for repeats in [vec![1], vec![0, 0]] {
            let page = Page { elements: long.elements.clone(), repeats, ..page(1, 0) };
            assert!(encode(&page, &mut record).is_err());
        }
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
