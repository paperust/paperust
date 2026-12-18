//! Pages of a book kept in a file, so that only the page on screen is in memory.
//!
//! The file survives between sessions: [`PageStore::open`] finds the pages laid out before.
//! Whether they still match the book and the layout settings is the caller's business.
//!
//! File layout: a 16-byte header, then one record per page, appended as the book is paginated.
//! The header is the magic `PRPG`, the u16 little-endian format version, two zero bytes and the
//! u64 little-endian key of the layout the pages belong to (the caller's, for example from
//! [`crate::book::RenderConfig::cache_key`] and the book's identity): a file of another format or
//! another layout does not open. A record is a u32 little-endian payload length and the payload:
//! the start of the page in the source ([`Page::start`], u16 spine and u32 byte), u16 element
//! count, then for every element a u8 kind, i16 x and i16 y. A line (kind 0) goes on with u8
//! block style, u16 word count and for every word u16 x, u8 font style, u16 text length and the
//! text; a picture (kind 1) with u16 width, u16 height, u16 path length and the path. All
//! numbers are little-endian. Record offsets are kept in memory; the start of a page is read
//! from its record alone, six bytes, to find the page that holds a position
//! ([`PageStore::page_holding`]) without the memory of a start per page.
//!
//! Format 2 put the start of the page into the record and dropped the word indexes of each line
//! (format 1), which counted words inside one block and meant nothing outside the layout.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use paperust_fonts::Style;

use paperust_doc::SourcePos;
use paperust_layout::{BlockStyle, LineWord, Page, PageElement, TextLine};

const BLOCK_STYLES: [BlockStyle; 4] = [BlockStyle::Justified, BlockStyle::Left, BlockStyle::Center, BlockStyle::Right];
const FONT_STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];
const MAGIC: &[u8; 4] = b"PRPG";
/// Changes with the header or the record encoding.
const FORMAT_VERSION: u16 = 2;
const HEADER_LEN: u64 = 16;
/// The record length and the start of the page.
const START_LEN: usize = 4 + 6;
/// The shortest record after its length: the start and the count of elements.
const MIN_RECORD_LEN: u32 = START_LEN as u32 - 4 + 2;
const KIND_LINE: u8 = 0;
const KIND_IMAGE: u8 = 1;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn encode(page: &Page) -> io::Result<Vec<u8>> {
    let count = |len: usize| u16::try_from(len).map_err(|_| invalid("too many items for a page record"));
    let mut out = Vec::new();
    out.extend(page.start.spine.to_le_bytes());
    out.extend(page.start.byte.to_le_bytes());
    out.extend(count(page.elements.len())?.to_le_bytes());
    for element in &page.elements {
        let (line, x, y) = match element {
            PageElement::Line { line, x, y } => (line, x, y),
            PageElement::Image { path, x, y, width, height } => {
                out.push(KIND_IMAGE);
                out.extend(x.to_le_bytes());
                out.extend(y.to_le_bytes());
                out.extend(width.to_le_bytes());
                out.extend(height.to_le_bytes());
                out.extend(count(path.len())?.to_le_bytes());
                out.extend(path.as_bytes());
                continue;
            }
        };
        out.push(KIND_LINE);
        out.extend(x.to_le_bytes());
        out.extend(y.to_le_bytes());
        out.push(BLOCK_STYLES.iter().position(|style| *style == line.style).unwrap_or(0) as u8);
        out.extend(count(line.words.len())?.to_le_bytes());
        for word in &line.words {
            out.extend(word.x.to_le_bytes());
            out.push(FONT_STYLES.iter().position(|style| *style == word.style).unwrap_or(0) as u8);
            out.extend(count(word.text.len())?.to_le_bytes());
            out.extend(&word.text);
        }
    }
    Ok(out)
}

/// Cursor over a record that fails instead of reading past the end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, len: usize) -> io::Result<&[u8]> {
        if self.0.len() < len {
            return Err(invalid("page record is truncated"));
        }
        let (head, tail) = self.0.split_at(len);
        self.0 = tail;
        Ok(head)
    }

    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> io::Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> io::Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }
}

