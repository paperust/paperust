#![no_main]

use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use paperust_fonts::{EpdFont, FontFamily, Style};
use paperust_gfx::{FontId, Orientation, Renderer};
use paperust_platform::Framebuffer;

// A font file from the card: parsing, lookups, measuring and drawing text in several scripts.
fuzz_target!(|data: &[u8]| {
    let Ok(font) = EpdFont::from_shared(Arc::new(data.to_vec())) else { return };
    for cp in [0, u32::from('A'), u32::from('Ж'), 0x0E01, 0x0627, u32::MAX] {
        if let Some(glyph) = font.glyph(cp) {
            let _ = font.bitmap(&glyph);
        }
    }
    let text = "Aж ก่ا ل؟ x\u{301}".as_bytes();
    let _ = (font.text_width(text), font.render_width(text), font.text_bounds(text));
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    let id = FontId::new(7);
    renderer.insert_font(id, FontFamily::new(font));
    let mut renderer = renderer.canvas(Orientation::Portrait);
    renderer.draw_text(id, 3, 40, "Aж ก่ा ل؟ x\u{301}", true, Style::Bold);
    renderer.draw_text(id, 790, 470, "WWWWWWWWWW", false, Style::Regular);
    // Thai alone: Arabic in the same text would take the other path.
    renderer.draw_text(id, 100, 300, "กี่น้ำ ป่ปุ", true, Style::Italic);
});
