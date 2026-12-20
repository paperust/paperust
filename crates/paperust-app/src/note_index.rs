//! The notes of a book (G1): where the body of each note is in the source, so that the popup of
//! a note starts reading at it rather than at the start of its file.
//!
//! The index is a hint: a note it does not hold, or holds at a wrong place, is read from the
//! start of its file ([`paperust_doc::EventSource::select_note`]), which costs time and nothing
//! else. So it is a plain file, `notes.bin` beside `pages.bin`, created with the first note
//! found and appended to after every batch of the layout, synced with the pages. Only the books
//! whose format reads a note from where it is given have one
//! ([`paperust_formats::Format::seeks_notes`]: FB2); the others read the note's file anyway:
//! - a 32-byte header: the magic `PRNT`, the u16 version of this file, two zero bytes, the u64
//!   key of the pages ([`PagesKey`]: the book file, the layout settings, the versions of the
//!   layout and the parsers) and 16 zero bytes;
//! - records of 16 bytes: the u64 hash of the id of a note ([`NoteId::id`]), the u16 spine of its
//!   file, two zero bytes and the u32 byte of its body ([`SourcePos`]).
//!
//! The records come in the order of the layout, so the notes of the files from where the layout
//! goes on are cut off before it does ([`NoteIndex::open`]); a record cut short by a power loss
//! is cut off too. At most [`MAX_NOTES`] records are kept: a book with more reads the others from
//! the start of their files. Memory: the open file and a buffer of 512 bytes while it is read.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use paperust_doc::{NoteId, SourcePos};

use crate::page_store::PagesKey;

const MAGIC: &[u8; 4] = b"PRNT";
const VERSION: u16 = 1;
const HEADER_LEN: u64 = 32;
const RECORD_LEN: usize = 16;
/// Most notes kept: 256 KiB of records.
pub const MAX_NOTES: u64 = 16 * 1024;
/// Records read at a time while the index is searched or cut.
const RECORDS_PER_READ: usize = 32;

/// The file of the index in the working folder of a book.
pub fn path(dir: &Path) -> PathBuf {
    dir.join("notes.bin")
}

fn header(key: &PagesKey) -> [u8; HEADER_LEN as usize] {
    let mut header = [0; HEADER_LEN as usize];
    header[..4].copy_from_slice(MAGIC);
    header[4..6].copy_from_slice(&VERSION.to_le_bytes());
    header[8..16].copy_from_slice(&key.fingerprint().to_le_bytes());
    header
}

/// The index of a book while its layout goes on: appended to after every batch.
pub struct NoteIndex {
    path: PathBuf,
    header: [u8; HEADER_LEN as usize],
    /// `None` until a note is found, if there was no index.
    file: Option<File>,
    records: u64,
}

impl NoteIndex {
    /// Opens the index of the pages of `key` for a layout that goes on at the file `from` of
    /// the source (`0` from the start of the book): the records of the files before it stay,
    /// the others are cut off, as the layout finds their notes again. An index of other pages
    /// starts empty; without one, the file is made when the first note is appended.
    pub fn open(path: &Path, key: &PagesKey, from: u16) -> io::Result<Self> {
        let header = header(key);
        let mut file = match OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self { path: path.to_path_buf(), header, file: None, records: 0 });
            }
            Err(error) => return Err(error),
        };
        let mut found = [0; HEADER_LEN as usize];
        let same = file.read_exact(&mut found).is_ok() && found == header;
        let records = if same && from > 0 { records_before(&mut file, from)? } else { 0 };
        if !same {
            file.set_len(0)?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header)?;
        }
        file.set_len(HEADER_LEN + records * RECORD_LEN as u64)?;
        Ok(Self { path: path.to_path_buf(), header, file: Some(file), records })
    }

    /// Appends the notes of a batch, as many as fit in [`MAX_NOTES`].
    pub fn append(&mut self, notes: &[(NoteId, SourcePos)]) -> io::Result<()> {
        let room = usize::try_from(MAX_NOTES.saturating_sub(self.records)).unwrap_or(usize::MAX);
        if notes.is_empty() || room == 0 {
            return Ok(());
        }
        let file = match &mut self.file {
            Some(file) => file,
            None => {
                let mut file =
                    OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&self.path)?;
                file.write_all(&self.header)?;
                self.file.insert(file)
            }
        };
        file.seek(SeekFrom::Start(HEADER_LEN + self.records * RECORD_LEN as u64))?;
        let mut buffer = [[0; RECORD_LEN]; RECORDS_PER_READ];
        for chunk in notes[..notes.len().min(room)].chunks(RECORDS_PER_READ) {
            for (record, (note, pos)) in buffer.iter_mut().zip(chunk) {
                record[..8].copy_from_slice(&note.id.to_le_bytes());
                record[8..10].copy_from_slice(&note.spine.to_le_bytes());
                record[10..12].fill(0);
                record[12..].copy_from_slice(&pos.byte.to_le_bytes());
            }
            file.write_all(buffer[..chunk.len()].as_flattened())?;
            self.records += chunk.len() as u64;
        }
        Ok(())
    }

    /// Makes the appended notes durable, as [`crate::page_store::PageStore::sync`] the pages.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), |file| file.sync_all())
    }

    /// Where the body of `note` is, if the index holds it: [`find`] through the open file, as
    /// FatFs does not open a file again while it is open for writing.
    pub fn find(&mut self, note: NoteId) -> Option<u32> {
        find_record(self.file.as_mut()?, note)
    }
}

