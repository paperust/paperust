//! Compares bitmap drawing with snapshot frames.
//!
//! The frames `images_*.pbm` of paperust-image show one scene drawn with `draw_bitmap`,
//! `draw_bitmap_on_white` and `draw_bitmap_streamed` from the BMPs in its `testdata/images` and
//! their conversions in its `testdata/golden/images`; they were first drawn by the C++ renderer
//! and are the project's own snapshots now. The tests read them from the sibling checkout
//! (`PAPERUST_IMAGE_DIR`, set by the shared `.cargo/config.toml`, see tools/siblings/config.toml).
//! With the environment variable `PAPERUST_BLESS` set to `1` (`just bless`), they write the
//! frames drawn here over the snapshots in that checkout instead.

use std::fs::File;
use std::path::PathBuf;

use paperust_gfx::{Canvas, Orientation, RenderMode, Renderer};
use paperust_image::BmpReader;
use paperust_platform::{Color, Framebuffer};

fn testdata(path: &str) -> PathBuf {
    PathBuf::from(concat!(env!("PAPERUST_IMAGE_DIR"), "/testdata")).join(path)
}

#[derive(Clone, Copy)]
enum Kind {
    Plain,
    OnWhite,
    Streamed,
}

/// The scene: file, call, dithering, x, y, maximum width and height. Sources are in
/// `testdata/images` of paperust-image, conversions in its `testdata/golden/images`.
const SCENE: [(&str, Kind, bool, i32, i32, i32, i32); 11] = [
    ("photo24.2bit.bmp", Kind::Plain, false, 10, 10, 0, 0),
    ("palette8.2bit.bmp", Kind::Plain, false, 170, 10, 100, 0),
    ("rgba32.1bit.bmp", Kind::Plain, false, 300, 10, 0, 0),
    ("photo24.bmp", Kind::Plain, true, 10, 130, 0, 0),
    ("palette8.bmp", Kind::Plain, false, 200, 130, 120, 60),
    ("rgba32.bmp", Kind::Plain, true, -20, 300, 0, 0),
    ("photo24.full.2bit.bmp", Kind::Plain, false, 100, 560, 133, 77),
    ("photo24.1bit.bmp", Kind::OnWhite, false, 330, 300, 80, 80),
    ("rgba32.2bit.bmp", Kind::OnWhite, false, 460, 420, 0, 0),
    ("photo24.full.1bit.bmp", Kind::Streamed, false, 250, 640, 0, 0),
    ("photo24.bmp", Kind::Plain, true, 20, 700, 90, 60),
];

fn open(name: &str, dithering: bool) -> BmpReader<File> {
    let converted = testdata(&format!("golden/images/{name}"));
    let path = if converted.exists() { converted } else { testdata(&format!("images/{name}")) };
    BmpReader::new(File::open(&path).unwrap(), dithering).unwrap_or_else(|error| panic!("{name}: {error:?}"))
}

fn draw_scene(renderer: &mut Canvas) {
    for (name, kind, dithering, x, y, max_width, max_height) in SCENE {
        let mut bitmap = open(name, dithering);
        match kind {
            Kind::Plain => renderer.draw_bitmap(&mut bitmap, x, y, max_width, max_height),
            Kind::OnWhite => renderer.draw_bitmap_on_white(&mut bitmap, x, y, max_width, max_height),
            Kind::Streamed => assert!(renderer.draw_bitmap_streamed(&mut bitmap, x, y), "{name}: streamed"),
        }
    }
}

const PBM_HEADER: &[u8] = b"P4\n800 480\n";

/// Framebuffer bytes of a snapshot PBM (PBM stores 1 as black, the framebuffer 0).
fn read_pbm(name: &str) -> Vec<u8> {
    let data = std::fs::read(testdata(&format!("golden/images/{name}.pbm"))).expect("snapshot frame exists");
    assert!(data.starts_with(PBM_HEADER), "{name}: unexpected PBM header");
    data[PBM_HEADER.len()..].iter().map(|byte| !byte).collect()
}

/// Writes framebuffer bytes over a snapshot PBM.
fn write_pbm(name: &str, frame: &[u8]) {
    let path = testdata(&format!("golden/images/{name}.pbm"));
    let mut data = PBM_HEADER.to_vec();
    data.extend(frame.iter().map(|byte| !byte));
    std::fs::write(&path, data).unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
}

#[test]
fn bitmap_frames_match_their_snapshots() {
    let bless = std::env::var_os("PAPERUST_BLESS").is_some_and(|bless| bless == "1");
    for (name, orientation, mode, ground) in [
        ("images_portrait", Orientation::Portrait, RenderMode::Bw, Color::White),
        ("images_portrait_dark", Orientation::Portrait, RenderMode::Bw, Color::Black),
        ("images_gray_msb", Orientation::Portrait, RenderMode::GrayscaleMsb, Color::Black),
        ("images_gray_lsb", Orientation::Portrait, RenderMode::GrayscaleLsb, Color::Black),
        ("images_landscape_cw", Orientation::LandscapeClockwise, RenderMode::Bw, Color::White),
    ] {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        let mut canvas = renderer.canvas(orientation).with_mode(mode);
        canvas.clear_screen(ground);
        draw_scene(&mut canvas);
        let actual = renderer.framebuffer().as_bytes();
        if bless {
            write_pbm(name, actual);
            continue;
        }
        let expected = read_pbm(name);
        let stride = renderer.framebuffer().stride();
        if let Some(at) = actual.iter().zip(&expected).position(|(a, e)| a != e) {
            panic!(
                "{name}: first difference at panel row {}, byte {} (`just bless` rewrites the snapshot)",
                at / stride,
                at % stride
            );
        }
        assert_eq!(actual.len(), expected.len(), "{name}");
    }
}

/// Whether every panel pixel that differs between the two frames lies in one of `rects`.
fn changes_covered(before: &Framebuffer, after: &Framebuffer, rects: &[paperust_gfx::Rect]) -> bool {
    (0..i32::from(after.height())).all(|y| {
        (0..i32::from(after.width())).all(|x| {
            before.get(x, y) == after.get(x, y)
                || rects.iter().any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
        })
    })
}

#[test]
fn the_dirty_rectangles_cover_the_bitmaps_drawn() {
    // On ground the scene draws over (black for white ink and white ground), every pixel it
    // changes is in the rectangles the canvas noted.
    for (orientation, mode, ground) in [
        (Orientation::Portrait, RenderMode::Bw, Color::Black),
        (Orientation::LandscapeClockwise, RenderMode::Bw, Color::White),
        (Orientation::PortraitInverted, RenderMode::GrayscaleMsb, Color::Black),
    ] {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        renderer.framebuffer_mut().clear(ground);
        let before = renderer.framebuffer().clone();
        let mut canvas = renderer.canvas(orientation).with_mode(mode);
        draw_scene(&mut canvas);
        let rects = canvas.dirty().to_vec();
        assert!(!rects.is_empty() && rects.len() <= 8, "{orientation:?}: {rects:?}");
        assert!(changes_covered(&before, renderer.framebuffer(), &rects), "{orientation:?}: {rects:?}");
    }
}
