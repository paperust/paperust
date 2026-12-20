//! The custom sleep image: a picture uploaded through the web file manager to `sleep/image` of
//! the reader's folder on the card ([`crate::DATA_DIR`]), shown on the sleep screen when the
//! setting "Sleep screen" is "Custom image".
//!
//! The picture (JPEG, PNG or BMP, recognised by its first bytes) is converted once into
//! `sleep/frame.bmp`: a black-and-white frame that fits the screen of the board, made by the
//! converter of the covers (`paperust_image::convert_image`, scaled and dithered row by row).
//! Every later sleep draws the frame as the cover is drawn.
//!
//! `sleep/frame.src` records what the frame was made from: the length and the modification time
//! of the picture as the card gives them (on the device not a real time, only a mark that
//! changes with the file), the screen size and the memory budget of the conversion, followed by
//! `ok`, or by `failed` for a picture that could not be converted, which is then not tried again.
//! Any difference (a new picture, another board, a larger budget) makes the frame again. The web server removes the frame and the record with
//! every new picture.

use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

#[cfg(test)]
use paperust_hal::storage::ReadFile;
use paperust_hal::storage::{Storage, WriteFile};
use paperust_image::{BmpReader, ConvertConfig, MemoryBudget, convert_image, is_packed_cover};

/// The folder of the picture and its frame, in the reader's folder on the card.
pub const SLEEP_DIR: &str = "sleep";
/// The picture as uploaded.
pub const IMAGE_FILE: &str = "image";
/// The picture converted for the screen.
pub const FRAME_FILE: &str = "frame.bmp";
/// What the frame was made from, or that the picture failed.
pub const STAMP_FILE: &str = "frame.src";

/// The frame of the custom sleep image for a screen of `width` × `height` (portrait); `None`
/// without a picture, when it cannot be converted, or when there is no frame of the picture yet
/// and `may_convert` is false (the caller lacks the memory now: a later sleep makes it).
///
/// The conversion is the one of the covers, within `budget`: memory depends on the width of the
/// picture only (one row or band of rows at a time), never on its height or file size.
pub fn frame(
    storage: &dyn Storage,
    data_root: &Path,
    width: i32,
    height: i32,
    budget: MemoryBudget,
    may_convert: bool,
) -> Option<PathBuf> {
    let folder = data_root.join(SLEEP_DIR);
    let image = folder.join(IMAGE_FILE);
    let frame = folder.join(FRAME_FILE);
    let stamp_path = folder.join(STAMP_FILE);
    let stamp = stamp(storage, &image, width, height, &budget)?;
    let recorded = storage.read_durable_to_string(&stamp_path).unwrap_or_default();
    if recorded == record(&stamp, MADE) && fits(storage, &frame, width, height) {
        return Some(frame);
    }
    if recorded == record(&stamp, FAILED) || !may_convert {
        return None;
    }
    // A conversion cut short by a power loss leaves no record, so it is made again.
    let _ = storage.remove_durable(&stamp_path);
    // A heap that could not give the buffers leaves no record: the next sleep tries again.
    let converted = convert(storage, &image, &frame, (width, height), budget)?;
    let outcome = if converted { MADE } else { FAILED };
    // Without a record the next sleep converts again: a card that cannot take it is not worse.
    let _ = storage.write_durable(&stamp_path, record(&stamp, outcome).as_bytes());
    converted.then_some(frame)
}

/// The outcomes of a conversion in [`STAMP_FILE`].
const MADE: &str = "ok";
const FAILED: &str = "failed";

/// The content of [`STAMP_FILE`] after a conversion.
fn record(stamp: &str, outcome: &str) -> String {
    format!("{stamp}\n{outcome}\n")
}

/// What identifies a picture, the screen it is converted for and the budget it is converted
/// within; `None` without a picture.
fn stamp(storage: &dyn Storage, image: &Path, width: i32, height: i32, budget: &MemoryBudget) -> Option<String> {
    let meta = storage.metadata(image).ok().filter(|meta| meta.is_file())?;
    let time = meta
        .modified
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or("-".to_string(), |since| format!("{}.{:09}", since.as_secs(), since.subsec_nanos()));
    let MemoryBudget { bytes, max_width, max_height } = budget;
    Some(format!("{} {time} {width}x{height} {bytes} {max_width}x{max_height}", meta.len))
}

