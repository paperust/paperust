#![no_main]

use libfuzzer_sys::fuzz_target;
use paperust_builtin_fonts::{READER_SMALL, families};
use paperust_fonts::{Dir, Run, Shaper, Spacing, Style, TextShaper};
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::Framebuffer;
use paperust_text::{Codepoints, bidi, linebreak};

// Hostile text through bidi, line breaking and the shaper, as the layout and the renderer use
// them: a line resolved whole and word by word with the contexts of its words (the same
// levels), break opportunities inside the words, and every piece of one level shaped in both
// modes, measured as it is placed and drawn.
fuzz_target!(|data: &[u8]| {
    let text = &data[..data.len().min(4096)];
    let mut levels = vec![0; text.len()];
    let (level, count) = bidi::resolve_line(text, None, &mut levels).expect("a byte per code point is enough");
    assert_eq!(count, Codepoints::new(text).count());
    assert!(levels[..count].iter().all(|at| *at <= 3));
    let mut order: Vec<usize> = (0..count).collect();
    bidi::reorder(&mut levels[..count], &mut order);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert!(sorted.iter().enumerate().all(|(index, at)| index == *at), "the order is a permutation");

    let cps: Vec<u32> = Codepoints::new(text).collect();
    for pair in cps.windows(2) {
        let _ = linebreak::break_between(pair[0], pair[1]);
    }

    let family = &families().iter().find(|(id, _)| *id == READER_SMALL).expect("the reader font").1;
    let font = family.font(Style::Regular);
    let fine = TextShaper { spacing: Spacing::FINE, runs: true, advance_widths: true };
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    renderer.insert_font(READER_SMALL, family.clone());
    let mut canvas = renderer.canvas(Orientation::Portrait);
    let paragraph = bidi::Context::paragraph(level);
    let mut scratch = vec![0; text.len()];
    let (mut strong, mut before) = (paragraph.strong, paragraph.before);
    for (index, word) in text.split(|byte| *byte == b' ').filter(|word| !word.is_empty()).take(64).enumerate() {
        let context = bidi::Context { start: index == 0, strong, before, after: paragraph.after };
        let summary = bidi::summarize(word, strong, &mut scratch).expect("room");
        (strong, before) = summary.after(&context);
        let mut word_levels = vec![0; word.len()];
        let n = bidi::resolve(word, level, &context, &mut word_levels).expect("room");
        assert_eq!(n, Codepoints::new(word).count());
        for dir in [Dir::Ltr, Dir::Rtl] {
            let run = Run::new(word, dir);
            let extent = fine.shape(run, font, false, &mut |_, _| {});
            assert_eq!(fine.width(run, font), extent.advance);
            assert!(extent.left <= 0 && extent.right >= 0);
            canvas.draw_run(READER_SMALL, 10, (index as i32 % 20) * 24, run, true, Style::Regular, &fine);
        }
        let v3 = TextShaper::VERSION_3;
        assert_eq!(v3.width(Run::ltr(word), font), font.render_width_spaced(word, Spacing::WHOLE));
    }
});
