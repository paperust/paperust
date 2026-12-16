//! The custom sleep image: a picture uploaded through the web file manager to `sleep/image` of
//! the reader's folder on the card ([`crate::DATA_DIR`]), shown on the sleep screen when the
//! setting "Sleep screen" is "Custom image".
//!
//! The picture (JPEG, PNG or BMP, recognised by its first bytes) is converted once, at the first
//! sleep after it came, into `sleep/frame.bmp`: a black-and-white frame that fits the screen of
//! the board, made by the converter of the covers (`paperust_image::convert_image`, scaled and
//! dithered row by row). Every later sleep draws the frame as the cover is drawn. The web server
//! removes the frame with every new picture; a frame that does not fit the screen (a card moved
//! to another board) or is older than the picture is made again.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use paperust_image::{BmpReader, ConvertConfig, convert_image, is_packed_cover};

/// The folder of the picture and its frame, in the reader's folder on the card.
pub const SLEEP_DIR: &str = "sleep";
/// The picture as uploaded.
pub const IMAGE_FILE: &str = "image";
/// The picture converted for the screen.
pub const FRAME_FILE: &str = "frame.bmp";

/// The frame of the custom sleep image for a screen of `width` × `height` (portrait), made from
/// the picture if needed; `None` without a picture or when it cannot be converted.
///
/// The conversion is the one of the covers: memory depends on the width of the picture only
/// (at most 2048 pixels, one row or band of rows at a time), never on its height or file size.
pub fn frame(data_root: &Path, width: i32, height: i32) -> Option<PathBuf> {
    let folder = data_root.join(SLEEP_DIR);
    let image = folder.join(IMAGE_FILE);
    let frame = folder.join(FRAME_FILE);
    let image_time = fs::metadata(&image).ok().filter(fs::Metadata::is_file)?.modified().ok();
    let frame_time = fs::metadata(&frame).ok().and_then(|meta| meta.modified().ok());
    let current = match (image_time, frame_time) {
        (Some(image), Some(frame)) => frame >= image,
        // A file system without times: the web server removes the frame with a new picture.
        (None, Some(_)) => true,
        _ => false,
    };
    if current && fits(&frame, width, height) {
        return Some(frame);
    }
    convert(&image, &frame, width, height).then_some(frame)
}

/// Whether `path` is a complete frame within `width` × `height`.
fn fits(path: &Path, width: i32, height: i32) -> bool {
    let Ok(file) = File::open(path) else { return false };
    BmpReader::new(BufReader::new(file), false).is_ok_and(|bitmap| is_packed_cover(&bitmap, width, height))
}

/// Converts the picture into the frame, through a temporary file; a failed conversion leaves no
/// frame.
fn convert(image: &Path, frame: &Path, width: i32, height: i32) -> bool {
    let part = frame.with_extension("part");
    // Black and white with dithering, as the covers: the sleep screen is a black-and-white frame.
    let config = ConvertConfig { max_width: width, max_height: height, one_bit: true, progressive_jpeg: true };
    let converted = (|| -> Result<(), paperust_image::ConvertError> {
        let input = BufReader::new(File::open(image)?);
        let mut output = BufWriter::new(File::create(&part)?);
        convert_image(input, &mut output, &config, &mut || false)?;
        output.into_inner().map_err(|error| error.into_error())?.sync_all()?;
        Ok(())
    })();
    if converted.is_ok() && fits(&part, width, height) && fs::rename(&part, frame).is_ok() {
        return true;
    }
    let _ = fs::remove_file(&part);
    let _ = fs::remove_file(frame);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn every_format_becomes_a_frame_that_fits_the_screen() {
        let root = data_root("formats");
        for name in ["jpeg420.jpg", "jpeg_progressive.jpg", "png_fixed.png", "photo24.bmp", "palette8.bmp"] {
            fs::copy(images().join(name), root.join(SLEEP_DIR).join(IMAGE_FILE)).unwrap();
            let _ = fs::remove_file(root.join(SLEEP_DIR).join(FRAME_FILE));
            let frame = frame(&root, 100, 100).unwrap_or_else(|| panic!("{name}"));
            let (width, height) = size(&frame);
            assert!(width <= 100 && height <= 100 && (width == 100 || height == 100), "{name}: {width}x{height}");
            assert!(fits(&frame, 100, 100));
            assert!(!root.join(SLEEP_DIR).join("frame.part").exists());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_frame_is_made_once_and_again_for_another_screen() {
        let root = data_root("again");
        fs::copy(images().join("jpeg444.jpg"), root.join(SLEEP_DIR).join(IMAGE_FILE)).unwrap();
        let made = frame(&root, 480, 800).unwrap();
        assert_eq!(size(&made), (200, 150), "a small picture is not enlarged");
        // Kept: a frame drawn over is not made again.
        let written = fs::metadata(&made).unwrap().modified().unwrap();
        assert_eq!(frame(&root, 480, 800), Some(made.clone()));
        assert_eq!(fs::metadata(&made).unwrap().modified().unwrap(), written);
        // A screen it does not fit: made again.
        assert_eq!(size(&frame(&root, 100, 100).unwrap()), (100, 75));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn no_picture_or_a_bad_one_gives_no_frame() {
        let root = data_root("bad");
        assert_eq!(frame(&root, 480, 800), None, "no picture");
        let image = root.join(SLEEP_DIR).join(IMAGE_FILE);
        for name in ["png_crc.png", "png_interlaced.png", "jpeg_too_wide.jpg"] {
            fs::copy(images().join(name), &image).unwrap();
            assert_eq!(frame(&root, 480, 800), None, "{name}");
            assert!(!root.join(SLEEP_DIR).join(FRAME_FILE).exists(), "{name}");
        }
        fs::write(&image, b"GIF89a not a picture the reader reads").unwrap();
        assert_eq!(frame(&root, 480, 800), None);
        // A picture removed after its frame was made: no frame either.
        fs::copy(images().join("jpeg444.jpg"), &image).unwrap();
        assert!(frame(&root, 480, 800).is_some());
        fs::remove_file(&image).unwrap();
        assert_eq!(frame(&root, 480, 800), None);
        fs::remove_dir_all(&root).unwrap();
    }
}