/// Whether `path` is a complete frame within `width` × `height`.
fn fits(storage: &dyn Storage, path: &Path, width: i32, height: i32) -> bool {
    let Ok(file) = storage.open(path) else { return false };
    BmpReader::new(BufReader::new(file), false).is_ok_and(|bitmap| is_packed_cover(&bitmap, width, height))
}

/// Converts the picture into the frame, through a temporary file; a failed conversion leaves no
/// frame. `None` when the heap could not give the buffers within the budget.
fn convert(
    storage: &dyn Storage,
    image: &Path,
    frame: &Path,
    (width, height): (i32, i32),
    budget: MemoryBudget,
) -> Option<bool> {
    let part = frame.with_extension("part");
    // Black and white with dithering, as the covers: the sleep screen is a black-and-white frame.
    let config = ConvertConfig { budget, ..ConvertConfig::new(width, height, true) };
    let converted = (|| -> Result<(), paperust_image::ConvertError> {
        let (input, output) = streams(storage, image, &part)?;
        let input = BufReader::with_capacity(crate::book::PICTURE_READ_BUFFER, input);
        let mut output = BufWriter::new(output);
        convert_image(input, &mut output, &config, &mut || false)?;
        output.into_inner().map_err(|error| error.into_error())?.sync()?;
        Ok(())
    })();
    if converted.is_ok() && fits(storage, &part, width, height) {
        // FAT renames onto no existing file: the frame made for another screen, or one whose
        // record a power loss cut off, goes first. Without a frame the next sleep converts again.
        let _ = storage.remove_file(frame);
        if storage.rename(&part, frame).is_ok() {
            return Some(true);
        }
    }
    let _ = storage.remove_file(&part);
    let _ = storage.remove_file(frame);
    (!matches!(converted, Err(paperust_image::ConvertError::OutOfMemory))).then_some(false)
}

/// The picture and the frame being written, as the converter reads and writes them: `File`s, for
/// which paperust-formats builds the converter already (the covers), so that the image does not
/// hold a second copy of it. A storage without `File`s cannot convert, outside the tests.
#[cfg(not(test))]
fn streams(storage: &dyn Storage, image: &Path, part: &Path) -> std::io::Result<(std::fs::File, std::fs::File)> {
    std_streams(storage, image, part).unwrap_or_else(|| Err(std::io::ErrorKind::Unsupported.into()))
}

/// The `File`s of the picture and the frame being written; `None` for a storage without them.
fn std_streams(
    storage: &dyn Storage,
    image: &Path,
    part: &Path,
) -> Option<std::io::Result<(std::fs::File, std::fs::File)>> {
    let input = match storage.open_std(image)? {
        Ok(input) => input,
        Err(error) => return Some(Err(error)),
    };
    let output = storage.create_std(part)?;
    Some(output.map(|output| (input, output)))
}

