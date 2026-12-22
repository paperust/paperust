//! The UI elements against frozen snapshots of the C++ ones: each scene is compared pixel by
//! pixel with `testdata/golden/ui/*.pbm`. A unit test, so that the elements the views share but
//! do not export are drawn alone too.

use crate::*;
use paperust_builtin_fonts as builtin;
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::{Color, Framebuffer};

type Draw = fn(&mut Canvas, &Theme);

const SCENES: &[(&str, bool, Draw)] = &[
    ("title", false, |r, t| {
        draw_title(r, t, 20, "Library");
        draw_brand_title(r, t, 60, "PapyriX");
    }),
    ("enum", false, |r, t| {
        draw_enum_value(r, t, 100, "Font size", "Medium", false, 30);
        draw_enum_value(r, t, 130, "Размер шрифта", "Крупный", true, 40);
    }),
    ("progress", false, |r, t| {
        draw_progress(r, t, 100, 3, 7);
        draw_progress(r, t, 200, 0, 0);
        draw_progress(r, t, 300, 7, 7);
    }),
    ("battery", false, |r, t| {
        draw_battery(r, t, 20, 50, 75, false);
        draw_battery(r, t, 20, 100, -1, false);
        draw_battery(r, t, 20, 150, 100, true);
        draw_battery_icon(r, t, 200, 50, 60, false);
        draw_battery_icon(r, t, 200, 100, 5, true);
        draw_battery_icon(r, t, 200, 150, 140, false);
    }),
    ("battery_dark", true, |r, t| draw_battery(r, t, 20, 150, 40, true)),
    ("placeholder", false, |r, t| {
        draw_book_placeholder(r, t, 40, 100, 400, 500, "No Cover");
        draw_book_placeholder(r, t, 40, 650, 120, 140, "No Cover");
        draw_book_placeholder(r, t, 300, 650, 30, 30, "No Cover");
    }),
    ("progress_edges", false, |r, t| {
        draw_progress(r, t, 100, 9, 7);
        draw_progress(r, t, 200, -3, 7);
        draw_progress(r, t, 300, 3, -7);
    }),
    ("battery_levels", false, |r, t| {
        for (i, level) in [0, 12, 13, 37, 38, 62, 63, 87, 88].into_iter().enumerate() {
            let i = i as i32;
            draw_battery_icon(r, t, 10 + (i % 5) * 50, 50 + (i / 5) * 40, level, i % 2 == 1);
        }
    }),
    ("placeholder_sweep", false, |r, t| {
        for (x, y, w, h) in
            [(10, 10, 50, 50), (70, 10, 57, 73), (140, 10, 333, 333), (10, 360, 401, 90), (10, 460, 460, 300)]
        {
            draw_book_placeholder(r, t, x, y, w, h, "No Cover");
        }
    }),
    ("dialog", false, |r, t| {
        Dialog { title: "Delete book?", message: "Remove it?", yes: "Yes", no: "No" }.draw(r, t, true)
    }),
    ("dialog_long", false, |r, t| {
        Dialog {
            title: "Delete book?",
            message: "The book and its page cache will be removed from the card, and this cannot be undone at all",
            yes: "Yes",
            no: "No",
        }
        .draw(r, t, false)
    }),
    ("dialog_dark", true, |r, t| {
        Dialog { title: "Delete book?", message: "Remove it?", yes: "Yes", no: "No" }.draw(r, t, false)
    }),
    ("buttons", false, |r, t| draw_button_bar(r, t, ["Back", "Open", "Up", "Down"])),
    // The labels of the C++ scene in the order of its front buttons left, right, back, confirm.
    ("buttons_cut", false, |r, t| draw_button_bar(r, t, ["Previous page of the book", "Down", "Back", ""])),
    ("landscape_buttons", false, |r, t| draw_button_bar(r, t, ["Back", "Open", "", "Down"])),
    ("dialog_over", false, |r, t| {
        r.fill_rect(0, 0, r.screen_width(), r.screen_height(), Color::Black);
        Dialog {
            title: "Delete book?",
            message: "The book and its page cache will be removed from the card, and this cannot be undone at all",
            yes: "Yes",
            no: "No",
        }
        .draw(r, t, true);
    }),
    ("home", false, |r, t| {
        draw_home(r, t, &home_view("Lorem Ipsum Dolor", "Amet Consectetur Adipisci", true, 87, true))
    }),
    ("home_empty", false, |r, t| draw_home(r, t, &home_view("", "", false, 87, true))),
    ("home_files", true, |r, t| draw_home(r, t, &home_view("", "", false, 5, false))),
    ("home_long", true, |r, t| {
        let view = home_view(
            "The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card",
            "Somebody With A Very Long Name Indeed, And Another Coauthor",
            true,
            42,
            true,
        );
        draw_home(r, t, &view);
    }),
    ("home_no_author", false, |r, t| {
        draw_home(
            r,
            t,
            &home_view(
                "The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card",
                "",
                true,
                100,
                true,
            ),
        )
    }),
    ("qr_url", false, |r, t| {
        draw_qr_code(r, t, (480 - QR_SIZE) / 2 + QR_PADDING, 80 + QR_PADDING, "http://192.168.4.1/");
    }),
    ("qr_wifi", true, |r, t| {
        draw_qr_code(r, t, (480 - QR_SIZE) / 2 + QR_PADDING, 80 + QR_PADDING, "WIFI:S:Paperust;;");
    }),
    ("qr_modes", false, |r, t| {
        draw_qr_code(r, t, 10 + QR_PADDING, 10 + QR_PADDING, "0123456789");
        draw_qr_code(r, t, 260 + QR_PADDING, 290 + QR_PADDING, "HTTP://10.0.0.2/");
        draw_qr_code(r, t, 10 + QR_PADDING, 570 + QR_PADDING, "WIFI:S:Кафе;;");
    }),
    ("clock", false, |r, t| clock(r, t, (1_772_892_309, 0), (true, 0), (87, false))),
    ("clock_12h", false, |r, t| clock(r, t, (1_772_892_309, -14), (false, 1), (12, true))),
    ("clock_pm", false, |r, t| clock(r, t, (1_772_892_309, 3), (false, 2), (-1, true))),
    ("clock_midnight", false, |r, t| clock(r, t, (1_772_841_600 - 3 * 3600, 3), (false, 3), (100, false))),
    ("clock_dotted", false, |r, t| clock(r, t, (4_102_444_799, 14), (true, 3), (50, false))),
    ("clock_dark", true, |r, t| clock(r, t, (1_772_892_309, 0), (true, 0), (40, false))),
    ("clock_unsynced", false, |r, t| clock(r, t, (946_684_799, 0), (true, 0), (-1, false))),
    ("game2048", false, |r, t| game2048(r, t, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 17], 123456, false)),
    ("game2048_touch", false, |r, t| game2048(r, t, [0, 1, 0, 1, 2, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 16], 4, true)),
    ("game2048_dark", true, |r, t| game2048(r, t, [6, 5, 0, 0, 0, 7, 0, 0, 0, 0, 11, 0, 1, 0, 0, 0], 9000, false)),
];

