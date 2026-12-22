//! Exclusive reading and network modes (D8): on `Lite` the open book closes while the radio is on
//! and opens again on its page when the radio is off; on `Full` it stays. One network service
//! at a time.

use super::*;

/// A card whose book is laid out in the family `Big` from the card, so that the glyph cache of
/// a family from the card is in memory while the book is open.
fn card_with_family(name: &str) -> PathBuf {
    let root = card(name);
    let family = root.join(crate::DATA_DIR).join("fonts/Big");
    std::fs::create_dir_all(&family).unwrap();
    let large =
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../paperust-builtin-fonts/assets/reader_large.epdfont"));
    std::fs::write(family.join("regular.epdfont"), large).unwrap();
    std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "reader_font_small=Big\n").unwrap();
    root
}

/// A shell of `profile` on `root`, in the library.
fn shell_on(root: &std::path::Path, profile: Profile, renderer: &mut Renderer) -> Shell {
    let mut shell = Shell::new(Arc::new(StdStorage), root, "test");
    shell.set_profile(profile);
    start(&mut shell, renderer);
    shell
}

/// Opens the book of the library, lays it out to its end and turns to its fourth page; returns
/// where that page starts and the pages laid out.
fn read_a_little(shell: &mut Shell, renderer: &mut Renderer) -> (paperust_doc::SourcePos, usize) {
    press(shell, renderer, POWER);
    while shell.idle() {}
    for _ in 0..3 {
        press(shell, renderer, DOWN);
    }
    let (page, known) = shell.reading_position().expect("the book is open");
    assert_eq!(page, 3);
    assert!(shell.book_is_complete());
    (shell.page_bounds().0, known)
}

/// From the page of the book to its settings, then "Sync time", then "Recent": the saved
/// network is being joined. Returns the frame of the step that asked for the radio.
fn join_from_the_book(shell: &mut Shell, renderer: &mut Renderer) -> Action {
    press(shell, renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(shell, renderer, DOWN);
    }
    press(shell, renderer, POWER);
    focus_in_settings(shell, renderer, SettingsAction::SyncTime);
    press(shell, renderer, POWER);
    assert!(shell.top() == Kind::Transfer);
    assert!(!shell.wants_radio(), "the radio stays off on the mode list");
    let joining = press(shell, renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    joining
}

/// [`join_from_the_book`], and the network answers: the time is being synced.
fn sync_time_from_the_book(shell: &mut Shell, renderer: &mut Renderer) -> Action {
    let joining = join_from_the_book(shell, renderer);
    shell.net_event(renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::Time));
    joining
}

/// Nothing of the book is in memory: no reader, no work holding one, no family from the card.
fn assert_unloaded(shell: &Shell, context: &str) {
    assert!(shell.ctx.book.is_none(), "{context}: the reader is in memory");
    assert!(shell.work.is_none(), "{context}: work holds a reader");
    assert!(shell.ctx.card_font.is_none(), "{context}: the family from the card and its glyph cache are in memory");
    assert_eq!(shell.reading_position(), None, "{context}");
}

