//! Compares text rendering with the C++ renderer.
//!
//! The frames in `testdata/golden/gfx` were drawn once from the same samples by `GfxRenderer`
//! with the built-in fonts, and are frozen snapshots now.

use std::fmt::Write as _;
use std::path::PathBuf;

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
use paperust_gfx::{Canvas, FontId, Orientation, RenderMode, Renderer};
use paperust_platform::{Color, Framebuffer};

const FONTS: [(FontId, &str); 6] = [
    (builtin::SMALL, "small"),
    (builtin::UI, "ui"),
    (builtin::READER_XSMALL, "reader_xsmall"),
    (builtin::READER_SMALL, "reader_small"),
    (builtin::READER_MEDIUM, "reader_medium"),
    (builtin::READER_LARGE, "reader_large"),
];
const STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::BoldItalic];

/// Same bytes as `SAMPLES` in the oracle.
const SAMPLES: [&[u8]; 9] = [
    b"Lorem ipsum dolor sit amet, jovix buzqak fyhwg cen 0123456789",
    "Лорем ипсум долор сит амет, жёщ хъюцэ фьчбяйзы гшкн вэ.".as_bytes(),
    "Ünïcödé: ñ ç ø å ß — “quotes” … €".as_bytes(),
    b"Combining: e\xCC\x81 a\xCC\x8A o\xCC\x88 n\xCC\x83",
    b"Missing \xE4\xB8\xAD\xE6\x96\x87 and spaces:a\xC2\xA0b\xE2\x80\x82c\xE2\x80\x83d",
    b"Broken \xC3 utf8 \xE2\x82 end",
    "ภาษาไทย เกี่ยว ปิ่น กุ้ง ก่์ ๑๒ Thai".as_bytes(),
    "لوريم إيبسوم (Lorem) ١٢٣ «لا» بَا".as_bytes(),
    b"",
];

fn golden(name: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/golden/gfx")).join(name)
}

fn renderer() -> Renderer<'static> {
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    renderer
}

/// Reads a binary PBM and returns framebuffer bytes (PBM stores 1 as black, the framebuffer 0).
fn read_pbm(name: &str) -> Vec<u8> {
    let data = std::fs::read(golden(name)).expect("golden frame exists");
    let header = b"P4\n800 480\n";
    assert!(data.starts_with(header), "{name}: unexpected PBM header");
    data[header.len()..].iter().map(|byte| !byte).collect()
}

fn draw_samples(renderer: &mut Canvas, start_x: i32, black: bool) {
    let mut y = 4;
    for (font, _) in FONTS {
        for style in STYLES {
            for sample in SAMPLES {
                renderer.draw_text(font, start_x, y, sample, black, style);
                y += renderer.line_height(font);
                if y > renderer.screen_height() - 10 {
                    y = -7;
                }
            }
        }
    }
}

#[test]
fn metrics_match_cpp_renderer() {
    let renderer = renderer();
    let renderer = renderer.fonts();
    let mut actual = String::new();
    for (font, name) in FONTS {
        writeln!(
            actual,
            "font {name} line={} ascender={} space={}",
            renderer.line_height(font),
            renderer.ascender(font),
            renderer.space_width(font)
        )
        .unwrap();
        for (style_index, style) in STYLES.into_iter().enumerate() {
            for (sample_index, sample) in SAMPLES.into_iter().enumerate() {
                let width = renderer.text_width(font, sample, style);
                writeln!(actual, "width {name} {style_index} {sample_index} {width}").unwrap();
            }
        }
    }
    let expected = std::fs::read_to_string(golden("metrics.txt")).expect("golden metrics exist");
    let mismatch = actual.lines().zip(expected.lines()).find(|(a, e)| a != e);
    assert_eq!(mismatch, None, "first differing line (rust, c++)");
    assert_eq!(actual.lines().count(), expected.lines().count());
}