fn decode(record: &[u8]) -> io::Result<Page> {
    let mut reader = Reader(record);
    let start = SourcePos::new(reader.u16()?, reader.u32()?);
    let element_count = reader.u16()?;
    let mut page = Page { start, ..Page::default() };
    for _ in 0..element_count {
        let kind = reader.u8()?;
        let x = reader.u16()? as i16;
        let y = reader.u16()? as i16;
        match kind {
            KIND_LINE => {}
            KIND_IMAGE => {
                let width = reader.u16()?;
                let height = reader.u16()?;
                let len = usize::from(reader.u16()?);
                let path =
                    String::from_utf8(reader.take(len)?.to_vec()).map_err(|_| invalid("picture path is not UTF-8"))?;
                page.elements.push(PageElement::Image { path, x, y, width, height });
                continue;
            }
            _ => return Err(invalid("unknown page element")),
        }
        let style = *BLOCK_STYLES.get(usize::from(reader.u8()?)).ok_or_else(|| invalid("unknown block style"))?;
        let word_count = reader.u16()?;
        let mut words = Vec::with_capacity(usize::from(word_count).min(256));
        for _ in 0..word_count {
            let word_x = reader.u16()?;
            let word_style =
                *FONT_STYLES.get(usize::from(reader.u8()?)).ok_or_else(|| invalid("unknown font style"))?;
            let len = usize::from(reader.u16()?);
            words.push(LineWord { text: reader.take(len)?.to_vec(), x: word_x, style: word_style });
        }
        page.elements.push(PageElement::Line { line: TextLine { words, style }, x, y });
    }
    Ok(page)
}

/// Append-only file of pages with random access by page number.
pub struct PageStore {
    file: File,
    /// Offset of every record, and the end of the last one.
    offsets: Vec<u64>,
}

impl PageStore {
    /// Creates an empty store for the layout `key`, replacing a previous file.
    pub fn create(path: &Path, key: u64) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = File::options().read(true).write(true).create(true).truncate(true).open(path)?;
        let mut header = [0; HEADER_LEN as usize];
        header[..4].copy_from_slice(MAGIC);
        header[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        header[8..].copy_from_slice(&key.to_le_bytes());
        file.write_all(&header)?;
        Ok(Self { file, offsets: vec![HEADER_LEN] })
    }

    /// Opens an existing store of the layout `key`; a file of another format or another key is
    /// refused as invalid data. Records are found by walking the file; a record cut short by a
    /// power loss during an append is dropped.
    pub fn open(path: &Path, key: u64) -> io::Result<Self> {
        let mut file = File::options().read(true).write(true).open(path)?;
        let size = file.metadata()?.len();
        let mut header = [0; HEADER_LEN as usize];
        if size < HEADER_LEN {
            return Err(invalid("page store without a header"));
        }
        file.read_exact(&mut header)?;
        if &header[..4] != MAGIC || header[4..6] != FORMAT_VERSION.to_le_bytes() {
            return Err(invalid("not a page store of this format"));
        }
        if header[8..] != key.to_le_bytes() {
            return Err(invalid("pages of another layout"));
        }
        let mut offsets = vec![HEADER_LEN];
        let mut position = HEADER_LEN;
        while position + 4 <= size {
            let mut length = [0; 4];
            file.seek(SeekFrom::Start(position))?;
            file.read_exact(&mut length)?;
            let length = u32::from_le_bytes(length);
            let end = position + 4 + u64::from(length);
            // A record too short to hold a page is damaged, as one that ends past the file.
            if end > size || length < MIN_RECORD_LEN {
                break;
            }
            offsets.push(end);
            position = end;
        }
        if position < size {
            file.set_len(position)?;
        }
        Ok(Self { file, offsets })
    }

    /// Number of pages stored.
    pub fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn append(&mut self, page: &Page) -> io::Result<()> {
        let payload = encode(page)?;
        let len = u32::try_from(payload.len()).map_err(|_| invalid("page record is too large"))?;
        let end = self.offsets[self.offsets.len() - 1];
        self.file.seek(SeekFrom::Start(end))?;
        self.file.write_all(&len.to_le_bytes())?;
        self.file.write_all(&payload)?;
        self.offsets.push(end + 4 + u64::from(len));
        Ok(())
    }

    /// Makes the appended pages durable. A FAT file that stays open keeps its size in memory:
    /// without this, pages appended since the last sync are lost when the device sleeps or
    /// loses power.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }

