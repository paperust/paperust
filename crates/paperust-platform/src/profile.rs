//! The memory profile a board gives, and the limits it sets (D8 of
//! `docs/ARCHITECTURE_REVIEW.md`): one code base for every board, the same features, with the
//! limits and the quality set by the profile at run time.

/// How much memory a board has to spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Profile {
    /// The ESP32-C3 boards (X3, X4): about 380 KB of heap and no PSRAM, so large blocks may not
    /// be there when they are needed.
    Lite,
    /// The ESP32-S3 with 8 MB of PSRAM (X4 Pro), and the PC.
    Full,
}

impl Profile {
    /// The limits of this profile.
    pub const fn limits(self) -> Limits {
        match self {
            Profile::Lite => Limits {
                sleep_image_block: Some(SLEEP_IMAGE_BLOCK),
                note_block: Some(NOTE_BLOCK),
                remote_parked: 2,
                zip_entries: 4096,
                glyph_cache: 16 * 1024,
                book_with_radio: false,
                image_memory: 120 * 1024,
                image_max_size: (2048, 3072),
                search_hits: 100,
                hyphen_files: 1,
                hyphen_file_bytes: HYPHEN_FILE_BYTES_LITE,
                hyphen_reserve: Some(HYPHEN_RESERVE),
                catalog_entries: 20,
                catalog_kept: 0,
                tls: false,
            },
            Profile::Full => Limits {
                sleep_image_block: None,
                note_block: None,
                remote_parked: 4,
                zip_entries: 10_000,
                glyph_cache: 32 * 1024,
                book_with_radio: true,
                image_memory: 1024 * 1024,
                image_max_size: (8192, 8192),
                search_hits: 500,
                hyphen_files: 2,
                hyphen_file_bytes: 1024 * 1024,
                hyphen_reserve: None,
                catalog_entries: 50,
                catalog_kept: 128 * 1024,
                tls: true,
            },
        }
    }
}

/// The largest pattern file read on [`Profile::Lite`]: Polish (16 KiB), Czech (18 KiB),
/// Estonian (19 KiB) and the smaller files fit, Dutch (64 KiB) does not. With such a file the
/// peak of a book's layout stays under that of a book of pictures (`just heap`: about 150 KiB for
/// the Dutch novel cold as EPUB without its file, 187 KiB for `images.epub` on the X3).
const HYPHEN_FILE_BYTES_LITE: usize = 32 * 1024;

/// The free block that must be left beside a pattern file read on [`Profile::Lite`]: what the
/// layout takes after the file is read (`just heap`, the Dutch novel on the X3: 76 KiB cold as
/// EPUB, 84 KiB laid out to its end, for the inflater, the parser and the page store), with
/// 12 KiB to spare.
const HYPHEN_RESERVE: usize = 96 * 1024;

/// The largest free block the conversion of the custom sleep image needs on [`Profile::Lite`]:
/// its peak, measured with `just heap` at 2048 × 3072 (103 KiB for a progressive JPEG), with room
/// to spare, so that its allocations cannot fail on a fragmented heap.
const SLEEP_IMAGE_BLOCK: usize = 112 * 1024;

/// The largest free block a note needs to open on [`Profile::Lite`], the layout of the book
/// stopped: the inflater of an EPUB file (its 32 KiB window and its state in one block, 42 KiB
/// measured with `just heap`), with room to spare.
const NOTE_BLOCK: usize = 48 * 1024;