#[test]
fn frames_match_cpp_renderer() {
    let scenarios = [
        ("portrait", Orientation::Portrait, RenderMode::Bw, 6, true),
        ("landscape_ccw", Orientation::LandscapeCounterClockwise, RenderMode::Bw, 6, true),
        ("landscape_cw", Orientation::LandscapeClockwise, RenderMode::Bw, 6, true),
        ("portrait_inverted", Orientation::PortraitInverted, RenderMode::Bw, 6, true),
        ("portrait_clipped", Orientation::Portrait, RenderMode::Bw, -37, true),
        ("portrait_white_on_black", Orientation::Portrait, RenderMode::Bw, 6, false),
        ("portrait_gray_lsb", Orientation::Portrait, RenderMode::GrayscaleLsb, 6, true),
        ("portrait_gray_msb", Orientation::Portrait, RenderMode::GrayscaleMsb, 6, true),
    ];
    let mut renderer = renderer();
    for (name, orientation, mode, start_x, black) in scenarios {
        let dark = !black || mode != RenderMode::Bw;
        let mut canvas = renderer.canvas(orientation).with_mode(mode);
        canvas.clear_screen(if dark { Color::Black } else { Color::White });
        draw_samples(&mut canvas, start_x, black);

        let expected = read_pbm(&format!("{name}.pbm"));
        let actual = renderer.framebuffer().as_bytes();
        let differing = actual.iter().zip(&expected).filter(|(a, e)| a != e).count();
        let ink = expected.iter().filter(|byte| **byte != if dark { 0x00 } else { 0xFF }).count();
        assert!(ink > 1000, "{name}: the golden frame is almost empty ({ink} bytes with ink)");
        assert_eq!(differing, 0, "{name}: {differing} of {} bytes differ from the C++ frame", expected.len());
    }
}

#[test]
fn hostile_text_is_cut_and_wrapped_in_bounded_time() {
    let renderer = renderer();
    let renderer = renderer.fonts();
    let started = std::time::Instant::now();
    let thai = "ภาษาไทย".repeat(3000);
    let cut = renderer.truncated_text(builtin::UI, &thai, 300, Style::Regular);
    assert!(cut.ends_with(b"...") && renderer.text_width(builtin::UI, &cut, Style::Regular) <= 300);
    let word = "x".repeat(1 << 20);
    let lines = renderer.wrap_text_with_hyphenation(builtin::UI, &word, 300, 3, Style::Regular);
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|line| renderer.text_width(builtin::UI, line, Style::Regular) <= 300));
    assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
}

#[test]
fn the_dirty_rectangles_cover_the_text_drawn() {
    // Every script and mode of the frames above, drawn on the ground they leave alone: what
    // changed is in the rectangles the canvas noted, and the page of text stays one of them.
    let mut renderer = renderer();
    for (orientation, mode, black) in [
        (Orientation::Portrait, RenderMode::Bw, true),
        (Orientation::LandscapeClockwise, RenderMode::Bw, false),
        (Orientation::PortraitInverted, RenderMode::GrayscaleLsb, true),
        (Orientation::LandscapeCounterClockwise, RenderMode::GrayscaleMsb, true),
    ] {
        let dark = !black || mode != RenderMode::Bw;
        renderer.framebuffer_mut().clear(if dark { Color::Black } else { Color::White });
        let before = renderer.framebuffer().clone();
        let mut canvas = renderer.canvas(orientation).with_mode(mode);
        draw_samples(&mut canvas, 6, black);
        let rects = canvas.dirty().to_vec();
        assert!(!rects.is_empty() && rects.len() <= 8, "{orientation:?}: {rects:?}");
        let after = renderer.framebuffer();
        for y in 0..i32::from(after.height()) {
            for x in 0..i32::from(after.width()) {
                let inside = rects.iter().any(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height);
                assert!(before.get(x, y) == after.get(x, y) || inside, "{orientation:?}: ({x}, {y}) not in {rects:?}");
            }
        }
    }
}

#[test]
fn text_far_off_the_screen_draws_nothing() {
    let mut renderer = renderer();
    let before = renderer.framebuffer().clone();
    for orientation in [Orientation::Portrait, Orientation::LandscapeClockwise] {
        let mut canvas = renderer.canvas(orientation);
        for (x, y) in [(i32::MIN, 10), (i32::MIN + 3, 10), (10, i32::MIN + 3), (i32::MIN + 3, i32::MIN + 3)] {
            canvas.draw_text(builtin::UI, x, y, "Wj", true, Style::Regular);
        }
        assert!(canvas.dirty().is_empty(), "{orientation:?}: {:?}", canvas.dirty());
    }
    assert!(*renderer.framebuffer() == before, "nothing drawn");
}