#[test]
fn on_lite_the_book_closes_while_the_radio_is_on_and_opens_again_on_its_page() {
    let root = card_with_family("radio-lite");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
    let (start, known) = read_a_little(&mut shell, &mut renderer);
    assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Big"));

    // The step that asks for the radio closes the book: the platform starts the radio after it.
    assert_eq!(sync_time_from_the_book(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
    assert_unloaded(&shell, "the radio on");
    assert_eq!(shell.parked.as_ref().map(|book| book.name()), Some("book.txt".into()));
    let place = std::fs::read_to_string(book_dir(&root).join("position.txt")).unwrap();
    assert!(place.contains(&format!("pos={}:{}", start.spine, start.byte)), "the place is saved: {place}");
    let synced = NetEvent::Time(TimeStatus::Synced { utc_seconds: 1_797_206_400 });
    assert_eq!(shell.net_event(&mut renderer, synced), Action::Refresh(RefreshMode::Half));
    assert_unloaded(&shell, "the time synced");

    // Leaving turns the radio off; the message of long work shows, and the book opens again
    // after it, when the platform has turned the radio off.
    let left = shell.handle(&mut renderer, InputEvent::Press(POWER), clock());
    assert_eq!(left, Action::None);
    let left = shell.handle(&mut renderer, InputEvent::Release { button: POWER, long: false }, clock());
    assert_eq!(left, Action::Refresh(RefreshMode::Fast), "the message of the book opening again");
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Settings, "the screens over the book stay");
    assert!(shell.ctx.book.is_none(), "not before the radio is off");
    assert_eq!(settle(&mut shell, &mut renderer, left), Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Settings);
    assert!(shell.in_book_menu());
    assert_eq!(shell.settings_focus(), Some(SettingsAction::SyncTime), "on the row");
    assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Big"));
    // The pages were read from the cache: none laid out again, the book still complete.
    assert_eq!(shell.reading_position(), Some((3, known)));
    assert!(shell.book_is_complete());

    // Back to the page: the same one; the first Back goes from the clock group to the groups.
    press(&mut shell, &mut renderer, Button::Back);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::BookMenu);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds().0, start);
    assert_eq!(shell.reading_position(), Some((3, known)));
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn on_full_the_book_stays_while_the_radio_is_on() {
    let root = card_with_family("radio-full");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = shell_on(&root, Profile::Full, &mut renderer);
    let (start, known) = read_a_little(&mut shell, &mut renderer);
    sync_time_from_the_book(&mut shell, &mut renderer);
    assert!(shell.ctx.book.is_some());
    assert!(shell.ctx.card_font.is_some());
    assert!(shell.parked.is_none());
    // Back to the settings at once, without a message.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Settings);
    // To the groups, out of the settings, out of the menu.
    for _ in 0..3 {
        press(&mut shell, &mut renderer, Button::Back);
    }
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds().0, start);
    assert_eq!(shell.reading_position(), Some((3, known)));
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_connection_given_up_keeps_the_book_closed_until_the_network_screen_is_left() {
    let root = card_with_family("radio-cancel");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
    let (start, _) = read_a_little(&mut shell, &mut renderer);
    join_from_the_book(&mut shell, &mut renderer);
    assert_unloaded(&shell, "joining");
    // Back while joining: the radio goes off on the mode list, which may turn it on again.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Transfer);
    assert_unloaded(&shell, "on the mode list");
    // Back from the modes: the book under the settings.
    let left = press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(left, Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Settings);
    assert!(shell.in_book_menu());
    press(&mut shell, &mut renderer, Button::Back);
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.page_bounds().0, start);
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_services_of_the_applications_run_without_the_book_on_every_board() {
    // File transfer, Calibre, LocalSend and the printer start from home, where no book is open:
    // on Lite nothing is closed for them, and the book opens from home on its page after.
    let rows = [TRANSFER_ROW, CALIBRE_ROW, LOCALSEND_ROW, PRINTER_ROW];
    for profile in [Profile::Lite, Profile::Full] {
        let root = card_with_family(&format!("radio-apps-{profile:?}"));
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = shell_on(&root, profile, &mut renderer);
        let (start, known) = read_a_little(&mut shell, &mut renderer);
        for row in rows {
            shell.apply(&mut renderer, Transition::Home);
            shell.home_choice(&mut renderer, paperust_ui::HomeHit::Apps);
            while shell.menu_selection() != Some(row) {
                press(&mut shell, &mut renderer, DOWN);
            }
            press(&mut shell, &mut renderer, POWER);
            assert!(shell.top() == Kind::Transfer);
            // "Recent": the saved network.
            press(&mut shell, &mut renderer, POWER);
            assert_eq!(shell.take_net_request(), connect("Home", "secret"), "{profile:?} row {row}");
            shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
            assert!(shell.service().is_some(), "{profile:?} row {row}");
            assert_unloaded(&shell, &format!("{profile:?} row {row}"));
            assert!(shell.parked.is_none());
            // Leaving returns to the applications at once.
            while shell.top() == Kind::Transfer {
                assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
            }
            assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
            assert!(shell.top() == Kind::Apps);
            // The book from home, on its page.
            shell.apply(&mut renderer, Transition::Home);
            press(&mut shell, &mut renderer, POWER);
            assert_eq!(shell.reading_position(), Some((3, known)), "{profile:?} row {row}");
            assert_eq!(shell.page_bounds().0, start);
        }
        drop(shell);
        // The renderer holds the family from the card open.
        drop(renderer);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn one_network_service_runs_at_a_time() {
    let root = card("radio-one");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    open_transfer(&mut shell, &mut renderer);
    // Create Hotspot: the web server serves.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    let started = NetEvent::HotspotStarted { ssid: crate::HOTSPOT_SSID.into(), ip: "192.168.4.1".into() };
    shell.net_event(&mut renderer, started);
    assert!(serving(&shell));
    // A second service asked for over it: a notice, and the first one goes on under it.
    let second = Transfer::new(Arc::clone(&shell.ctx.storage), &shell.ctx.sd_root, &shell.ctx.data_root, Service::Time);
    let shown = shell.apply(&mut renderer, Transition::Push(Box::new(second), RefreshMode::Half));
    assert_eq!(shown, Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Notice);
    assert_eq!(shell.take_net_request(), None, "the radio is left as it is");
    let notice = shell.top_as::<crate::screens::message::Notice>().expect("a notice");
    assert_eq!((notice.title, notice.hint), (Text::OneNetworkService, Text::LeaveTheRunningService));
    // While the notice shows, the platform still serves the screen under it, with its access
    // code, and keeps the device awake for it.
    assert!(serving(&shell), "under the notice");
    let code = shell.web_access_code().map(str::to_owned);
    assert!(code.is_some());
    assert_eq!(shell.idle_sleep(&mut renderer, 24 * 3_600_000), Action::None, "kept awake");
    assert!(shell.top() == Kind::Notice);
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Transfer);
    assert_eq!(shell.take_net_request(), None);
    assert!(serving(&shell));
    assert_eq!(shell.web_access_code().map(str::to_owned), code);

    // The news of the radio reaches the screen under the notice, which shows it once the
    // notice goes.
    let second = Transfer::new(Arc::clone(&shell.ctx.storage), &shell.ctx.sd_root, &shell.ctx.data_root, Service::Time);
    shell.apply(&mut renderer, Transition::Push(Box::new(second), RefreshMode::Half));
    assert!(shell.top() == Kind::Notice);
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert!(shell.top() == Kind::Notice);
    assert!(!serving(&shell), "the screen heard that the link went down");
    // Sleep over the notice turns the radio off and leaves the network screen.
    let slept = hold(&mut shell, &mut renderer, POWER);
    assert_eq!(slept, Action::Sleep);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(!shell.nav.holds(Kind::Transfer) && !shell.nav.holds(Kind::Notice));
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_book_deleted_or_the_card_emptied_while_the_radio_is_on_returns_to_the_library() {
    for gone in ["book", "card"] {
        let root = card_with_family(&format!("radio-gone-{gone}"));
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
        read_a_little(&mut shell, &mut renderer);
        sync_time_from_the_book(&mut shell, &mut renderer);
        match gone {
            // Deleted through the web server, which tells the shell.
            "book" => {
                std::fs::remove_file(root.join("book.txt")).unwrap();
                shell.forget_deleted(vec!["/book.txt".into()]);
            }
            // The card taken out and another put in: nothing of the book is there.
            _ => {
                for entry in std::fs::read_dir(&root).unwrap().flatten() {
                    let path = entry.path();
                    if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) }.unwrap();
                }
            }
        }
        let left = press(&mut shell, &mut renderer, Button::Back);
        assert_eq!(left, Action::Refresh(RefreshMode::Half), "{gone}: the message after the work");
        assert!(shell.top() == Kind::Message, "{gone}");
        assert_eq!(shell.message_home(), Some(false), "{gone}: the message returns to the library");
        assert!(shell.ctx.book.is_none() && shell.parked.is_none(), "{gone}");
        press(&mut shell, &mut renderer, DOWN);
        assert!(shell.top() == Kind::Library, "{gone}");
        if gone == "book" {
            assert!(book_dir(&root).join("position.txt").exists(), "the place is kept");
        }
        drop(shell);
        // The renderer holds the family from the card open.
        drop(renderer);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn a_book_replaced_while_the_radio_is_on_opens_again_near_its_place() {
    let root = card_with_family("radio-replaced");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
    let (start, _) = read_a_little(&mut shell, &mut renderer);
    sync_time_from_the_book(&mut shell, &mut renderer);
    // Uploaded again with a paragraph more at its end: its pages are laid out again.
    let mut text = std::fs::read_to_string(root.join("book.txt")).unwrap();
    text.push_str("Another paragraph at the end.\n\n");
    std::fs::write(root.join("book.txt"), text).unwrap();
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Settings);
    assert!(shell.in_book_menu());
    assert_holds(&shell, start, "the replaced book");
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn sleep_with_the_radio_on_wakes_with_the_book_on_its_page() {
    for plugged in [false, true] {
        let root = card_with_family(&format!("radio-sleep-{plugged}"));
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
        let (start, known) = read_a_little(&mut shell, &mut renderer);
        sync_time_from_the_book(&mut shell, &mut renderer);
        // On external power with the time known the clock shows instead of sleep.
        if plugged {
            shell.set_clock(Some(1_797_206_400), true);
        }
        let slept = hold(&mut shell, &mut renderer, POWER);
        assert_eq!(slept, if plugged { Action::Refresh(RefreshMode::Full) } else { Action::Sleep });
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert_unloaded(&shell, "asleep");
        assert!(shell.top() == Kind::Settings, "the network screen is left");
        assert!(!shell.ctx.session.is_active(), "the reading session ended");
        // The wake: the book opens again under the settings.
        let woke = if plugged {
            shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock())
        } else {
            shell.start(&mut renderer, clock())
        };
        assert_eq!(woke, Action::Refresh(RefreshMode::Fast));
        assert_eq!(settle(&mut shell, &mut renderer, woke), Action::Refresh(RefreshMode::Full));
        assert!(shell.top() == Kind::Settings);
        assert!(shell.in_book_menu());
        assert!(shell.ctx.session.is_active(), "a new session");
        assert_eq!(shell.reading_position(), Some((3, known)));
        assert_eq!(shell.page_bounds().0, start);

        // After a restart (the C3 wakes from deep sleep as a new start): the page itself.
        drop(shell);
        let shell = shell_on(&root, Profile::Lite, &mut renderer);
        assert!(shell.top() == Kind::Reader);
        assert_eq!(shell.page_bounds().0, start);
        drop(shell);
        // The renderer holds the family from the card open.
        drop(renderer);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// Every way the book closed for the radio can fail to come back leaves the settings over it
/// first (the shell asserts that no settings are being edited when a screen replaces them all):
/// the family from the card lost while it opens, or while its page is drawn, gives way to the
/// built-in font; another error shows and returns to the library.
#[test]
fn a_failed_return_from_the_radio_leaves_the_settings_over_the_book() {
    for failure in ["font while opening", "font while drawing", "drawing"] {
        let root = card_with_family(&format!("radio-failed-{}", failure.replace(' ', "-")));
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
        read_a_little(&mut shell, &mut renderer);
        sync_time_from_the_book(&mut shell, &mut renderer);
        let shown = if failure == "font while opening" {
            // What the work of opening it again does when the family stops reading.
            let source = shell.parked.take().expect("closed for the radio");
            shell.nav.pop();
            assert!(shell.ctx.edited.is_some(), "the settings are being edited");
            // The family loaded with the book, whose file then fails.
            drop(shell.ctx.begin_reader(&source, &mut renderer).expect("opens"));
            assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Big"));
            shell.resume_failed(&mut renderer, &source, AppError::FontLost)
        } else {
            // Opened again under the settings; drawing its page fails, as `opened` would see it.
            press(&mut shell, &mut renderer, Button::Back);
            assert!(shell.top() == Kind::Settings && shell.ctx.book.is_some(), "{failure}");
            assert!(shell.ctx.edited.is_some(), "the settings are being edited");
            let error = if failure == "drawing" { AppError::Unreadable } else { AppError::FontLost };
            shell.show_error(&mut renderer, error, Return::Library)
        };
        assert!(shell.ctx.edited.is_none(), "{failure}: the settings are left");
        assert!(shell.parked.is_none(), "{failure}");
        if failure == "drawing" {
            assert!(shell.top() == Kind::Message, "{failure}");
            assert_eq!(shell.message_home(), Some(false), "{failure}: back to the library");
            assert!(shell.ctx.book.is_none(), "{failure}");
        } else {
            assert_eq!(shown, Action::Refresh(RefreshMode::Fast), "{failure}: the message of the work");
            settle(&mut shell, &mut renderer, shown);
            assert!(shell.top() == Kind::Reader, "{failure}: the page in the built-in font");
            assert!(matches!(&shell.ctx.card_font, Some((name, None)) if name == "Big"), "{failure}");
            assert!(shell.reading_position().is_some(), "{failure}");
        }
        drop(shell);
        // The renderer holds the family from the card open.
        drop(renderer);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// Sleep while the radio is still up draws a cover made before, but does not read the book for
/// one: the memory of the radio is not back while the sleep screen is drawn.
#[test]
fn sleep_with_the_radio_on_draws_only_a_cover_made_before() {
    let root = card("radio-cover");
    let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
    std::fs::copy(images.join("jpeg_progressive.jpg"), root.join("book.jpg")).unwrap();
    saved_networks(&root, &[("Home", "secret")]);
    let source = paperust_formats::BookSource::file(root.join("book.txt"));
    let mut renderer = renderer();
    let mut frames = Vec::new();
    for cached in [false, true] {
        let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
        let shown = shell.open_book(&mut renderer, source.clone(), Return::Library);
        settle(&mut shell, &mut renderer, shown);
        assert!(shell.top() == Kind::Reader);
        let cover = book_dir(&root).join(crate::book::cover::COVER_FILE);
        if cached {
            let slept = shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
            assert_eq!(slept, Action::Sleep, "a sleep with the radio off makes the cover");
            assert!(cover.is_file());
            let woke = shell.start(&mut renderer, clock());
            settle(&mut shell, &mut renderer, woke);
            assert!(shell.top() == Kind::Reader);
        } else {
            assert!(!cover.exists(), "no cover made yet");
        }
        sync_time_from_the_book(&mut shell, &mut renderer);
        assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
        assert_eq!(cover.is_file(), cached, "cached={cached}: the book was not read for a cover");
        frames.push(renderer.framebuffer().clone());
    }
    assert!(frames[0] != frames[1], "the text, then the cover");
    std::fs::remove_dir_all(&root).unwrap();
}

/// A book still being laid out when the radio goes on: no layout runs while it is closed, and
/// it opens again with the pages laid out before, then the layout goes on in idle time.
#[test]
fn on_lite_a_book_being_laid_out_goes_on_after_the_radio() {
    let root = card_with_family("radio-laying-out");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = shell_on(&root, Profile::Lite, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.idle(), "the layout runs");
    let before = shell.reading_position().expect("the book is open");
    assert!(!shell.book_is_complete());

    sync_time_from_the_book(&mut shell, &mut renderer);
    assert_unloaded(&shell, "the radio on");
    assert!(!shell.idle(), "no layout while the book is closed");
    let left = press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(left, Action::Refresh(RefreshMode::Half), "opened again after its message");
    assert!(shell.in_book_menu());
    assert_eq!(shell.reading_position(), Some(before), "the pages known before, no more");
    assert!(!shell.book_is_complete());

    assert!(shell.idle(), "the layout goes on");
    while shell.idle() {}
    assert!(shell.book_is_complete());
    let (page, known) = shell.reading_position().unwrap();
    assert_eq!(page, before.0);
    assert!(known > before.1, "{known} pages after {before:?}");
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}
