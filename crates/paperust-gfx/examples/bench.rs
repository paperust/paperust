//! Times the renderer's hot paths on the host: `cargo run --release -p paperust-gfx --example
//! bench`. Rectangle fills (a full screen, a list row, a rule), a page of reader text, and
//! single short texts, where the cost per call shows; with the built-in fonts, which borrow their
//! bytes, and with a font as one from the card, whose bytes are shared.

use std::sync::Arc;
use std::time::Instant;

use paperust_builtin_fonts as builtin;
use paperust_fonts::{EpdFont, FontFamily, Style};
use paperust_gfx::{FontId, Orientation, Renderer};
use paperust_platform::{Color, Framebuffer};

/// Average microseconds per run of `f`, after one run to warm up.
fn time(name: &str, runs: u32, mut f: impl FnMut()) {
    f();
    let start = Instant::now();
    for _ in 0..runs {
        f();
    }
    println!("{name:44} {:>10.2} us", start.elapsed().as_secs_f64() * 1e6 / f64::from(runs));
}

/// A face of the built-in set read as a font from the card is: its bytes shared.
fn shared(name: &str) -> EpdFont<'static> {
    let path = format!("{}/../paperust-builtin-fonts/assets/{name}.epdfont", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    EpdFont::from_shared(Arc::new(bytes)).expect("a built-in face")
}

fn main() {
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    let card = FontId::new(1);
    renderer.insert_font(
        card,
        FontFamily {
            bold: Some(shared("reader_medium_bold")),
            italic: Some(shared("reader_medium_italic")),
            bold_italic: Some(shared("reader_medium_bold")),
            ..FontFamily::new(shared("reader_medium"))
        },
    );
    let line = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do";
    for orientation in [Orientation::Portrait, Orientation::LandscapeCounterClockwise] {
        let mut canvas = renderer.canvas(orientation);
        let name = |what: &str| format!("{orientation:?} {what}");
        time(&name("fill_rect screen"), 200, || canvas.fill_rect(0, 0, 800, 800, Color::Black));
        time(&name("fill_rect row 440x40"), 5000, || canvas.fill_rect(20, 300, 440, 40, Color::Black));
        time(&name("fill_rect rule 440x1"), 50000, || canvas.fill_rect(20, 300, 440, 1, Color::Black));
        time(&name("page of 28 lines"), 200, || {
            canvas.clear_screen(Color::White);
            for row in 0..28 {
                canvas.draw_text(builtin::READER_MEDIUM, 20, 10 + row * 27, line, true, Style::Regular);
            }
        });
        time(&name("1000 texts of one letter"), 200, || {
            for _ in 0..1000 {
                canvas.draw_text(builtin::UI, 20, 10, "i", true, Style::Regular);
            }
        });
        time(&name("1000 texts of one letter, card font"), 200, || {
            for _ in 0..1000 {
                canvas.draw_text(card, 20, 10, "i", true, Style::Regular);
            }
        });
    }
}