    /// Where the page `index` starts in the source ([`Page::start`]), read from its record.
    pub fn start(&self, index: usize) -> io::Result<SourcePos> {
        let Some(&offset) = self.offsets.get(index).filter(|_| index < self.len()) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such page"));
        };
        let mut bytes = [0; START_LEN];
        let mut file = &self.file;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)?;
        let spine = u16::from_le_bytes([bytes[4], bytes[5]]);
        Ok(SourcePos::new(spine, u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]])))
    }

    /// The page that holds the word at `pos`, among the pages stored: the last that starts at
    /// or before it (the first page if none does), by binary search over the starts, which never
    /// go back. `None` without pages. While the book is not laid out to its end, a later page
    /// can hold it too, unless the last page stored starts after it.
    pub fn page_holding(&self, pos: SourcePos) -> io::Result<Option<usize>> {
        let (mut low, mut high) = (0, self.len());
        if high == 0 {
            return Ok(None);
        }
        // The first page that starts after `pos` is in `low..=high`.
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

    pub fn load(&mut self, index: usize) -> io::Result<Page> {
        let (start, end) = match (self.offsets.get(index), self.offsets.get(index + 1)) {
            (Some(start), Some(end)) => (*start, *end),
            _ => return Err(io::Error::new(io::ErrorKind::NotFound, "no such page")),
        };
        let mut record = vec![0; (end - start) as usize];
        self.file.seek(SeekFrom::Start(start))?;
        self.file.read_exact(&mut record)?;
        let stored_len = u32::from_le_bytes([record[0], record[1], record[2], record[3]]) as usize;
        if stored_len != record.len() - 4 {
            return Err(invalid("page record length does not match the index"));
        }
        decode(&record[4..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(seed: u16) -> Page {
        let word = |text: &str, x: u16, style| LineWord { text: text.as_bytes().to_vec(), x, style };
        let line = TextLine {
            words: vec![
                word("Слово", 0, Style::Regular),
                word("bold", 60 + seed, Style::Bold),
                word("", 120, Style::Italic),
            ],
            style: BlockStyle::Justified,
        };
        let last = TextLine { words: Vec::new(), style: BlockStyle::Center };
        Page {
            start: SourcePos::new(seed / 3, u32::from(seed) * 1000 + 70_000),
            elements: vec![
                PageElement::Line { line, x: 0, y: seed as i16 },
                PageElement::Image {
                    path: format!("/книга/images/{seed}.bmp"), x: 7, y: -1, width: 300, height: 20
                },
                PageElement::Line { line: last, x: -3, y: 700 },
            ],
        }
    }

    const KEY: u64 = 0x0123_4567_89ab_cdef;

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("paperust-store-{}-{name}", std::process::id())).join("pages.bin")
    }

    #[test]
    fn pages_round_trip_in_any_order() {
        let path = temp_path("roundtrip");
        let mut store = PageStore::create(&path, KEY).unwrap();
        assert!(store.is_empty());
        for seed in 0..5 {
            store.append(&page(seed)).unwrap();
        }
        assert_eq!(store.len(), 5);
        for seed in [4u16, 0, 2] {
            assert_eq!(store.load(usize::from(seed)).unwrap(), page(seed));
        }
        // Appending after a load keeps earlier pages intact.
        store.append(&page(9)).unwrap();
        assert_eq!(store.load(5).unwrap(), page(9));
        assert_eq!(store.load(1).unwrap(), page(1));
        assert_eq!(store.load(6).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn reopening_finds_the_pages_and_drops_a_torn_record() {
        let path = temp_path("reopen");
        let mut store = PageStore::create(&path, KEY).unwrap();
        for seed in 0..4 {
            store.append(&page(seed)).unwrap();
        }
        drop(store);

        let mut store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 4);
        assert_eq!(store.load(3).unwrap(), page(3));

        // Simulate a power loss in the middle of the fifth append.
        store.append(&page(4)).unwrap();
        drop(store);
        let size = std::fs::metadata(&path).unwrap().len();
        File::options().write(true).open(&path).unwrap().set_len(size - 3).unwrap();
        let mut store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 4, "the torn record is dropped");
        store.append(&page(7)).unwrap();
        assert_eq!(store.load(4).unwrap(), page(7));
        assert!(PageStore::open(&temp_path("missing"), KEY).is_err());

        // A record too short to have a start is dropped with what follows it.
        drop(store);
        let size = std::fs::metadata(&path).unwrap().len();
        let mut file = File::options().append(true).open(&path).unwrap();
        file.write_all(&[7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        file.write_all(&[0; 12]).unwrap();
        drop(file);
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.len(), 5);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn another_key_format_or_a_torn_header_does_not_open() {
        let path = temp_path("header");
        let mut store = PageStore::create(&path, KEY).unwrap();
        store.append(&page(1)).unwrap();
        drop(store);
        let refused = |path: &Path, key| PageStore::open(path, key).err().map(|error| error.kind());
        assert_eq!(refused(&path, KEY + 1), Some(io::ErrorKind::InvalidData));
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[4] = 9; // format version
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(refused(&path, KEY), Some(io::ErrorKind::InvalidData));
        // A file of the old format, records from the first byte.
        std::fs::write(&path, &bytes[16..]).unwrap();
        assert_eq!(refused(&path, KEY), Some(io::ErrorKind::InvalidData));
        // A power loss while the header was written.
        std::fs::write(&path, &bytes[..9]).unwrap();
        assert_eq!(refused(&path, KEY), Some(io::ErrorKind::InvalidData));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_page_that_holds_a_position_is_found_by_the_starts() {
        let path = temp_path("holding");
        let mut store = PageStore::create(&path, KEY).unwrap();
        assert_eq!(store.page_holding(SourcePos::START).unwrap(), None);
        // Starts 0:70000, 0:71000, 0:72000, 1:73000, ..., 3:79000; two pages at 3:80000.
        for seed in 0..10 {
            store.append(&page(seed)).unwrap();
        }
        store.append(&page(10)).unwrap();
        store.append(&Page { start: SourcePos::new(3, 80_000), ..Page::default() }).unwrap();
        let holding = |spine, byte| store.page_holding(SourcePos::new(spine, byte)).unwrap();
        assert_eq!(store.start(4).unwrap(), SourcePos::new(1, 74_000));
        assert_eq!(holding(0, 0), Some(0), "before the first start: the first page");
        assert_eq!(holding(0, 70_000), Some(0));
        assert_eq!(holding(0, 71_999), Some(1));
        assert_eq!(holding(0, 4_000_000), Some(2), "the rest of file 0");
        assert_eq!(holding(1, 74_000), Some(4));
        assert_eq!(holding(3, 80_000), Some(11), "the last of equal starts");
        assert_eq!(holding(9, 0), Some(11));
        assert_eq!(store.start(12).unwrap_err().kind(), io::ErrorKind::NotFound);
        // The same after the file is opened again.
        drop(store);
        let store = PageStore::open(&path, KEY).unwrap();
        assert_eq!(store.page_holding(SourcePos::new(1, 74_500)).unwrap(), Some(4));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_page_record_holds_its_start_and_no_word_indexes() {
        // 6 bytes of start and 2 of count; a line of one word: kind, x, y, style, count, and
        // the word: x, style, length, text.
        let page = Page {
            elements: vec![PageElement::Line {
                line: TextLine {
                    words: vec![LineWord { text: b"ab".to_vec(), x: 3, style: Style::Bold }],
                    style: BlockStyle::Left,
                },
                x: 1,
                y: 2,
            }],
            start: SourcePos::new(0x0102, 0x0304_0506),
        };
        let record = encode(&page).unwrap();
        assert_eq!(record, [2, 1, 6, 5, 4, 3, 1, 0, 0, 1, 0, 2, 0, 1, 1, 0, 3, 0, 1, 2, 0, b'a', b'b']);
        assert_eq!(decode(&record).unwrap(), page);
    }

    #[test]
    fn damaged_records_are_reported() {
        assert!(decode(&[0, 0, 0, 0, 0, 0, 1, 0, 0]).is_err());
        assert!(decode(&[0, 0, 0, 0]).is_err(), "a start cut short");
        let mut record = encode(&page(1)).unwrap();
        record[13] = 9; // block style
        assert!(decode(&record).is_err());
        let mut record = encode(&page(1)).unwrap();
        record[8] = 5; // element kind
        assert!(decode(&record).is_err());
        let record = encode(&page(1)).unwrap();
        assert!(decode(&record[..record.len() - 1]).is_err());
    }
}
