//! Cases of the C++ unit tests `GfxRendererDrawBitmapTest` and `BmpPolarityRoundTripTest`, and
//! the scaling property `FixedPointScaleTest` checks.

use std::io::Cursor;

use paperust_gfx::{Canvas, Orientation, Renderer};
use paperust_image::BmpReader;
use paperust_platform::{Color, Framebuffer};

/// A 2-bit BMP with the panel's palette; `rows` holds the level of every pixel, top row first.
fn two_bit(rows: &[Vec<u8>], top_down: bool) -> BmpReader<Cursor<Vec<u8>>> {
    let (width, height) = (rows[0].len(), rows.len());
    let row_size = (width * 2).div_ceil(32) * 4;
    let mut stored: Vec<Vec<u8>> = rows
        .iter()
        .map(|levels| {
            let mut row = vec![0u8; row_size];
            for (x, level) in levels.iter().enumerate() {
                row[x / 4] |= level << (6 - (x % 4) * 2);
            }
            row
        })
        .collect();
    if !top_down {
        stored.reverse();
    }
    let mut data = Vec::new();
    paperust_image::write_header(&mut data, width as i32, height as i32, 2).unwrap();
    if !top_down {
        // The writer stores top-down; flip the sign of the height for bottom-up.
        data[22..26].copy_from_slice(&(height as i32).to_le_bytes());
    }
    data.extend(stored.concat());
    BmpReader::new(Cursor::new(data), false).unwrap()
}

/// A screen, drawn in the panel's native orientation so that logical and panel coordinates
/// agree.
fn screen(width: u16, height: u16) -> Renderer<'static> {
    Renderer::new(Framebuffer::new(width, height))
}

/// The frame in the panel's native orientation.
const NATIVE: Orientation = Orientation::LandscapeCounterClockwise;

fn black(renderer: &Canvas, x: i32, y: i32) -> bool {
    renderer.pixel(x, y) == Some(Color::Black)
}

#[test]
fn rows_land_where_the_storage_order_says() {
    // Logical rows from the top: black, dark gray, light gray, white.
    let rows: Vec<Vec<u8>> = (0..4).map(|level| vec![level; 4]).collect();
    for top_down in [true, false] {
        let mut screen = screen(16, 8);
        let mut renderer = screen.canvas(NATIVE);
        renderer.draw_bitmap(&mut two_bit(&rows, top_down), 0, 0, 0, 0);
        for y in 0..3 {
            assert!(black(&renderer, 0, y), "top_down {top_down}: row {y} is ink");
        }
        assert!(!black(&renderer, 0, 3), "top_down {top_down}: the white row is not drawn");
        assert!(!black(&renderer, 4, 0), "nothing right of the image");
    }
}

#[test]
fn scaling_samples_stored_rows() {
    // 8 rows, only the first stored row is ink. Scaling samples stored rows 0, 2, 4, 6, so that
    // row is drawn at the top of a top-down image and at the bottom of a bottom-up one, as in C++.
    for (top_down, ink_row) in [(true, 0), (false, 3)] {
        let mut rows = vec![vec![3u8; 8]; 8];
        rows[if top_down { 0 } else { 7 }] = vec![0; 8];
        let mut screen = screen(16, 16);
        let mut renderer = screen.canvas(NATIVE);
        renderer.draw_bitmap(&mut two_bit(&rows, top_down), 0, 0, 4, 4);
        for y in 0..8 {
            assert_eq!(black(&renderer, 0, y), y == ink_row, "top_down {top_down}: row {y}");
        }
        assert!(!black(&renderer, 4, ink_row), "scaled to four columns");
    }
}

#[test]
fn every_third_pixel_at_a_third_of_the_size() {
    // Columns 0, 3, 6, ... are ink; scaled by 1/3 every drawn column samples one of them.
    let row: Vec<u8> = (0..30).map(|x| if x % 3 == 0 { 0 } else { 3 }).collect();
    let mut screen = screen(32, 8);
    let mut renderer = screen.canvas(NATIVE);
    // Three rows: one would scale to none.
    renderer.draw_bitmap(&mut two_bit(&[row.clone(), row.clone(), row], true), 0, 0, 10, 0);
    for x in 0..10 {
        assert!(black(&renderer, x, 0), "column {x}");
    }
    assert!(!black(&renderer, 10, 0));
}

#[test]
fn a_fitted_cover_reaches_its_last_row() {
    // 450 x 691 into 320 x 440: the f32 scale makes 286 x 440, and the last row is drawn.
    let rows = vec![vec![0u8; 450]; 691];
    let mut screen = screen(800, 480);
    let mut renderer = screen.canvas(NATIVE);
    renderer.draw_bitmap(&mut two_bit(&rows, true), 0, 0, 320, 440);
    assert!(black(&renderer, 0, 439), "the fitted bottom row is drawn");
    assert!(!black(&renderer, 0, 440), "nothing below it");
}

#[test]
fn clipped_images_draw_their_visible_part() {
    let rows = vec![vec![0u8; 6]; 6];
    let mut screen = screen(8, 8);
    let mut renderer = screen.canvas(NATIVE);
    renderer.draw_bitmap(&mut two_bit(&rows, false), -2, 5, 0, 0);
    assert!(black(&renderer, 0, 5) && black(&renderer, 3, 7), "visible part drawn");
    assert!(!black(&renderer, 4, 5), "the image ends at x 3");
    assert!(!black(&renderer, 0, 4), "nothing above the image");
}