/// The count of the records before the first of a file from `from` on, the file read from its
/// first record.
fn records_before(file: &mut File, from: u16) -> io::Result<u64> {
    let mut kept = 0;
    let mut stop = false;
    each_record(file, &mut |record| {
        let spine = u16::from_le_bytes([record[8], record[9]]);
        stop = spine >= from;
        if !stop {
            kept += 1;
        }
        !stop
    })?;
    Ok(kept)
}

/// Calls `on_record` with every whole record from the first on, until it returns false.
fn each_record(file: &mut File, on_record: &mut dyn FnMut(&[u8; RECORD_LEN]) -> bool) -> io::Result<()> {
    file.seek(SeekFrom::Start(HEADER_LEN))?;
    let mut buffer = [0; RECORD_LEN * RECORDS_PER_READ];
    let mut read_records = 0u64;
    loop {
        let mut filled = 0;
        while filled < buffer.len() {
            match file.read(&mut buffer[filled..])? {
                0 => break,
                read => filled += read,
            }
        }
        for record in buffer[..filled].as_chunks::<RECORD_LEN>().0 {
            if read_records >= MAX_NOTES || !on_record(record) {
                return Ok(());
            }
            read_records += 1;
        }
        if filled < buffer.len() {
            return Ok(());
        }
    }
}

/// Where the body of `note` is, if the index of the pages of `key` at `path` holds it. While
/// the layout goes on, [`NoteIndex::find`] instead: the file is open for writing.
pub fn find(path: &Path, key: &PagesKey, note: NoteId) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut found = [0; HEADER_LEN as usize];
    file.read_exact(&mut found).ok()?;
    if found != header(key) {
        return None;
    }
    find_record(&mut file, note)
}

/// The byte of the body of `note` in the records of `file`, if they hold it.
fn find_record(file: &mut File, note: NoteId) -> Option<u32> {
    let mut at = None;
    each_record(file, &mut |record| {
        let [id @ .., s0, s1, _, _, b0, b1, b2, b3] = *record;
        if u64::from_le_bytes(id) == note.id && u16::from_le_bytes([s0, s1]) == note.spine {
            at = Some(u32::from_le_bytes([b0, b1, b2, b3]));
        }
        at.is_none()
    })
    .ok()?;
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: PagesKey = PagesKey { book_format: 3, layout: 5, parser: 4, settings: 1, source: 2 };

    fn note(spine: u16, id: u64, byte: u32) -> (NoteId, SourcePos) {
        (NoteId { spine, id }, SourcePos::new(spine, byte))
    }

    /// The notes found are kept by their ids, found in the open index between batches too; a
    /// layout that goes on at a file drops the notes from it on; another book or other settings start empty; a torn record is cut off.
    #[test]
    fn notes_are_found_and_the_index_follows_the_layout() {
        let dir = std::env::temp_dir().join(format!("paperust-notes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = path(&dir);
        let mut index = NoteIndex::open(&path, &KEY, 0).unwrap();
        // No file until a note is found.
        index.append(&[]).unwrap();
        index.sync().unwrap();
        assert_eq!(index.find(NoteId { spine: 0, id: 0 }), None);
        assert!(!path.exists(), "a book without notes has no index");
        let notes: Vec<_> = (0..100).map(|n| note(n / 40, u64::from(n) * 7, u32::from(n) * 10)).collect();
        index.append(&notes[..50]).unwrap();
        // Searched while it is open for writing, between batches.
        assert_eq!(index.find(NoteId { spine: 1, id: 49 * 7 }), Some(490));
        assert_eq!(index.find(NoteId { spine: 2, id: 99 * 7 }), None, "not yet found");
        index.append(&notes[50..]).unwrap();
        assert_eq!(index.find(NoteId { spine: 2, id: 99 * 7 }), Some(990));
        index.sync().unwrap();
        drop(index);
        let find = |key: &PagesKey, spine, id| find(&path, key, NoteId { spine, id });
        assert_eq!(find(&KEY, 1, 49 * 7), Some(490));
        assert_eq!(find(&KEY, 2, 99 * 7), Some(990));
        assert_eq!(find(&KEY, 1, 99 * 7), None, "another file");
        assert_eq!(find(&KEY, 0, 3), None);
        assert_eq!(find(&PagesKey { settings: 9, ..KEY }, 0, 0), None, "other pages");

        // The layout goes on at the file 1: its notes and those after it are found again.
        drop(NoteIndex::open(&path, &KEY, 1).unwrap());
        assert_eq!(find(&KEY, 0, 39 * 7), Some(390));
        assert_eq!(find(&KEY, 1, 40 * 7), None);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), HEADER_LEN + 40 * RECORD_LEN as u64);

        // A record cut short is not read, and goes when the layout goes on.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&[1, 2, 3]).unwrap();
        drop(file);
        assert_eq!(find(&KEY, 0, 39 * 7), Some(390));
        let mut index = NoteIndex::open(&path, &KEY, 3).unwrap();
        index.append(&[note(3, 5, 6)]).unwrap();
        drop(index);
        assert_eq!(find(&KEY, 3, 5), Some(6));

        // Other pages: the index starts empty.
        drop(NoteIndex::open(&path, &PagesKey { source: 7, ..KEY }, 1).unwrap());
        assert_eq!(std::fs::metadata(&path).unwrap().len(), HEADER_LEN);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
