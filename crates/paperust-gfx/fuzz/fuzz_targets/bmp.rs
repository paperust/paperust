#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use paperust_gfx::{Orientation, Renderer};
use paperust_image::{BmpReader, ConvertConfig, convert_bmp};
use paperust_platform::Framebuffer;

// A BMP from the card: headers, every row both ways, conversion at two sizes and drawing.
fuzz_target!(|data: &[u8]| {
    let Ok(mut bitmap) = BmpReader::new(Cursor::new(data), true) else { return };
    let mut raw = vec![0u8; bitmap.row_bytes()];
    let mut gray = vec![0u8; bitmap.width() as usize];
    let mut packed = vec![0u8; (bitmap.width() as usize).div_ceil(4)];
    for row in 0..bitmap.height() {
        let _ = bitmap.read_gray_row(&mut gray, &mut raw, row);
        let _ = bitmap.read_row(&mut packed, &mut raw, row);
    }
    for (max_width, max_height, one_bit) in [(0, 0, false), (37, 23, true)] {
        let config = ConvertConfig { max_width, max_height, one_bit, progressive_jpeg: true };
        let _ = convert_bmp(Cursor::new(data), &mut std::io::sink(), &config, &mut || false);
    }
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    let mut renderer = renderer.canvas(Orientation::Portrait);
    let _ = bitmap.rewind();
    renderer.draw_bitmap(&mut bitmap, -3, 5, 300, 200);
    if let Ok(mut bitmap) = BmpReader::new(Cursor::new(data), false) {
        renderer.draw_bitmap_streamed(&mut bitmap, 1, 1);
    }
});
