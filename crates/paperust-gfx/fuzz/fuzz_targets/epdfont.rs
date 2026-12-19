#![no_main]

use std::io::Cursor;
use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use paperust_fonts::{EpdFont, FontFamily, GlyphCache, Spacing, Style};
use paperust_gfx::{FontId, Orientation, Renderer};
use paperust_platform::Framebuffer;

// A font file from the card, version 1 or 2: parsed in memory, and read in place through a
// small glyph cache, as the reader reads it; lookups, kerning, measuring and drawing text in
// several scripts, with whole and fine spacing.
fuzz_target!(|data: &[u8]| {
    if let Ok(font) = EpdFont::from_shared(Arc::new(data.to_vec())) {
        exercise(font);
    }
    let cache = GlyphCache::new(4096);
    if let Ok(font) = EpdFont::open(Cursor::new(data.to_vec()), &cache) {
        exercise(font);
    }
});

fn exercise(font: EpdFont<'static>) {
    for cp in [0, u32::from('A'), u32::from('Ж'), 0x0E01, 0x0627, u32::MAX] {
        if let Some(glyph) = font.glyph(cp) {
            let _ = font.with_bitmap(&glyph, |bitmap| bitmap.len());
            let _ = font.kerning(&glyph, &glyph);
        }
    }
    let _ = (font.glyph_by_id(0), font.glyph_by_id(u32::MAX), font.name(1), font.kerning_classes());
    let text = "Aж ก่ا ل؟ x\u{301}".as_bytes();
    let _ = (font.text_width(text), font.render_width(text), font.text_bounds(text));
    let _ = font.render_width_spaced(b"AVATAR To\xe2\x80\x83x\xcc\x81", Spacing::FINE);
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    let id = FontId::new(7);
    renderer.insert_font(id, FontFamily::new(font));
    let mut renderer = renderer.canvas(Orientation::Portrait);
    renderer.draw_text(id, 3, 40, "Aж ก่ा ل؟ x\u{301}", true, Style::Bold);
    renderer.draw_text(id, 790, 470, "WWWWWWWWWW", false, Style::Regular);
    renderer.draw_text_spaced(id, 3, 200, "AVATAR To\u{2003}x\u{301}", true, Style::Regular, Spacing::FINE);
    renderer.draw_text_spaced(id, -20, 470, "WAVE", true, Style::Italic, Spacing { fractional: false, kerning: true });
    // Thai alone: Arabic in the same text would take the other path.
    renderer.draw_text(id, 100, 300, "กี่น้ำ ป่ปุ", true, Style::Italic);
}
