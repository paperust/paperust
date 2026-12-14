//! The UI elements against the C++ ones: the scenes of `tools/oracle/gfx/ui.cpp`, compared
//! pixel by pixel with `testdata/golden/ui/*.pbm` (`just oracle gfx`).

use paperust_fonts::builtin;
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::{Color, Framebuffer};
use paperust_ui::*;

type Draw = fn(&mut Renderer, &Theme);

const ARABIC_TITLE: &str = "مرحبا بالعالم مرحبا بالعالم x";

const SCENES: &[(&str, bool, Draw)] = &[
    ("title", false, |r, t| {
        draw_title(r, t, 20, "Library");
        draw_brand_title(r, t, 60, "PapyriX");
    }),
    ("menu", false, |r, t| {
        draw_menu_item(r, t, 100, "Continue reading", false);
        draw_menu_item(r, t, 130, "Settings", true);
    }),
    ("menu_dark", true, |r, t| {
        draw_menu_item(r, t, 100, "Continue reading", false);
        draw_menu_item(r, t, 130, "Settings", true);
    }),
    ("toggle", false, |r, t| {
        draw_toggle(r, t, 100, "Hyphenation", "ON", false);
        draw_toggle(r, t, 130, "Text smoothing", "OFF", true);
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
    ("text", false, |r, t| draw_text_line(r, t, 100, "A plain line of text")),
    ("battery", false, |r, t| {
        draw_battery(r, t, 20, 50, 75, false);
        draw_battery(r, t, 20, 100, -1, false);
        draw_battery(r, t, 20, 150, 100, true);
        draw_battery_icon(r, t, 200, 50, 60, false);
        draw_battery_icon(r, t, 200, 100, 5, true);
        draw_battery_icon(r, t, 200, 150, 140, false);
    }),
    ("battery_dark", true, |r, t| draw_battery(r, t, 20, 150, 40, true)),
    ("status_bar", false, |r, t| draw_status_bar(r, t, 12, 340, 4)),
    ("files", false, |r, t| {
        draw_file_entry(r, t, 100, "Фантастика", true, false);
        draw_file_entry(
            r,
            t,
            130,
            "A very long file name that does not fit into the row of the list at all, really.epub",
            false,
            true,
        );
        draw_file_entry(r, t, 160, "short.txt", false, false);
    }),
    ("chapters", false, |r, t| {
        draw_chapter_item(r, t, t.ui_font_id, 100, "Chapter One", 0, false, true);
        draw_chapter_item(
            r,
            t,
            t.reader_font_id,
            130,
            "Глава вторая, в которой название длиннее строки и обрезается многоточием",
            2,
            true,
            false,
        );
        draw_chapter_item(r, t, t.ui_font_id, 160, "Deep", 34, true, true);
    }),
    ("wifi", false, |r, t| {
        draw_wifi_entry(r, t, 100, "HomeNet", 80, true, false);
        draw_wifi_entry(r, t, 130, "A network with a name much longer than the row", 30, false, true);
    }),
    ("placeholder", false, |r, t| {
        draw_book_placeholder(r, t, 40, 100, 400, 500, "No Cover");
        draw_book_placeholder(r, t, 40, 650, 120, 140, "No Cover");
        draw_book_placeholder(r, t, 300, 650, 30, 30, "No Cover");
    }),
    ("overlay", false, |r, t| draw_overlay_box(r, t, t.ui_font_id, 300, "Saved")),
    ("two_columns", false, |r, t| draw_two_column_row(r, t, 100, "Battery", "84%")),
    ("reader_status", false, |r, t| {
        let data = ReaderStatus {
            mode: 1,
            battery_percent: 75,
            current_page: 12,
            total_pages: 340,
            is_partial: false,
            title: "The Count of Monte Cristo, volume one of five".as_bytes(),
        };
        draw_reader_status_bar(r, t, 10, 10, 40, &data);
    }),
    ("reader_status_partial", false, |r, t| {
        let unknown = ReaderStatus {
            mode: 1,
            battery_percent: -1,
            current_page: 3,
            total_pages: 0,
            is_partial: true,
            title: "Short".as_bytes(),
        };
        draw_reader_status_bar(r, t, 10, 10, 30, &unknown);
        let partial = ReaderStatus {
            mode: 1,
            battery_percent: 100,
            current_page: 3,
            total_pages: 90,
            is_partial: true,
            title: ARABIC_TITLE.as_bytes(),
        };
        draw_reader_status_bar(r, t, 200, 10, 60, &partial);
        let hidden = ReaderStatus {
            mode: 0,
            battery_percent: 50,
            current_page: 1,
            total_pages: 1,
            is_partial: false,
            title: "Hidden".as_bytes(),
        };
        draw_reader_status_bar(r, t, 10, 10, 100, &hidden);
    }),
    ("dark_rows", true, |r, t| {
        draw_toggle(r, t, 100, "Hyphenation", "ON", false);
        draw_file_entry(r, t, 130, "Folder", true, false);
        draw_file_entry(r, t, 160, "book.epub", false, true);
        draw_wifi_entry(r, t, 190, "Net", 100, true, true);
        draw_wifi_entry(r, t, 220, "Weak", 0, false, false);
        draw_overlay_box(r, t, t.ui_font_id, 300, "Saved");
        draw_book_placeholder(r, t, 40, 400, 200, 250, "No Cover");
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
    ("wide", false, |r, t| {
        draw_enum_value(
            r,
            t,
            100,
            "Label",
            "A value far wider than the row could ever hold, so it starts left of the screen",
            false,
            30,
        );
        draw_overlay_box(
            r,
            t,
            t.ui_font_id,
            300,
            "A message much wider than the screen of the reader, so the box starts off screen",
        );
    }),
    ("bytes", false, |r, t| {
        draw_file_entry(r, t, 100, b"bad \xE2\x82 utf8 \xFF name", false, false);
        draw_file_entry(r, t, 130, b"abc\0def", true, false);
        draw_wifi_entry(r, t, 160, b"ss\xFFid\0hidden", 50, false, false);
        draw_file_entry(
            r,
            t,
            190,
            "Очень длинное название папки, которое заведомо длиннее ста тридцати одного байта в UTF-8",
            true,
            false,
        );
    }),
    ("thai_status", false, |r, t| {
        let data = ReaderStatus {
            mode: 1,
            battery_percent: 33,
            current_page: 5,
            total_pages: 50,
            is_partial: false,
            title: "ภาษาไทย เกี่ยว ปิ่น กุ้ง ภาษาไทย เกี่ยว ปิ่น กุ้ง".as_bytes(),
        };
        draw_reader_status_bar(r, t, 10, 10, 40, &data);
    }),
    ("landscape", false, |r, t| {
        draw_title(r, t, 20, "Library");
        draw_progress(r, t, 100, 2, 5);
        draw_overlay_box(r, t, t.ui_font_id, 200, "Saved");
        draw_file_entry(
            r,
            t,
            300,
            "A long name that is cut at the right edge of the landscape row of the list.epub",
            false,
            true,
        );
    }),
    ("wrapped", false, |r, t| {
        draw_text_wrapped(
            r,
            t,
            100,
            "Laying out a book takes a while: supercalifragilisticexpialidociousextraordinarilylongwordthatneverends and then the rest of the sentence goes on for quite a few more words than fit",
            4,
        );
        draw_centered_text(
            r,
            t,
            300,
            "Centered text that wraps onto a second line because it is quite long indeed and more",
        );
        draw_text_wrapped(
            r,
            t,
            400,
            "Пожалуйста, подождите: книга раскладывается заново, а очень-очень-длинноесловобезпробеловкотороенепомещается переносится по частям",
            3,
        );
    }),
    ("wrap_edges", false, |r, t| {
        draw_text_wrapped(r, t, 100, "   leading spaces and  double  spaces between the words of this line of text", 2);
        draw_text_wrapped(r, t, 200, "ภาษาไทย เกี่ยว ปิ่น กุ้ง ภาษาไทย เกี่ยว ปิ่น กุ้ง ภาษาไทย เกี่ยว ปิ่น กุ้ง ภาษาไทย เกี่ยว", 2);
        draw_text_wrapped(
            r,
            t,
            300,
            "Laying out a book takes a while: supercalifragilisticexpialidociousextraordinarilylongwordthatneverends and then the rest of the sentence goes on for quite a few more words than fit",
            1,
        );
        draw_text_wrapped(r, t, 350, "word", 0);
        draw_text_wrapped(
            r,
            t,
            400,
            b"bad \xE2\x82 utf8 \xFF in a line long enough to wrap onto the next line of text",
            2,
        );
    }),
    ("message", false, |r, t| {
        draw_centered_message(
            r,
            t,
            t.ui_font_id,
            "Applying settings: the book is laid out again, which can take a minute in a long book",
        )
    }),
    ("dialog", false, |r, t| draw_dialog(r, t, "Delete book?", "Remove it?", 0, "Yes", "No")),
    ("dialog_long", false, |r, t| {
        draw_dialog(
            r,
            t,
            "Delete book?",
            "The book and its page cache will be removed from the card, and this cannot be undone at all",
            1,
            "Yes",
            "No",
        )
    }),
    ("dialog_dark", true, |r, t| draw_dialog(r, t, "Delete book?", "Remove it?", 1, "Yes", "No")),
    ("buttons", false, |r, t| draw_button_bar(r, t, [b"Back", b"Open", b"Up", b"Down"], false)),
    ("buttons_lrbc", false, |r, t| {
        draw_button_bar(r, t, [b"Back", b"", "Previous page of the book".as_bytes(), b"Down"], true)
    }),
    ("landscape_buttons", false, |r, t| draw_button_bar(r, t, [b"Back", b"Open", b"", b"Down"], false)),
    ("popup", false, |r, t| draw_popup_menu(r, t, "Sort", &[b"Name", b"Date", b"A size label"], 1)),
    ("popup_over", false, |r, t| {
        r.fill_rect(0, 0, r.screen_width(), r.screen_height(), Color::Black);
        draw_popup_menu(r, t, "Sort", &[b"Name", b"Date", b"A size label"], 1);
    }),
    ("dialog_over", false, |r, t| {
        r.fill_rect(0, 0, r.screen_width(), r.screen_height(), Color::Black);
        draw_dialog(
            r,
            t,
            "Delete book?",
            "The book and its page cache will be removed from the card, and this cannot be undone at all",
            0,
            "Yes",
            "No",
        );
    }),
    ("landscape_popup_over", false, |r, t| {
        r.fill_rect(0, 0, r.screen_width(), r.screen_height(), Color::Black);
        draw_popup_menu(r, t, "Menu", &[b"One", b"Two"], 0);
    }),
    ("home", false, |r, t| {
        draw_home(r, t, &home_view(b"The Secret Garden", b"Frances Hodgson Burnett", true, 87, true))
    }),
    ("home_empty", false, |r, t| draw_home(r, t, &home_view(b"", b"", false, 87, true))),
    ("home_files", true, |r, t| draw_home(r, t, &home_view(b"", b"", false, 5, false))),
    ("home_long", true, |r, t| {
        let view = home_view(b"The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card", b"Somebody With A Very Long Name Indeed, And Another Coauthor", true, 42, true);
        draw_home(r, t, &view);
        draw_home_battery(r, t, &view);
    }),
    ("home_no_author", false, |r, t| {
        draw_home(r, t, &home_view(b"The Remarkable and Extraordinarily Long-Winded History of a Book Whose Title Will Never Fit on Four Lines of the Card", b"", true, 100, true))
    }),
    ("qr_url", false, |r, t| {
        draw_qr_code(
            r,
            (480 - QR_SIZE) / 2 + QR_PADDING,
            80 + QR_PADDING,
            b"http://192.168.4.1/",
            t.primary_text_black,
        );
    }),
    ("qr_wifi", true, |r, t| {
        draw_qr_code(r, (480 - QR_SIZE) / 2 + QR_PADDING, 80 + QR_PADDING, b"WIFI:S:Paperust;;", t.primary_text_black);
    }),
    ("qr_modes", false, |r, t| {
        draw_qr_code(r, 10 + QR_PADDING, 10 + QR_PADDING, b"0123456789", t.primary_text_black);
        draw_qr_code(r, 260 + QR_PADDING, 290 + QR_PADDING, b"HTTP://10.0.0.2/", t.primary_text_black);
        draw_qr_code(r, 10 + QR_PADDING, 570 + QR_PADDING, "WIFI:S:Кафе;;".as_bytes(), t.primary_text_black);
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
fn home_view(title: &[u8], author: &[u8], has_book: bool, battery: i32, recents: bool) -> HomeView<'static> {
    HomeView {
        brand: b"PapyriX",
        title: copy_utf8_safe(title, MAX_TITLE_BYTES),
        author: copy_utf8_safe(author, MAX_AUTHOR_BYTES),
        has_book,
        battery_percent: battery,
        labels: [b"Read", if recents { b"Books" } else { b"Files" }, b"Apps", b"Settings"],
        no_book: b"No book open",
        no_cover: b"No Cover",
        hint: if recents { b"Press \"Books\" to explore" } else { b"Press \"Files\" to explore" },
        ..HomeView::default()
    }
}

/// The clock scenes of `ui.cpp`: 2026-03-07 14:05:09 UTC, a Saturday.
fn clock(
    r: &mut Renderer,
    t: &Theme,
    (utc_seconds, utc_offset): (i64, i8),
    (use_24h, date_format): (bool, u8),
    (battery, usb): (i32, bool),
) {
    let view = ClockView {
        utc_seconds,
        utc_offset,
        use_24h,
        date_format,
        battery_percent: battery,
        external_power: usb,
        weekdays: [b"SUN", b"MON", b"TUE", b"WED", b"THU", b"FRI", b"SAT"],
        not_set: b"Time not synced",
        hint: b"Press Power to unlock",
    };
    draw_clock(r, t, &view);
}

fn game2048(r: &mut Renderer, t: &Theme, cells: [u8; 16], score: u32, touch: bool) {
    let hint: &[u8] = if touch { b"Swipe or tap an arrow" } else { b"Use direction buttons" };
    let arrows: [&[u8]; 2] = if touch { [b"", b""] } else { [b"<", b">"] };
    draw_game2048(r, t, &cells, score, touch, b"Score", hint, [b"Back", b"Menu", arrows[0], arrows[1]]);
}

fn golden(name: &str) -> Vec<u8> {
    let path = format!("{}/../../testdata/golden/ui/{name}.pbm", env!("CARGO_MANIFEST_DIR"));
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
        renderer.set_orientation(if name.starts_with("landscape") {
            Orientation::LandscapeClockwise
        } else {
            Orientation::Portrait
        });
        let theme = if *dark { Theme::dark() } else { Theme::light() };
        renderer.clear_screen(theme.background());
        draw(&mut renderer, &theme);
        let expected = golden(name);
        let actual = renderer.framebuffer().as_bytes();
        let differing = expected.iter().zip(actual).map(|(a, b)| (a ^ b).count_ones()).sum::<u32>();
        if differing != 0 {
            std::fs::write(std::env::temp_dir().join(format!("paperust-ui-{name}.pgm")), renderer.to_pgm()).ok();
            mismatched.push(format!("{name}: {differing} pixels"));
        }
    }
    assert!(mismatched.is_empty(), "scenes differ from C++ (Rust frames in the temp folder): {mismatched:?}");
}