#[test]
fn images_far_off_the_screen_draw_nothing() {
    let rows = vec![vec![0u8; 6]; 6];
    for orientation in [NATIVE, Orientation::Portrait, Orientation::LandscapeClockwise, Orientation::PortraitInverted] {
        let mut screen = screen(8, 8);
        let mut canvas = screen.canvas(orientation);
        for (x, y) in [(i32::MIN, 0), (i32::MIN + 3, 2), (2, i32::MIN + 3), (i32::MAX - 3, 2)] {
            canvas.draw_bitmap(&mut two_bit(&rows, false), x, y, 0, 0);
        }
        assert!(canvas.dirty().is_empty(), "{orientation:?}: {:?}", canvas.dirty());
        assert!((0..8).all(|y| (0..8).all(|x| !black(&canvas, x, y))), "{orientation:?}: drawn");
    }
}

/// 16 x 2, 1 bit, bottom-up, palette black then white: the top row is 0x80 0x00, the bottom row
/// 0x7F 0x00 (the C++ "printout" bitmap). `inverted` swaps the palette and every bit, so the
/// picture stays the same.
fn printout_with(inverted: bool) -> BmpReader<Cursor<Vec<u8>>> {
    let mut data = Vec::new();
    paperust_image::write_header(&mut data, 16, 2, 1).unwrap();
    data[22..26].copy_from_slice(&2i32.to_le_bytes());
    let mut pixels = vec![0x7F, 0, 0, 0, 0x80, 0, 0, 0];
    if inverted {
        // Palette entry 0 white, entry 1 black.
        data[54..62].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0]);
        for (index, byte) in pixels.iter_mut().enumerate() {
            if index % 4 < 2 {
                *byte = !*byte;
            }
        }
    }
    data.extend(pixels);
    BmpReader::new(Cursor::new(data), false).unwrap()
}

fn printout() -> BmpReader<Cursor<Vec<u8>>> {
    printout_with(false)
}

#[test]
fn streaming_reads_the_white_bit_from_the_palette() {
    // The same picture with the palette the other way round: a clear bit is white now.
    let mut screen = screen(24, 8);
    let mut renderer = screen.canvas(NATIVE);
    assert!(renderer.draw_bitmap_streamed(&mut printout_with(true), 0, 0));
    assert!(!black(&renderer, 0, 0) && black(&renderer, 1, 0));
    assert!(!black(&renderer, 7, 1) && black(&renderer, 8, 1) && black(&renderer, 0, 1));
    assert!(black(&renderer, 15, 0), "0xFF is eight black pixels in this palette");
}

#[test]
fn plain_drawing_ignores_a_one_bit_palette() {
    // As in C++, `draw_bitmap` reads a set bit as white whatever the palette says.
    let mut screen = screen(24, 8);
    let mut renderer = screen.canvas(NATIVE);
    renderer.draw_bitmap(&mut printout_with(true), 0, 0, 0, 0);
    assert!(black(&renderer, 0, 0), "set bit 0 of the top row (clear in the file) is drawn as ink");
    assert!(!black(&renderer, 1, 0), "a set file bit is white");
}

#[test]
fn streamed_one_bit_bitmaps_follow_the_palette() {
    let mut screen = screen(24, 8);
    let mut renderer = screen.canvas(NATIVE);
    assert!(renderer.draw_bitmap_streamed(&mut printout(), 0, 0));
    assert!(!black(&renderer, 0, 0), "set bit stays white");
    assert!(black(&renderer, 1, 0), "clear bit drawn black");
    assert!(!black(&renderer, 7, 1) && black(&renderer, 8, 1) && black(&renderer, 0, 1));

    renderer.clear_screen(Color::Black);
    assert!(renderer.draw_bitmap_streamed(&mut printout(), 0, 0));
    assert!(!black(&renderer, 1, 1), "white ground on a black page");
    assert!(black(&renderer, 1, 0) && black(&renderer, 0, 2), "ink and the page below stay black");

    renderer.clear_screen(Color::Black);
    assert!(renderer.draw_bitmap_streamed(&mut printout(), 4, 1));
    assert!(black(&renderer, 3, 1) && black(&renderer, 20, 1) && black(&renderer, 4, 0), "neighbours untouched");

    let mut two_bit_image = two_bit(&[vec![0u8; 4]], true);
    assert!(!renderer.draw_bitmap_streamed(&mut two_bit_image, 0, 0), "only 1-bit bitmaps stream");
}

#[test]
fn white_ground_covers_only_the_drawn_image() {
    let mut screen = screen(24, 8);
    let mut renderer = screen.canvas(NATIVE);
    renderer.clear_screen(Color::Black);
    renderer.draw_bitmap_on_white(&mut printout(), 2, 1, 100, 100);
    assert!(!black(&renderer, 2, 1), "a white pixel stays white on white ground");
    assert!(black(&renderer, 3, 1), "ink is black");
    assert!(!black(&renderer, 9, 2), "row 2 ground is white");
    assert!(black(&renderer, 2, 3) && black(&renderer, 1, 1) && black(&renderer, 18, 1), "around stays black");
}