/// The limits a [`Profile`] sets: the values of the product that differ between the boards.
/// The libraries of their own repositories keep their own limits, or take them as parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The largest free block the allocator must be able to give before the custom sleep image
    /// is converted; `None`: the conversion is not held back for memory.
    pub sleep_image_block: Option<usize>,
    /// The largest free block the allocator must be able to give before a note opens (G1);
    /// short of it, a notice says so instead of the note. With a value, the layout of the book
    /// stops first, its parser freed, and goes on later where its last part starts: 48 KiB on
    /// [`Profile::Lite`]. `None`: the note opens beside the layout ([`Profile::Full`]).
    pub note_block: Option<usize>,
    /// Requests of the remote image's API that may wait at once (`paperust-remote`).
    pub remote_parked: usize,
    /// Entries of a zip archive (an EPUB book, a book in an archive, an archive browsed as a
    /// folder) that opens: the index of paperust-formats takes 8 bytes each, in one block.
    /// 4096 (32 KiB) on [`Profile::Lite`]; on [`Profile::Full`] the 10,000 of paperust-formats
    /// (80 KB).
    pub zip_entries: usize,
    /// The budget in bytes of the glyph cache of a font family read from the card in place
    /// (`GlyphCache` of paperust-fonts): 16 KiB on [`Profile::Lite`], 32 KiB on
    /// [`Profile::Full`]. Before, such a family was read into memory whole, about 220 KB a face.
    pub glyph_cache: usize,
    /// The open book stays in memory while the radio is on. False on [`Profile::Lite`]: the
    /// book closes, its place saved, before the radio goes on, and opens there again when the
    /// radio is off (exclusive reading and network modes, D8), as the Wi-Fi driver and lwIP
    /// take what a book being read holds. True on [`Profile::Full`].
    pub book_with_radio: bool,
    /// The working memory of one picture conversion (the `MemoryBudget` of paperust-image):
    /// 120 KiB on [`Profile::Lite`], what the converters took before for the largest picture
    /// they accepted (a progressive JPEG 2048 pixels wide), so that nothing past it is tried on
    /// a fragmented heap; 1 MiB of PSRAM on [`Profile::Full`].
    pub image_memory: usize,
    /// The largest picture converted, in pixels: 2048 x 3072 on [`Profile::Lite`], as before;
    /// 8192 x 8192 on [`Profile::Full`], where the time a conversion takes is the limit.
    pub image_max_size: (u32, u32),
    /// The matches of a search in the book (G4) kept at once, each with a short piece of the
    /// text around it within 128 bytes a match: 100 on [`Profile::Lite`] (12,800 bytes of text
    /// and 2,400 of matches, reserved with the first and kept while the book is read); 500 on
    /// [`Profile::Full`]. The search stops at them, and goes on from there with the next ones
    /// in their place.
    pub search_hits: usize,
    /// The pattern files of hyphenation from the card (G9) kept at once: 1 on
    /// [`Profile::Lite`], let go when the book closes; the last 2 used on [`Profile::Full`].
    pub hyphen_files: usize,
    /// The largest pattern file read, in bytes: 32 KiB on [`Profile::Lite`], 1 MiB on
    /// [`Profile::Full`]. A file is read whole and kept as it is.
    pub hyphen_file_bytes: usize,
    /// The free block that must be left beside a pattern file for it to be read; `None`: no
    /// check ([`Profile::Full`]). 96 KiB on [`Profile::Lite`].
    pub hyphen_reserve: Option<usize>,
    /// Entries of a feed of a book catalog in memory at once; "More" gives the next ones.
    pub catalog_entries: usize,
    /// Bytes of the pages of a catalog kept for Back; past them a page is asked for again: none
    /// on [`Profile::Lite`], 128 KiB on [`Profile::Full`].
    pub catalog_kept: usize,
    /// The image has TLS, for `https` addresses; [`Profile::Lite`] has no memory for it (D8).
    pub tls: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Board;

    /// The values each board had before they were gathered here: the custom sleep image waited
    /// for a block of 112 KiB on the C3 only, and the remote API let 2 requests wait on the C3,
    /// 4 on the X4 Pro. Zip archives had at most 10,000 entries everywhere; the C3 takes 4096.
    /// A family from the card was read whole; it is read in place through a glyph cache of
    /// 16 KiB on the C3 and 32 KiB on the X4 Pro. The C3 closes the open book while the radio is
    /// on; the X4 Pro keeps it. Pictures were converted within 2048 x 3072 everywhere (and
    /// progressive JPEG files within 512 KiB); the C3 keeps the size with the memory it took, the
    /// X4 Pro takes 8192 x 8192 within 1 MiB. A search keeps 100 matches on the C3, 500 on the
    /// X4 Pro. The C3 keeps one pattern file of up to 32 KiB, read beside a free block of
    /// 96 KiB; the X4 Pro the last two used, of up to 1 MiB. The C3 has 20 entries of a book
    /// catalog at a time and no page kept, the X4 Pro 50 and 128 KiB, and TLS.
    #[test]
    fn the_limits_of_each_board_are_the_values_it_had() {
        for board in Board::ALL {
            let limits = board.profile().limits();
            match board {
                Board::X4Pro => {
                    assert_eq!(board.profile(), Profile::Full);
                    assert_eq!(
                        limits,
                        Limits {
                            sleep_image_block: None,
                            note_block: None,
                            remote_parked: 4,
                            zip_entries: 10_000,
                            glyph_cache: 32_768,
                            book_with_radio: true,
                            image_memory: 1_048_576,
                            image_max_size: (8192, 8192),
                            search_hits: 500,
                            hyphen_files: 2,
                            hyphen_file_bytes: 1_048_576,
                            hyphen_reserve: None,
                            catalog_entries: 50,
                            catalog_kept: 131_072,
                            tls: true,
                        }
                    );
                }
                Board::X4 | Board::X3 => {
                    assert_eq!(board.profile(), Profile::Lite);
                    assert_eq!(
                        limits,
                        Limits {
                            sleep_image_block: Some(114_688),
                            note_block: Some(49_152),
                            remote_parked: 2,
                            zip_entries: 4096,
                            glyph_cache: 16_384,
                            book_with_radio: false,
                            image_memory: 122_880,
                            image_max_size: (2048, 3072),
                            search_hits: 100,
                            hyphen_files: 1,
                            hyphen_file_bytes: 32_768,
                            hyphen_reserve: Some(98_304),
                            catalog_entries: 20,
                            catalog_kept: 0,
                            tls: false,
                        }
                    );
                }
            }
        }
    }
}
