//! Compares bitmap drawing with the C++ renderer.
//!
//! `tools/oracle/image/main.cpp` of paperust-image (`just oracle images` there) draws the same
//! scene with `GfxRenderer::drawBitmap`, `drawBitmapOnWhite` and `drawBitmapStreamed` from the
//! BMPs in its `testdata/images` and their conversions in its `testdata/golden/images`. The
//! tests read them from the sibling checkout (`PAPERUST_IMAGE_DIR`, set by the shared
//! `.cargo/config.toml`, see tools/siblings/config.toml).

use std::fs::File;
use std::path::PathBuf;

use paperust_gfx::{Orientation, RenderMode, Renderer};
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

/// `IMAGE_SCENE` of the oracle: file, call, dithering, x, y, maximum width and height. Sources
/// are in `testdata/images` of paperust-image, conversions in its `testdata/golden/images`.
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

fn draw_scene(renderer: &mut Renderer) {
    for (name, kind, dithering, x, y, max_width, max_height) in SCENE {
        let mut bitmap = open(name, dithering);
        match kind {
            Kind::Plain => renderer.draw_bitmap(&mut bitmap, x, y, max_width, max_height),
            Kind::OnWhite => renderer.draw_bitmap_on_white(&mut bitmap, x, y, max_width, max_height),
            Kind::Streamed => assert!(renderer.draw_bitmap_streamed(&mut bitmap, x, y), "{name}: streamed"),
        }
    }
}

/// Framebuffer bytes of a golden PBM (PBM stores 1 as black, the framebuffer 0).
fn read_pbm(name: &str) -> Vec<u8> {
    let data = std::fs::read(testdata(&format!("golden/images/{name}.pbm"))).expect("golden frame exists");
    let header = b"P4\n800 480\n";
    assert!(data.starts_with(header), "{name}: unexpected PBM header");
    data[header.len()..].iter().map(|byte| !byte).collect()
}

#[test]
fn bitmap_frames_match_cpp_renderer() {
    for (name, orientation, mode, ground) in [
        ("images_portrait", Orientation::Portrait, RenderMode::Bw, Color::White),
        ("images_portrait_dark", Orientation::Portrait, RenderMode::Bw, Color::Black),
        ("images_gray_msb", Orientation::Portrait, RenderMode::GrayscaleMsb, Color::Black),
        ("images_gray_lsb", Orientation::Portrait, RenderMode::GrayscaleLsb, Color::Black),
        ("images_landscape_cw", Orientation::LandscapeClockwise, RenderMode::Bw, Color::White),
    ] {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        renderer.clear_screen(ground);
        renderer.set_orientation(orientation);
        renderer.set_render_mode(mode);
        draw_scene(&mut renderer);
        let expected = read_pbm(name);
        let actual = renderer.framebuffer().as_bytes();
        let stride = renderer.framebuffer().stride();
        if let Some(at) = actual.iter().zip(&expected).position(|(a, e)| a != e) {
            panic!("{name}: first difference at panel row {}, byte {}", at / stride, at % stride);
        }
        assert_eq!(actual.len(), expected.len(), "{name}");
    }
}
