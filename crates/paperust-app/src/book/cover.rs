//! The cover of a book and its home-screen thumbnail, kept in the book's working folder.
//!
//! paperust-formats finds the cover ([`find_cover`]); here it is converted into `cover.bmp`, at
//! most the size of the screen, in black and white, and reduced into the thumbnail of the home
//! screen, `thumb.bmp`, to fit 320 × 440 (`home_thumbnail` of the C++ firmware). A search that
//! found nothing leaves a mark, so that it is not repeated.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use paperust_formats::cover::{CoverStep, find_cover};
use paperust_formats::{BookSource, Format, ZipLimits};
use paperust_image::{
    BmpReader, ConvertConfig, ConvertError, MemoryBudget, THUMBNAIL_MAX_HEIGHT, THUMBNAIL_MAX_WIDTH, convert_image,
    is_packed_cover, reduce_packed_cover, thumbnail_size,
};

pub const COVER_FILE: &str = "cover.bmp";
pub const THUMBNAIL_FILE: &str = "thumb.bmp";
/// Left by a book without a cover image next to it (text, Markdown, HTML), so the search is not
/// repeated; by a cover that gives no thumbnail. Not left when a picture was over the memory
/// budget or the heap could not give its buffers: those are tried again at the next request.
const COVER_FAILED: &str = ".cover.failed";
const THUMBNAIL_FAILED: &str = ".thumb.failed";
/// What the markers hold. A marker of an older firmware is empty: it may stand for a cover that
/// failed only for its size (progressive JPEG over 512 KiB), so it is tried once more.
const MARKER_TEXT: &str = "failed";

/// Whether the marker at `path` stops a new attempt; an older one is removed instead, so the
/// attempt is made once more.
fn marker_holds(path: &Path) -> bool {
    match fs::read(path) {
        Ok(text) if text == MARKER_TEXT.as_bytes() => true,
        Ok(_) => {
            let _ = fs::remove_file(path);
            false
        }
        Err(_) => false,
    }
}

fn write_marker(path: &Path) {
    let _ = fs::write(path, MARKER_TEXT);
}

/// What became of a request for a cover or a thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverOutcome {
    Ready(PathBuf),
    /// The book has no usable cover.
    Unavailable,
    /// `should_abort` asked to stop; the next request starts again.
    Cancelled,
}

/// The size of a cover: the screen in its reading orientation (480 × 800 on the X4), as
/// `CoverHelpers::convertImageToBmp` takes it. Covers are always black and white: C++ accepts
/// only a 1-bit cover (`validateCover`), so a 2-bit one never counts there either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverRequest {
    pub max_width: i32,
    pub max_height: i32,
    /// The limits of the book's archive, if it is in one or is one.
    pub zip: ZipLimits,
    /// What the conversion of the picture may take ([`crate::book::image_budget`]).
    pub images: MemoryBudget,
}

/// Converts the image at `input` into the cover of `work_dir`; `short` is set when the picture
/// failed for want of memory (over the budget, or the heap), not for what it is.
fn convert(
    work_dir: &Path,
    request: CoverRequest,
    input: &Path,
    should_abort: &mut dyn FnMut() -> bool,
    short: &mut bool,
) -> CoverStep {
    let cover = work_dir.join(COVER_FILE);
    let part = work_dir.join(format!("{COVER_FILE}.part"));
    let config =
        ConvertConfig { budget: request.images, ..ConvertConfig::new(request.max_width, request.max_height, true) };
    let converted = (|| -> Result<(), ConvertError> {
        let input = BufReader::with_capacity(crate::book::PICTURE_READ_BUFFER, File::open(input)?);
        let mut output = BufWriter::new(File::create(&part)?);
        convert_image(input, &mut output, &config, should_abort)?;
        output.into_inner().map_err(|error| error.into_error())?.sync_all()?;
        Ok(())
    })();
    *short |= matches!(converted, Err(ConvertError::TooLarge | ConvertError::OutOfMemory));
    let valid = converted.is_ok() && cover_is_valid(&part, 0, 0);
    if !valid || fs::rename(&part, &cover).is_err() {
        let _ = fs::remove_file(&part);
        return if should_abort() { CoverStep::Cancelled } else { CoverStep::NotFound };
    }
    CoverStep::Done
}

