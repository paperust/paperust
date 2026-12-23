//! A book catalog as the platform sees it: the requests asked for, their answers shown, and the
//! way back.

use paperust_platform::Board;

use super::*;
use crate::ScannedNetwork;
use crate::screens::apps::CATALOGS_ROW;
use paperust_net::opds::net::{Failure, Job, Update};
use paperust_net::opds::{Download, Entry, Format, Kind as Entries, Page, Search};

const URL: &str = "http://nas/opds";

/// The shell of a board with a catalog on the card, the network joined, waiting for its page.
fn joined(name: &str, board: Board, renderer: &mut Renderer) -> (Shell, std::path::PathBuf) {
    let root = card(name);
    let data = root.join(".config/paperust");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("catalogs.txt"), format!("catalog={URL} dQ== cA==\n")).unwrap();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(board.profile());
    shell.start(renderer, clock());
    shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
    while shell.menu_selection() != Some(CATALOGS_ROW) {
        press(&mut shell, renderer, DOWN);
    }
    // The catalogs, the catalog, "Open", "Join Network".
    for _ in 0..4 {
        press(&mut shell, renderer, POWER);
    }
    let networks = vec![ScannedNetwork { ssid: b"Cafe".to_vec(), rssi: -40, secured: false }];
    shell.net_event(renderer, NetEvent::ScanDone(networks));
    press(&mut shell, renderer, POWER);
    assert_eq!(shell.service(), None);
    connect(&mut shell, renderer);
    (shell, root)
}