/// In the tests, the `File`s where the storage has them, as on the device, and the boxed files
/// of any other storage: the card in memory too.
#[cfg(test)]
fn streams<'a>(
    storage: &'a dyn Storage,
    image: &Path,
    part: &Path,
) -> std::io::Result<(Box<dyn ReadFile + 'a>, Box<dyn WriteFile + 'a>)> {
    match std_streams(storage, image, part) {
        Some(files) => files.map(|(input, output)| (Box::new(input) as Box<dyn ReadFile>, Box::new(output) as _)),
        None => Ok((storage.open(image)?, storage.create(part)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};

    use paperust_hal::storage::StdStorage;

    fn images() -> PathBuf {
        Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images")
    }

    fn data_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-sleep-image-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(SLEEP_DIR)).unwrap();
        root
    }

    fn size(path: &Path) -> (i32, i32) {
        let bitmap = BmpReader::new(BufReader::new(File::open(path).unwrap()), false).unwrap();
        (bitmap.width(), bitmap.height())
    }

    fn written(path: &Path) -> std::time::SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn every_format_becomes_a_frame_that_fits_the_screen() {
        let root = data_root("formats");
        for name in ["jpeg420.jpg", "jpeg_progressive.jpg", "png_fixed.png", "photo24.bmp", "palette8.bmp"] {
            fs::copy(images().join(name), root.join(SLEEP_DIR).join(IMAGE_FILE)).unwrap();
            let _ = fs::remove_file(root.join(SLEEP_DIR).join(STAMP_FILE));
            let frame =
                frame(&StdStorage, &root, 100, 100, MemoryBudget::DEFAULT, true).unwrap_or_else(|| panic!("{name}"));
            let (width, height) = size(&frame);
            assert!(width <= 100 && height <= 100 && (width == 100 || height == 100), "{name}: {width}x{height}");
            assert!(!root.join(SLEEP_DIR).join("frame.part").exists());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_same_stamp_reuses_the_frame_and_another_makes_it_again() {
        let root = data_root("again");
        let image = root.join(SLEEP_DIR).join(IMAGE_FILE);
        fs::copy(images().join("jpeg444.jpg"), &image).unwrap();
        let made = frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true).unwrap();
        assert_eq!(size(&made), (200, 150), "a small picture is not enlarged");
        let first = written(&made);
        let record = fs::read_to_string(root.join(SLEEP_DIR).join(STAMP_FILE)).unwrap();
        assert!(record.ends_with(" 480x800 122880 2048x3072\nok\n"), "{record}");
        // The same picture and screen: kept, also when it may not be converted now.
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, false), Some(made.clone()));
        assert_eq!(written(&made), first);
        // Another screen (a card moved to another board): made again, even if it would fit.
        assert_eq!(
            frame(&StdStorage, &root, 528, 792, MemoryBudget::DEFAULT, false),
            None,
            "not converted without leave"
        );
        assert_eq!(size(&frame(&StdStorage, &root, 528, 792, MemoryBudget::DEFAULT, true).unwrap()), (200, 150));
        assert_eq!(size(&frame(&StdStorage, &root, 100, 100, MemoryBudget::DEFAULT, true).unwrap()), (100, 75));
        // A new picture under the old frame, whatever the times say: made again.
        fs::copy(images().join("png_fixed.png"), &image).unwrap();
        assert_eq!(
            frame(&StdStorage, &root, 100, 100, MemoryBudget::DEFAULT, false),
            None,
            "the old frame is not shown for a new picture"
        );
        assert_eq!(size(&frame(&StdStorage, &root, 100, 100, MemoryBudget::DEFAULT, true).unwrap()), (100, 66));
        // A frame without its record (a power loss after the conversion): made again.
        fs::remove_file(root.join(SLEEP_DIR).join(STAMP_FILE)).unwrap();
        assert!(frame(&StdStorage, &root, 100, 100, MemoryBudget::DEFAULT, true).is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_picture_that_fails_is_not_tried_again() {
        let root = data_root("failed");
        let image = root.join(SLEEP_DIR).join(IMAGE_FILE);
        fs::copy(images().join("png_interlaced.png"), &image).unwrap();
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None);
        let record = root.join(SLEEP_DIR).join(STAMP_FILE);
        assert!(fs::read_to_string(&record).unwrap().ends_with("\nfailed\n"));
        let marked = written(&record);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None);
        assert_eq!(written(&record), marked, "skipped while the stamp matches");
        // A good picture in its place is converted.
        fs::copy(images().join("jpeg444.jpg"), &image).unwrap();
        assert!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true).is_some());
        // A picture over the budget fails within it, and is made within a larger one (the card
        // in an X4 Pro).
        fs::copy(images().join("jpeg_too_wide.jpg"), &image).unwrap();
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None);
        assert!(fs::read_to_string(&record).unwrap().ends_with(" 122880 2048x3072\nfailed\n"));
        let full = MemoryBudget::new(1 << 20, 8192, 8192);
        assert!(frame(&StdStorage, &root, 480, 800, full, true).is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_picture_or_a_bad_one_gives_no_frame() {
        let root = data_root("bad");
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None, "no picture");
        let image = root.join(SLEEP_DIR).join(IMAGE_FILE);
        for name in ["png_crc.png", "png_interlaced.png", "jpeg_too_wide.jpg"] {
            fs::copy(images().join(name), &image).unwrap();
            let _ = fs::remove_file(root.join(SLEEP_DIR).join(STAMP_FILE));
            assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None, "{name}");
            assert!(!root.join(SLEEP_DIR).join(FRAME_FILE).exists(), "{name}");
        }
        fs::write(&image, b"GIF89a not a picture the reader reads").unwrap();
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None);
        // A picture removed after its frame was made: no frame either.
        fs::copy(images().join("jpeg444.jpg"), &image).unwrap();
        assert!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true).is_some());
        fs::remove_file(&image).unwrap();
        assert_eq!(frame(&StdStorage, &root, 480, 800, MemoryBudget::DEFAULT, true), None);
        fs::remove_dir_all(&root).unwrap();
    }
}