/// The home view of the C++ scenes, with its English texts.
fn home_view(title: &str, author: &str, has_book: bool, battery: i32, recents: bool) -> HomeView<'static> {
    HomeView {
        brand: "PapyriX",
        title: copy_utf8_safe(title, MAX_TITLE_BYTES),
        author: copy_utf8_safe(author, MAX_AUTHOR_BYTES),
        has_book,
        battery_percent: battery,
        labels: ["Read", if recents { "Books" } else { "Files" }, "Apps", "Settings"],
        no_book: "No book open",
        no_cover: "No Cover",
        hint: if recents { "Press \"Books\" to explore" } else { "Press \"Files\" to explore" },
        ..HomeView::default()
    }
}

/// The clock scenes of `ui.cpp`: 2026-03-07 14:05:09 UTC, a Saturday.
fn clock(
    r: &mut Canvas,
    t: &Theme,
    (utc_seconds, hours_east): (i64, i8),
    (use_24h, date_format): (bool, u8),
    (battery, usb): (i32, bool),
) {
    let view = ClockView {
        utc_seconds,
        offset_seconds: i32::from(hours_east) * 3600,
        use_24h,
        date_format,
        battery_percent: battery,
        external_power: usb,
        weekdays: ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"],
        not_set: "Time not synced",
        hint: "Press Power to unlock",
    };
    draw_clock(r, t, &view);
}

fn game2048(r: &mut Canvas, t: &Theme, cells: [u8; 16], score: u32, touch: bool) {
    let hint: &str = if touch { "Swipe or tap an arrow" } else { "Use direction buttons" };
    let arrows: [&str; 2] = if touch { ["", ""] } else { ["<", ">"] };
    draw_game2048(r, t, &cells, score, touch, "Score", hint, ["Back", "Menu", arrows[0], arrows[1]]);
}

fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/testdata/golden/ui/{name}.pbm", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let header = b"P4\n800 480\n";
    assert!(data.starts_with(header), "{name}: unexpected PBM header");
    // PBM stores 1 as black, the framebuffer 0.
    data[header.len()..].iter().map(|byte| !byte).collect()
}

#[test]
fn elements_match_cpp() {
    let mut mismatched = Vec::new();
    for (name, dark, draw) in SCENES {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let orientation =
            if name.starts_with("landscape") { Orientation::LandscapeClockwise } else { Orientation::Portrait };
        let theme = if *dark { Theme::dark() } else { Theme::light() };
        let mut canvas = renderer.canvas(orientation);
        canvas.clear_screen(theme.paper);
        draw(&mut canvas, &theme);
        let expected = golden(name);
        let actual = renderer.framebuffer().as_bytes();
        let differing = expected.iter().zip(actual).map(|(a, b)| (a ^ b).count_ones()).sum::<u32>();
        if differing != 0 {
            std::fs::write(
                std::env::temp_dir().join(format!("paperust-ui-{name}.pgm")),
                renderer.canvas(orientation).to_pgm(),
            )
            .ok();
            mismatched.push(format!("{name}: {differing} pixels"));
        }
    }
    assert!(mismatched.is_empty(), "scenes differ from C++ (Rust frames in the temp folder): {mismatched:?}");
}