fn connect(shell: &mut Shell, renderer: &mut Renderer) {
    shell.net_event(renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
}

/// What the shell asks for.
fn asked(shell: &Shell) -> Job {
    assert_eq!(shell.service(), Some(Service::Catalog));
    assert!(shell.nav.active().keeps_awake());
    shell.catalog_request().unwrap().job.clone()
}

fn answer(shell: &mut Shell, renderer: &mut Renderer, update: Update) -> Action {
    let id = shell.catalog_request().unwrap().id;
    shell.net_event(renderer, NetEvent::Catalog { id, update })
}

fn page(url: &str, skipped: usize, left: usize) -> Update {
    let entry = |title: &str, kind| Entry { title: title.into(), author: "Author".into(), kind };
    let download = |format| Download { url: "http://nas/b".into(), format, label: String::new(), size: Some(1000) };
    let entries = vec![
        entry("Folder", Entries::Feed("http://nas/f".into())),
        entry("Book", Entries::Book(vec![download(Format::Epub), download(Format::Fb2)])),
        entry("For sale", Entries::Other),
    ];
    let search = Some(Search::Template("http://nas/s?q={searchTerms}".into()));
    let next = Some("http://nas/n".into());
    Update::Page(Box::new(Page { url: url.into(), title: "Feed".into(), skipped, entries, left, next, search }))
}

fn url_of(job: &Job) -> (&str, usize) {
    match job {
        Job::Page { url, skip, .. } => (url, *skip),
        _ => panic!("no page is asked for: {job:?}"),
    }
}

#[test]
fn a_catalog_is_walked_forth_and_back() {
    for (board, kept) in [(Board::X4Pro, true), (Board::X4, false)] {
        let mut renderer = renderer();
        let (mut shell, root) = joined("catalog-walk", board, &mut renderer);
        let limits = board.profile().limits();
        assert_eq!(asked(&shell), Job::Page { url: URL.into(), skip: 0, count: limits.catalog_entries });
        assert!(shell.catalog_request().unwrap().credentials().is_some());
        answer(&mut shell, &mut renderer, page(URL, 0, 7));
        assert_eq!(
            (shell.service(), shell.nav.active().keeps_awake()),
            (None, false),
            "nothing is asked for while it is read"
        );

        // Into the folder; the answer of an earlier request changes nothing.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(url_of(&asked(&shell)), ("http://nas/f", 0));
        let old = NetEvent::Catalog { id: u32::MAX, update: Update::Failed(Failure::Network) };
        assert_eq!(shell.net_event(&mut renderer, old), Action::None);
        answer(&mut shell, &mut renderer, page("http://nas/f", 0, 0));
        press(&mut shell, &mut renderer, Button::Back);
        if kept {
            assert_eq!(shell.service(), None, "the page was kept");
        } else {
            assert_eq!(url_of(&asked(&shell)), (URL, 0), "the page is asked for again");
            answer(&mut shell, &mut renderer, page(URL, 0, 7));
        }

        // "More", past the three entries: the next window of the same feed.
        for _ in 0..3 {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(url_of(&asked(&shell)), (URL, 3));
        // A failure, then again.
        answer(&mut shell, &mut renderer, Update::Failed(Failure::Status(500)));
        assert_eq!(shell.service(), None);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(url_of(&asked(&shell)), (URL, 3));
        // The last window goes on with the next feed.
        answer(&mut shell, &mut renderer, page(URL, 3, 0));
        for _ in 0..3 {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(url_of(&asked(&shell)), ("http://nas/n", 0));
        // Back cancels it, then goes to the first page, then leaves the catalog.
        press(&mut shell, &mut renderer, Button::Back);
        if !kept {
            assert_eq!(url_of(&asked(&shell)), (URL, 3));
        }
        press(&mut shell, &mut renderer, Button::Back);
        press(&mut shell, &mut renderer, Button::Back);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert_eq!((shell.service(), shell.top()), (None, Kind::Page));
        drop(shell);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn a_book_is_downloaded_over_a_link_that_drops() {
    let mut renderer = renderer();
    let (mut shell, root) = joined("catalog-book", Board::X4Pro, &mut renderer);
    // Without the link nothing is asked for; the request waits for it.
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!((shell.service(), shell.catalog_request()), (None, None));
    connect(&mut shell, &mut renderer);
    assert_eq!(url_of(&asked(&shell)), (URL, 0));
    answer(&mut shell, &mut renderer, page(URL, 0, 0));

    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), None, "the formats are shown first");
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    let wanted =
        Job::Book { url: "http://nas/b".into(), format: Format::Fb2, author: "Author".into(), title: "Book".into() };
    assert_eq!(asked(&shell), wanted);
    let receiving = |received| Update::Progress { received, total: Some(1000) };
    assert_eq!(answer(&mut shell, &mut renderer, receiving(10)), Action::None);
    assert_eq!(answer(&mut shell, &mut renderer, receiving(60)), Action::Refresh(RefreshMode::Fast));
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    connect(&mut shell, &mut renderer);
    assert_eq!(asked(&shell), wanted);
    answer(&mut shell, &mut renderer, Update::Saved { path: "/books/Author - Book.fb2".into() });
    assert_eq!(shell.service(), None);
    press(&mut shell, &mut renderer, POWER);

    // The search is the last row; the words typed go into the request.
    for _ in 0..3 {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), None);
    type_search(&mut shell, &mut renderer, "мы ab");
    let Job::Search { base, words, .. } = asked(&shell) else { panic!("no search") };
    assert_eq!((base.as_str(), words.as_str()), (URL, "мы ab"));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_catalog_is_typed_changed_and_forgotten() {
    let root = card("catalog-typed");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    shell.home_choice(&mut renderer, paperust_ui::HomeHit::Apps);
    choose_row(&mut shell, &mut renderer, CATALOGS_ROW);
    let file = || std::fs::read_to_string(root.join(".config/paperust/catalogs.txt")).unwrap_or_default();
    let typed = |shell: &mut Shell, renderer: &mut Renderer, text: &str| {
        type_on(paperust_ui::KeyboardLayout::default(), shell, renderer, text);
    };
    // "Add", the only row after "Back": not an address, then one without a user.
    press(&mut shell, &mut renderer, POWER);
    typed(&mut shell, &mut renderer, "");
    typed(&mut shell, &mut renderer, "nas/opds");
    assert_eq!(file(), "", "the user is asked for first");
    typed(&mut shell, &mut renderer, "");
    assert!(file().ends_with("\ncatalog=http://nas/opds\n"), "{}", file());
    // "Edit" after "Open": the address stays, a user and a password are added.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    typed(&mut shell, &mut renderer, "");
    typed(&mut shell, &mut renderer, "me");
    typed(&mut shell, &mut renderer, "pw");
    assert!(file().ends_with("\ncatalog=http://nas/opds bWU= cHc=\n"), "{}", file());
    // "Forget": "No" is marked first.
    for answer in [DOWN, UP] {
        for button in [DOWN, DOWN, POWER, answer, POWER] {
            press(&mut shell, &mut renderer, button);
        }
        assert_eq!(file().contains("catalog=http"), answer == DOWN);
        if answer == DOWN {
            // Back to "Open" from "Forget".
            press(&mut shell, &mut renderer, UP);
            press(&mut shell, &mut renderer, UP);
        }
    }
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}