/// `validateBmp`: whether the file is a complete 1-bit top-down BMP within the size (0: any).
fn cover_is_valid(path: &Path, max_width: i32, max_height: i32) -> bool {
    let Ok(file) = File::open(path) else { return false };
    let Ok(bitmap) = BmpReader::new(BufReader::new(file), false) else { return false };
    is_packed_cover(&bitmap, max_width, max_height)
}

/// Makes the cover of the book, `cover.bmp` in `work_dir`, or finds the one made before.
///
/// As in C++, an EPUB book searches again on every request until it has a cover, while the
/// other formats leave `.cover.failed` after a search that found nothing usable and do not
/// search again while it is there.
/// The cover made before for the book of `work_dir`, without reading the book.
pub fn cached_cover(work_dir: &Path) -> Option<PathBuf> {
    let cover = work_dir.join(COVER_FILE);
    cover_is_valid(&cover, 0, 0).then_some(cover)
}

pub fn book_cover(
    source: &BookSource,
    work_dir: &Path,
    request: CoverRequest,
    should_abort: &mut dyn FnMut() -> bool,
) -> CoverOutcome {
    let Some(format) = source.format() else { return CoverOutcome::Unavailable };
    if format == Format::Epub {
        epub_book_cover(source, work_dir, request, should_abort)
    } else {
        marked_book_cover(source, work_dir, request, should_abort)
    }
}

/// The search of paperust-formats, converting what it finds into the cover.
fn search(
    source: &BookSource,
    work_dir: &Path,
    request: CoverRequest,
    should_abort: &mut dyn FnMut() -> bool,
) -> (CoverStep, bool) {
    let mut short = false;
    let mut convert = |input: &Path, should_abort: &mut dyn FnMut() -> bool| {
        convert(work_dir, request, input, should_abort, &mut short)
    };
    let step = find_cover(source, work_dir, &mut convert, should_abort, request.zip);
    (step, short)
}

/// `finish` of `Epub::generateCoverBmp`, and the end of the others: a cover made while a stop
/// was asked for is thrown away.
fn finish(work_dir: &Path, should_abort: &mut dyn FnMut() -> bool, step: CoverStep) -> CoverStep {
    let cover = work_dir.join(COVER_FILE);
    if should_abort() {
        let _ = fs::remove_file(&cover);
        return CoverStep::Cancelled;
    }
    match step {
        CoverStep::Done if cover_is_valid(&cover, 0, 0) => CoverStep::Done,
        CoverStep::Cancelled => CoverStep::Cancelled,
        _ => CoverStep::NotFound,
    }
}

fn outcome(work_dir: &Path, step: CoverStep) -> CoverOutcome {
    match step {
        CoverStep::Done => CoverOutcome::Ready(work_dir.join(COVER_FILE)),
        CoverStep::NotFound => CoverOutcome::Unavailable,
        CoverStep::Cancelled => CoverOutcome::Cancelled,
    }
}

/// `Epub::generateCoverBmp`.
fn epub_book_cover(
    source: &BookSource,
    work_dir: &Path,
    request: CoverRequest,
    should_abort: &mut dyn FnMut() -> bool,
) -> CoverOutcome {
    if should_abort() {
        return CoverOutcome::Cancelled;
    }
    if fs::create_dir_all(work_dir).is_err() {
        return CoverOutcome::Unavailable;
    }
    let cover = work_dir.join(COVER_FILE);
    if cover_is_valid(&cover, 0, 0) {
        return CoverOutcome::Ready(cover);
    }
    let _ = fs::remove_file(&cover);
    let (step, _) = search(source, work_dir, request, should_abort);
    let step = finish(work_dir, should_abort, step);
    if let CoverStep::Done = step {
        // A new cover may give the thumbnail that failed before.
        let _ = fs::remove_file(work_dir.join(THUMBNAIL_FAILED));
    }
    outcome(work_dir, step)
}

/// `Fb2::generateCoverBmp`, `Txt::generateCoverBmp` and the like.
fn marked_book_cover(
    source: &BookSource,
    work_dir: &Path,
    request: CoverRequest,
    should_abort: &mut dyn FnMut() -> bool,
) -> CoverOutcome {
    let cover = work_dir.join(COVER_FILE);
    let marker = work_dir.join(COVER_FAILED);
    if cover_is_valid(&cover, 0, 0) {
        let _ = fs::remove_file(&marker);
        return CoverOutcome::Ready(cover);
    }
    let _ = fs::remove_file(&cover);
    if marker_holds(&marker) {
        return CoverOutcome::Unavailable;
    }
    if fs::create_dir_all(work_dir).is_err() {
        return CoverOutcome::Unavailable;
    }
    let (step, short) = search(source, work_dir, request, should_abort);
    let step = finish(work_dir, should_abort, step);
    match step {
        CoverStep::Done => {
            let _ = fs::remove_file(&marker);
        }
        // A picture that wanted more memory is tried again at the next request.
        CoverStep::NotFound if !short => write_marker(&marker),
        CoverStep::NotFound | CoverStep::Cancelled => {}
    }
    outcome(work_dir, step)
}

/// Makes the home-screen thumbnail of the book, `thumb.bmp` in `work_dir`, from its cover, or
/// finds the one made before: `home_thumbnail::generateFromCover` after the cover.
pub fn book_thumbnail(
    source: &BookSource,
    work_dir: &Path,
    request: CoverRequest,
    should_abort: &mut dyn FnMut() -> bool,
) -> CoverOutcome {
    let thumbnail = work_dir.join(THUMBNAIL_FILE);
    let marker = work_dir.join(THUMBNAIL_FAILED);
    if cover_is_valid(&thumbnail, THUMBNAIL_MAX_WIDTH, THUMBNAIL_MAX_HEIGHT) {
        let _ = fs::remove_file(&marker);
        return CoverOutcome::Ready(thumbnail);
    }
    let cover = match book_cover(source, work_dir, request, should_abort) {
        CoverOutcome::Ready(cover) => cover,
        other => return other,
    };
    if marker_holds(&marker) {
        return CoverOutcome::Unavailable;
    }
    if should_abort() {
        return CoverOutcome::Cancelled;
    }
    let part = work_dir.join(format!("{THUMBNAIL_FILE}.part"));
    let reduced = (|| -> Result<(), ConvertError> {
        let mut bitmap = BmpReader::new(BufReader::new(File::open(&cover)?), false)?;
        if !is_packed_cover(&bitmap, 0, 0) {
            return Err(ConvertError::Unsupported);
        }
        let (width, height) = thumbnail_size(bitmap.width(), bitmap.height());
        if (width, height) == (bitmap.width(), bitmap.height()) {
            fs::copy(&cover, &part)?;
            return Ok(());
        }
        let mut output = BufWriter::new(File::create(&part)?);
        reduce_packed_cover(&mut bitmap, &mut output, width, height, should_abort)?;
        output.into_inner().map_err(|error| error.into_error())?.sync_all()?;
        Ok(())
    })();
    if matches!(reduced, Err(ConvertError::Aborted)) || should_abort() {
        let _ = fs::remove_file(&part);
        return CoverOutcome::Cancelled;
    }
    if reduced.is_ok()
        && cover_is_valid(&part, THUMBNAIL_MAX_WIDTH, THUMBNAIL_MAX_HEIGHT)
        && fs::rename(&part, &thumbnail).is_ok()
    {
        let _ = fs::remove_file(&marker);
        return CoverOutcome::Ready(thumbnail);
    }
    let _ = fs::remove_file(&part);
    write_marker(&marker);
    CoverOutcome::Unavailable
}
