use super::*;
use std::any::Any;
use std::sync::Arc;

use paperust_gfx::{Orientation, View};

use crate::screens::apps::{CALIBRE_ROW, LOCALSEND_ROW, PRINTER_ROW, TRANSFER_ROW};
use crate::screens::go_to::GO_TO_ROWS;
use crate::screens::message::{Return, Working};
use crate::screens::settings::{SettingsAction, SettingsScreen};
use crate::settings::{Control, Setting, Settings, SleepScreen};
use crate::stats;
use crate::transfer::Transfer;

use crate::library::RecentBook;
use crate::transfer::TimeStatus;
use paperust_hal::storage::StdStorage;

thread_local! {
    static CLOCK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The platform's clock: every event comes a second after the one before.
fn clock() -> u64 {
    CLOCK.with(|clock| {
        clock.set(clock.get() + 1000);
        clock.get()
    })
}

/// Lets time pass without input.
fn wait(ms: u64) {
    CLOCK.with(|clock| clock.set(clock.get() + ms));
}

/// What the tests look at and do beyond what the platform can.
impl Shell {
    /// Which screen is on top.
    fn top(&self) -> Kind {
        self.nav.top().kind()
    }

    /// The screen on top, if it is a `T`.
    fn top_as<T: Screen>(&mut self) -> Option<&mut T> {
        (self.nav.top_mut() as &mut dyn Any).downcast_mut::<T>()
    }

    /// True if the screen on top is a `T`.
    fn top_is<T: Screen>(&self) -> bool {
        (self.nav.top() as &dyn Any).is::<T>()
    }

    /// Where the error message on top returns: home or not.
    fn message_home(&self) -> Option<bool> {
        (self.nav.top() as &dyn Any).downcast_ref::<Message>().map(|message| message.back == Return::Home)
    }

    /// Whether "Yes" is selected in the question about the imported files on top.
    fn import_yes(&self) -> Option<bool> {
        (self.nav.top() as &dyn Any).downcast_ref::<ImportQuestion>().map(|question| question.yes)
    }

    /// The home screen as if a button was chosen there.
    fn home_choice(&mut self, renderer: &mut Renderer, hit: paperust_ui::HomeHit) -> Action {
        let transition = Home::choice(hit, &mut self.ctx);
        self.apply(renderer, transition)
    }

    /// The top of the library, as from home.
    fn open_library(&mut self, renderer: &mut Renderer) -> Action {
        self.apply(renderer, Transition::Library { top: true })
    }

    /// The settings on top.
    fn settings_screen(&self) -> &SettingsScreen {
        (self.nav.top() as &dyn Any).downcast_ref::<SettingsScreen>().expect("not in the settings")
    }

    /// The action of the row with the focus in the settings on top; `None` while a sheet is
    /// open over them.
    fn settings_focus(&self) -> Option<SettingsAction> {
        self.settings_screen().focused(&self.ctx)
    }

    /// The value with the focus in the sheet open over the settings on top.
    fn settings_sheet(&self) -> Option<usize> {
        self.settings_screen().sheet_selected()
    }

    /// Long work on the screen, as after the settings changed, with the open book put aside;
    /// returns the screens and the book it replaced.
    fn put_work(&mut self, work: Work) -> (Nav, Option<Box<crate::reader::Reader>>) {
        self.work = Some(work);
        (std::mem::replace(&mut self.nav, Nav::new(Box::new(Working))), self.ctx.book.take())
    }

    /// The screens and the book put aside, back.
    fn put_back(&mut self, (nav, book): (Nav, Option<Box<crate::reader::Reader>>)) {
        self.work = None;
        self.nav = nav;
        self.ctx.book = book;
    }
}

/// The rows of the book menu as the reader sees them, without a front light: the search follows
/// the bookmark row, the bookmarks the search (and the rows of a page after it), the chapters the
/// bookmarks. With a front light, its brightness and warmth come before the bookmark row.
const MENU_CONTINUE: usize = 0;
const MENU_LIBRARY: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_GO_TO: usize = 3;
const MENU_STATISTICS: usize = 4;
const MENU_BOOKMARK: usize = 5;
const MENU_SEARCH: usize = 6;
const MENU_FIRST_BOOKMARK: usize = 7;
const MENU_BRIGHTNESS: usize = 5;
/// First chapter row of a book without bookmarks.
const FIRST_CHAPTER: usize = MENU_FIRST_BOOKMARK;

use paperust_builtin_fonts as builtin;
use paperust_platform::Framebuffer;

fn renderer() -> Renderer<'static> {
    let mut renderer = Renderer::new(Framebuffer::new(800, 480));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    renderer
}

fn card(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("paperust-shell-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let paragraph = "Лорем ипсум долор сит амет, жёщ консектетур адиписцинг элит. Lorem ipsum dolor amet.\n\n";
    std::fs::write(root.join("book.txt"), paragraph.repeat(400)).unwrap();
    std::fs::write(root.join("empty.txt"), "").unwrap();
    let section = "<section><title><p>Глава</p></title><p>Лорем <emphasis>ипсумом</emphasis> и долор.</p></section>";
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}</body></FictionBook>",
        section.repeat(3)
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
    root
}

const POWER: Button = Button::Power;
const DOWN: Button = Button::Down;
const UP: Button = Button::Up;

/// Starts the shell; without a book left open, goes on from home to the library, where the
/// tests begin.
fn start(shell: &mut Shell, renderer: &mut Renderer) -> Action {
    let shown = shell.start(renderer, clock());
    let shown = settle(shell, renderer, shown);
    if shell.top() == Kind::Home {
        shell.open_library(renderer);
    }
    shown
}

/// A short press: the press and the release. Returns what the application asked for.
fn press(shell: &mut Shell, renderer: &mut Renderer, button: Button) -> Action {
    let pressed = shell.handle(renderer, InputEvent::Press(button), clock());
    let released = shell.handle(renderer, InputEvent::Release { button, long: false }, clock());
    let shown = if pressed == Action::None { released } else { pressed };
    settle(shell, renderer, shown)
}

/// As the platform does: work announced by the screen is done after showing it, with the
/// progress shown on the way. Returns the last action.
fn settle(shell: &mut Shell, renderer: &mut Renderer, shown: Action) -> Action {
    let mut last = shown;
    let mut steps = 0;
    loop {
        match shell.settle(renderer) {
            Action::None => return last,
            settled => {
                assert_eq!(last, Action::Refresh(RefreshMode::Fast), "a message is shown before long work");
                last = settled;
            }
        }
        steps += 1;
        assert!(steps < 10_000);
    }
}

/// The frame on the panel, as the shell drew it last.
fn shown<'r, 'f>(shell: &Shell, renderer: &'r Renderer<'f>) -> View<'r, 'f> {
    renderer.view(shell.shown_orientation())
}

/// The colour of a point of the frame on the panel.
fn shown_pixel(shell: &Shell, renderer: &mut Renderer, x: i32, y: i32) -> Option<paperust_platform::Color> {
    renderer.canvas(shell.shown_orientation()).pixel(x, y)
}

/// A tap at a point of the screen; the shell gets panel coordinates.
fn tap(shell: &mut Shell, renderer: &mut Renderer, x: i32, y: i32) -> Action {
    let (x, y) = shown(shell, renderer).to_panel(x, y).unwrap();
    let shown = shell.handle(renderer, InputEvent::Tap { x: x as i16, y: y as i16 }, clock());
    settle(shell, renderer, shown)
}

/// A swipe between two points of the screen.
fn swipe(shell: &mut Shell, renderer: &mut Renderer, from: (i32, i32), to: (i32, i32)) -> Action {
    let view = shown(shell, renderer);
    let panel = |(x, y): (i32, i32)| {
        let (x, y) = view.to_panel(x, y).unwrap();
        (x as i16, y as i16)
    };
    let event = InputEvent::Swipe { from: panel(from), to: panel(to) };
    shell.handle(renderer, event, clock())
}

/// Height of the middle of a list row on screen, counted from the first row.
fn row_y(renderer: &Renderer, row: usize) -> i32 {
    // As `ListState::draw` lays the rows out.
    let first = 12 + renderer.fonts().line_height(builtin::UI) + 4 + 8;
    let height = renderer.fonts().line_height(builtin::UI) + 6;
    first + height * row as i32 + height / 2
}

/// A tap on a row of the list on screen.
fn tap_row(shell: &mut Shell, renderer: &mut Renderer, row: usize) -> Action {
    let y = row_y(renderer, row);
    tap(shell, renderer, 200, y)
}

/// A tap on the value at `index` in the list open over the settings on top.
fn tap_value(shell: &mut Shell, renderer: &mut Renderer, index: usize) -> Action {
    let (x, y) = {
        let view = renderer.view(shell.shown);
        shell.settings_screen().value_point(&view, index).expect("the value is shown")
    };
    tap(shell, renderer, x, y)
}

#[test]
fn the_touch_screen_turns_pages_and_opens_rows() {
    let root = card("touch");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let (width, height) = (shown(&shell, &renderer).screen_width(), shown(&shell, &renderer).screen_height());

    // The browser lists book.txt, empty.txt, novel.fb2: a tap on the first row opens it.
    assert_eq!(tap_row(&mut shell, &mut renderer, 5), Action::None, "no row there");
    assert_eq!(tap_row(&mut shell, &mut renderer, 0), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.reading_position().unwrap().0, 0);

    // Right third: forward. Left third: back. Swipes: to the left forward, to the right back.
    tap(&mut shell, &mut renderer, width - 10, height / 2);
    tap(&mut shell, &mut renderer, width * 2 / 3 + 1, 20);
    assert_eq!(shell.reading_position().unwrap().0, 2);
    tap(&mut shell, &mut renderer, 10, height - 10);
    assert_eq!(shell.reading_position().unwrap().0, 1);
    swipe(&mut shell, &mut renderer, (400, 300), (100, 320));
    assert_eq!(shell.reading_position().unwrap().0, 2);
    swipe(&mut shell, &mut renderer, (100, 300), (400, 280));
    assert_eq!(shell.reading_position().unwrap().0, 1);
    // A vertical swipe does nothing in a book.
    assert_eq!(swipe(&mut shell, &mut renderer, (200, 600), (220, 200)), Action::None);
    assert_eq!(shell.reading_position().unwrap().0, 1);

    // The middle opens the menu; a tap on "Settings", on "Font size" and on a size changes it.
    assert_eq!(tap(&mut shell, &mut renderer, width / 2, height / 2), Action::Refresh(RefreshMode::Half));
    assert!(shell.in_book_menu());
    tap_row(&mut shell, &mut renderer, MENU_SETTINGS);
    assert_eq!(tap_row(&mut shell, &mut renderer, 1), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.settings_sheet(), Some(1), "the list of sizes, on the size in use");
    assert_eq!(tap_value(&mut shell, &mut renderer, 2), Action::Refresh(RefreshMode::Fast));
    // "Apply" lays the book out again and returns to it.
    assert_eq!(tap_row(&mut shell, &mut renderer, 0), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert_eq!(shell.ctx.settings.row(Setting::FontSize, crate::strings::Language::English).1, "Medium");

    // Menu again, "Library": back in the browser.
    tap(&mut shell, &mut renderer, width / 2, height / 2);
    tap_row(&mut shell, &mut renderer, MENU_LIBRARY);
    assert_eq!(shell.reading_position(), None);
    // A tap above the rows does nothing.
    assert_eq!(tap(&mut shell, &mut renderer, 200, 5), Action::None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_back_key_opens_the_menu_and_returns() {
    let root = card("back");
    std::fs::create_dir_all(root.join("shelf")).unwrap();
    std::fs::write(root.join("shelf/inner.txt"), "Text of a book in a folder. ".repeat(200)).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let back = |shell: &mut Shell, renderer: &mut Renderer| {
        let shown = shell.handle(renderer, InputEvent::Release { button: Button::Back, long: false }, clock());
        match shell.settle(renderer) {
            Action::None => shown,
            settled => settled,
        }
    };
    let top = renderer.framebuffer().clone();
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half), "home above the top");
    assert!(shell.top() == Kind::Home);
    shell.open_library(&mut renderer);

    // Into the folder (the first row) and back up.
    press(&mut shell, &mut renderer, POWER);
    assert!(renderer.framebuffer() != &top);
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Fast));
    assert!(renderer.framebuffer() == &top);

    // Into the folder, open the book (after the ".." row): Back opens the menu, Back
    // again returns to the page.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    let page = renderer.framebuffer().clone();
    assert_eq!(shell.reading_position().unwrap().0, 1);
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
    assert!(shell.in_book_menu());
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert!(renderer.framebuffer() == &page);

    // From the settings Back returns to the menu when nothing changed, and applies a change.
    back(&mut shell, &mut renderer);
    tap_row(&mut shell, &mut renderer, MENU_SETTINGS);
    back(&mut shell, &mut renderer);
    assert_eq!(shell.menu_selection(), Some(MENU_SETTINGS));
    tap_row(&mut shell, &mut renderer, MENU_SETTINGS);
    tap_row(&mut shell, &mut renderer, 1);
    // Back closes the list without a change, then applies none.
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Fast));
    tap_row(&mut shell, &mut renderer, 1);
    tap_value(&mut shell, &mut renderer, 2);
    assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert_eq!(shell.ctx.settings.row(Setting::FontSize, crate::strings::Language::English).1, "Medium");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_swipe_scrolls_a_long_list() {
    let root = card("scroll");
    for index in 0..60 {
        std::fs::write(root.join(format!("note-{index:02}.txt")), "text").unwrap();
    }
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let first_screen = renderer.framebuffer().clone();
    assert_eq!(swipe(&mut shell, &mut renderer, (200, 600), (210, 200)), Action::Refresh(RefreshMode::Fast));
    assert!(renderer.framebuffer() != &first_screen);
    // Sliding down returns to the top; there is nothing above it.
    assert_eq!(swipe(&mut shell, &mut renderer, (200, 200), (210, 600)), Action::Refresh(RefreshMode::Fast));
    assert!(renderer.framebuffer() == &first_screen);
    assert_eq!(swipe(&mut shell, &mut renderer, (200, 200), (210, 600)), Action::None);
    // A horizontal swipe does nothing in a list.
    assert_eq!(swipe(&mut shell, &mut renderer, (100, 300), (400, 300)), Action::None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Leaves the open book through its menu: Power, down to "Library", Power.
fn leave_book(shell: &mut Shell, renderer: &mut Renderer) -> Action {
    press(shell, renderer, Button::Power);
    assert!(shell.in_book_menu());
    while shell.menu_selection() != Some(MENU_LIBRARY) {
        press(shell, renderer, Button::Down);
    }
    press(shell, renderer, Button::Power)
}

#[test]
fn recent_books_are_listed_first_newest_first() {
    let root = card("recent");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // No book was opened yet: no recent row.
    assert_eq!(shell.ctx.browser.row_names(), ["book.txt", "empty.txt", "novel.fb2"]);

    // book.txt, three pages on; then novel.fb2.
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..3 {
        press(&mut shell, &mut renderer, DOWN);
    }
    leave_book(&mut shell, &mut renderer);
    assert_eq!(shell.ctx.browser.row_names()[0], "", "the recent row comes first");
    while shell.ctx.browser.row_names()[shell.ctx.browser.selected()] != "novel.fb2" {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    leave_book(&mut shell, &mut renderer);

    let books = shell.ctx.recent.load();
    let shown: Vec<(&str, usize)> = books.iter().map(|book| (book.title.as_str(), book.page)).collect();
    assert_eq!(shown, [("novel.fb2", 1), ("book.txt", 4)]);
    // The short book was laid out to its end: its length is known.
    assert!(books[0].total > 0);

    // The list, newest first, with the newest selected; Back returns to the root.
    while shell.ctx.browser.selected() != 0 {
        press(&mut shell, &mut renderer, UP);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.ctx.browser.row_names(), ["..", "novel.fb2", "book.txt"]);
    assert_eq!(shell.ctx.browser.selected(), 1);
    // Opening book.txt from it returns to its page and moves it to the top.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position().unwrap().0, 3);
    leave_book(&mut shell, &mut renderer);
    assert_eq!(shell.ctx.browser.row_names(), ["..", "book.txt", "novel.fb2"]);
    assert_eq!(shell.ctx.browser.selected(), 1, "the book stays selected");

    // A book removed from the card is dropped when the list is shown.
    std::fs::remove_file(root.join("novel.fb2")).unwrap();
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.ctx.browser.selected(), 0);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.ctx.browser.row_names(), ["..", "book.txt"]);
    assert_eq!(shell.ctx.recent.load().len(), 1);
    // One that no longer opens is dropped when it fails.
    std::fs::write(root.join("book.txt"), "").unwrap();
    assert_eq!(shell.ctx.browser.selected(), 1);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position(), None);
    assert!(shell.ctx.recent.load().is_empty());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The statistics of the open book, as the screen shows them.
fn statistics(shell: &mut Shell, renderer: &mut Renderer) -> stats::Record {
    press(shell, renderer, POWER);
    while shell.menu_selection() != Some(MENU_STATISTICS) {
        press(shell, renderer, DOWN);
    }
    press(shell, renderer, POWER);
    assert!(shell.top() == Kind::Statistics, "the statistics are not shown");
    let reader = shell.ctx.book.as_deref().expect("the book");
    let live = shell.ctx.session.snapshot(shell.ctx.now_ms);
    let record = shell.ctx.stats.find(reader.source()).unwrap_or_default().with_live(&live);
    // Any key returns to the menu, on the statistics row.
    press(shell, renderer, Button::Back);
    assert_eq!(shell.menu_selection(), Some(MENU_STATISTICS));
    press(shell, renderer, Button::Back);
    assert!(!shell.in_book_menu());
    record
}

#[test]
fn reading_time_and_pages_are_counted() {
    let root = card("statistics");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    // A press is two events, a second apart; a long pause counts as 90 s.
    press(&mut shell, &mut renderer, DOWN);
    wait(20_000);
    press(&mut shell, &mut renderer, DOWN);
    wait(3_600_000);
    press(&mut shell, &mut renderer, DOWN);
    let first = statistics(&mut shell, &mut renderer);
    assert_eq!(first.pages, 3);
    assert_eq!(first.sessions, 1);
    // 2 s to the first turn, 22 s, 90 s, then the menu: opening it, four steps down and
    // opening the statistics, 2 s each.
    assert_eq!(first.seconds, 2 + 22 + 90 + 2 * (1 + 4 + 1));
    assert_eq!(first.progress, None, "the length of the book is not known yet");

    // Sleep ends the session; it is saved with how far the reader got.
    while shell.idle() {}
    hold(&mut shell, &mut renderer, POWER);
    let saved = shell.ctx.stats.load();
    assert_eq!(saved.len(), 1);
    let (_, record) = &saved[0];
    assert_eq!((record.sessions, record.pages), (1, 3));
    assert!(record.seconds >= first.seconds);
    let progress = record.progress.expect("laid out to its end");
    assert!(progress > 0 && progress < 10, "{progress}");

    // Waking: a new session adds up with the saved one.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    let second = statistics(&mut shell, &mut renderer);
    assert_eq!((second.sessions, second.pages), (2, 4));

    // Asleep in the menu and woken on the same shell, as the simulator does: a new session,
    // without the time asleep.
    press(&mut shell, &mut renderer, POWER);
    hold(&mut shell, &mut renderer, POWER);
    assert!(!shell.ctx.session.is_active());
    wait(3_600_000);
    start(&mut shell, &mut renderer);
    assert!(shell.ctx.session.is_active());
    assert_eq!(shell.ctx.session.snapshot(shell.ctx.now_ms).seconds, 0);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn games_open_from_home_and_keep_the_device_awake_until_saved() {
    let root = card("apps");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    shell.start(&mut renderer, clock());
    // Holding Down on the home screen opens the applications, on the first one.
    shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock());
    shell.handle(&mut renderer, InputEvent::Release { button: DOWN, long: true }, clock());
    assert!(shell.top() == Kind::Apps);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    assert!(shell.top() == Kind::App);
    // Moves by buttons and by swipes; Power opens the game's menu, Back closes it.
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, DOWN);
    swipe(&mut shell, &mut renderer, (300, 400), (100, 400));
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::App);
    // Sleep saves the game.
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
    let saved = crate::apps::game2048::save_path(&shell.ctx.data_root);
    assert!(saved.exists());
    // Back leaves for the list, and the list for home.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Apps);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);

    // When the save cannot be written the device stays awake, asking.
    shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock());
    tap_row(&mut shell, &mut renderer, 1);
    assert!(shell.top() == Kind::App);
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, DOWN);
    std::fs::remove_dir_all(shell.ctx.data_root.join("apps")).unwrap();
    std::fs::write(shell.ctx.data_root.join("apps"), "").unwrap();
    let action = shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
    assert_eq!(action, Action::Refresh(RefreshMode::Fast));
}

#[test]
fn the_settings_open_the_saved_networks_and_return() {
    let root = card("networks");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    press(&mut shell, &mut renderer, UP);
    assert!(shell.ctx.edited.is_some(), "not in the settings");
    let row = SettingsAction::Networks;
    focus_in_settings(&mut shell, &mut renderer, row);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(shell.top_is::<crate::networks::Networks>());
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert!((shell.top() == Kind::Settings && shell.ctx.book.is_none()));
    assert_eq!(shell.settings_focus(), Some(row), "back on the row of the networks");
}

#[test]
fn the_settings_hand_a_firmware_update_to_the_platform() {
    let root = card("firmware");
    std::fs::write(root.join(crate::firmware_update::FILE), vec![0u8; 100_000]).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    press(&mut shell, &mut renderer, UP);
    assert!(shell.ctx.edited.is_some(), "not in the settings");
    let row = SettingsAction::FirmwareUpdate;
    focus_in_settings(&mut shell, &mut renderer, row);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_firmware_update(), None, "not before Power");

    // A failure: the boot slot stays, any button goes on, Down leaves.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(
        shell.take_firmware_update().map(|request| request.image),
        Some(root.join(crate::firmware_update::FILE))
    );
    assert_eq!(shell.take_firmware_update(), None);
    assert_eq!(shell.firmware_progress(&mut renderer, 1000, 100_000), Action::None);
    assert_eq!(shell.firmware_progress(&mut renderer, 50_000, 100_000), Action::Refresh(RefreshMode::Fast));
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None, "held while it writes");
    let failed = shell.firmware_finished(&mut renderer, crate::FirmwareResult::WrongDevice);
    assert_eq!(failed, Action::Refresh(RefreshMode::Half));
    press(&mut shell, &mut renderer, UP);
    assert!(shell.top() == Kind::Page);
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
    assert!((shell.top() == Kind::Settings && shell.ctx.book.is_none()));
    assert_eq!(shell.settings_focus(), Some(row), "back on the row of the update");

    // A success: the screen says so and stays for the restart.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.take_firmware_update().is_some());
    shell.firmware_finished(&mut renderer, crate::FirmwareResult::Updated);
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::None);
    assert!(shell.top() == Kind::Page);
    assert_eq!(shell.draw_firmware_notice(&mut renderer), Action::Refresh(RefreshMode::Full));
    assert_eq!(shell.draw_firmware_file_kept(&mut renderer), Action::Refresh(RefreshMode::Full));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_step_returns_the_request_before_its_frame_and_the_update_after_it() {
    use crate::{Effect, Step};
    let root = card("step-effects");
    std::fs::write(root.join(crate::firmware_update::FILE), vec![0u8; 100_000]).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let started = shell.step(&mut renderer, Step::Start { now_ms: clock() });
    assert_eq!(started, [Effect::Show(Action::Refresh(RefreshMode::Full))]);
    let release = |button| Step::Input { event: InputEvent::Release { button, long: false }, now_ms: clock() };

    // The update screen of the settings: Power hands the image over after its frame.
    press(&mut shell, &mut renderer, UP);
    assert!(shell.ctx.edited.is_some(), "not in the settings");
    let row = SettingsAction::FirmwareUpdate;
    focus_in_settings(&mut shell, &mut renderer, row);
    press(&mut shell, &mut renderer, POWER);
    let effects = shell.step(&mut renderer, release(POWER));
    assert_eq!(
        effects.last(),
        Some(&Effect::Update(crate::UpdateRequest {
            image: root.join(crate::firmware_update::FILE),
            unsigned_confirmed: false
        })),
        "after the frame: {effects:?}"
    );
    assert_eq!(shell.take_firmware_update(), None, "handed over once");
    let finished = shell.step(&mut renderer, Step::FirmwareFinished(crate::FirmwareResult::Failed));
    assert_eq!(finished, [Effect::Show(Action::Refresh(RefreshMode::Half))]);
    assert_eq!(shell.step(&mut renderer, Step::Settle), []);

    // A step that turns the radio off and sleeps: the stop comes first.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    let held = shell.step(&mut renderer, Step::Input { event: InputEvent::LongPress(POWER), now_ms: clock() });
    assert_eq!(held, [Effect::Radio(NetRequest::Stop), Effect::Show(Action::Sleep)]);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_calibre_password_is_set_in_the_settings_and_refusal_is_shown() {
    let root = card("calibre-password");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert!(!shell.calibre_password().is_set());
    shell.start(&mut renderer, clock());
    press(&mut shell, &mut renderer, UP);
    assert!(shell.ctx.edited.is_some(), "not in the settings");
    let row = SettingsAction::CalibrePassword;
    focus_in_settings(&mut shell, &mut renderer, row);
    // Its page opens on "Set": the masked keyboard.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    press(&mut shell, &mut renderer, POWER);
    fn keyboard(shell: &mut Shell) -> &mut paperust_ui::KeyboardView {
        let screen = shell.top_as::<crate::calibre_password::PasswordScreen>().expect("not on the password page");
        screen.keyboard().expect("the keyboard")
    }
    assert!(keyboard(&mut shell).password);
    for byte in *b"ab" {
        keyboard(&mut shell).keyboard = Default::default();
        for _ in 0..(byte - b'a') {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
    }
    for _ in 0..3 {
        shell.handle(&mut renderer, InputEvent::LongPress(UP), clock());
    }
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    // Kept on the card, and given to Calibre at once, before the page is left.
    assert_eq!(crate::CalibrePassword::load(&StdStorage, &shell.ctx.data_root).as_bytes(), b"ab");
    assert_eq!(shell.calibre_password().as_bytes(), b"ab");
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert!((shell.top() == Kind::Settings && shell.ctx.book.is_none()));
    assert_eq!(shell.settings_focus(), Some(row), "back on the row of the password");
    assert_eq!(shell.calibre_password().as_bytes(), b"ab");
    assert!(!format!("{:?}", shell.calibre_password()).contains("ab"));
    assert_eq!(Shell::new(Arc::new(StdStorage), &root, "test").calibre_password().as_bytes(), b"ab", "read at start");
    press(&mut shell, &mut renderer, Button::Back);

    // Calibre refuses it: the screen says so, and Power tries again.
    open_calibre(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    shell.net_event(&mut renderer, NetEvent::ScanDone(vec![scanned("Open", -50, false)]));
    press(&mut shell, &mut renderer, POWER);
    shell.take_net_request();
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
    assert_eq!(shell.service(), Some(Service::Calibre));
    let refused = calibre(crate::CalibreStatus::Failed(crate::CalibreFailure::Password));
    assert_eq!(shell.net_event(&mut renderer, refused), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    let before = renderer.framebuffer().clone();
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    assert!(renderer.framebuffer() == &before, "the refusal is what the screen shows");
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), Some(Service::Calibre));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn home_comes_first_and_leads_everywhere() {
    let root = card("home");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert_eq!(shell.start(&mut renderer, clock()), Action::Refresh(RefreshMode::Full));
    assert!(shell.top() == Kind::Home);
    assert!(shell.ctx.home.is_none(), "nothing read yet");
    let empty = renderer.framebuffer().clone();
    // Back reads nothing without a book; Power opens the library, Back returns.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::None);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Library);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);
    assert!(renderer.framebuffer() == &empty);

    // Up: the settings, which return home.
    press(&mut shell, &mut renderer, UP);
    assert!((shell.top() == Kind::Settings && shell.ctx.book.is_none()));
    assert!(!shell.in_book_menu());
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);

    // Read a book, leave it for the library and go home: its card is there, and Read,
    // Power and a tap on the card open it.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.reading_position().is_some());
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Library);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);
    assert_eq!(shell.ctx.home.as_ref().map(|book| book.title.as_str()), Some("book"));
    assert!(renderer.framebuffer() != &empty);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.reading_position().is_some());

    // The card under the finger, and the third button: the applications.
    let card = paperust_ui::CardDimensions::calculate(480, 800);
    let home = |shell: &mut Shell, renderer: &mut Renderer| {
        shell.handle(renderer, InputEvent::LongPress(POWER), clock());
        shell.ctx.last_book.clear();
        shell.go_home(renderer);
    };
    home(&mut shell, &mut renderer);
    tap(&mut shell, &mut renderer, card.x + card.width / 2, card.y + card.height / 2);
    assert!(shell.reading_position().is_some());
    home(&mut shell, &mut renderer);
    let apps = paperust_ui::button_bar_button_rect(2, 480, 800, paperust_ui::BUTTON_HINT_WIDTH);
    tap(&mut shell, &mut renderer, apps.x + 10, apps.y + 10);
    assert!(shell.top() == Kind::Apps);
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);

    // A book that no longer opens: the error, then home again, without it.
    home(&mut shell, &mut renderer);
    std::fs::write(root.join("book.txt"), "").unwrap();
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.message_home() == Some(true));
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Home);
    assert!(shell.ctx.home.is_none(), "forgotten among the recent books");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A card that PapyriX used: its settings, its Wi-Fi networks ("Home" with "pw") and a file
/// of its own that the import does not read.
fn papyrix_card(name: &str) -> PathBuf {
    let root = card(name);
    let papyrix = root.join(".papyrix");
    std::fs::create_dir_all(&papyrix).unwrap();
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/papyrix/settings.bin");
    std::fs::copy(golden, papyrix.join("settings.bin")).unwrap();
    // Version 1, one network; the password is masked with "Papyrix".
    let wifi = [1, 1, 4, b'H', b'o', b'm', b'e', 2, b'p' ^ b'P', b'w' ^ b'a'];
    std::fs::write(papyrix.join("wifi.bin"), wifi).unwrap();
    std::fs::write(papyrix.join("state.bin"), b"other").unwrap();
    root
}

fn papyrix_files(root: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(".papyrix"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn the_papyrix_import_asks_once_whether_to_erase_what_it_read() {
    let mut renderer = renderer();

    // The networks come over with the settings, and the question shows first.
    let root = papyrix_card("papyrix-yes");
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert_eq!(crate::wifi::saved_count(Arc::new(StdStorage), &shell.ctx.data_root), 1);
    let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &shell.ctx.data_root);
    assert!(store.load());
    assert_eq!(store.find(b"Home").unwrap().password, b"pw");
    assert_eq!(shell.ctx.settings.orientation(), Orientation::LandscapeCounterClockwise);
    assert_eq!(shell.start(&mut renderer, clock()), Action::Refresh(RefreshMode::Full));
    assert!(shell.import_yes() == Some(false), "\"No\" comes selected");
    assert_eq!(papyrix_files(&root), ["settings.bin", "state.bin", "wifi.bin"], "nothing erased unasked");

    // Switched off before the answer: asked again at the next start.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::ImportQuestion);

    // "Yes" erases exactly the files read, then home.
    press(&mut shell, &mut renderer, UP);
    assert!(shell.import_yes() == Some(true));
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Home);
    assert_eq!(papyrix_files(&root), ["state.bin"]);
    assert_eq!(crate::wifi::saved_count(Arc::new(StdStorage), &shell.ctx.data_root), 1, "the imported networks stay");

    // Not asked twice.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Home);

    // "No" keeps them, and is not asked again either.
    let kept = papyrix_card("papyrix-no");
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &kept, "test");
    shell.start(&mut renderer, clock());
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Home);
    assert_eq!(papyrix_files(&kept), ["settings.bin", "state.bin", "wifi.bin"]);
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &kept, "test");
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Home);

    // A tap on "Yes" answers too.
    let tapped = papyrix_card("papyrix-tap");
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &tapped, "test");
    shell.start(&mut renderer, clock());
    let theme = paperust_ui::Theme::light();
    let question = crate::screens::import_question::question(shell.ctx.settings.language());
    let [yes, _] = question.buttons(&shown(&shell, &renderer), &theme);
    tap(&mut shell, &mut renderer, yes.x + yes.width / 2, yes.y + yes.height / 2);
    assert!(shell.top() == Kind::Home);
    assert_eq!(papyrix_files(&tapped), ["state.bin"]);

    // A list that stays on the card (a folder in the way of its backup keeps it from being
    // removed or emptied) is not asked about again before the next start.
    let stuck = papyrix_card("papyrix-stuck");
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &stuck, "test");
    let mark = shell.ctx.data_root.join("papyrix-import.txt");
    std::fs::create_dir_all(paperust_hal::storage::backup_path(&mark).join("x")).unwrap();
    shell.start(&mut renderer, clock());
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Home);
    assert!(mark.is_file(), "the list could not go");
    shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Home, "woken from sleep: not asked again");

    // Nothing imported, no question: a card without PapyriX data, and one that already has
    // Paperust's.
    let plain = card("papyrix-none");
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &plain, "test");
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Home);
    let used = papyrix_card("papyrix-used");
    Settings::default().save(&StdStorage, &used.join(crate::DATA_DIR)).unwrap();
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &used, "test");
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Home);
    assert_eq!(crate::wifi::saved_count(Arc::new(StdStorage), &shell.ctx.data_root), 0);
    assert_eq!(papyrix_files(&used), ["settings.bin", "state.bin", "wifi.bin"]);
    drop(shell);
    for root in [root, kept, tapped, stuck, plain, used] {
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn the_sleep_screen_shows_the_cover() {
    let root = card("sleep-cover");
    let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
    std::fs::copy(images.join("jpeg_progressive.jpg"), root.join("book.jpg")).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let sleep = |shell: &mut Shell, renderer: &mut Renderer| {
        assert_eq!(shell.handle(renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
        renderer.framebuffer().clone()
    };
    // Nothing read yet: the text.
    start(&mut shell, &mut renderer);
    let text = sleep(&mut shell, &mut renderer);
    // In the book with a cover: the cover, and the same from home once the book is left.
    shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")), Return::Library);
    let cover = sleep(&mut shell, &mut renderer);
    assert!(cover != text);
    shell.ctx.last_book.clear();
    shell.go_home(&mut renderer);
    assert!(sleep(&mut shell, &mut renderer) == cover);
    // A book without a cover, or the setting on Text: the text.
    shell.ctx.settings.cycle(Setting::SleepScreen);
    assert_eq!(shell.ctx.settings.sleep_screen(), SleepScreen::Text);
    assert!(sleep(&mut shell, &mut renderer) == text);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("novel.fb2")), Return::Library);
    assert!(sleep(&mut shell, &mut renderer) == text);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opening the book that is open (the platform can ask for it, as can a recent row): its reader
/// and its page file go first, with the place, so that the file is never open twice.
#[test]
fn opening_the_open_book_closes_it_first() {
    let root = card("reopen-open");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let source = paperust_formats::BookSource::file(root.join("novel.fb2"));
    shell.open_book(&mut renderer, source.clone(), Return::Library);
    while shell.settle(&mut renderer) != Action::None {}
    for _ in 0..6 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let (page, _) = shell.reading_position().unwrap();
    assert!(page > 0);
    let shown = shell.page_and_bookmarks().0;

    shell.open_book(&mut renderer, source, Return::Library);
    while shell.settle(&mut renderer) != Action::None {}
    assert_eq!(shell.reading_position().unwrap().0, page, "the place of the reader before");
    assert_eq!(shell.page_and_bookmarks().0, shown);
    // Read on, and back, from the page file opened again.
    while shell.idle() {}
    let (_, total) = shell.reading_position().unwrap();
    press(&mut shell, &mut renderer, UP);
    assert_eq!(shell.reading_position().unwrap(), (page - 1, total));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_sleep_screen_shows_the_custom_image_or_falls_back() {
    let root = card("sleep-custom");
    let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
    std::fs::copy(images.join("jpeg_progressive.jpg"), root.join("book.jpg")).unwrap();
    let folder = root.join(crate::DATA_DIR).join(crate::SLEEP_DIR);
    let image = folder.join(crate::SLEEP_IMAGE_FILE);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let sleep = |shell: &mut Shell, renderer: &mut Renderer| {
        assert_eq!(shell.handle(renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
        assert!(!shell.inverted(), "the sleep screen keeps its colours");
        renderer.framebuffer().clone()
    };
    start(&mut shell, &mut renderer);
    let text = sleep(&mut shell, &mut renderer);
    shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")), Return::Library);
    let cover = sleep(&mut shell, &mut renderer);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    assert_eq!(shell.ctx.settings.sleep_screen(), SleepScreen::CustomImage);
    // No picture yet: the cover, and the text without a book.
    assert!(sleep(&mut shell, &mut renderer) == cover);
    // A picture: converted once to fit the portrait screen, shown centred.
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(images.join("png_fixed.png"), &image).unwrap();
    let custom = sleep(&mut shell, &mut renderer);
    assert!(custom != cover && custom != text);
    let frame = folder.join(crate::SLEEP_FRAME_FILE);
    let bitmap =
        paperust_image::BmpReader::new(std::io::BufReader::new(std::fs::File::open(&frame).unwrap()), false).unwrap();
    assert_eq!((bitmap.width(), bitmap.height()), (300, 200), "not enlarged");
    drop(bitmap);
    assert!(sleep(&mut shell, &mut renderer) == custom, "from the frame made before");
    // A picture the reader cannot read: the cover again, and no frame is kept.
    std::fs::write(&image, b"\xFF\xD8\xFF broken").unwrap();
    std::fs::remove_file(&frame).unwrap();
    assert!(sleep(&mut shell, &mut renderer) == cover);
    assert!(!frame.exists());
    shell.ctx.last_book.clear();
    shell.go_home(&mut renderer);
    shell.ctx.home = None;
    assert!(sleep(&mut shell, &mut renderer) == text, "no book: the text");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_custom_image_is_converted_only_with_the_radio_off_and_memory_to_spare() {
    let root = card("sleep-custom-later");
    let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
    let folder = root.join(crate::DATA_DIR).join(crate::SLEEP_DIR);
    std::fs::create_dir_all(&folder).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    let block = Profile::Lite.limits().sleep_image_block.unwrap();
    let sleep = |shell: &mut Shell, renderer: &mut Renderer| {
        assert_eq!(shell.handle(renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
        renderer.framebuffer().clone()
    };
    let wake = |shell: &mut Shell, renderer: &mut Renderer| {
        shell.start(renderer, clock());
        assert_eq!(shell.take_net_request(), None);
    };
    start(&mut shell, &mut renderer);
    let text = sleep(&mut shell, &mut renderer);
    wake(&mut shell, &mut renderer);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    shell.ctx.settings.cycle(Setting::SleepScreen);
    std::fs::copy(images.join("png_fixed.png"), folder.join(crate::SLEEP_IMAGE_FILE)).unwrap();
    let frame = folder.join(crate::SLEEP_FRAME_FILE);

    // Asleep from the file transfer screen: the radio still holds its memory, so there is
    // no conversion and, without a frame, the fallback.
    open_transfer(&mut shell, &mut renderer);
    assert!(sleep(&mut shell, &mut renderer) == text);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(!frame.exists());
    // Too little memory: not now either.
    wake(&mut shell, &mut renderer);
    shell.set_largest_free_block(move || block - 1);
    assert!(sleep(&mut shell, &mut renderer) == text);
    assert!(!frame.exists());
    // A later sleep with the radio off and memory: converted.
    wake(&mut shell, &mut renderer);
    shell.set_largest_free_block(move || block);
    let custom = sleep(&mut shell, &mut renderer);
    assert!(custom != text && frame.exists());
    // A frame made before is shown whatever the radio and the memory.
    wake(&mut shell, &mut renderer);
    shell.set_largest_free_block(|| 0);
    open_transfer(&mut shell, &mut renderer);
    assert!(sleep(&mut shell, &mut renderer) == custom);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn only_the_lite_profile_waits_for_a_block_for_the_custom_image() {
    let root = card("sleep-custom-profile");
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert!(shell.sleep_image_memory(), "no probe");
    shell.set_largest_free_block(|| 0);
    assert!(shell.sleep_image_memory(), "the full profile, the default, has no limit");
    shell.set_profile(Profile::Lite);
    assert!(!shell.sleep_image_memory());
    shell.set_largest_free_block(|| 112 * 1024);
    assert!(shell.sleep_image_memory(), "112 KiB, as before the profile");
    shell.set_largest_free_block(|| 112 * 1024 - 1);
    assert!(!shell.sleep_image_memory());
    shell.set_profile(Profile::Full);
    assert!(shell.sleep_image_memory());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_profile_sets_the_zip_limits_of_the_books_the_browser_and_the_recent_list() {
    let root = card("zip-profile");
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let entries = |shell: &Shell| {
        let zip = crate::book::zip_limits(&shell.ctx.limits);
        (zip.max_entries, shell.ctx.browser.zip_limits().max_entries, shell.ctx.recent.zip_limits().max_entries)
    };
    assert_eq!(entries(&shell), (10_000, 10_000, 10_000), "the full profile, the default");
    shell.set_profile(Profile::Lite);
    assert_eq!(entries(&shell), (4096, 4096, 4096));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// On the X3 and the X4, Confirm chooses a row as Power does, and Left and Right move the value
/// of a row back and forward without wrapping.
#[test]
fn confirm_chooses_and_left_and_right_step_a_value() {
    let root = card("settings-buttons");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    // From home the groups, on the reading group: Confirm opens it, on "Font size", Small by
    // default.
    assert_eq!(press(&mut shell, &mut renderer, Button::Confirm), Action::Refresh(RefreshMode::Half));
    let size = |shell: &Shell| shell.ctx.shown_settings().index_of(Setting::FontSize);
    assert_eq!(press(&mut shell, &mut renderer, Button::Left), Action::Refresh(RefreshMode::Fast));
    assert_eq!(size(&shell), 0);
    assert_eq!(press(&mut shell, &mut renderer, Button::Left), Action::None, "not past the first value");
    for _ in 0..5 {
        press(&mut shell, &mut renderer, Button::Right);
    }
    assert_eq!(size(&shell), Setting::FontSize.value_count() - 1, "not past the last value");
    // Confirm opens the list of sizes as Power does, and sets a size.
    assert_eq!(press(&mut shell, &mut renderer, Button::Confirm), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.settings_sheet(), Some(size(&shell)));
    press(&mut shell, &mut renderer, Button::Up);
    assert_eq!(press(&mut shell, &mut renderer, Button::Confirm), Action::Refresh(RefreshMode::Fast));
    assert_eq!(size(&shell), Setting::FontSize.value_count() - 2);
    // Confirm on "‹ Settings" goes to the groups, on the reading group; there on "Back" it
    // leaves.
    press(&mut shell, &mut renderer, Button::Up);
    press(&mut shell, &mut renderer, Button::Confirm);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Open(crate::screens::settings::Group::Reading)));
    press(&mut shell, &mut renderer, Button::Up);
    press(&mut shell, &mut renderer, Button::Confirm);
    assert_eq!(shell.top(), Kind::Home);
    assert_eq!(shell.ctx.settings.index_of(Setting::FontSize), Setting::FontSize.value_count() - 2);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_dark_theme_inverts_the_screens_and_switches_with_a_full_refresh() {
    let root = card("theme");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert!(!shell.inverted(), "light by default");
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    // The theme switches in place: a full refresh at each switch, shown at once while being
    // edited.
    assert_eq!(set_via_ui(&mut shell, &mut renderer, Setting::Theme, 1), Action::Refresh(RefreshMode::Full));
    assert!(shell.inverted());
    assert!(!shell.ctx.settings.dark(), "not applied yet");
    assert_eq!(set_via_ui(&mut shell, &mut renderer, Setting::Theme, 0), Action::Refresh(RefreshMode::Full));
    assert!(!shell.inverted());
    // Another setting: fast, as before.
    assert_eq!(set_via_ui(&mut shell, &mut renderer, Setting::SleepScreen, 1), Action::Refresh(RefreshMode::Fast));
    assert_eq!(set_via_ui(&mut shell, &mut renderer, Setting::Theme, 1), Action::Refresh(RefreshMode::Full));
    // Applied and saved; the screens stay inverted, asleep they are not.
    leave_settings(&mut shell, &mut renderer);
    assert!(shell.ctx.settings.dark() && shell.inverted());
    assert!(Settings::load(&StdStorage, &shell.ctx.data_root).dark());
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
    assert!(!shell.inverted());
    let mut woken = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut woken, &mut renderer);
    assert!(woken.inverted(), "kept across a restart");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn home_shows_the_cover_of_the_last_book() {
    let root = card("home-cover");
    let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
    // A picture named after the book is its cover.
    std::fs::copy(images.join("jpeg_progressive.jpg"), root.join("book.jpg")).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")), Return::Library);
    shell.ctx.last_book.clear();
    shell.go_home(&mut renderer);
    assert!(shell.ctx.home.as_ref().unwrap().thumbnail.is_none(), "made in idle time, not by home");
    shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")), Return::Library);
    // Input that waits stops the thumbnail, which a later idle time makes.
    for _ in 0..1000 {
        shell.idle_or_yield(&mut || true);
    }
    assert!(shell.idle_or_yield(&mut || true), "the thumbnail still waits for idle time without input");
    while shell.idle() {}
    assert!(!shell.idle(), "made once");
    shell.ctx.last_book.clear();
    shell.go_home(&mut renderer);
    let with_cover = renderer.framebuffer().clone();
    let book = shell.ctx.home.as_ref().unwrap();
    let thumbnail = book.thumbnail.clone().expect("the book has a cover");
    assert!(thumbnail.starts_with(root.join(crate::DATA_DIR)));

    // Without the cover the placeholder shows instead.
    shell.ctx.home.as_mut().unwrap().thumbnail = None;
    shell.redraw(&mut renderer, RefreshMode::Half);
    assert!(renderer.framebuffer() != &with_cover);
    // A broken thumbnail falls back to the placeholder too, and is not tried again.
    std::fs::write(&thumbnail, b"BM broken").unwrap();
    shell.ctx.home.as_mut().unwrap().thumbnail = Some(thumbnail);
    let placeholder = renderer.framebuffer().clone();
    shell.redraw(&mut renderer, RefreshMode::Half);
    assert!(renderer.framebuffer() == &placeholder);
    assert!(shell.ctx.home.as_ref().unwrap().thumbnail.is_none());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_status_bar_shows_the_battery_charge() {
    let root = card("battery");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let without = renderer.framebuffer().clone();
    shell.set_battery(None);
    shell.redraw(&mut renderer, RefreshMode::Fast);
    let unknown = renderer.framebuffer().clone();
    assert_ne!(without, unknown, "an unknown charge reads --%");
    shell.set_battery(Some(75));
    shell.redraw(&mut renderer, RefreshMode::Fast);
    assert_ne!(renderer.framebuffer(), &unknown);
    assert!(shell.top() == Kind::Reader, "not in the book");
    let reader = shell.ctx.book.as_deref().expect("the book");
    assert_eq!(reader.battery, Some(Some(75)));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_library_starts_at_the_books_folder() {
    let root = card("booksfolder");
    std::fs::create_dir_all(root.join("books/Фантастика")).unwrap();
    std::fs::write(root.join("books/Фантастика/story.txt"), "Text.\n\n".repeat(50)).unwrap();
    std::fs::write(root.join("books/note.txt"), "A note.").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.ctx.browser.row_names(), ["Фантастика", "note.txt"], "/books, not the whole card");
    // Back at the top goes home; the library opens at its folder again.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Home);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.ctx.browser.row_names(), ["Фантастика", "note.txt"]);

    // In the settings of a book: the books folder row, from /books to the next folder of
    // the card, then to the whole card.
    while shell.ctx.browser.row_names()[shell.ctx.browser.selected()] != "note.txt" {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::BooksFolder);
    assert_eq!(shell.ctx.folders_available, ["books"], "hidden folders are not offered");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.settings_sheet(), Some(1), "the whole card, then the folder in use");
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, POWER);
    let edited = shell.ctx.edited.as_ref().expect("not in the settings");
    assert_eq!(edited.books_folder(), "", "the whole card");
    leave_settings(&mut shell, &mut renderer);
    leave_book(&mut shell, &mut renderer);
    let names = shell.ctx.browser.row_names();
    assert!(names.contains(&"books".to_string()) && names.contains(&"book.txt".to_string()), "{names:?}");
    let saved = std::fs::read_to_string(root.join(crate::DATA_DIR).join("settings.txt")).unwrap();
    assert!(saved.contains("books_folder=/\n"), "{saved}");

    // A books folder the card does not have: the whole card.
    std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "books_folder=/missing\n").unwrap();
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert!(shell.ctx.browser.row_names().contains(&"book.txt".to_string()));
    // Its list offers it, marked, after the card's: Power keeps it.
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, Button::Back);
    press(&mut shell, &mut renderer, UP);
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::BooksFolder);
    assert_eq!(shell.ctx.folders_available, ["books", "missing"]);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.settings_sheet(), Some(2));
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.ctx.edited.as_ref().map(Settings::books_folder), Some("missing"));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A family from the card of `.epdfont` version 1 is read in place on the C3, through a glyph
/// cache that keeps the glyphs of the pages being read; when its file stops reading (the card
/// removed), the book opens again with the built-in font, without a message.
#[test]
fn a_font_from_the_card_is_read_in_place_and_a_lost_one_gives_way_to_the_builtin_font() {
    let root = card("cardfont-lost");
    // Cyrillic and Latin in a regular and a bold face, about 200 glyphs a page.
    let paragraph = "Лорем ипсум долор сит амет, **жёщ консектетур адиписцинг элит, сед до эюсмод** темпор \
                     инцididунт ут лаборе. ЭЙ ЩЮЖ Ъ Ы ЦФ. Lorem **ipsum dolor sit amet, QUIZ JAWBOX** vex.\n\n";
    let book = format!("{}Ωμέγα ΑΒΓΔ 0123456789 «№»\n\n", paragraph.repeat(150));
    std::fs::write(root.join("book.md"), book).unwrap();
    let family = root.join(crate::DATA_DIR).join("fonts/Card");
    std::fs::create_dir_all(&family).unwrap();
    let v1 = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/fonts/reader_small_v1.epdfont"));
    std::fs::write(family.join("regular.epdfont"), v1).unwrap();
    let bold = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../paperust-builtin-fonts/assets/reader_small_bold.epdfont"
    ));
    std::fs::write(family.join("bold.epdfont"), bold).unwrap();
    std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "reader_font_small=Card\n").unwrap();

    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Card"));
    let pages = shell.reading_position().unwrap().1;
    // Page turns read the glyphs of the page from the cache: after the first pages, few reads.
    let mut misses = Vec::new();
    for _ in 0..8 {
        let before = shell.glyph_cache_stats().unwrap();
        press(&mut shell, &mut renderer, DOWN);
        let after = shell.glyph_cache_stats().unwrap();
        misses.push((after.glyph_misses - before.glyph_misses, after.bitmap_misses - before.bitmap_misses));
        assert_eq!(after.glyph_misses, before.glyph_misses, "laid out: every glyph measured once");
    }
    let stats = shell.glyph_cache_stats().unwrap();
    println!("C3 glyph cache over a laid-out book and 8 page turns: {stats:?}; bitmap misses per turn {misses:?}");
    assert!(misses[2..].iter().all(|(_, bitmaps)| *bitmaps == 0), "{misses:?}");

    // Closed for the library: the family leaves memory and its files are closed, so the web
    // server may replace them; its counts stay for the log. Opened again, it is read again.
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_LIBRARY) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position(), None);
    assert!(shell.ctx.card_font.is_none(), "no font files held without a book");
    assert_eq!(shell.glyph_cache_stats(), Some(stats), "the counts stay for the log");
    std::fs::write(family.join("regular.epdfont"), v1).unwrap();
    let source = paperust_formats::BookSource::file(root.join("book.md"));
    let shown = shell.open_book(&mut renderer, source, Return::Library);
    settle(&mut shell, &mut renderer, shown);
    while shell.idle() {}
    assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Card"), "read again");

    // The card goes away: the file reads no more. The last page has glyphs not drawn yet. It
    // is emptied by another process, as the file is open here and FAT refuses to write it.
    let emptied = std::process::Command::new("sh")
        .args(["-c", ": > \"$0\""])
        .arg(family.join("regular.epdfont"))
        .status()
        .unwrap();
    assert!(emptied.success());
    for _ in 0..pages {
        press(&mut shell, &mut renderer, DOWN);
    }
    assert!(matches!(&shell.ctx.card_font, Some((name, None)) if name == "Card"), "given up");
    assert!(shell.glyph_cache_stats().is_none());
    assert_eq!(shell.top(), Kind::Reader, "no message");
    while shell.idle() {}
    let builtin_pages = shell.reading_position().unwrap().1;
    assert!(builtin_pages > 0);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_font_family_from_the_card_lays_the_book_out() {
    let root = card("cardfont");
    let family = root.join(crate::DATA_DIR).join("fonts/Big");
    std::fs::create_dir_all(&family).unwrap();
    let large =
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../paperust-builtin-fonts/assets/reader_large.epdfont"));
    std::fs::write(family.join("regular.epdfont"), large).unwrap();
    // Not a font: never offered as the size's family loads.
    std::fs::create_dir_all(root.join(crate::DATA_DIR).join("fonts/Broken")).unwrap();
    std::fs::write(root.join(crate::DATA_DIR).join("fonts/Broken/regular.epdfont"), b"EPDF").unwrap();

    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let builtin_pages = shell.reading_position().unwrap().1;

    // Settings: the font row comes before the last one; its first family is Big.
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.ctx.fonts_available, ["Big", "Broken"]);
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::Font);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.settings_sheet(), Some(0), "the built-in font, then the families");
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    let edited = shell.ctx.edited.as_ref().expect("not in the settings");
    assert_eq!(edited.font_family(), "Big");
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::Leave);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let big_pages = shell.reading_position().unwrap().1;
    assert!(big_pages > builtin_pages, "{big_pages} pages in the large font, {builtin_pages} before");
    assert!(matches!(&shell.ctx.card_font, Some((name, Some(_))) if name == "Big"));
    let saved = std::fs::read_to_string(root.join(crate::DATA_DIR).join("settings.txt")).unwrap();
    assert!(saved.contains("reader_font_small=Big"), "{saved}");

    // The same book on the next start: the family is loaded again, the pages are kept.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().1, big_pages);

    // A broken family falls back to the built-in font.
    std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "reader_font_small=Broken\n").unwrap();
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    while shell.idle() {}
    assert_eq!(shell.reading_position().unwrap().1, builtin_pages);
    assert!(matches!(&shell.ctx.card_font, Some((name, None)) if name == "Broken"), "the failure is remembered");
    drop(shell);
    // The renderer holds the family from the card open.
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_pattern_file_on_the_card_hyphenates_its_language_and_its_changes_lay_the_book_out_again() {
    let root = std::env::temp_dir().join(format!("paperust-shell-{}-hyphen", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let paragraph = "<p>Przedsiębiorstwo państwowe odpowiedzialne za bezpieczeństwo społeczeństwa \
        najprawdopodobniej przygotowało ogólnopolskie sprawozdanie o rzeczywistości uniwersyteckiej.</p>";
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>pl-PL</lang></title-info>\
         </description><body><section>{}</section></body></FictionBook>",
        paragraph.repeat(60)
    );
    std::fs::write(root.join("polski.fb2"), fb2).unwrap();
    let data = root.join(crate::DATA_DIR);
    let cache = crate::library::book_dir(&data, &paperust_formats::BookSource::file(root.join("polski.fb2")));
    let hyphen_line = || {
        let text = std::fs::read_to_string(cache.join("cache.txt")).unwrap();
        text.lines().find_map(|line| line.strip_prefix("hyphen=")).map(str::to_string)
    };
    let pattern_file = data.join(crate::HYPHEN_DIR).join("pl.hyph");
    let shipped = std::fs::read(std::path::Path::new(env!("PAPERUST_HYPHEN_DIR")).join("patterns/pl.hyph")).unwrap();
    let mut renderer = renderer();
    // The pages known right after the start, then once the book is laid out to its end.
    let reopen = |renderer: &mut Renderer| {
        let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
        start(&mut shell, renderer);
        let at_start = shell.reading_position().unwrap().1;
        while shell.idle() {}
        (at_start, shell.reading_position().unwrap().1)
    };

    // No pattern file: the book asks for one and finds none.
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let plain = shell.reading_position().unwrap().1;
    assert!(plain > 10, "{plain} pages");
    assert_eq!(hyphen_line().as_deref(), Some("pl="));
    drop(shell);
    assert_eq!(reopen(&mut renderer), (plain, plain), "the pages are kept");

    // A pattern file comes: the book is laid out again, hyphenated.
    std::fs::create_dir_all(pattern_file.parent().unwrap()).unwrap();
    std::fs::write(&pattern_file, &shipped).unwrap();
    let (at_start, hyphenated) = reopen(&mut renderer);
    assert!(at_start < hyphenated && hyphenated <= plain, "{at_start} then {hyphenated} pages, {plain} without");
    let line = hyphen_line().unwrap();
    assert!(line.starts_with(&format!("pl=pl:{}:", shipped.len())), "{line}");
    assert_eq!(reopen(&mut renderer), (hyphenated, hyphenated), "the pages are kept");

    // Damaged: laid out again without it, and kept so until it changes.
    let mut damaged = shipped.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    std::fs::write(&pattern_file, &damaged).unwrap();
    // Of the same size: another time tells it (the card keeps seconds at best).
    std::fs::File::options()
        .write(true)
        .open(&pattern_file)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(10))
        .unwrap();
    let (at_start, total) = reopen(&mut renderer);
    assert!(at_start < plain && total == plain, "{at_start} then {total} pages");
    assert!(hyphen_line().unwrap().starts_with("pl=-pl:"));
    assert_eq!(reopen(&mut renderer), (plain, plain), "the pages are kept");

    // On the X4 Pro the book stays open under the transfer screens: a file mended over the
    // network lays it out again once they are left.
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    while shell.idle() {}
    assert!(shell.reading_position().is_some(), "the book is open");
    let transfer =
        Transfer::new(Arc::clone(&shell.ctx.storage), &shell.ctx.sd_root, &shell.ctx.data_root, Service::Web);
    shell.apply(&mut renderer, Transition::Push(Box::new(transfer), RefreshMode::Half));
    assert!(shell.top() == Kind::Transfer);
    std::fs::write(&pattern_file, &shipped).unwrap();
    press(&mut shell, &mut renderer, Button::Back);
    while shell.idle() {}
    assert!(shell.reading_position().is_some(), "open again");
    assert!(hyphen_line().unwrap().starts_with("pl=pl:"), "laid out again with the file");
    assert_eq!(shell.reading_position().unwrap().1, hyphenated);
    // Left again with nothing changed: the book stays as it is.
    let transfer =
        Transfer::new(Arc::clone(&shell.ctx.storage), &shell.ctx.sd_root, &shell.ctx.data_root, Service::Web);
    shell.apply(&mut renderer, Transition::Push(Box::new(transfer), RefreshMode::Half));
    assert!(!shell.ctx.book.as_ref().unwrap().patterns_changed());
    drop(shell);
    drop(renderer);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A long press: the press, the long-press report and the release.
fn hold(shell: &mut Shell, renderer: &mut Renderer, button: Button) -> Action {
    shell.handle(renderer, InputEvent::Press(button), clock());
    let held = shell.handle(renderer, InputEvent::LongPress(button), clock());
    shell.handle(renderer, InputEvent::Release { button, long: true }, clock());
    held
}

#[test]
fn holding_an_arrow_scrolls_lists_but_not_the_book() {
    let root = card("repeat");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // The card lists book.txt, empty.txt and novel.fb2; the first is selected.
    let start = shell.ctx.browser.selected();
    shell.handle(&mut renderer, InputEvent::Press(DOWN), clock());
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock()), Action::None);
    assert_eq!(shell.ctx.browser.selected(), start + 1, "the long press itself does not step");
    assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(DOWN), clock()), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.ctx.browser.selected(), start + 2);
    shell.handle(&mut renderer, InputEvent::Release { button: DOWN, long: true }, clock());
    assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(UP), clock()), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.ctx.browser.selected(), start + 1);

    // In a book a repeat turns no page: holding is the chapter jump, once.
    while shell.ctx.browser.selected() != start {
        press(&mut shell, &mut renderer, UP);
    }
    press(&mut shell, &mut renderer, POWER);
    let page = shell.reading_position().unwrap();
    assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(DOWN), clock()), Action::None);
    assert_eq!(shell.reading_position().unwrap(), page);

    // In the book menu and the settings a repeat moves the selection.
    press(&mut shell, &mut renderer, POWER);
    let selected = shell.menu_selection().unwrap();
    assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(DOWN), clock()), Action::Refresh(RefreshMode::Fast));
    assert_ne!(shell.menu_selection(), Some(selected));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn opens_a_book_and_turns_pages() {
    let root = card("read");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert_eq!(start(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Full));
    assert_eq!(shell.reading_position(), None);
    assert_eq!(shell.open_book_path(), None);

    // The first entry is book.txt.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.open_book_path().as_deref(), Some("/book.txt"), "the web server leaves it alone");
    let (page, known) = shell.reading_position().unwrap();
    assert_eq!(page, 0);
    assert!(known >= 4, "the first batch lays out several pages, got {known}");
    let first_page = renderer.framebuffer().clone();

    assert_eq!(press(&mut shell, &mut renderer, UP), Action::None, "no page before the first");
    for turn in 1..=12 {
        let expected = if turn % 10 == 0 { RefreshMode::Half } else { RefreshMode::Fast };
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(expected), "turn {turn}");
    }
    let (page, known) = shell.reading_position().unwrap();
    assert_eq!(page, 12);
    assert!(known > 15, "pages are laid out ahead of the reader, got {known}");
    assert!(renderer.framebuffer() != &first_page, "another page is on screen");

    for _ in 0..12 {
        press(&mut shell, &mut renderer, UP);
    }
    assert_eq!(shell.reading_position().unwrap().0, 0);
    // The status bar now counts more pages, so compare with a fresh look at the first page.
    let back_on_first = renderer.framebuffer().clone();
    assert!(back_on_first != first_page, "the page count in the status bar grew");
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, UP);
    assert!(renderer.framebuffer() == &back_on_first, "going forth and back shows the same page");

    assert_eq!(leave_book(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.reading_position(), None);
    assert!(root.join(".config/paperust/cache").is_dir(), "working files go to .config/paperust on the card");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn reads_to_the_last_page_and_stops() {
    let root = card("end");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let mut turns = 0;
    while press(&mut shell, &mut renderer, DOWN) != Action::None {
        turns += 1;
        assert!(turns < 2000, "the book must end");
    }
    let (page, known) = shell.reading_position().unwrap();
    assert_eq!(page + 1, known, "the last page is the last laid-out page");
    assert!(known > 50, "400 paragraphs make more than 50 pages, got {known}");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn opens_an_fb2_book() {
    let root = card("fb2");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // Entries: book.txt, empty.txt, novel.fb2.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    // Three sections, each on its own page.
    assert_eq!(shell.reading_position(), Some((0, 3)));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn long_work_shows_how_far_it_got() {
    let root = card("progress");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(!shell.book_is_complete());
    // "Go to" lays the book out to its end with the bar on the screen, which fills up.
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_GO_TO) {
        press(&mut shell, &mut renderer, DOWN);
    }
    shell.handle(&mut renderer, InputEvent::Press(POWER), clock());
    let shown = shell.handle(&mut renderer, InputEvent::Release { button: POWER, long: false }, clock());
    assert_eq!(shown, Action::Refresh(RefreshMode::Fast));
    // Black pixels across the middle of the bar, which `draw_working` puts below the hint.
    let filled = |shell: &Shell, renderer: &mut Renderer| {
        let canvas = renderer.canvas(shell.shown_orientation());
        let y = canvas.screen_height() / 2 + canvas.line_height(paperust_builtin_fonts::UI) + 24 + 10;
        (0..canvas.screen_width()).filter(|x| canvas.pixel(*x, y) == Some(paperust_platform::Color::Black)).count()
    };
    let mut bars = vec![filled(&shell, &mut renderer)];
    loop {
        match shell.settle(&mut renderer) {
            Action::Refresh(RefreshMode::Fast) => bars.push(filled(&shell, &mut renderer)),
            Action::Refresh(RefreshMode::Half) => break,
            other => panic!("{other:?}"),
        }
        assert!(bars.len() < 1000);
    }
    assert!(bars.len() >= 3, "{bars:?}");
    assert!(bars.windows(2).all(|pair| pair[0] < pair[1]), "{bars:?}");
    assert!(shell.book_is_complete());
}

#[test]
fn an_error_found_during_long_work_is_shown() {
    let root = card("work-error");
    let source = paperust_formats::BookSource::file(root.join("empty.txt"));
    // A place in a chapter with no pages laid out: opening lays the book out to find it.
    let position = crate::library::book_dir(&root.join(crate::DATA_DIR), &source).join("position.txt");
    std::fs::create_dir_all(position.parent().unwrap()).unwrap();
    std::fs::write(&position, "page=3\nchapter=1\npermille=500\n").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let shown = shell.open_book(&mut renderer, source, Return::Library);
    assert!(shell.top() == Kind::Working, "the place is looked for as long work");
    settle(&mut shell, &mut renderer, shown);
    assert!(shell.message_home() == Some(false));
    assert!(shell.ctx.last_book.load().is_none(), "an empty book is not the last one");
}

/// An error message is drawn again when the shell draws again, as at a wake: not left to what
/// the framebuffer holds, such as the sleep screen.
#[test]
fn an_error_message_is_drawn_again_at_a_wake() {
    let root = card("error-wake");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let shown =
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("empty.txt")), Return::Library);
    assert_eq!(shown, Action::Refresh(RefreshMode::Half));
    assert!(shell.message_home() == Some(false));
    let message = renderer.framebuffer().clone();
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power), clock()), Action::Sleep);
    assert!(*renderer.framebuffer() != message, "the sleep screen");
    assert_eq!(shell.start(&mut renderer, clock()), Action::Refresh(RefreshMode::Full));
    assert!(shell.top() == Kind::Message);
    assert!(*renderer.framebuffer() == message, "the message again");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn remembers_the_book_and_the_page_across_restarts() {
    let root = card("resume");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..7 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let page_seven = renderer.framebuffer().clone();
    let known_before = shell.reading_position().unwrap().1;
    // Going to sleep saves the place.
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power), clock()), Action::Sleep);

    // A restart, as after deep sleep: the same book on the same page, without parsing.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    assert_eq!(start(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Full));
    assert_eq!(shell.reading_position(), Some((7, known_before)));
    assert!(renderer.framebuffer() == &page_seven, "the same page is shown");

    // Reading goes on past the pages laid out before the restart.
    for _ in 0..20 {
        assert_ne!(press(&mut shell, &mut renderer, DOWN), Action::None);
    }
    assert_eq!(shell.reading_position().unwrap().0, 27);

    // Idle time lays out the rest of the book.
    assert!(!shell.book_is_complete());
    let mut steps = 0;
    while shell.idle() {
        steps += 1;
        assert!(steps < 10_000);
    }
    assert!(shell.book_is_complete());
    let total = shell.reading_position().unwrap().1;

    // Leaving the book forgets it as the last book but keeps its page.
    leave_book(&mut shell, &mut renderer);
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position(), None, "the browser shows after the book was closed");
    // The root starts with the recent books; the book is the newest.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position(), None);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position(), Some((27, total)), "the book opens on its page, fully laid out");
    assert!(shell.book_is_complete());
    assert!(!shell.idle(), "nothing is left to lay out");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn holding_up_or_down_jumps_between_chapters() {
    let root = card("chapters");
    let chapter = |title: &str| {
        format!(
            "<section><title><p>{title}</p></title>{}</section>",
            "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>".repeat(60)
        )
    };
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
        chapter("Первая"),
        chapter("Вторая"),
        chapter("Третья")
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position().unwrap().0, 0);

    // Forward: the starts of the second and third chapters, found while laying out.
    assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
    let second = shell.reading_position().unwrap().0;
    assert!(second > 3, "the first chapter has several pages, the second starts on page {second}");
    hold(&mut shell, &mut renderer, DOWN);
    let third = shell.reading_position().unwrap().0;
    assert!(third > second + 3);
    // There is no chapter after the last one: the page stays.
    assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
    assert_eq!(shell.reading_position().unwrap().0, third);
    while shell.idle() {}
    assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
    assert_eq!(shell.reading_position().unwrap().0, third);

    // Backward: from inside a chapter to its start, then to the previous ones.
    press(&mut shell, &mut renderer, DOWN);
    hold(&mut shell, &mut renderer, UP);
    assert_eq!(shell.reading_position().unwrap().0, third);
    hold(&mut shell, &mut renderer, UP);
    assert_eq!(shell.reading_position().unwrap().0, second);
    press(&mut shell, &mut renderer, DOWN);
    hold(&mut shell, &mut renderer, UP);
    assert_eq!(shell.reading_position().unwrap().0, second, "from inside a chapter, back to its start");
    hold(&mut shell, &mut renderer, UP);
    assert_eq!(shell.reading_position().unwrap().0, 0);
    assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);

    // The chapter starts are kept with the pages: a restart jumps without parsing.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    hold(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.reading_position().unwrap().0, second);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_book_menu_lists_chapters_and_jumps_to_them() {
    let root = card("menu");
    let chapter = |title: &str| {
        format!(
            "<section><title><p>{title}</p></title>{}</section>",
            "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>".repeat(60)
        )
    };
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
        chapter("Первая"),
        chapter("Вторая"),
        chapter("Третья")
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    press(&mut shell, &mut renderer, DOWN);
    let page_in_first = renderer.framebuffer().clone();

    // The menu opens on the current chapter; "Continue reading" returns to the same page.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.menu_selection(), Some(FIRST_CHAPTER));
    assert_eq!(press(&mut shell, &mut renderer, UP), Action::Refresh(RefreshMode::Fast));
    for _ in 0..FIRST_CHAPTER - 1 {
        press(&mut shell, &mut renderer, UP);
    }
    assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert_eq!(shell.reading_position().unwrap().0, 1);
    assert!(renderer.framebuffer() == &page_in_first);

    // Choosing the third chapter opens its first page.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.menu_selection(), Some(FIRST_CHAPTER + 2));
    press(&mut shell, &mut renderer, POWER);
    let third = shell.reading_position().unwrap().0;
    assert!(third > 8 && !shell.in_book_menu());
    // From there the menu opens on the third chapter, and wraps to "Continue reading".
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.menu_selection(), Some(FIRST_CHAPTER + 2));
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));

    // Sleep from the menu keeps the place; the device wakes in the book.
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().0, third);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens the settings from a book, presses Power on the given rows, and applies.
fn change_settings(shell: &mut Shell, renderer: &mut Renderer, settings: &[Setting]) -> Action {
    press(shell, renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(shell, renderer, UP);
    }
    press(shell, renderer, POWER);
    for setting in settings {
        next_via_ui(shell, renderer, *setting);
    }
    leave_settings(shell, renderer)
}

/// Moves the focus of the settings on top to the row of `action`, as the reader does: Down to
/// it, or to the row on the way (the group it is in, or back to the groups) and Power.
fn focus_in_settings(shell: &mut Shell, renderer: &mut Renderer, action: SettingsAction) {
    for _ in 0..8 {
        let screen = shell.settings_screen();
        let target = if screen.has_row(&shell.ctx, action) { action } else { screen.way_to(&shell.ctx, action) };
        for _ in 0..64 {
            if shell.settings_focus() == Some(target) {
                break;
            }
            press(shell, renderer, DOWN);
        }
        if target == action {
            assert_eq!(shell.settings_focus(), Some(action));
            return;
        }
        press(shell, renderer, POWER);
    }
    panic!("no row {action:?} in the settings");
}

/// Sets `setting` to its value at `index` through the settings on top, as the reader does: on
/// its row, Power switches a setting of two values in place, or opens the list of its values,
/// where Down moves to the value and Power sets it. Returns what the last press showed.
fn set_via_ui(shell: &mut Shell, renderer: &mut Renderer, setting: Setting, index: usize) -> Action {
    focus_in_settings(shell, renderer, SettingsAction::Cycle(setting));
    let value = |shell: &Shell| shell.ctx.shown_settings().index_of(setting);
    let mut last = Action::None;
    if setting.control() == Control::Toggle {
        while value(shell) != index {
            last = press(shell, renderer, POWER);
        }
        return last;
    }
    press(shell, renderer, POWER);
    assert!(shell.settings_sheet().is_some(), "{setting:?} opens the list of its values");
    while shell.settings_sheet() != Some(index) {
        press(shell, renderer, DOWN);
    }
    last = press(shell, renderer, POWER);
    assert_eq!((shell.settings_sheet(), value(shell)), (None, index), "{setting:?} set, the list closed");
    last
}

/// Sets `setting` to its next value, after the last to the first, through the settings on top.
fn next_via_ui(shell: &mut Shell, renderer: &mut Renderer, setting: Setting) -> Action {
    let next = (shell.ctx.shown_settings().index_of(setting) + 1) % setting.value_count();
    set_via_ui(shell, renderer, setting, next)
}

/// Leaves the settings on top through their first row, "Back" or "Apply", as the reader does.
fn leave_settings(shell: &mut Shell, renderer: &mut Renderer) -> Action {
    focus_in_settings(shell, renderer, SettingsAction::Leave);
    press(shell, renderer, POWER)
}

#[test]
fn changing_the_font_size_keeps_the_place_in_the_chapter() {
    let root = card("settings");
    let chapter = |title: &str| {
        format!(
            "<section><title><p>{title}</p></title>{}</section>",
            "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>".repeat(80)
        )
    };
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
        chapter("Первая"),
        chapter("Вторая"),
        chapter("Третья")
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    // Go to the second chapter and half-way into it.
    hold(&mut shell, &mut renderer, DOWN);
    let chapter_start = shell.reading_position().unwrap().0;
    for _ in 0..chapter_start / 2 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let (page, total) = shell.reading_position().unwrap();
    assert_eq!(shell.current_chapter(), Some(1));

    // Font size is the first setting; two presses go from Small to Large.
    assert_eq!(
        change_settings(&mut shell, &mut renderer, &[Setting::FontSize, Setting::FontSize]),
        Action::Refresh(RefreshMode::Half)
    );
    assert!(!shell.in_book_menu(), "applying returns to the book");
    while shell.idle() {}
    let (large_page, large_total) = shell.reading_position().unwrap();
    assert!(large_total > total, "larger type makes more pages: {large_total} after {total}");
    assert_eq!(shell.current_chapter(), Some(1), "still in the second chapter");
    let (before, after) = (page * 1000 / total, large_page * 1000 / large_total);
    assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");

    // The settings are saved: a restart uses them and opens on the same page.
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position(), Some((large_page, large_total)));

    // Back to Small: Large -> Extra small -> Small. The page is the old one, or next to it.
    change_settings(&mut shell, &mut renderer, &[Setting::FontSize, Setting::FontSize]);
    while shell.idle() {}
    let (small_page, small_total) = shell.reading_position().unwrap();
    assert_eq!(small_total, total);
    assert!(small_page.abs_diff(page) <= 2, "page {small_page} after {page}");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn changing_the_margins_keeps_the_place_in_the_chapter() {
    let root = card("margins");
    let chapter = |title: &str| {
        format!(
            "<section><title><p>{title}</p></title>{}</section>",
            "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>".repeat(80)
        )
    };
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
        chapter("Первая"),
        chapter("Вторая"),
        chapter("Третья")
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    hold(&mut shell, &mut renderer, DOWN);
    let chapter_start = shell.reading_position().unwrap().0;
    for _ in 0..chapter_start / 2 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let (page, total) = shell.reading_position().unwrap();
    assert_eq!(shell.current_chapter(), Some(1));

    // Page margins are the sixth setting: Normal -> Wide makes the text narrower.
    assert_eq!(change_settings(&mut shell, &mut renderer, &[Setting::Margins]), Action::Refresh(RefreshMode::Half));
    while shell.idle() {}
    let (wide_page, wide_total) = shell.reading_position().unwrap();
    assert!(wide_total > total, "wide margins make more pages: {wide_total} after {total}");
    assert_eq!(shell.current_chapter(), Some(1), "still in the second chapter");
    let (before, after) = (page * 1000 / total, wide_page * 1000 / wide_total);
    assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");

    // Wide -> Narrow: 8 pixels wider than at first, so no more pages.
    change_settings(&mut shell, &mut renderer, &[Setting::Margins]);
    while shell.idle() {}
    let (narrow_page, narrow_total) = shell.reading_position().unwrap();
    assert!(narrow_total <= total, "narrow margins make no more pages: {narrow_total} after {total}");
    assert_eq!(shell.current_chapter(), Some(1));
    let after = narrow_page * 1000 / narrow_total;
    assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A card with `book` of the test books of the formats as its only book, under `name`.
fn card_with(name: &str, book: &str) -> PathBuf {
    let root = card(name);
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let books = std::path::Path::new(env!("PAPERUST_FORMATS_DIR")).join("testdata/books");
    std::fs::copy(books.join(book), root.join(book)).unwrap();
    root
}

/// Checks that the page shown holds the word at `pos`: it starts at or before it, and the next
/// page after it. Returns where the page starts.
fn assert_holds(shell: &Shell, pos: paperust_doc::SourcePos, context: &str) -> paperust_doc::SourcePos {
    let (start, next) = shell.page_bounds();
    assert!(start <= pos, "{context}: the page starts at {start:?}, after {pos:?}");
    assert!(next.is_none_or(|next| next > pos), "{context}: the next page starts at {next:?}, at or before {pos:?}");
    start
}

/// The first word of the page shown, without the hyphen of a piece.
fn first_word(shell: &mut Shell) -> String {
    let (text, _) = shell.page_and_bookmarks();
    text.split(' ').next().unwrap().trim_end_matches('-').to_string()
}

#[test]
fn every_format_reopens_on_the_page_with_the_saved_word_in_any_layout() {
    for book in ["reference.txt", "reference.md", "reference.fb2", "reference.html", "reference.epub"] {
        let root = card_with(&format!("word-{book}"), book);
        let mut renderer = renderer();
        let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..12 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let (page, _) = shell.reading_position().unwrap();
        assert_eq!(page, 12, "{book} has pages to turn");
        let (pos, _) = shell.page_bounds();
        let word = first_word(&mut shell);

        // A larger font, then wider margins: each time the page that holds the first word of
        // the page before.
        let mut pages = vec![page];
        for (rows, change) in [(&[Setting::FontSize][..], "a larger font"), (&[Setting::Margins][..], "wider margins")]
        {
            change_settings(&mut shell, &mut renderer, rows);
            let context = format!("{book} after {change}");
            assert_holds(&shell, pos, &context);
            let (text, _) = shell.page_and_bookmarks();
            assert!(text.contains(&word), "{context}: {word} is on the page: {text}");
            pages.push(shell.reading_position().unwrap().0);
        }
        assert!(pages[1] > page, "{book}: a larger font makes the place a later page: {pages:?}");

        // A restart opens on the same page; so does a lost page file, laid out again.
        let place = shell.reading_position().unwrap();
        drop(shell);
        let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position().unwrap().0, place.0, "{book} after a restart");
        let (start_now, _) = shell.page_bounds();
        drop(shell);
        for cached in std::fs::read_dir(root.join(".config/paperust/cache")).unwrap().flatten() {
            lose_pages(&cached.path());
        }
        let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position().unwrap().0, place.0, "{book} after the pages are lost");
        assert_eq!(shell.page_bounds().0, start_now);
        drop(shell);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn unchanged_settings_return_to_the_menu() {
    let root = card("nosettings");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    let page = shell.reading_position().unwrap();
    // Change a setting and change it back: alignment has two values.
    change_settings(&mut shell, &mut renderer, &[Setting::Alignment, Setting::Alignment]);
    assert!(shell.in_book_menu());
    assert_eq!(shell.menu_selection(), Some(MENU_SETTINGS));
    assert_eq!(shell.reading_position().unwrap(), page);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Writes `novel.fb2`: three chapters of the same length, every word different, so that a
/// page is known by its words.
fn write_three_chapters(root: &std::path::Path) {
    let chapter = |number: usize| {
        let paragraphs: String = (0..60)
            .map(|paragraph| {
                let words: Vec<String> = (0..14).map(|word| format!("w{number}p{paragraph}w{word}")).collect();
                format!("<p>{}</p>", words.join(" "))
            })
            .collect();
        format!("<section><title><p>Chapter {number}</p></title>{paragraphs}</section>")
    };
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>en</lang></title-info></description><body>{}{}{}</body></FictionBook>",
        chapter(1),
        chapter(2),
        chapter(3)
    );
    std::fs::write(root.join("novel.fb2"), fb2).unwrap();
}

#[test]
fn go_to_lays_out_the_book_and_opens_the_percent() {
    let root = card("goto");
    write_three_chapters(&root);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(!shell.book_is_complete());

    // Not laid out yet: a message first (the press helper checks it), then the screen on
    // the current place, the first page.
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..FIRST_CHAPTER - MENU_GO_TO {
        press(&mut shell, &mut renderer, UP);
    }
    assert_eq!(shell.menu_selection(), Some(MENU_GO_TO));
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(shell.book_is_complete());
    assert_eq!(shell.menu_selection(), Some(0));
    for _ in 0..10 {
        press(&mut shell, &mut renderer, DOWN);
    }
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    let (page, total) = shell.reading_position().unwrap();
    assert_eq!(page, ((total - 1) * 50 + 50) / 100);
    assert_eq!(shell.current_chapter(), Some(1), "the middle of three equal chapters");

    // Laid out: the screen opens on the current place; Back returns to the menu.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_GO_TO);
    assert_eq!(shell.menu_selection(), Some(10));
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.menu_selection(), Some(MENU_GO_TO));

    // 100 % is the last page, 0 % the first.
    tap_row(&mut shell, &mut renderer, MENU_GO_TO);
    press(&mut shell, &mut renderer, UP);
    for _ in 0..10 {
        press(&mut shell, &mut renderer, UP);
    }
    assert_eq!(shell.menu_selection(), Some(GO_TO_ROWS - 1), "wraps from 0 % to 100 %");
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.reading_position().unwrap(), (total - 1, total));
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_GO_TO);
    assert_eq!(shell.menu_selection(), Some(GO_TO_ROWS - 1));
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position().unwrap().0, 0);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_bookmark_finds_its_words_again_after_the_font_changes() {
    let root = card("bookmarks");
    write_three_chapters(&root);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    hold(&mut shell, &mut renderer, DOWN);
    let chapter_start = shell.reading_position().unwrap().0;
    for _ in 0..chapter_start / 2 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let (marked, _) = shell.reading_position().unwrap();
    let (text, bookmarks) = shell.page_and_bookmarks();
    assert!(bookmarks.is_empty());

    // Add a bookmark: back on the page, with its first words as the label.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(tap_row(&mut shell, &mut renderer, MENU_BOOKMARK), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    let (_, bookmarks) = shell.page_and_bookmarks();
    assert_eq!(bookmarks.len(), 1);
    assert!(text.starts_with(&bookmarks[0]), "{} is the start of {text}", bookmarks[0]);
    let first_word = bookmarks[0].split(' ').next().unwrap().to_string();

    // Leave the book and come back to it: the bookmark is kept, and leads to its page.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_LIBRARY);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.reading_position().unwrap().0, marked);
    hold(&mut shell, &mut renderer, DOWN);
    assert_ne!(shell.reading_position().unwrap().0, marked);
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
    assert_eq!(shell.reading_position().unwrap().0, marked);

    // A larger font: the bookmark finds the same words by its chapter and its distance
    // into it.
    hold(&mut shell, &mut renderer, DOWN);
    change_settings(&mut shell, &mut renderer, &[Setting::FontSize]);
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
    let (text, _) = shell.page_and_bookmarks();
    assert!(text.split(' ').any(|word| word == first_word), "{first_word} is on the page: {text}");
    assert_eq!(shell.current_chapter(), Some(1));

    // On the bookmarked page the row removes it.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
    assert!(shell.page_and_bookmarks().1.is_empty());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_bookmark_without_a_chapter_is_found_again_and_can_be_removed() {
    let root = card("plainbookmark");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..5 {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
    // Another layout: the page is a guess until the bookmark is used, then it is exact
    // again and the menu offers to remove it.
    change_settings(&mut shell, &mut renderer, &[Setting::FontSize]);
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
    assert!(shell.page_and_bookmarks().1.is_empty(), "the bookmark is removed, not doubled");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_bookmark_leads_to_the_page_with_its_word_in_any_layout() {
    let root = card_with("bookmark-word", "reference.epub");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..9 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let (pos, _) = shell.page_bounds();
    menu_row(&mut shell, &mut renderer, MENU_BOOKMARK);
    // Back to the start in a larger font; the bookmark's page is found when it is used.
    change_settings(&mut shell, &mut renderer, &[Setting::FontSize]);
    for _ in 0..20 {
        press(&mut shell, &mut renderer, UP);
    }
    assert_eq!(shell.reading_position().unwrap().0, 0);
    menu_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
    assert_holds(&shell, pos, "the bookmark in another layout");
    // On its page the row removes it.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
    assert!(shell.page_and_bookmarks().1.is_empty());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The working folder of the only book opened on the card.
fn book_dir(root: &std::path::Path) -> PathBuf {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join(".config/paperust/cache"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    dirs.pop().unwrap()
}

/// The page file of a book is gone, as after a power loss before it reached the card: the file
/// is there, empty.
fn lose_pages(book: &std::path::Path) {
    std::fs::write(book.join("pages.bin"), b"").unwrap();
}

/// Leaves the files of a book as the firmware before the positions left them: a page file of
/// format 1, which does not open, and the place and the bookmarks as pages. `same_layout`
/// keeps the layout of `cache.txt`, otherwise it is of other settings.
fn write_old_state(dir: &std::path::Path, position: &str, bookmarks: &[&str], same_layout: bool) {
    let mut header = b"PRPG\x01\x00\x00\x00".to_vec();
    header.extend([0x5a; 8]);
    std::fs::write(dir.join("pages.bin"), header).unwrap();
    let cache = std::fs::read_to_string(dir.join("cache.txt")).unwrap();
    let fingerprint = cache.lines().find_map(|line| line.strip_prefix("fingerprint=")).unwrap().to_string();
    let fingerprint = if same_layout { fingerprint } else { "6:1:2:3".to_string() };
    std::fs::write(dir.join("cache.txt"), format!("fingerprint={fingerprint}\ncomplete=0\n")).unwrap();
    std::fs::write(dir.join("position.txt"), position).unwrap();
    let mut marks = format!("layout\t{fingerprint}\n");
    for bookmark in bookmarks {
        marks.push_str(bookmark);
        marks.push('\n');
    }
    std::fs::write(dir.join("bookmarks.txt"), marks).unwrap();
}

#[test]
fn the_place_and_bookmarks_of_the_old_form_are_converted_once() {
    let root = card("migration");
    write_three_chapters(&root);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    // The pages of this layout, to compare: those of the firmware before were the same. The
    // first words of a page were the label of a bookmark made on it.
    let mut words = Vec::new();
    let total = shell.reading_position().unwrap().1;
    for _ in 0..total {
        let (text, _) = shell.page_and_bookmarks();
        words.push(text.split(' ').take(3).collect::<Vec<_>>().join(" "));
        press(&mut shell, &mut renderer, DOWN);
    }
    let chapter_two = (0..total).find(|page| words[*page].starts_with("Chapter 2")).unwrap();
    let chapter_three = (0..total).find(|page| words[*page].starts_with("Chapter 3")).unwrap();
    drop(shell);
    let dir = book_dir(&root);

    // Saved in this layout: the same pages, exactly; a bookmark at a guessed page is found by
    // its words near it.
    let label = |page: usize| words[page].clone();
    write_old_state(
        &dir,
        "page=7\nchapter=0\npermille=500\n",
        &[&format!("-\t-\t~{}\t{}", chapter_two + 2, label(chapter_two + 3)), &format!("0\t0\t3\t{}", label(3))],
        true,
    );
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().0, 7, "the saved page");
    assert!(shell.page_and_bookmarks().0.starts_with(&words[7]));
    let position = std::fs::read_to_string(dir.join("position.txt")).unwrap();
    assert!(position.starts_with("pos=0:"), "converted: {position}");
    // The bookmarks wait for the menu: opening the book does not lay it out to the far one.
    let marks = std::fs::read_to_string(dir.join("bookmarks.txt")).unwrap();
    assert!(marks.starts_with("layout\t"), "not converted yet: {marks}");
    let known = shell.reading_position().unwrap().1;
    assert!(known < chapter_two + 2, "laid out to page {known}, the far bookmark is on {}", chapter_two + 3);
    menu_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK + 1);
    assert_eq!(shell.reading_position().unwrap().0, chapter_two + 3, "found by its words");
    let marks = std::fs::read_to_string(dir.join("bookmarks.txt")).unwrap();
    assert!(marks.starts_with("positions\n"), "converted: {marks}");
    assert_eq!(shell.page_and_bookmarks().1, [label(3), label(chapter_two + 3)]);
    menu_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
    assert_eq!(shell.reading_position().unwrap().0, 3);
    drop(shell);
    // Read once the book is closed: FAT refuses to open its page file while it is written.
    let header = std::fs::read(dir.join("pages.bin")).unwrap();
    assert_eq!(header[4..6], crate::page_store::FORMAT_VERSION.to_le_bytes(), "the old page file is made again");

    // Saved in another layout: the distance into the chapter, as before; once converted the
    // files are not read again as pages.
    write_old_state(&dir, "page=999\nchapter=2\npermille=500\n", &[], false);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let middle = chapter_three + (total - chapter_three) / 2;
    let (page, _) = shell.reading_position().unwrap();
    assert!(page.abs_diff(middle) <= 1, "page {page}, the middle of the chapter is {middle}");
    assert!(shell.page_and_bookmarks().1.is_empty());
    let converted = std::fs::read_to_string(dir.join("position.txt")).unwrap();
    drop(shell);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().0, page);
    assert_eq!(std::fs::read_to_string(dir.join("position.txt")).unwrap(), converted);
    drop(shell);

    // An open cut short once the pages were made again, which marks them as of this layout:
    // the place of the old form is still a guess when the book opens again.
    write_old_state(&dir, "page=7\nchapter=2\npermille=500\n", &[], false);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let source = paperust_formats::BookSource::file(root.join("novel.fb2"));
    drop(shell.ctx.begin_reader(&source, &mut renderer).unwrap());
    let cache = std::fs::read_to_string(dir.join("cache.txt")).unwrap();
    assert!(!cache.contains("6:1:2:3"), "the cache state is of this layout: {cache}");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().0, page, "not page 7 as if it were exact");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens the book menu from the page and takes a row of it.
fn menu_row(shell: &mut Shell, renderer: &mut Renderer, row: usize) {
    press(shell, renderer, POWER);
    tap_row(shell, renderer, row);
}

#[test]
fn text_smoothing_asks_for_gray_planes_without_a_new_layout() {
    let root = card("smoothing");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Fast));
    let (page, total) = shell.reading_position().unwrap();

    // Text smoothing is the seventh setting; it changes no page, so the book is not laid
    // out again and no message is shown.
    assert_eq!(
        change_settings(&mut shell, &mut renderer, &[Setting::TextSmoothing]),
        Action::RefreshGray { mode: RefreshMode::Half, pictures: false }
    );
    assert!(!shell.in_book_menu());
    assert_eq!(shell.reading_position().unwrap(), (page, total));
    assert_eq!(
        press(&mut shell, &mut renderer, DOWN),
        Action::RefreshGray { mode: RefreshMode::Fast, pictures: false }
    );

    // The planes: gray edges are marked in the most significant one, fewer in the least
    // significant one; the black-and-white frame comes back unchanged.
    let bw = renderer.framebuffer().clone();
    let marked =
        |renderer: &Renderer| renderer.framebuffer().as_bytes().iter().map(|byte| byte.count_ones()).sum::<u32>();
    shell.draw_plane(&mut renderer, Plane::GrayMsb);
    let msb = marked(&renderer);
    shell.draw_plane(&mut renderer, Plane::GrayLsb);
    let lsb = marked(&renderer);
    assert!(msb > 0 && lsb > 0 && lsb < msb, "gray pixels: msb {msb}, lsb {lsb}");
    shell.draw_plane(&mut renderer, Plane::Bw);
    assert!(renderer.framebuffer() == &bw);

    // Lists stay black and white.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_page_with_a_picture_is_shown_in_two_steps() {
    let root = card("smoothpicture");
    let books = std::path::Path::new(env!("PAPERUST_FORMATS_DIR")).join("testdata/books");
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    std::fs::copy(books.join("images.fb2"), root.join("images.fb2")).unwrap();
    std::fs::create_dir_all(root.join(crate::DATA_DIR)).unwrap();
    std::fs::write(root.join(".config/paperust/settings.txt"), "text_smoothing=On\n").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let mut action = press(&mut shell, &mut renderer, POWER);
    let mut turns = 0;
    while action != (Action::RefreshGray { mode: RefreshMode::Fast, pictures: true }) {
        assert!(matches!(action, Action::RefreshGray { .. }), "the book is shown in gray: {action:?}");
        action = press(&mut shell, &mut renderer, DOWN);
        turns += 1;
        assert!(turns < 20, "a page with a picture comes");
    }
    // Without the pictures the frame has fewer black pixels, and only that.
    let bw = renderer.framebuffer().clone();
    shell.draw_plane(&mut renderer, Plane::BwWithoutImages);
    let blanked = renderer.framebuffer().clone();
    let white =
        |frame: &paperust_platform::Framebuffer| frame.as_bytes().iter().map(|byte| byte.count_ones()).sum::<u32>();
    assert!(white(&blanked) > white(&bw));
    assert!(bw.as_bytes().iter().zip(blanked.as_bytes()).all(|(bw, blanked)| bw & !blanked == 0));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_gray_planes_of_a_landscape_page_lie_under_its_ink() {
    // The planes are drawn in the orientation of the page on the panel: every pixel a gray
    // plane marks (a set bit) is ink (a clear bit) of the black-and-white frame.
    let root = card("landscapegray");
    std::fs::create_dir_all(root.join(".config/paperust")).unwrap();
    std::fs::write(root.join(".config/paperust/settings.txt"), "orientation=Landscape CW\ntext_smoothing=On\n")
        .unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let action = press(&mut shell, &mut renderer, POWER);
    assert!(matches!(action, Action::RefreshGray { .. }), "{action:?}");
    assert_eq!(shell.shown_orientation(), Orientation::LandscapeClockwise);
    let bw = renderer.framebuffer().clone();
    for plane in [Plane::GrayMsb, Plane::GrayLsb] {
        shell.draw_plane(&mut renderer, plane);
        let planes = bw.as_bytes().iter().zip(renderer.framebuffer().as_bytes());
        assert!(planes.clone().any(|(_, gray)| *gray != 0), "{plane:?} marks gray pixels");
        assert!(planes.into_iter().all(|(bw, gray)| bw & gray == 0), "{plane:?} lies under the ink");
    }
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_landscape_book_turns_by_touch_and_its_menu_stays_portrait() {
    let root = card("landscape");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..3 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let portrait_page = shell.reading_position().unwrap().0;
    assert_eq!(shown(&shell, &renderer).screen_width(), 480);

    // Reading orientation is the eighth setting: Portrait -> Landscape CW. The book is laid
    // out again for a screen 800 wide, near the same place.
    assert_eq!(change_settings(&mut shell, &mut renderer, &[Setting::Orientation]), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert_eq!((shown(&shell, &renderer).screen_width(), shown(&shell, &renderer).screen_height()), (800, 480));
    let page = shell.reading_position().unwrap().0;
    assert!(page <= portrait_page + 1, "near the same place: {page} after {portrait_page}");
    // The lines run past the width of a portrait screen.
    let inked = (600..780)
        .any(|x| (20..400).any(|y| shown_pixel(&shell, &mut renderer, x, y) == Some(paperust_platform::Color::Black)));
    assert!(inked, "text reaches the right part of the landscape page");

    // Touch zones are thirds of the landscape screen.
    assert_eq!(tap(&mut shell, &mut renderer, 750, 240), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.reading_position().unwrap().0, page + 1);
    assert_eq!(tap(&mut shell, &mut renderer, 50, 240), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.reading_position().unwrap().0, page);

    // The menu is in portrait, and the page turns again when it closes.
    assert_eq!(tap(&mut shell, &mut renderer, 400, 240), Action::Refresh(RefreshMode::Half));
    assert!(shell.in_book_menu());
    assert_eq!(shown(&shell, &renderer).screen_width(), 480);
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shown(&shell, &renderer).screen_width(), 800);

    // Landscape CCW is the panel's own layout: a touch point is a screen point.
    change_settings(&mut shell, &mut renderer, &[Setting::Orientation, Setting::Orientation]);
    assert_eq!(shell.shown_orientation(), Orientation::LandscapeCounterClockwise);
    let page = shell.reading_position().unwrap().0;
    assert_eq!(
        shell.handle(&mut renderer, InputEvent::Tap { x: 750, y: 240 }, clock()),
        Action::Refresh(RefreshMode::Fast)
    );
    assert_eq!(shell.reading_position().unwrap().0, page + 1);

    // Sleep and the wake-up screen are in portrait too.
    shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
    assert_eq!(shown(&shell, &renderer).screen_width(), 480);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn russian_is_chosen_without_a_new_layout() {
    let root = card("language");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let english_library = renderer.framebuffer().clone();
    press(&mut shell, &mut renderer, POWER);
    let position = shell.reading_position().unwrap();
    press(&mut shell, &mut renderer, POWER);
    let english_menu = renderer.framebuffer().clone();
    press(&mut shell, &mut renderer, Button::Back);

    // Language is the ninth setting; it changes no page.
    assert_eq!(change_settings(&mut shell, &mut renderer, &[Setting::Language]), Action::Refresh(RefreshMode::Half));
    assert!(!shell.in_book_menu());
    assert_eq!(shell.reading_position().unwrap(), position);
    assert_eq!(shell.ctx.settings.language(), crate::strings::Language::Russian);
    press(&mut shell, &mut renderer, POWER);
    assert!(renderer.framebuffer() != &english_menu, "the menu is in Russian");
    tap_row(&mut shell, &mut renderer, MENU_LIBRARY);
    assert!(renderer.framebuffer() != &english_library, "the library is in Russian");
    // The choice is kept.
    assert_eq!(
        Shell::new(Arc::new(StdStorage), &root, "test").ctx.settings.language(),
        crate::strings::Language::Russian
    );
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_book_without_chapters_has_a_menu_of_seven_rows() {
    let root = card("plainmenu");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
    for _ in 0..MENU_FIRST_BOOKMARK {
        press(&mut shell, &mut renderer, DOWN);
    }
    assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE), "seven rows wrap around");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_book_without_chapters_ignores_chapter_jumps() {
    let root = card("nochapters");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..4 {
        press(&mut shell, &mut renderer, DOWN);
    }
    // A text file has no chapters: holding a button moves nowhere, laid out or not.
    assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
    assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);
    while shell.idle() {}
    assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
    assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);
    assert_eq!(shell.reading_position().unwrap().0, 4);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A zip archive of stored files, as an EPUB book is.
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let crc = |data: &[u8]| {
        !data.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
        })
    };
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let offset = out.len() as u32;
        let fields = |out: &mut Vec<u8>| {
            out.extend(20u16.to_le_bytes()); // version needed
            out.extend([0; 6]); // flags, method (stored), time
            out.extend([0, 0]); // date
            out.extend(crc(data).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]); // extra
        };
        out.extend(0x0403_4b50u32.to_le_bytes());
        fields(&mut out);
        out.extend(name.as_bytes());
        out.extend(*data);
        directory.extend(0x0201_4b50u32.to_le_bytes());
        directory.extend(20u16.to_le_bytes()); // version made by
        fields(&mut directory);
        directory.extend([0; 10]); // comment, disk, attributes
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&directory);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// An EPUB book of `chapters` documents of a few pages each, with a table of contents that
/// points at each and at a heading inside every third.
fn write_epub(path: &std::path::Path, chapters: usize) {
    let paragraph = "Лорем ипсум долор сит амет, консектетур адиписцинг элит, сед до эиусмод темпор. ";
    let mut docs = Vec::new();
    let (mut manifest, mut spine, mut nav) = (String::new(), String::new(), String::new());
    for chapter in 0..chapters {
        let body: String = (0..2 + chapter % 4).map(|_| format!("<p>{}</p>", paragraph.repeat(6))).collect();
        let doc = format!("<html><body><h1>Глава {chapter}</h1>{body}<h2 id=\"s\">Часть</h2>{body}</body></html>");
        docs.push((format!("OPS/c{chapter}.xhtml"), doc));
        manifest.push_str(&format!(
            "<item id=\"c{chapter}\" href=\"c{chapter}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        ));
        spine.push_str(&format!("<itemref idref=\"c{chapter}\"/>"));
        nav.push_str(&format!("<li><a href=\"c{chapter}.xhtml\">Глава {chapter}</a></li>"));
        if chapter % 3 == 1 {
            nav.push_str(&format!("<li><a href=\"c{chapter}.xhtml#s\">Часть {chapter}</a></li>"));
        }
    }
    let opf = format!(
        "<package><metadata><dc:language>ru</dc:language></metadata><manifest>{manifest}<item id=\"nav\" \
         href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/></manifest><spine>{spine}</spine></package>"
    );
    let nav = format!("<html><body><nav epub:type=\"toc\"><ol>{nav}</ol></nav></body></html>");
    let container = r#"<container><rootfiles><rootfile full-path="OPS/content.opf"/></rootfiles></container>"#;
    let mut files: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", container.as_bytes()),
        ("OPS/content.opf", opf.as_bytes()),
        ("OPS/nav.xhtml", nav.as_bytes()),
    ];
    files.extend(docs.iter().map(|(name, doc)| (name.as_str(), doc.as_bytes())));
    std::fs::write(path, stored_zip(&files)).unwrap();
}

/// The text of every page of the open book and its chapters, laid out to its end.
fn all_pages(shell: &mut Shell, renderer: &mut Renderer) -> (Vec<String>, Vec<paperust_layout::Section>) {
    while shell.idle() {}
    let total = shell.reading_position().unwrap().1;
    while shell.reading_position().unwrap().0 > 0 {
        press(shell, renderer, UP);
    }
    let mut pages = Vec::new();
    for _ in 0..total {
        pages.push(shell.page_and_bookmarks().0);
        press(shell, renderer, DOWN);
    }
    (pages, shell.ctx.book.as_ref().unwrap().sections().to_vec())
}

#[test]
fn a_restart_goes_on_laying_out_an_epub_book_in_the_document_it_stopped_in() {
    let mut renderer = renderer();
    let whole = card_with("epub-whole", "reference.epub");
    write_epub(&whole.join("reference.epub"), 12);
    let mut shell = Shell::new(Arc::new(StdStorage), &whole, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let (pages, chapters) = all_pages(&mut shell, &mut renderer);
    assert!(pages.len() > 30 && chapters.len() == 16, "{} pages, {} chapters", pages.len(), chapters.len());
    drop(shell);
    std::fs::remove_dir_all(&whole).unwrap();

    let root = card_with("epub-resume", "reference.epub");
    write_epub(&root.join("reference.epub"), 12);
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..10 {
        press(&mut shell, &mut renderer, DOWN);
    }
    // The power goes: the parts laid out to their end have ended, the last has not.
    drop(shell);

    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().unwrap().0, 10);
    let (part, first, skip) = shell.ctx.book.as_ref().unwrap().store_resume().expect("parts that ended");
    assert!(part >= 2 && first > 0 && skip > 0, "{part} {first} {skip}");
    // The layout goes on in the document after the last part that ended.
    shell.idle();
    assert_eq!(shell.ctx.book.as_ref().unwrap().resumed_part(), Some(part));
    assert_eq!(all_pages(&mut shell, &mut renderer), (pages, chapters));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_lost_page_file_does_not_lose_the_place() {
    let root = card("lost");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..30 {
        press(&mut shell, &mut renderer, DOWN);
    }
    let page_thirty = renderer.framebuffer().clone();
    drop(shell);

    // The page file is gone, as after a power loss before it reached the card.
    for book in std::fs::read_dir(root.join(".config/paperust/cache")).unwrap().flatten() {
        lose_pages(&book.path());
    }
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.reading_position().map(|(page, _)| page), Some(30));
    // Only the page count in the status bar may differ; compare after it settles.
    while shell.idle() {}
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, UP);
    let restored = renderer.framebuffer().clone();
    let complete = shell.book_is_complete();
    drop(shell);
    let mut reference = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut reference, &mut renderer);
    assert!(renderer.framebuffer() == &restored, "a restart shows the same page");
    assert!(restored != page_thirty || complete);
    drop(reference);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn asleep_on_external_power_the_clock_shows() {
    let root = card("clock");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.reading_position().is_some());

    // A clock that was never set, or a battery alone: the usual sleep.
    shell.set_clock(Some(946_684_799), true);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    start(&mut shell, &mut renderer);
    shell.set_clock(Some(1_772_892_309), false);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    start(&mut shell, &mut renderer);

    // 2026-03-07 14:05:09 UTC: the session ends as with sleep, and the clock shows.
    shell.set_clock(Some(1_772_892_309), true);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    assert!(shell.shows_clock());
    assert!(!shell.ctx.session.is_active());
    let mut expected = super::tests::renderer();
    let view = paperust_ui::ClockView {
        utc_seconds: 1_772_892_309,
        offset_seconds: 0,
        use_24h: true,
        date_format: 0,
        battery_percent: -1,
        external_power: true,
        weekdays: ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"],
        not_set: "Time not synced",
        hint: "Hold Power to wake",
    };
    paperust_ui::draw_clock(&mut expected.canvas(Orientation::Portrait), &paperust_ui::Theme::light(), &view);
    assert!(renderer.framebuffer() == expected.framebuffer());

    // The same minute draws nothing, the next one redraws; buttons other than holding
    // Power do nothing.
    shell.set_clock(Some(1_772_892_359), true);
    assert_eq!(shell.tick(&mut renderer), Action::None);
    shell.set_clock(Some(1_772_892_360), true);
    assert_eq!(shell.tick(&mut renderer), Action::Refresh(RefreshMode::Fast));
    assert!(renderer.framebuffer() != expected.framebuffer());
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None);
    assert_eq!(shell.handle(&mut renderer, InputEvent::Tap { x: 10, y: 10 }, clock()), Action::None);
    assert!(shell.shows_clock());

    // Holding Power wakes on the book, with a new session.
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    assert!(!shell.shows_clock());
    assert!(shell.ctx.session.is_active());
    assert!(shell.reading_position().is_some());

    // Unplugged while the clock shows: the usual sleep.
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    shell.set_clock(Some(1_772_892_400), false);
    assert_eq!(shell.tick(&mut renderer), Action::Sleep);
    assert!(!shell.shows_clock());
    assert_eq!(shell.tick(&mut renderer), Action::None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn asleep_on_battery_in_power_saving_the_clock_sleeps_with_a_timer() {
    let root = card("clock-battery");
    let data = root.join(crate::DATA_DIR);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("settings.txt"),
        "clock_on_battery=Power saving\nlanguage=Russian\ntime_zone=Europe/Moscow\n",
    )
    .unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    shell.set_battery(Some(57));

    // Without a set clock: the usual sleep, until Power.
    shell.set_clock(Some(946_684_799), false);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    assert_eq!(shell.sleep_clock(), None);
    start(&mut shell, &mut renderer);

    // With the time: the clock is the sleep screen, and the frame is for the timer.
    shell.set_clock(Some(1_772_892_309), false);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    let frame = shell.sleep_clock().expect("a timer sleep");
    assert_eq!(
        frame,
        crate::ClockFrame {
            utc_seconds: 1_772_892_309,
            zone: crate::time_zone::Zone::by_name("Europe/Moscow").unwrap(),
            use_24h: true,
            date_format: 0,
            russian: true,
            battery_percent: 57,
        }
    );
    let mut expected = super::tests::renderer();
    crate::draw_clock_frame(&mut expected, &frame, false);
    assert!(renderer.framebuffer() == expected.framebuffer(), "the platform draws the same on a timer wake");
    assert_eq!(crate::next_minute_delay(frame.utc_seconds), Some(51));
    assert!(!shell.shows_clock(), "asleep, not the clock kept awake");

    // A Power wake starts as from any sleep.
    start(&mut shell, &mut renderer);
    assert_eq!(shell.sleep_clock(), None);
    // On external power the clock stays awake as before.
    shell.set_clock(Some(1_772_892_309), true);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    assert_eq!(shell.sleep_clock(), None);
    // Unplugged there: the clock sleeps with the timer.
    shell.set_clock(Some(1_772_892_400), false);
    assert_eq!(shell.tick(&mut renderer), Action::Sleep);
    assert_eq!(shell.sleep_clock().map(|frame| frame.utc_seconds), Some(1_772_892_400));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_time_zone_is_a_setting() {
    let root = card("time-zone");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // In the settings of the open book.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    let row = SettingsAction::TimeZone;
    focus_in_settings(&mut shell, &mut renderer, row);
    let zone = |shell: &Shell| shell.ctx.shown_settings().time_zone().name();
    // The zones of its region open on UTC, a full sheet: UTC+3 three rows down.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    for _ in 0..3 {
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Fast));
    }
    // Back goes to the regions, and from them to the settings, without a change.
    assert_eq!(
        shell.handle(&mut renderer, InputEvent::Release { button: Button::Back, long: false }, clock()),
        Action::Refresh(RefreshMode::Half)
    );
    assert_eq!(
        shell.handle(&mut renderer, InputEvent::Release { button: Button::Back, long: false }, clock()),
        Action::Refresh(RefreshMode::Fast)
    );
    assert_eq!((shell.top(), zone(&shell)), (Kind::Settings, "Etc/UTC"));
    // Again, and chosen.
    press(&mut shell, &mut renderer, POWER);
    for _ in 0..3 {
        press(&mut shell, &mut renderer, DOWN);
    }
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(zone(&shell), "Etc/GMT-3");
    assert_eq!(shell.settings_focus(), Some(row), "back on the row");
    // Through the regions: the first row of the zones, then Europe, then its zones.
    use crate::time_zone::{Region, Zone};
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(0) {
        press(&mut shell, &mut renderer, UP);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.menu_selection(), Some(Region::Etc.index()), "the regions, on that of the zone");
    while shell.menu_selection() != Some(Region::Europe.index()) {
        press(&mut shell, &mut renderer, UP);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.menu_selection(), Some(1), "on the first zone of another region");
    let berlin = 1 + Zone::by_name("Europe/Berlin").unwrap().index() - Region::Europe.zones().start;
    while shell.menu_selection() != Some(berlin) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(zone(&shell), "Europe/Berlin");
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::Leave);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.ctx.settings.time_zone().name(), "Europe/Berlin");
    assert_eq!(Settings::load(&StdStorage, &shell.ctx.data_root).time_zone().name(), "Europe/Berlin");
    // Noon UTC in January and in July.
    assert_eq!(shell.local_seconds(1_768_478_400), 1_768_478_400 + 3600);
    assert_eq!(shell.local_seconds(1_784_116_800), 1_784_116_800 + 7200);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The platform's clock now, without moving it.
fn now() -> u64 {
    CLOCK.with(|clock| clock.get())
}

#[test]
fn auto_sleep_comes_after_the_time_without_input() {
    const TEN_MINUTES: u64 = 600_000;
    let root = card("auto-sleep");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    // Laying out the book keeps it awake.
    while shell.idle() {}
    let laid_out = now() + TEN_MINUTES;
    assert_eq!(shell.idle_sleep(&mut renderer, laid_out), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, laid_out + TEN_MINUTES - 1), Action::None);
    // Input starts the wait again.
    wait(TEN_MINUTES);
    press(&mut shell, &mut renderer, DOWN);
    let pressed = now();
    assert_eq!(shell.idle_sleep(&mut renderer, pressed), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + TEN_MINUTES - 1), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + TEN_MINUTES), Action::Sleep);
    assert!(shell.top() == Kind::Reader, "wakes in the book");

    // Long work under way keeps it awake.
    let book = shell.reading_position();
    let source = paperust_formats::BookSource::file(root.join("book.txt"));
    let reader = shell.put_work(Work::Reopen(source));
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 5 * TEN_MINUTES), Action::None);
    shell.put_back(reader);
    assert_eq!(shell.reading_position(), book);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 6 * TEN_MINUTES - 1), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 6 * TEN_MINUTES), Action::Sleep);

    // On external power with the time known: the clock, as when Power is held.
    shell.set_clock(Some(1_797_206_400), true);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 8 * TEN_MINUTES), Action::Refresh(RefreshMode::Full));
    assert!(shell.shows_clock());
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 10 * TEN_MINUTES), Action::None, "already asleep");
    hold(&mut shell, &mut renderer, POWER);
    assert!(!shell.shows_clock());

    // "Never".
    shell.ctx.settings = Settings::parse("auto_sleep=Never\n");
    assert_eq!(shell.idle_sleep(&mut renderer, now() + 100 * TEN_MINUTES), Action::None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_front_light_follows_its_settings_and_goes_off_to_sleep() {
    let root = card("front-light");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let off = crate::Light { brightness: 0, warmth: 50, smooth: false };
    assert_eq!(shell.front_light(), off);
    shell.set_front_light(true);
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    // The book menu: brightness and warmth before the bookmark row, applied and kept at once.
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_BRIGHTNESS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    for _ in 0..3 {
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Fast));
    }
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.front_light(), crate::Light { brightness: 30, warmth: 60, smooth: false });
    assert_eq!(Settings::load(&StdStorage, &shell.ctx.data_root).brightness(), 30);
    // The bookmark row comes after them.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    let reader = shell.ctx.book.as_deref().expect("the book");
    assert!(reader.bookmark_here().is_some(), "the bookmark row added one");

    // The settings: the four rows after the saved networks; a change shows while editing.
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    let first = SettingsAction::Light(crate::settings::LightRow::Brightness);
    focus_in_settings(&mut shell, &mut renderer, first);
    // A level: Up steps it, Power keeps it.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Fast));
    assert_eq!(press(&mut shell, &mut renderer, UP), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.front_light().brightness, 40, "shown while edited");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.settings_focus(), Some(first), "back on the row");
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, POWER);
    // The timer: a list; smoothing: switched in place.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Light(crate::settings::LightRow::Smooth)));
    press(&mut shell, &mut renderer, POWER);
    // The last row of the display group: down wraps to the top, back to the groups.
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Groups));
    leave_settings(&mut shell, &mut renderer);
    assert!(shell.ctx.settings.smooth_light());
    assert_eq!(shell.ctx.settings.light_timer_ms(), Some(30_000));
    assert_eq!(shell.front_light(), crate::Light { brightness: 40, warmth: 70, smooth: true });

    // The timer: off 30 s after the last input, whatever keeps the device awake; input
    // brings it back.
    let pressed = now();
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 29_999), Action::None);
    assert_eq!(shell.front_light().brightness, 40);
    assert_eq!(shell.idle_sleep(&mut renderer, pressed + 30_000), Action::None);
    assert_eq!(shell.front_light().brightness, 0);
    assert_eq!(shell.front_light().warmth, 70);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.front_light().brightness, 40);
    // The timer being edited counts too, as the light shows the edited level.
    let reader = (std::mem::replace(&mut shell.nav, Nav::new(Box::new(Home))), shell.ctx.book.take());
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    let mut edited = shell.ctx.settings.clone();
    for _ in 0..4 {
        edited.step_light(crate::settings::LightRow::Timer);
    }
    assert_eq!(edited.light_timer_ms(), None);
    let mut half_minute = edited.clone();
    half_minute.step_light(crate::settings::LightRow::Timer);
    shell.ctx.edited = Some(edited);
    let typed = now();
    assert_eq!(shell.idle_sleep(&mut renderer, typed + 600_000), Action::None);
    assert_eq!(shell.front_light().brightness, 40, "no timer while edited");
    shell.ctx.edited = Some(half_minute);
    shell.idle_sleep(&mut renderer, typed + 600_001);
    assert_eq!(shell.front_light().brightness, 0, "the edited 30 s");
    shell.ctx.edited = None;
    shell.put_back(reader);
    press(&mut shell, &mut renderer, DOWN);

    // Off from the sleep screen until the device starts again.
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    assert_eq!(shell.front_light().brightness, 0);
    shell.start(&mut renderer, clock());
    assert_eq!(shell.front_light().brightness, 40);
    // And while the clock shows on external power.
    shell.set_clock(Some(1_797_206_400), true);
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
    assert!(shell.shows_clock());
    assert_eq!(shell.front_light(), crate::Light { brightness: 0, warmth: 70, smooth: false }, "off at once");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_radio_keeps_the_device_awake() {
    const FIVE_MINUTES: u64 = 300_000;
    let root = card("auto-sleep-radio");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.ctx.settings = Settings::parse("auto_sleep=5 min\n");
    open_transfer(&mut shell, &mut renderer);
    // "Create Hotspot": the radio is on, the device stays awake however long.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.wants_radio());
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    assert!(!shell.wants_radio());
    shell.net_event(&mut renderer, NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() });
    assert!(serving(&shell));
    let serving_since = now();
    for minutes in 1..=60 {
        assert_eq!(shell.idle_sleep(&mut renderer, serving_since + minutes * 60_000), Action::None);
    }
    // Back on the mode list the radio is off: sleep comes after the wait from there.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(!shell.wants_radio(), "a stop needs no radio");
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    let left = now();
    assert_eq!(shell.idle_sleep(&mut renderer, left), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, left + FIVE_MINUTES - 1), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, left + FIVE_MINUTES), Action::Sleep);
    assert_eq!(shell.take_net_request(), None, "off already");
    // Scanning is not a link, as in C++: sleep comes, and turns the radio off as holding
    // Power does.
    open_transfer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    let scanning = now();
    assert_eq!(shell.idle_sleep(&mut renderer, scanning), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, scanning + FIVE_MINUTES), Action::Sleep);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn long_work_counts_to_its_end() {
    const TEN_MINUTES: u64 = 600_000;
    let root = card("auto-sleep-work");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    let started = now();
    assert_eq!(shell.idle_sleep(&mut renderer, started), Action::None);
    // Work that runs past the time of the auto-sleep within one pass of the loop.
    let source = paperust_formats::BookSource::file(root.join("book.txt"));
    shell.put_work(Work::Reopen(source));
    while shell.settle(&mut renderer) != Action::None {}
    assert!(shell.top() == Kind::Reader);
    let done = started + 2 * TEN_MINUTES;
    assert_eq!(shell.idle_sleep(&mut renderer, done), Action::None, "not at once after the work");
    assert_eq!(shell.idle_sleep(&mut renderer, done + TEN_MINUTES - 1), Action::None);
    assert_eq!(shell.idle_sleep(&mut renderer, done + TEN_MINUTES), Action::Sleep);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_time_syncs_from_the_settings_over_a_station() {
    let root = card("time-sync");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // In the settings of the open book.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    let row = SettingsAction::SyncTime;
    focus_in_settings(&mut shell, &mut renderer, row);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(!transfer(&mut shell).offers_hotspot(), "the time is beyond a station");
    assert_eq!(shell.take_net_request(), None);
    // Back, "Recent", "Join Network": the saved networks first.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    assert_eq!(shell.service(), None, "joining");
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Time(TimeStatus::Failed)), Action::None);
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::Time));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    // The link drops: the sync stops, and runs again when it is back.
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::Time));
    // A failure; Power tries again.
    let failed = shell.net_event(&mut renderer, NetEvent::Time(TimeStatus::Failed));
    assert_eq!(failed, Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), Some(Service::Time));
    let synced = NetEvent::Time(TimeStatus::Synced { utc_seconds: 1_797_206_400 });
    assert_eq!(shell.net_event(&mut renderer, synced.clone()), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None, "done");
    assert_eq!(shell.net_event(&mut renderer, synced), Action::None, "only once");
    for language in [crate::strings::Language::English, crate::strings::Language::Russian] {
        transfer(&mut shell).draw(&mut renderer.canvas(Orientation::Portrait), &paperust_ui::Theme::light(), language);
    }
    // Power leaves for the settings, on the row, with the radio off.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert_eq!(shell.settings_focus(), Some(row));
    assert!(shell.in_book_menu());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_changed_book_is_laid_out_again() {
    let root = card("changed");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let total = shell.reading_position().unwrap().1;
    leave_book(&mut shell, &mut renderer);

    // Half of the text: the old pages must not be used.
    let text = std::fs::read_to_string(root.join("book.txt")).unwrap();
    std::fs::write(root.join("book.txt"), &text[..text.len() / 2]).unwrap();
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let shorter = shell.reading_position().unwrap().1;
    assert!(shorter < total && shorter > total / 3, "{shorter} pages after {total}");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn reads_books_from_archives() {
    let root = card("archives");
    let books = std::path::Path::new(concat!(env!("PAPERUST_FORMATS_DIR"), "/testdata/books"));
    for file in std::fs::read_dir(&root).unwrap().flatten() {
        std::fs::remove_file(file.path()).unwrap();
    }
    for archive in ["features.md.zip", "reference.fb2.zip", "reference.txt.zip"] {
        std::fs::copy(books.join(archive), root.join(archive)).unwrap();
    }
    std::fs::copy(books.join("reference.txt"), root.join("plain.txt")).unwrap();

    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    // Entries by name: features.md.zip, plain.txt, reference.fb2.zip, reference.txt.zip.
    let mut pages_laid_out = Vec::new();
    for _ in 0..4 {
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        let (page, known) = shell.reading_position().expect("the entry opens as a book");
        assert_eq!(page, 0);
        pages_laid_out.push(known);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.reading_position().unwrap().0, 1, "the second page opens");
        leave_book(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, DOWN);
    }
    assert_eq!(pages_laid_out[1], pages_laid_out[3], "the zipped text file lays out like the plain one");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_empty_file_shows_a_message_and_returns() {
    let root = card("empty");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.reading_position(), None);
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half), "any button goes back");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_long_power_press_sleeps_from_anywhere() {
    let root = card("sleep");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power), clock()), Action::Sleep);
    // The release of a long press must not open the selected entry.
    let release = InputEvent::Release { button: Button::Power, long: true };
    assert_eq!(shell.handle(&mut renderer, release, clock()), Action::None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens "File transfer" from home through the list of applications.
fn open_transfer(shell: &mut Shell, renderer: &mut Renderer) {
    shell.start(renderer, clock());
    shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
    while !(shell.top() == Kind::Apps && shell.menu_selection() == Some(TRANSFER_ROW)) {
        press(shell, renderer, DOWN);
    }
    assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Transfer);
    assert_eq!(shell.take_net_request(), None, "the radio stays off on the mode list");
}

fn saved_networks(root: &std::path::Path, networks: &[(&str, &str)]) {
    let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &root.join(crate::DATA_DIR));
    for (ssid, password) in networks {
        assert!(store.add(ssid.as_bytes(), password.as_bytes()));
    }
}

/// The web server runs.
fn serving(shell: &Shell) -> bool {
    shell.service() == Some(Service::Web)
}

fn connect(ssid: &str, password: &str) -> Option<NetRequest> {
    Some(NetRequest::Connect { ssid: ssid.as_bytes().to_vec(), password: password.as_bytes().to_vec() })
}

#[test]
fn saved_networks_are_tried_in_order_and_the_one_that_answers_goes_first() {
    let root = card("transfer-saved");
    saved_networks(&root, &[("First", "one"), ("Second", "two")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    // Back, "Recent", "Join Network", "Create Hotspot": the saved networks are chosen first.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("First", "one"));
    assert!(!serving(&shell));
    // The first one times out: the second is tried.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), connect("Second", "two"));
    assert!(!serving(&shell));
    let ip = "192.168.1.7".to_string();
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip }), Action::Refresh(RefreshMode::Half));
    assert!(serving(&shell));
    assert_eq!(shell.take_net_request(), None);
    let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &root.join(crate::DATA_DIR));
    store.load();
    let order: Vec<&[u8]> = store.credentials().iter().map(|credential| credential.ssid.as_slice()).collect();
    assert_eq!(order, [b"Second".as_slice(), b"First"], "the network that answered is promoted");

    // A late answer that does not fit the screen changes nothing.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::HotspotFailed), Action::None);
    // The link drops: the server stops, the screen stays; it comes back, the server too.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::Refresh(RefreshMode::Half));
    assert!(!serving(&shell));
    assert!(shell.top() == Kind::Transfer);
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::None);
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "192.168.1.8".into() });
    assert!(serving(&shell));

    // Back stops the radio once and returns to the list of applications.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert_eq!(shell.take_net_request(), None);
    assert!(!serving(&shell));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(TRANSFER_ROW)));
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.1".into() }), Action::None);
    assert_eq!(shell.take_net_request(), None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn when_every_saved_network_fails_the_modes_return() {
    let root = card("transfer-failed");
    saved_networks(&root, &[("First", "one"), ("Second", "two")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("First", "one"));
    shell.net_event(&mut renderer, NetEvent::Failed);
    assert_eq!(shell.take_net_request(), connect("Second", "two"));
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(!serving(&shell));
    assert!(shell.top() == Kind::Transfer);
    // Back on the mode list leaves; the radio is told to stop once more.
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Apps);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_hotspot_serves_until_the_device_sleeps() {
    let root = card("transfer-hotspot");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    // Without saved networks: Back, "Join Network", which is selected, "Create Hotspot".
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    assert_eq!(shell.net_event(&mut renderer, NetEvent::HotspotFailed), Action::Refresh(RefreshMode::Half));
    assert!(!serving(&shell));
    assert_eq!(shell.take_net_request(), None);
    // Power returns to the modes on "Create Hotspot", which tries again.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    // The platform asks for the password before it starts the hotspot; it is kept.
    let password = shell.hotspot_password().expect("a password");
    assert_eq!(password.len(), crate::secrets::PASSWORD_LEN);
    assert_eq!(shell.hotspot_password().as_deref(), Some(password.as_str()));
    let started = NetEvent::HotspotStarted { ssid: crate::HOTSPOT_SSID.into(), ip: "192.168.4.1".into() };
    assert_eq!(shell.net_event(&mut renderer, started), Action::Refresh(RefreshMode::Half));
    assert!(serving(&shell));
    let code = shell.web_access_code().expect("the web server's code").to_string();
    assert_eq!(code.len(), crate::secrets::CODE_LEN);

    // Sleep stops the radio before the device sleeps, and wakes in the list.
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert_eq!(shell.take_net_request(), None);
    assert!(!serving(&shell));
    shell.start(&mut renderer, clock());
    assert!(shell.top() == Kind::Apps);
    assert_eq!(shell.take_net_request(), None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_connection_can_be_cancelled() {
    let root = card("transfer-cancel");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Transfer);
    // The answer to the cancelled request is ignored.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() }), Action::None);
    assert!(!serving(&shell));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

fn transfer(shell: &mut Shell) -> &mut Transfer {
    shell.top_as::<Transfer>().expect("not on the file transfer screen")
}

fn scanned(ssid: &str, rssi: i8, secured: bool) -> crate::ScannedNetwork {
    crate::ScannedNetwork { ssid: ssid.as_bytes().to_vec(), rssi, secured }
}

/// Names of the networks listed after a scan and the selected row.
fn listed(shell: &mut Shell) -> (Vec<String>, usize) {
    let (networks, selected) = transfer(shell).listed().expect("the scan list");
    (networks.into_iter().map(|(name, ..)| name).collect(), selected)
}

/// Opens "Join Network" from the mode list and answers the scan with `found`.
fn join_network(shell: &mut Shell, renderer: &mut Renderer, found: Vec<crate::ScannedNetwork>) {
    open_transfer(shell, renderer);
    // With saved networks "Recent" comes first.
    let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &shell.ctx.data_root);
    store.load();
    if !store.credentials().is_empty() {
        press(shell, renderer, DOWN);
    }
    assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half), "\"Scanning...\"");
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    assert_eq!(shell.net_event(renderer, NetEvent::ScanDone(found)), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), None);
}

/// Types `text` (lower-case letters only) on the password keyboard, then presses Confirm.
fn type_password(shell: &mut Shell, renderer: &mut Renderer, text: &str) {
    for byte in text.bytes() {
        // From the first letter: Down steps forward through the keys.
        transfer(shell).password_keyboard().expect("the keyboard").keyboard = Default::default();
        for _ in 0..(byte - b'a') {
            press(shell, renderer, DOWN);
        }
        press(shell, renderer, POWER);
    }
    // Held Up climbs to the control row; Down steps to Confirm.
    for _ in 0..3 {
        shell.handle(renderer, InputEvent::LongPress(UP), clock());
    }
    press(shell, renderer, DOWN);
    press(shell, renderer, DOWN);
    press(shell, renderer, POWER);
}

fn stored(root: &std::path::Path) -> Vec<(String, String)> {
    let mut store = crate::wifi::WifiStore::new(Arc::new(StdStorage), &root.join(crate::DATA_DIR));
    store.load();
    store
        .credentials()
        .iter()
        .map(|credential| {
            (
                String::from_utf8_lossy(&credential.ssid).into_owned(),
                String::from_utf8_lossy(&credential.password).into_owned(),
            )
        })
        .collect()
}

#[test]
fn join_network_lists_the_scan_and_asks_again_when_it_is_empty() {
    let root = card("transfer-scan");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_transfer(&mut shell, &mut renderer);
    // Without saved networks "Join Network" is the first choice.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    assert!(transfer(&mut shell).listed().is_none(), "scanning");
    // An empty answer is asked again twice ("Initializing WiFi..."), then shown.
    for _ in 0..2 {
        assert_eq!(shell.net_event(&mut renderer, NetEvent::ScanDone(Vec::new())), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
        assert!(transfer(&mut shell).listed().is_none());
    }
    // Blank names count as nothing.
    let blank = NetEvent::ScanDone(vec![scanned(" ", -40, false)]);
    assert_eq!(shell.net_event(&mut renderer, blank), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), None);
    assert_eq!(listed(&mut shell), (Vec::new(), 1), "no networks: Back and Scan");
    // A late answer is ignored once the list is shown.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::ScanDone(vec![scanned("Late", -40, false)])), Action::None);

    // "Scan" scans again, with retries afresh.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    shell.net_event(&mut renderer, NetEvent::ScanDone(Vec::new()));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan), "retries start over");
    let found = vec![
        scanned("Weak", -95, true),
        scanned("Cafe", -70, false),
        scanned("Home", -45, true),
        scanned("Cafe", -50, true),
        scanned("", -30, true),
    ];
    shell.net_event(&mut renderer, NetEvent::ScanDone(found));
    let (networks, selected) = transfer(&mut shell).listed().unwrap();
    assert_eq!(
        networks,
        [("Home".to_string(), 78, true), ("Cafe".to_string(), 71, true), ("Weak".to_string(), 7, true)],
        "deduplicated, strongest first, signal in percent"
    );
    assert_eq!(selected, 1, "on the strongest network");
    // Drawn in both languages.
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    // Back returns to the modes on "Join Network" and turns the radio off.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    // Power on "Join Network" again: a new scan, while Power during it returns.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(shell.top() == Kind::Transfer);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_secured_network_takes_a_typed_password_which_yes_saves() {
    let root = card("transfer-typed");
    saved_networks(&root, &[("Saved", "stored")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let found = vec![scanned("Secure", -50, true), scanned("Saved", -60, true), scanned("Open", -70, false)];
    join_network(&mut shell, &mut renderer, found.clone());
    assert_eq!(listed(&mut shell), (vec!["Secure".into(), "Saved".into(), "Open".into()], 1));

    // Not saved and secured: the keyboard; Back from it returns to the list.
    press(&mut shell, &mut renderer, POWER);
    assert!(transfer(&mut shell).password_keyboard().is_some());
    assert_eq!(shell.take_net_request(), None);
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(listed(&mut shell).1, 1);
    press(&mut shell, &mut renderer, POWER);
    type_password(&mut shell, &mut renderer, "zebra");
    assert_eq!(shell.take_net_request(), connect("Secure", "zebra"));
    assert!(!serving(&shell));
    assert_eq!(
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.5".into() }),
        Action::Refresh(RefreshMode::Half)
    );
    assert!(transfer(&mut shell).asks_to_save());
    assert!(!serving(&shell), "the server waits for the answer");
    // Yes is marked: the password is saved and goes first, then the server starts.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(serving(&shell));
    assert_eq!(stored(&root), [("Secure".into(), "zebra".into()), ("Saved".into(), "stored".into())]);
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));

    // Saved now: it joins with the stored password, without asking.
    join_network(&mut shell, &mut renderer, found);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Secure", "zebra"));
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.5".into() });
    assert!(serving(&shell));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn saved_and_open_networks_join_without_the_keyboard_and_no_keeps_nothing() {
    let root = card("transfer-join");
    saved_networks(&root, &[("Saved", "stored")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let found = vec![scanned("Secure", -50, true), scanned("Saved", -60, true), scanned("Open", -70, false)];
    join_network(&mut shell, &mut renderer, found.clone());

    // The saved network: its stored password. It fails: "Connection failed", then Power
    // returns to the list on it.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Saved", "stored"));
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(transfer(&mut shell).listed().is_none(), "the failure is shown");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(listed(&mut shell).1, 2, "back on the network that failed");

    // The open network: no password; cancelling returns to the list.
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Open", ""));
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert_eq!(listed(&mut shell).1, 3);
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.6".into() }), Action::None);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Open", ""));
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.6".into() });
    assert!(serving(&shell), "no question without a typed password");
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));

    // A typed password answered No: nothing is saved; the link lost meanwhile shows on the
    // server screen.
    join_network(&mut shell, &mut renderer, found);
    press(&mut shell, &mut renderer, POWER);
    type_password(&mut shell, &mut renderer, "pw");
    assert_eq!(shell.take_net_request(), connect("Secure", "pw"));
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.7".into() });
    assert!(transfer(&mut shell).asks_to_save());
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::None);
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Fast), "No is marked");
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Transfer);
    assert!(!serving(&shell), "the link went down during the question");
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.7".into() });
    assert!(serving(&shell));
    assert_eq!(stored(&root), [("Saved".into(), "stored".into())]);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn requests_keep_passwords_out_of_debug() {
    let shown = format!("{:?}", connect("Home", "zebra42").unwrap());
    assert!(shown.contains("Home") && !shown.contains("zebra42"), "{shown}");
    assert!(!format!("{:#?}", connect("Home", "zebra42").unwrap()).contains("zebra42"));
}

#[test]
fn books_deleted_over_the_web_are_forgotten() {
    let root = card("transfer-deleted");
    std::fs::create_dir_all(root.join("shelf")).unwrap();
    std::fs::write(root.join("shelf/inner.txt"), "text").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    let recent = |path: PathBuf| RecentBook {
        title: path.file_name().unwrap().to_string_lossy().into_owned(),
        source: paperust_formats::BookSource { path, entry: None },
        page: 1,
        total: 0,
    };
    for path in [root.join("novel.fb2"), root.join("shelf/inner.txt"), root.join("book.txt")] {
        shell.ctx.recent.record(recent(path)).unwrap();
    }
    shell.ctx.last_book.save(&recent(root.join("book.txt")).source).unwrap();
    std::fs::remove_file(root.join("book.txt")).unwrap();
    std::fs::remove_file(root.join("shelf/inner.txt")).unwrap();
    std::fs::remove_dir(root.join("shelf")).unwrap();

    // Paths the server never gives change nothing.
    shell.forget_deleted(vec!["/../book.txt".into(), "/".into()]);
    assert_eq!(shell.ctx.recent.load().len(), 3);
    shell.forget_deleted(vec!["/book.txt".into(), "/shelf".into()]);
    let titles: Vec<String> = shell.ctx.recent.load().into_iter().map(|book| book.title).collect();
    assert_eq!(titles, ["novel.fb2"]);
    assert_eq!(shell.ctx.last_book.stored(), None, "the last book was deleted");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn only_the_server_screen_with_a_link_serves() {
    let root = card("transfer-serving");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.start(&mut renderer, clock());
    assert!(!serving(&shell), "home");
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::None);
    open_transfer(&mut shell, &mut renderer);
    assert!(!serving(&shell), "mode list");
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(!serving(&shell), "starting the hotspot");
    shell.net_event(&mut renderer, NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() });
    assert!(serving(&shell), "server screen, link up");
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert!(!serving(&shell), "server screen, link down");
    shell.net_event(&mut renderer, NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() });
    assert!(serving(&shell));
    // Power leaves as Back does, for boards without a Back key.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!(!serving(&shell), "list of applications");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens "Calibre Sync" from home through the list of applications.
fn open_calibre(shell: &mut Shell, renderer: &mut Renderer) {
    shell.start(renderer, clock());
    shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
    while !(shell.top() == Kind::Apps && shell.menu_selection() == Some(CALIBRE_ROW)) {
        press(shell, renderer, DOWN);
    }
    assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(!transfer(shell).offers_hotspot(), "Calibre is on the network joined");
    assert_eq!(shell.take_net_request(), None, "the radio stays off on the mode list");
}

fn calibre(status: crate::CalibreStatus) -> NetEvent {
    NetEvent::Calibre(status)
}

#[test]
fn calibre_joins_a_saved_network_and_takes_books_until_it_disconnects() {
    use crate::CalibreStatus::*;
    let root = card("calibre");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    let recent = RecentBook {
        title: "book.txt".into(),
        source: paperust_formats::BookSource { path: root.join("book.txt"), entry: None },
        page: 1,
        total: 0,
    };
    shell.ctx.recent.record(recent).unwrap();
    open_calibre(&mut shell, &mut renderer);
    assert_eq!(shell.books_folder(), "/books");
    // Back, "Recent", "Join Network": the saved networks first.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    assert_eq!(shell.service(), None, "joining");
    assert_eq!(calibre_event(&mut shell, &mut renderer, Connected { library: "Lib".into() }), Action::None);
    assert_eq!(
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() }),
        Action::Refresh(RefreshMode::Half)
    );
    assert_eq!(shell.service(), Some(Service::Calibre), "the session runs; no web server");
    assert_eq!(shell.take_net_request(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    assert_eq!(
        calibre_event(&mut shell, &mut renderer, Connected { library: String::new() }),
        Action::Refresh(RefreshMode::Half)
    );
    assert_eq!(
        calibre_event(&mut shell, &mut renderer, Connected { library: "Lib".into() }),
        Action::Refresh(RefreshMode::Half)
    );
    assert_eq!(calibre_event(&mut shell, &mut renderer, Connected { library: "Lib".into() }), Action::None);
    let receiving = |received| Receiving { title: "Book".into(), received, total: 100_000 };
    assert_eq!(calibre_event(&mut shell, &mut renderer, receiving(0)), Action::Refresh(RefreshMode::Half));
    assert_eq!(calibre_event(&mut shell, &mut renderer, receiving(50_000)), Action::Refresh(RefreshMode::Fast));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    // The book made the books folder: the library starts there now.
    std::fs::create_dir_all(root.join("books")).unwrap();
    std::fs::write(root.join("books/a.epub"), "epub").unwrap();
    assert_eq!(calibre_event(&mut shell, &mut renderer, Received), Action::Refresh(RefreshMode::Half));
    assert_eq!(calibre_event(&mut shell, &mut renderer, Received), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.ctx.browser.root(), root, "listed again only when shown");
    // A deleted book leaves the recent list.
    std::fs::remove_file(root.join("book.txt")).unwrap();
    assert_eq!(calibre_event(&mut shell, &mut renderer, Deleted { path: "/book.txt".into() }), Action::None);
    assert!(shell.ctx.recent.load().is_empty());

    // Calibre closes after a book: complete; the session is over.
    assert_eq!(calibre_event(&mut shell, &mut renderer, Disconnected), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    assert_eq!(calibre_event(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
    // Power starts it again, without a word to the radio.
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), Some(Service::Calibre));
    assert_eq!(shell.take_net_request(), None);
    assert_eq!(calibre_event(&mut shell, &mut renderer, NotFound), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    // Back leaves for its row and turns the radio off.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(CALIBRE_ROW)));
    assert_eq!(shell.service(), None);
    shell.open_library(&mut renderer);
    assert_eq!(shell.ctx.browser.root(), root.join("books"));
    assert_eq!(shell.ctx.browser.row_names(), ["a.epub"]);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

fn calibre_event(shell: &mut Shell, renderer: &mut Renderer, status: crate::CalibreStatus) -> Action {
    shell.net_event(renderer, calibre(status))
}

#[test]
fn calibre_keeps_a_typed_password_and_follows_the_link() {
    use crate::CalibreStatus::*;
    let root = card("calibre-typed");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_calibre(&mut shell, &mut renderer);
    // Without saved networks: Back, "Join Network", which is selected.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
    shell.net_event(&mut renderer, NetEvent::ScanDone(vec![scanned("Secure", -50, true)]));
    press(&mut shell, &mut renderer, POWER);
    type_password(&mut shell, &mut renderer, "zebra");
    assert_eq!(shell.take_net_request(), connect("Secure", "zebra"));
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
    // Kept without asking, as C++ does for Calibre.
    assert!(!transfer(&mut shell).asks_to_save());
    assert_eq!(stored(&root), [("Secure".into(), "zebra".into())]);
    assert_eq!(shell.service(), Some(Service::Calibre));

    // The link drops: the session stops; it returns: Calibre is looked for again.
    assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    assert_eq!(calibre_event(&mut shell, &mut renderer, Connected { library: "L".into() }), Action::None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
    assert_eq!(shell.service(), Some(Service::Calibre));

    // A failure is shown; Power tries again.
    let failed = calibre(Failed(crate::CalibreFailure::Card));
    assert_eq!(shell.net_event(&mut renderer, failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), Some(Service::Calibre));
    // Power while the session runs stops it, as Back does.
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(CALIBRE_ROW)));

    // Sleep stops the radio before the device sleeps.
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, POWER);
    shell.take_net_request();
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
    assert_eq!(shell.service(), Some(Service::Calibre));
    assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert_eq!(shell.service(), None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn calibre_news_elsewhere_only_keeps_the_library_current() {
    let root = card("calibre-elsewhere");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    std::fs::create_dir_all(root.join("books")).unwrap();
    assert_eq!(calibre_event(&mut shell, &mut renderer, crate::CalibreStatus::Received), Action::None);
    assert_eq!(shell.ctx.browser.root(), root.join("books"));
    assert_eq!(calibre_event(&mut shell, &mut renderer, crate::CalibreStatus::NotFound), Action::None);
    assert_eq!(shell.service(), None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens "LocalSend" from home through the list of applications.
fn open_localsend(shell: &mut Shell, renderer: &mut Renderer) {
    shell.start(renderer, clock());
    shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
    while !(shell.top() == Kind::Apps && shell.menu_selection() == Some(LOCALSEND_ROW)) {
        press(shell, renderer, DOWN);
    }
    assert_eq!(PRINTER_ROW, LOCALSEND_ROW + 1, "the printer after LocalSend, as in C++");
    assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(transfer(shell).offers_hotspot(), "senders may join the hotspot");
    assert_eq!(shell.take_net_request(), None);
}

fn localsend(shell: &mut Shell, renderer: &mut Renderer, status: crate::LocalSendStatus) -> Action {
    shell.net_event(renderer, NetEvent::LocalSend(status))
}

#[test]
fn localsend_receives_files_on_a_saved_network() {
    use crate::LocalSendStatus::*;
    let root = card("localsend");
    saved_networks(&root, &[("Home", "secret")]);
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_localsend(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    assert_eq!(localsend(&mut shell, &mut renderer, Ready), Action::None, "not yet");
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::LocalSend));
    assert_eq!(localsend(&mut shell, &mut renderer, Ready), Action::None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    let receiving = |received| Receiving { name: "a.epub".into(), received, total: 10_000 };
    assert_eq!(localsend(&mut shell, &mut renderer, receiving(0)), Action::Refresh(RefreshMode::Half));
    assert_eq!(localsend(&mut shell, &mut renderer, receiving(5_000)), Action::Refresh(RefreshMode::Fast));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    let received = Received { path: "/received/a.epub".into(), name: "a.epub".into() };
    assert_eq!(localsend(&mut shell, &mut renderer, received), Action::Refresh(RefreshMode::Half));
    assert!(shell.ctx.library_stale, "the library lists it when shown");
    assert_eq!(localsend(&mut shell, &mut renderer, Dropped), Action::Refresh(RefreshMode::Half));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    assert_eq!(shell.service(), Some(Service::LocalSend), "a broken file does not stop the receiver");

    // The link drops and returns: the receiver stops and starts again. What it stored
    // before it stopped still counts.
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    assert_eq!(localsend(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
    let late = Received { path: "/received/b.epub".into(), name: "b.epub".into() };
    assert_eq!(localsend(&mut shell, &mut renderer, late), Action::Refresh(RefreshMode::Half));
    assert_eq!(transfer(&mut shell).localsend_files(), Some(2));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::LocalSend));

    // A failed start is shown; Power tries again; Power while it runs leaves.
    assert_eq!(localsend(&mut shell, &mut renderer, Failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    assert_eq!(localsend(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), Some(Service::LocalSend));
    assert_eq!(shell.take_net_request(), None);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(LOCALSEND_ROW)));
    assert_eq!(shell.service(), None);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn localsend_serves_on_the_hotspot() {
    let root = card("localsend-hotspot");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_localsend(&mut shell, &mut renderer);
    // Without saved networks: Back, "Join Network", "Create Hotspot".
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    let started = NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() };
    assert_eq!(shell.net_event(&mut renderer, started.clone()), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), Some(Service::LocalSend), "LocalSend, not the web server");
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.9".into() });
    assert_eq!(shell.service(), None, "the hotspot comes back as the hotspot");
    shell.net_event(&mut renderer, started);
    assert_eq!(shell.service(), Some(Service::LocalSend));
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(LOCALSEND_ROW)));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Opens "Printer" from home through the list of applications.
fn open_printer(shell: &mut Shell, renderer: &mut Renderer) {
    shell.start(renderer, clock());
    shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
    while !(shell.top() == Kind::Apps && shell.menu_selection() == Some(PRINTER_ROW)) {
        press(shell, renderer, DOWN);
    }
    assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert!(transfer(shell).offers_hotspot(), "clients may join the hotspot");
    assert_eq!(shell.take_net_request(), None);
}

fn printer(shell: &mut Shell, renderer: &mut Renderer, status: crate::PrinterStatus) -> Action {
    shell.net_event(renderer, NetEvent::Printer(status))
}

/// A 1-bit BMP of `width` x `height`, all white.
fn white_bmp(width: u32, height: u32) -> Vec<u8> {
    let padded = (width.div_ceil(8) + 3) & !3;
    let size = 62 + padded * height;
    let mut out = b"BM".to_vec();
    for value in [size, 0, 62, 40, width, height] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    for value in [0, padded * height, 2835, 2835, 2, 2] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0]);
    out.resize(size as usize, 0xFF);
    out
}

#[test]
fn the_printer_shows_its_pages_and_pages_through_them() {
    use crate::PrinterStatus::*;
    let root = card("printer");
    saved_networks(&root, &[("Home", "secret")]);
    std::fs::create_dir_all(root.join("printouts")).unwrap();
    std::fs::write(root.join("printouts/print-000003.bmp"), white_bmp(100, 50)).unwrap();
    std::fs::write(root.join("printouts/print-000010.bmp"), b"broken").unwrap();
    std::fs::write(root.join("printouts/notes.bmp"), b"not a printout").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_printer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), connect("Home", "secret"));
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::Printer));
    assert_eq!(printer(&mut shell, &mut renderer, Ready), Action::None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );

    // Paging from the details: the newest first, then older; the broken one says so.
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
    assert_eq!(transfer(&mut shell).printer_view(), Some((0, Some("print-000010.bmp".into()))));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None, "the newest");
    assert_eq!(press(&mut shell, &mut renderer, Button::Up), Action::Refresh(RefreshMode::Half));
    assert_eq!(transfer(&mut shell).printer_view(), Some((0, Some("print-000003.bmp".into()))));
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );
    // Back returns to the details, not out.
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(transfer(&mut shell).printer_view(), Some((0, None)));

    // A job: the page shows at once.
    assert_eq!(printer(&mut shell, &mut renderer, Printing), Action::Refresh(RefreshMode::Half));
    std::fs::write(root.join("printouts/print-000011.bmp"), white_bmp(480, 800)).unwrap();
    let printed = Printed { paths: vec!["/printouts/print-000011.bmp".into()] };
    assert_eq!(printer(&mut shell, &mut renderer, printed), Action::Refresh(RefreshMode::Full));
    assert_eq!(transfer(&mut shell).printer_view(), Some((1, Some("print-000011.bmp".into()))));
    assert!(shell.ctx.library_stale);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    assert_eq!(printer(&mut shell, &mut renderer, PrintFailed), Action::None, "the page stays");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(transfer(&mut shell).printer_view(), Some((1, None)), "Power: the details");
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::English,
    );

    // The link goes: a page told late still counts.
    shell.net_event(&mut renderer, NetEvent::Lost);
    assert_eq!(shell.service(), None);
    assert_eq!(printer(&mut shell, &mut renderer, Printing), Action::None);
    // A job of two pages is one update: both count, the first shows, the second follows.
    std::fs::write(root.join("printouts/print-000013.bmp"), white_bmp(480, 800)).unwrap();
    let late = Printed { paths: vec!["/printouts/print-000012.bmp".into(), "/printouts/print-000013.bmp".into()] };
    assert_eq!(printer(&mut shell, &mut renderer, late), Action::Refresh(RefreshMode::Full));
    assert_eq!(transfer(&mut shell).printer_view(), Some((3, Some("print-000012.bmp".into()))));
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
    assert_eq!(transfer(&mut shell).printer_view(), Some((3, Some("print-000013.bmp".into()))));
    press(&mut shell, &mut renderer, Button::Back);
    shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
    assert_eq!(shell.service(), Some(Service::Printer));

    // A failed start; Power tries again; Power while it runs leaves.
    assert_eq!(printer(&mut shell, &mut renderer, Failed), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.service(), None);
    transfer(&mut shell).draw(
        &mut renderer.canvas(Orientation::Portrait),
        &paperust_ui::Theme::light(),
        crate::strings::Language::Russian,
    );
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.service(), Some(Service::Printer));
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    assert!((shell.top() == Kind::Apps && shell.menu_selection() == Some(PRINTER_ROW)));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_printer_serves_on_the_hotspot() {
    let root = card("printer-hotspot");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    open_printer(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
    let started = NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() };
    shell.net_event(&mut renderer, started);
    assert_eq!(shell.service(), Some(Service::Printer));
    assert_eq!(transfer(&mut shell).printer_view(), Some((0, None)));
    assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None, "no printouts yet");
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

mod catalog;
mod layout_thread;
mod radio;
mod wifi_update;

/// A card with one FB2 book whose first page refers to two notes, the second long.
fn notes_card(name: &str) -> PathBuf {
    let root = card(name);
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let paragraph = "<p>Лорем ипсум долор сит амет, консектетур адиписцинг элит. Lorem ipsum dolor amet.</p>";
    let long = "<p>Долор сит амет, консектетур адиписцинг элит, сед до эиусмод темпор.</p>".repeat(40);
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook xmlns:l=\"http://www.w3.org/1999/xlink\"><description><title-info>\
         <lang>ru</lang></title-info></description><body><section><p>Слово<a l:href=\"#n1\" type=\"note\">1</a> и \
         ещё<a l:href=\"#n2\" type=\"note\">2</a>.</p>{}</section></body><body name=\"notes\"><section id=\"n1\">\
         <title><p>1</p></title><p>Первая сноска.</p></section><section id=\"n2\"><title><p>2</p></title>{long}\
         </section></body></FictionBook>",
        paragraph.repeat(60)
    );
    std::fs::write(root.join("notes.fb2"), fb2).unwrap();
    root
}

/// Notes (G1): the book menu lists the notes of the page (a row of its own, after the bookmark
/// row), a note opens over the page with its pages, and Back closes it on the page as it was;
/// a tap on a reference opens its note, a tap above the sheet closes it.
#[test]
fn a_note_opens_over_the_page_from_the_menu_and_by_a_tap() {
    use crate::screens::note::NotePopup;
    let root = notes_card("notes");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    let page = renderer.framebuffer().clone();
    let place = shell.page_bounds();

    // The menu: "Notes on this page" after the search row, then the list of the two notes.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH + 1);
    assert!(shell.top() == Kind::BookMenu);
    assert_eq!(shell.menu_selection(), Some(1));
    tap_row(&mut shell, &mut renderer, 2);
    assert!(shell.top() == Kind::Note);
    let (at, pages) = shell.top_as::<NotePopup>().unwrap().pages();
    assert!(at == 0 && pages == crate::book::MAX_NOTE_PAGES, "the long note has pages: {pages}");
    assert!(shell.top_as::<NotePopup>().unwrap().cut(), "and goes on past them");
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.top_as::<NotePopup>().unwrap().pages().0, 1);
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, UP);
    assert_eq!(shell.top_as::<NotePopup>().unwrap().pages().0, 0, "the first page stays");
    let back = shell.handle(&mut renderer, InputEvent::Release { button: Button::Back, long: false }, clock());
    settle(&mut shell, &mut renderer, back);
    assert!(shell.top() == Kind::Reader, "back on the page, not in the menu");
    assert_eq!(shell.page_bounds(), place);
    assert!(renderer.framebuffer() == &page);

    // A tap on the first reference opens the short note; a tap above the sheet closes it.
    let notes = shell.ctx.book.as_deref().unwrap().page_notes().unwrap();
    assert_eq!(notes.iter().map(|note| note.label.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    let first = &notes[0];
    // Beside the word, a tap finds it within 12 pixels, and anywhere on its line; never on the
    // side margins, where taps turn pages.
    let reader = shell.ctx.book.as_deref().unwrap();
    let width = shown(&shell, &renderer).screen_width();
    let (right, middle) = (first.x + first.width, first.y + first.height / 2);
    assert_eq!(reader.note_at(right + 12, middle, width), Some(first.note));
    assert_eq!(reader.note_at(right + 12, first.y, width), Some(first.note));
    assert_eq!(reader.note_at(right + 12, first.y + first.height - 1, width), Some(first.note));
    assert_eq!(reader.note_at(right + 13, middle, width), None);
    assert_eq!(reader.note_at(first.x, first.y + 2 * first.height, width), None, "the line below");
    assert_eq!(reader.note_at(0, middle, width), None);
    tap(&mut shell, &mut renderer, first.x + first.width / 2, first.y + first.height / 2);
    assert!(shell.top() == Kind::Note);
    assert_eq!(shell.top_as::<NotePopup>().unwrap().pages(), (0, 1));
    tap(&mut shell, &mut renderer, 200, 100);
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds(), place);
    assert!(renderer.framebuffer() == &page);

    // A page without references has no row of notes: the bookmarks follow the bookmark row.
    press(&mut shell, &mut renderer, DOWN);
    assert!(shell.ctx.book.as_deref().unwrap().page_notes().unwrap().is_empty());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// On a small heap (`Limits::note_block`) a message comes before the note, the layout of the
/// book stops to free its memory and goes on after; without a block for the note, a notice.
#[test]
fn a_note_on_a_small_heap_stops_the_layout_and_needs_a_block() {
    use crate::screens::message::Notice;
    use crate::screens::note::NotePopup;
    let root = notes_card("notes-lite");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    let block = Profile::Lite.limits().note_block.unwrap();
    let free = Arc::new(std::sync::atomic::AtomicUsize::new(block));
    let probe = Arc::clone(&free);
    shell.set_largest_free_block(move || probe.load(std::sync::atomic::Ordering::Relaxed));
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    let open_first = |shell: &mut Shell, renderer: &mut Renderer| {
        press(shell, renderer, POWER);
        tap_row(shell, renderer, MENU_SEARCH + 1);
        // The message before the note: `settle` checks a fast frame comes first.
        tap_row(shell, renderer, 1)
    };
    open_first(&mut shell, &mut renderer);
    assert!(shell.top() == Kind::Note);
    assert_eq!(shell.top_as::<NotePopup>().unwrap().pages(), (0, 1));
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Reader);
    // The layout goes on where it stopped.
    let known = shell.ctx.book.as_deref().unwrap().pages_known();
    while shell.ctx.book.as_deref_mut().unwrap().idle().unwrap() {}
    assert!(shell.ctx.book.as_deref().unwrap().pages_known() >= known);

    free.store(block - 1, std::sync::atomic::Ordering::Relaxed);
    open_first(&mut shell, &mut renderer);
    assert!(shell.top() == Kind::Notice);
    assert!(matches!(shell.top_as::<Notice>().unwrap().title, Text::NoteNoMemory));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A card with one FB2 book of 60 chapters whose first page links to the second chapter, to the
/// fiftieth (far past the pages laid out when it opens), out of the book, to nothing, and to a
/// note; every chapter links to the next.
fn links_card(name: &str) -> PathBuf {
    let root = card(name);
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let paragraph = "<p>Лорем ипсум долор сит амет, консектетур адиписцинг элит. Lorem ipsum dolor amet.</p>";
    let chapters: String = (1..=60)
        .map(|chapter| {
            format!(
                "<section id=\"s{chapter}\"><title><p>Глава {chapter}</p></title><p><a l:href=\"#s{}\">Дальше</a></p>{}\
                 </section>",
                chapter + 1,
                paragraph.repeat(12)
            )
        })
        .collect();
    let fb2 = format!(
        "<?xml version=\"1.0\"?><FictionBook xmlns:l=\"http://www.w3.org/1999/xlink\"><description><title-info>\
         <lang>ru</lang></title-info></description><body><section id=\"top\"><title><p>Оглавление</p></title>\
         <p><a l:href=\"#s2\">Близко</a></p><p><a l:href=\"#s50\">Далеко</a></p>\
         <p><a l:href=\"https://example.org/книга\">Сайт</a></p><p><a l:href=\"#nowhere\">Никуда</a></p>\
         <p><a l:href=\"#n1\">Сноска</a></p><p><a l:href=\"#top\">Сюда</a></p></section>{chapters}</body><body name=\"notes\"><section id=\"n1\">\
         <title><p>1</p></title><p>Первая сноска.</p></section></body></FictionBook>"
    );
    std::fs::write(root.join("links.fb2"), fb2).unwrap();
    root
}

/// The middle of the first box of the link of the page shown whose words are `label`.
fn link_point(shell: &Shell, label: &str) -> (i32, i32) {
    let links = shell.ctx.book.as_deref().unwrap().page_links().unwrap();
    let link = links.iter().find(|link| link.label == label).unwrap_or_else(|| panic!("{label} in {links:?}"));
    let (x, y, width, height) = link.boxes[0];
    (x + width / 2, y + height / 2)
}

/// Links (G3) on the X4 Pro: a tap on a link follows it, to a page laid out or, as long work
/// with its message, to one the pages did not reach; Back returns to the page left, and opens
/// the menu again once there is none. A link out of the book shows its URL, a link to nothing a
/// notice, a link to a note its popup. Following and returning saves the place.
#[test]
fn a_tap_follows_a_link_and_back_returns() {
    use crate::screens::links::LinkNotice;
    use crate::screens::message::Notice;
    use crate::screens::note::NotePopup;
    let root = links_card("links-touch");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    let contents = shell.page_bounds();

    // Near: laid out already, the page shows at once.
    let (x, y) = link_point(&shell, "Близко");
    assert_eq!(tap(&mut shell, &mut renderer, x, y), Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Reader);
    assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains("Глава 2"));
    let saved = shell.ctx.book.as_deref().unwrap().position_saved();
    assert_eq!(Some(shell.page_bounds().0), saved, "the place is saved");
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds(), contents);
    assert_eq!(shell.ctx.book.as_deref().unwrap().position_saved(), Some(contents.0));

    // Far: the pages do not reach it; a message, the layout to it, then its page.
    let known = shell.ctx.book.as_deref().unwrap().pages_known();
    let (x, y) = link_point(&shell, "Далеко");
    let (px, py) = shown_panel(&shell, &renderer, x, y);
    let first = shell.handle(&mut renderer, InputEvent::Tap { x: px, y: py }, clock());
    // A book of one file: the search of the target has its message first, over the page.
    assert_eq!(first, Action::Refresh(RefreshMode::Fast), "the message first");
    assert!(shell.work.is_some());
    settle(&mut shell, &mut renderer, first);
    assert!(shell.top() == Kind::Reader);
    let reader = shell.ctx.book.as_deref_mut().unwrap();
    assert!(reader.page_text().contains("Глава 50"), "{}", reader.page_text());
    assert!(reader.pages_known() > known + 50, "laid out to it");
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.page_bounds(), contents);

    // Out of the book, to nothing, to a note.
    let (x, y) = link_point(&shell, "Сайт");
    tap(&mut shell, &mut renderer, x, y);
    assert_eq!(shell.top_as::<LinkNotice>().unwrap().url, "https://example.org/книга");
    press(&mut shell, &mut renderer, Button::Back);
    let (x, y) = link_point(&shell, "Никуда");
    tap(&mut shell, &mut renderer, x, y);
    assert!(matches!(shell.top_as::<Notice>().unwrap().title, Text::LinkNotFound));
    press(&mut shell, &mut renderer, Button::Back);
    let (x, y) = link_point(&shell, "Сноска");
    tap(&mut shell, &mut renderer, x, y);
    assert!(shell.top_is::<NotePopup>());
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::Reader);
    // To the page shown: nothing to go back to.
    let (x, y) = link_point(&shell, "Сюда");
    tap(&mut shell, &mut renderer, x, y);
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds(), contents, "none of them moved the reader");
    assert!(!shell.ctx.book.as_deref().unwrap().can_go_back());
    // Without a page to return to, Back opens the menu.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::BookMenu);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Links (G3): the search of a link's target in a book of one file stops when input waits,
/// the page as it was; asked again, it goes on to the target.
#[test]
fn the_search_of_a_target_stops_for_input() {
    let root = links_card("links-input");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let contents = shell.page_bounds();
    let (x, y) = link_point(&shell, "Далеко");
    let (px, py) = shown_panel(&shell, &renderer, x, y);
    let first = shell.handle(&mut renderer, InputEvent::Tap { x: px, y: py }, clock());
    assert_eq!(first, Action::Refresh(RefreshMode::Fast), "the message first");
    shell.set_input_waiting(true);
    assert_eq!(shell.settle(&mut renderer), Action::Refresh(RefreshMode::Half), "the page again");
    assert!(shell.work.is_none());
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds(), contents);
    assert!(!shell.ctx.book.as_deref().unwrap().can_go_back());
    shell.set_input_waiting(false);
    tap(&mut shell, &mut renderer, x, y);
    assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains("Глава 50"));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The row of `action` in the book menu chosen, as after going to it with Up and Down.
fn choose_in_menu(shell: &mut Shell, renderer: &mut Renderer, action: crate::screens::book_menu::BookAction) {
    let menu = crate::screens::book_menu::BookMenu::on(&shell.ctx, action);
    shell.apply(renderer, Transition::Push(Box::new(menu), RefreshMode::Half));
    press(shell, renderer, POWER);
}

/// The point of the panel of a point of the screen.
fn shown_panel(shell: &Shell, renderer: &Renderer, x: i32, y: i32) -> (i16, i16) {
    let (x, y) = shown(shell, renderer).to_panel(x, y).unwrap();
    (x as i16, y as i16)
}

/// Links (G3) with buttons: the book menu lists the links of the page ("Links on this page",
/// after the search row) and follows the one chosen; then "Return" (before the links) goes
/// back. The last four pages left are kept.
#[test]
fn the_menu_lists_the_links_and_returns() {
    use crate::screens::links::LinksList;
    let root = links_card("links-menu");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let contents = shell.page_bounds();

    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::BookMenu);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH + 1);
    assert!(shell.top_is::<LinksList>());
    assert_eq!(shell.menu_selection(), Some(1));
    // Back, then the five links by their words.
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top() == Kind::Reader);
    assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains("Глава 2"));
    let chapter_2 = shell.page_bounds();

    // Back is the menu on a board without touch; "Return" comes first after the search row.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::BookMenu);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH + 1);
    assert!(shell.top() == Kind::Reader);
    assert_eq!(shell.page_bounds(), contents);

    // Five links followed, chapter after chapter: four pages to go back to.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH + 1);
    press(&mut shell, &mut renderer, POWER);
    for chapter in 3..=6 {
        // The page of a chapter: its link to the next one, the only link.
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_SEARCH + 2);
        assert!(shell.top_is::<LinksList>(), "chapter {chapter}");
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains(&format!("Глава {chapter}")));
    }
    let mut back = 0;
    while shell.ctx.book.as_deref().unwrap().can_go_back() {
        choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::Return);
        back += 1;
    }
    assert_eq!(back, crate::reader::MAX_HISTORY);
    assert_eq!(shell.page_bounds(), chapter_2, "the oldest page left is gone");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// On a small heap a message comes before a link is followed, the layout of the book stops to
/// free its memory and goes on after; without a block for it, a notice.
#[test]
fn a_link_on_a_small_heap_stops_the_layout_and_needs_a_block() {
    use crate::screens::message::Notice;
    let root = links_card("links-lite");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    let block = Profile::Lite.limits().note_block.unwrap();
    let free = Arc::new(std::sync::atomic::AtomicUsize::new(block));
    let probe = Arc::clone(&free);
    shell.set_largest_free_block(move || probe.load(std::sync::atomic::Ordering::Relaxed));
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let contents = shell.page_bounds();
    let follow = |shell: &mut Shell, renderer: &mut Renderer, row: usize| {
        press(shell, renderer, POWER);
        tap_row(shell, renderer, MENU_SEARCH + 1);
        // The message before the link: `settle` checks a fast frame comes first.
        tap_row(shell, renderer, row)
    };
    follow(&mut shell, &mut renderer, 2);
    assert!(shell.top() == Kind::Reader);
    assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains("Глава 50"));
    // The menu opens on the chapter, far down the list: up to "Return".
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::Return);
    assert_eq!(shell.page_bounds(), contents);
    // The layout goes on.
    while shell.ctx.book.as_deref_mut().unwrap().idle().unwrap() {}
    assert!(shell.ctx.book.as_deref().unwrap().is_complete());
    // Found before and laid out: at once, without the message, the layout left as it is.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH + 1);
    let (x, y) = shown(&shell, &renderer).to_panel(200, row_y(&renderer, 2)).unwrap();
    let action = shell.handle(&mut renderer, InputEvent::Tap { x: x as i16, y: y as i16 }, clock());
    assert_eq!(action, Action::Refresh(RefreshMode::Half));
    assert!(shell.work.is_none(), "no message, no work");
    assert!(shell.ctx.book.as_deref_mut().unwrap().page_text().contains("Глава 50"));
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::Return);

    free.store(block - 1, std::sync::atomic::Ordering::Relaxed);
    follow(&mut shell, &mut renderer, 1);
    assert!(shell.top() == Kind::Notice);
    assert!(matches!(shell.top_as::<Notice>().unwrap().title, Text::LinkNoMemory));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Types `text` on the keyboard of a search by taps on its keys, then taps Confirm.
fn type_search(shell: &mut Shell, renderer: &mut Renderer, text: &str) {
    type_on(paperust_ui::KeyboardLayout::Search, shell, renderer, text);
}

/// Types `text` on a keyboard with `layout` by taps on its keys, then taps Confirm.
fn type_on(layout: paperust_ui::KeyboardLayout, shell: &mut Shell, renderer: &mut Renderer, text: &str) {
    let margin = shell.ctx.theme.metrics.margin_side;
    let width = shown(shell, renderer).screen_width();
    let tap_key = |shell: &mut Shell, renderer: &mut Renderer, (row, column): (i32, i32)| {
        let key = paperust_ui::KeyboardView::key_bounds(row, column, width, margin);
        tap(shell, renderer, key.x + key.width / 2, key.y + key.height / 2)
    };
    for character in text.chars() {
        let key = layout.position(character).unwrap();
        assert_eq!(tap_key(shell, renderer, key), Action::Refresh(RefreshMode::Fast), "{character}");
    }
    tap_key(shell, renderer, (0, 8));
}

/// Chooses a row of the list on top with the buttons: Up to it (around the top), then Power.
fn choose_row(shell: &mut Shell, renderer: &mut Renderer, row: usize) {
    for _ in 0..1000 {
        if shell.menu_selection() == Some(row) {
            press(shell, renderer, POWER);
            return;
        }
        press(shell, renderer, UP);
    }
    panic!("no row {row}");
}

/// The text of the page shown.
fn page_text(shell: &mut Shell) -> String {
    shell.ctx.book.as_deref_mut().unwrap().page_text()
}

/// The bars the page shown draws under the matches of a search.
fn highlights(shell: &mut Shell) -> Vec<(i32, i32, i32)> {
    shell.ctx.book.as_deref_mut().unwrap().highlights()
}

/// Search (G4) on the X4 Pro: a query typed by taps on the keyboard, the matches listed with
/// their pieces of text, a match chosen shown on its page with its words underlined until the
/// page turns; "Next match" and "Previous match" from the menu, and "Return" back to the page
/// the search left. The query is kept among the recent ones.
#[test]
fn a_search_lists_its_matches_and_shows_them_underlined() {
    use crate::screens::search::SearchScreen;
    let root = links_card("search-touch");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let contents = shell.page_bounds();

    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH);
    assert!(shell.top_is::<SearchScreen>());
    assert_eq!(shell.menu_selection(), None, "the keyboard: no recent query yet");
    // "глава 5": Глава 5 and Глава 50 to 59, whatever their case.
    type_search(&mut shell, &mut renderer, "глава 5");
    assert!(shell.top_is::<SearchScreen>());
    let search = shell.ctx.search.as_deref().unwrap();
    assert_eq!((search.hits.len(), search.has_more()), (11, false));
    let (snippet, mark) = search.hits.snippet(search.hits.get(0).unwrap());
    assert_eq!(&snippet[mark], "Глава 5");
    assert_eq!(shell.ctx.recent_queries, ["глава 5"]);
    assert_eq!(shell.menu_selection(), Some(1), "on the first match");

    // The first match: its page, underlined; the page left kept to go back to.
    assert_eq!(tap_row(&mut shell, &mut renderer, 1), Action::Refresh(RefreshMode::Half));
    assert!(shell.top() == Kind::Reader);
    assert!(page_text(&mut shell).contains("Глава 5 "));
    let underlined = highlights(&mut shell);
    // "Глава 5" in the title, the two words with a space between: one bar for each.
    assert_eq!(underlined.len(), 2, "{underlined:?}");
    let chapter_5 = shell.page_bounds();
    assert_eq!(shell.ctx.book.as_deref().unwrap().position_saved(), Some(chapter_5.0), "the place is saved");

    // "Next match" from the menu, and back with "Previous match": underlined again.
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::NextMatch);
    assert!(page_text(&mut shell).contains("Глава 50"));
    assert!(!highlights(&mut shell).is_empty());
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::PreviousMatch);
    assert_eq!(shell.page_bounds(), chapter_5);
    assert_eq!(highlights(&mut shell), underlined, "the same page, underlined the same");

    // A turn of the page takes the underline away, also back on the page.
    press(&mut shell, &mut renderer, DOWN);
    assert!(highlights(&mut shell).is_empty());
    press(&mut shell, &mut renderer, UP);
    assert_eq!(shell.page_bounds(), chapter_5);
    assert!(highlights(&mut shell).is_empty());

    // The results again, on the match shown; "Return" goes back to where the search began.
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::SearchResults);
    assert!(shell.top_is::<SearchScreen>());
    assert_eq!(shell.menu_selection(), Some(1), "on the match shown last");
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.page_bounds(), chapter_5);
    assert_eq!(highlights(&mut shell), underlined);
    while shell.ctx.book.as_deref().unwrap().can_go_back() {
        choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::Return);
    }
    assert_eq!(shell.page_bounds(), contents);

    // A new search starts from the recent queries.
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH);
    assert_eq!(shell.menu_selection(), Some(1), "on the last query");
    tap_row(&mut shell, &mut renderer, 1);
    assert_eq!(shell.ctx.search.as_deref().unwrap().hits.len(), 11);
    // Back to the menu under the search: it has the rows of the search now.
    press(&mut shell, &mut renderer, Button::Back);
    assert!(shell.top() == Kind::BookMenu);
    assert_eq!(shell.menu_selection(), Some(MENU_SEARCH));
    press(&mut shell, &mut renderer, DOWN);
    press(&mut shell, &mut renderer, POWER);
    assert!(shell.top_is::<SearchScreen>(), "the row after the search: its results");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Search on the X3: the layout stops before the search reads the book and goes on after; the
/// search keeps 100 matches and goes on with the next ones in their place, from the list and by
/// "Next match"; input stops it where it is, with what it found; without a free block for it, a
/// notice.
#[test]
fn a_search_on_a_small_heap_keeps_its_matches_and_stops_for_input() {
    use crate::screens::message::Notice;
    use crate::screens::search::SearchScreen;
    let root = links_card("search-lite");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_profile(Profile::Lite);
    let block = Profile::Lite.limits().note_block.unwrap();
    let free = Arc::new(std::sync::atomic::AtomicUsize::new(block));
    let probe = Arc::clone(&free);
    shell.set_largest_free_block(move || probe.load(std::sync::atomic::Ordering::Relaxed));
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let contents = shell.page_bounds();

    // A key waiting stops the search at its first step: the list, with a row to go on.
    shell.ctx.recent_queries = vec!["лорем".to_string()];
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH);
    shell.set_input_waiting(true);
    tap_row(&mut shell, &mut renderer, 1);
    assert!(shell.top_is::<SearchScreen>());
    let search = shell.ctx.search.as_deref().unwrap();
    assert!(search.hits.is_empty() && search.has_more());
    assert!(!shell.ctx.book.as_deref().unwrap().is_complete());
    shell.set_input_waiting(false);

    // Going on: 100 matches of the 721 (12 a chapter and one in the contents), then the next.
    tap_row(&mut shell, &mut renderer, 1);
    let search = shell.ctx.search.as_deref().unwrap();
    assert_eq!((search.before, search.hits.len(), search.full), (0, 100, true));
    // Reserved with the first match, the rest given back at the end of the batch.
    let reserved = 100 * crate::book::search::TEXT_PER_HIT + 100 * std::mem::size_of::<crate::book::search::Hit>();
    assert!(search.hits.bytes() <= reserved, "{} bytes for the matches", search.hits.bytes());
    // The second source stays open under the screen of the search, and the layout waits.
    assert!(search.scan.is_some());
    assert!(!shell.idle());
    choose_row(&mut shell, &mut renderer, 101);
    let search = shell.ctx.search.as_deref().unwrap();
    assert_eq!((search.before, search.hits.len()), (100, 100));
    assert_eq!(shell.menu_selection(), Some(1), "the next matches from the top");

    // A match of the second hundred, far into the book: laid out to it with the work screen,
    // the second source closed first.
    tap_row(&mut shell, &mut renderer, 1);
    assert!(shell.ctx.search.as_deref().unwrap().scan.is_none());
    assert!(shell.top() == Kind::Reader);
    assert!(page_text(&mut shell).contains("Лорем"));
    assert!(!highlights(&mut shell).is_empty());
    // "Next match" past the hundred kept goes on with the search.
    {
        let search = shell.ctx.search.as_deref_mut().unwrap();
        search.current = Some(99);
    }
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::NextMatch);
    let search = shell.ctx.search.as_deref().unwrap();
    assert_eq!((search.before, search.current), (200, Some(0)));
    assert!(!highlights(&mut shell).is_empty());
    // The layout goes on after the search.
    while shell.ctx.book.as_deref_mut().unwrap().idle().unwrap() {}
    assert!(shell.ctx.book.as_deref().unwrap().is_complete());
    choose_in_menu(&mut shell, &mut renderer, crate::screens::book_menu::BookAction::Return);
    assert_eq!(shell.page_bounds(), contents);

    // Without the block for the second source of the book: a notice.
    free.store(block - 1, std::sync::atomic::Ordering::Relaxed);
    press(&mut shell, &mut renderer, POWER);
    tap_row(&mut shell, &mut renderer, MENU_SEARCH);
    tap_row(&mut shell, &mut renderer, 1);
    assert!(shell.top() == Kind::Notice);
    assert!(matches!(shell.top_as::<Notice>().unwrap().title, Text::SearchNoMemory));
    // Closing the book forgets the search.
    free.store(block, std::sync::atomic::Ordering::Relaxed);
    shell.ctx.close_book();
    assert!(shell.ctx.search.is_none());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The bars under the matches (G4) follow the words of a match wherever the layout puts them:
/// a word for each bar, on both lines of a match the end of a line cuts, on both pieces of a
/// word the layout hyphenates, and on the last words of a page whose match goes on on the next
/// page, but not on the words that only begin the query. Every match of the book is shown, on
/// its page, and the bars are counted against the matches of the page's words.
#[test]
fn the_bars_follow_matches_across_lines_hyphens_and_pages() {
    use crate::book::search::{BookSearch, Hits, SearchScan, Step};
    use paperust_text::search::{Folded, Query, SPACE, fold};
    let root = card("search-bars");
    for entry in std::fs::read_dir(&root).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let filler = ["one", "two words", "three more words", "a few words more here", "and then some more words"];
    let text: String = (0..150)
        .map(|index| {
            format!(
                "{} the secret garden of the incomprehensibilities, a secret door {}.\n\n",
                filler[index % filler.len()],
                filler[(index * 3) % filler.len()]
            )
        })
        .collect();
    std::fs::write(root.join("bars.txt"), text).unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    let reader = shell.ctx.book.as_deref_mut().unwrap();
    while reader.idle().unwrap() {}

    let letters = |word: &str| -> Vec<u32> {
        word.chars()
            .flat_map(|c| match fold(u32::from(c)) {
                Folded::Units(units, len) => units[..usize::from(len)].to_vec(),
                Folded::Ignored | Folded::Space => Vec::new(),
            })
            .filter(|unit| {
                *unit != SPACE && *unit != u32::from(b'-') && char::from_u32(*unit).is_some_and(char::is_alphanumeric)
            })
            .collect()
    };
    let (mut across_lines, mut hyphenated, mut across_pages) = (0, 0, 0);
    for needle in ["incomprehensibilities", "secret garden", "secret door"] {
        let query = Query::new(needle.as_bytes()).unwrap();
        let wanted = letters(needle);
        let mut search = BookSearch::new(&query);
        let mut hits = Hits::default();
        let (source, config, work, limits) = reader.search_source();
        let mut scan = SearchScan::open(source, config, work, limits, None).unwrap();
        while search.step(&mut scan, 4096, &mut hits, &mut || false).unwrap() == Step::Going {}
        assert_eq!(hits.len(), 150, "{needle}");
        for index in 0..hits.len() {
            let pos = hits.get(index).unwrap().pos;
            reader.show_match(pos, &query, false).unwrap();
            let bars = reader.highlights();
            // The matches of the words of the page, and of the next one for the last.
            let page: Vec<String> = reader.page_text().split(' ').map(str::to_string).collect();
            let shown = reader.page_index();
            let next: Vec<String> = if reader.turn(true).unwrap() {
                let words = reader.page_text().split(' ').map(str::to_string).collect();
                reader.turn(false).unwrap();
                words
            } else {
                Vec::new()
            };
            assert_eq!(reader.page_index(), shown);
            let stream: Vec<(usize, u32)> = page
                .iter()
                .chain(&next)
                .enumerate()
                .flat_map(|(word, text)| letters(text).into_iter().map(move |unit| (word, unit)))
                .collect();
            let mut expected = 0;
            for start in 0..stream.len() {
                let window = stream.get(start..start + wanted.len());
                if window.is_some_and(|window| window.iter().map(|(_, unit)| *unit).eq(wanted.iter().copied()))
                    && stream[start].0 < page.len()
                    && (start == 0 || stream[start - 1].0 != stream[start].0)
                {
                    let mut words: Vec<usize> =
                        stream[start..start + wanted.len()].iter().map(|(word, _)| *word).collect();
                    words.dedup();
                    if words.iter().any(|word| *word >= page.len()) {
                        across_pages += 1;
                    }
                    if words.len() > needle.split(' ').count() {
                        hyphenated += 1;
                    }
                    expected += words.iter().filter(|word| **word < page.len()).count();
                }
            }
            assert_eq!(bars.len(), expected, "{needle} at {pos:?}: {bars:?} on {page:?}");
            assert!(!bars.is_empty() && bars.iter().all(|(_, _, width)| *width > 0), "{needle} at {pos:?}");
            if needle == "secret garden" {
                // Two bars a match: a line with an odd number of them has a match cut by its end.
                let mut lines = std::collections::BTreeMap::new();
                bars.iter().for_each(|(_, baseline, _)| *lines.entry(*baseline).or_insert(0) += 1);
                across_lines += lines.values().filter(|count| *count % 2 == 1).count();
            }
        }
    }
    assert!(across_lines > 0 && hyphenated > 0 && across_pages > 0, "{across_lines} {hyphenated} {across_pages}");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The interface font draws every key of the keyboard of a search.
#[test]
fn the_interface_font_has_every_key_of_the_search_keyboard() {
    let (_, family) = builtin::families().iter().find(|(id, _)| *id == builtin::UI).unwrap();
    for row in 1..10 {
        for column in 0..10 {
            let character = (0..2000u32)
                .filter_map(char::from_u32)
                .find(|c| paperust_ui::KeyboardLayout::Search.position(*c) == Some((row, column)))
                .unwrap_or_else(|| panic!("no key at {row}, {column}"));
            let glyph = family.glyph(u32::from(character), paperust_fonts::Style::Regular);
            assert!(glyph.is_some(), "{character}");
        }
    }
    // The ellipsis before a piece of text cut to show its match.
    assert!(family.glyph(0x2026, paperust_fonts::Style::Regular).is_some());
}

/// Every text of the settings fits its place on the narrowest screen, 480 pixels in portrait,
/// in both languages: a row with the widest value of every setting, the summaries of the groups
/// with the widest values (the longest city, eight networks), every value of the lists in its
/// sheet, and the hints of the footer and of the sheets.
#[test]
fn the_settings_texts_fit_their_places() {
    use crate::strings::{Language, Text};
    use paperust_fonts::Style;
    let root = card("settings-fit");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    shell.ctx.has_front_light = true;
    let view = renderer.view(Orientation::Portrait);
    assert_eq!(view.screen_width(), 480);
    let theme = paperust_ui::Theme::light();
    let (ui, small) = (theme.metrics.ui_font, theme.metrics.small_font);
    let width = |text: &str, font| view.text_width(font, text, Style::Regular);
    // The room of a row, of a value in a sheet, and of the hints: the margins of the list
    // (paperust_ui::list), the sheet 12 pixels narrower with a border of 2.
    let (row_room, sheet_room) = (480 - 2 * 12, 480 - 12 - 4 - 2 * 12);
    for language in [Language::English, Language::Russian] {
        let mut widest = Settings::default();
        widest.set_index(Setting::Language, usize::from(language == Language::Russian));
        for setting in Setting::ALL.iter().copied().filter(|setting| *setting != Setting::Language) {
            let index =
                (0..setting.value_count()).max_by_key(|index| width(setting.value_text(*index, language), ui)).unwrap();
            widest.set_index(setting, index);
        }
        let zone = (0..crate::Zone::COUNT)
            .filter_map(crate::Zone::at)
            .max_by_key(|zone| {
                let mut city = String::new();
                zone.write_city(&mut city);
                width(&city, ui)
            })
            .unwrap();
        widest.set_time_zone(zone);
        shell.ctx.edited = Some(widest.clone());
        for row in SettingsScreen::every_row(&shell.ctx, 8) {
            // The mark and its gap, and the patch of 8 pixels left of the note (paperust_ui::list).
            let mark = match row.mark {
                paperust_ui::Mark::None => 0,
                paperust_ui::Mark::Check => view.line_height(ui) + 6,
                paperust_ui::Mark::Chevron => width("›", ui) + 6,
            };
            let used = width(&row.label, ui) + 8 + width(&row.note, ui) + mark;
            assert!(used <= row_room, "{language:?}: {row:?} takes {used} of {row_room} pixels");
        }
        for setting in Setting::ALL {
            for index in 0..setting.value_count() {
                let value = setting.value_text(index, language);
                assert!(width(value, ui) + 30 <= sheet_room, "{language:?}: {value}");
            }
            assert!(width(setting.label_text(language), ui) <= sheet_room);
        }
        for hint in [Text::HintSettingsButtons, Text::HintSettingsTouch, Text::HintChange] {
            let text = hint.get(language);
            assert!(width(text, small) <= row_room, "{language:?}: {text} in the footer");
        }
        for hint in [
            Text::HintPickButtons,
            Text::HintPickTouch,
            Text::HintPickPower,
            Text::HintLevelButtons,
            Text::HintLevelTouch,
            Text::HintLevelPower,
        ] {
            let text = hint.get(language);
            assert!(width(text, small) <= sheet_room, "{language:?}: {text} in a sheet");
        }
        for region in crate::time_zone::Region::ALL {
            let text = region.text().get(language);
            assert!(width(text, ui) + 30 <= sheet_room, "{language:?}: {text}");
        }
    }
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A tap on a target of the stepper open over the settings on top.
fn tap_level(shell: &mut Shell, renderer: &mut Renderer, target: paperust_ui::StepperHit) -> Action {
    let (x, y) = {
        let view = renderer.view(shell.shown);
        shell.settings_screen().level_point(&view, target).expect("the target is shown")
    };
    tap(shell, renderer, x, y)
}

/// The X3 and the X4: Confirm opens the zones of the region of the zone in use and sets one,
/// Left and Right page through them, Back goes to the regions and then cancels; on the row,
/// Left and Right step the zone in place.
#[test]
fn the_time_zone_is_picked_with_confirm_and_paged_on_the_x3_and_the_x4() {
    use crate::time_zone::{Region, Zone};
    let root = card("time-zone-buttons");
    std::fs::create_dir_all(root.join(crate::DATA_DIR)).unwrap();
    std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "time_zone=Europe/Berlin\n").unwrap();
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_button_row(true);
    start(&mut shell, &mut renderer);
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::TimeZone);
    let zone = |shell: &Shell| shell.ctx.shown_settings().time_zone().name();
    let berlin = 1 + Zone::by_name("Europe/Berlin").unwrap().index() - Region::Europe.zones().start;
    assert_eq!(press(&mut shell, &mut renderer, Button::Confirm), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.settings_sheet(), Some(berlin), "on the zone in use");
    // Right: a sheet of zones further; Left back; at the end, the last zone.
    assert_eq!(press(&mut shell, &mut renderer, Button::Right), Action::Refresh(RefreshMode::Fast));
    let paged = shell.settings_sheet().unwrap();
    assert!(paged > berlin + 5, "a page further: {paged}");
    press(&mut shell, &mut renderer, Button::Left);
    assert!(shell.settings_sheet().unwrap() < paged);
    // Back: the regions, on Europe; Back again: no change.
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.settings_sheet(), Some(Region::Europe.index()));
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!((shell.settings_sheet(), zone(&shell)), (None, "Europe/Berlin"));
    // Asia, its first zone.
    press(&mut shell, &mut renderer, Button::Confirm);
    press(&mut shell, &mut renderer, Button::Back);
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(shell.settings_sheet(), Some(Region::Asia.index()));
    press(&mut shell, &mut renderer, Button::Confirm);
    assert_eq!(shell.settings_sheet(), Some(1), "the first zone of a region not in use");
    assert_eq!(press(&mut shell, &mut renderer, Button::Confirm), Action::Refresh(RefreshMode::Half));
    let first = Zone::at(Region::Asia.zones().start).unwrap();
    assert_eq!(zone(&shell), first.name());
    assert_eq!(shell.settings_focus(), Some(SettingsAction::TimeZone), "back on the row");
    // On the row, Left and Right step through the table, without wrapping at its ends.
    assert_eq!(press(&mut shell, &mut renderer, Button::Right), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.ctx.shown_settings().time_zone().index(), first.index() + 1);
    for _ in 0..2 {
        press(&mut shell, &mut renderer, Button::Left);
    }
    assert_eq!(shell.ctx.shown_settings().time_zone().index(), first.index() - 1);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The X4 Pro: a tap on the row opens the zones, the Back key or "‹ All regions" the regions, a
/// region its zones, a zone sets it; a tap outside the sheet cancels.
#[test]
fn the_time_zone_is_picked_by_touch_on_the_x4_pro() {
    use crate::time_zone::{Region, Zone};
    let root = card("time-zone-touch");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    start(&mut shell, &mut renderer);
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::TimeZone);
    let row = shell.menu_selection().unwrap();
    let zone = |shell: &Shell| shell.ctx.shown_settings().time_zone().name();
    assert_eq!(tap_row(&mut shell, &mut renderer, row), Action::Refresh(RefreshMode::Half));
    // Outside the sheet: no change.
    assert_eq!(tap(&mut shell, &mut renderer, 1, 1), Action::Refresh(RefreshMode::Half));
    assert_eq!((shell.settings_sheet(), zone(&shell)), (None, "Etc/UTC"));
    tap_row(&mut shell, &mut renderer, row);
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.settings_sheet(), Some(Region::Etc.index()), "the regions");
    tap_value(&mut shell, &mut renderer, Region::Europe.index());
    assert_eq!(tap_value(&mut shell, &mut renderer, 0), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.settings_sheet(), Some(Region::Europe.index()), "the regions again");
    tap_value(&mut shell, &mut renderer, Region::Europe.index());
    let berlin = 1 + Zone::by_name("Europe/Berlin").unwrap().index() - Region::Europe.zones().start;
    assert_eq!(tap_value(&mut shell, &mut renderer, berlin), Action::Refresh(RefreshMode::Half));
    assert_eq!((shell.settings_sheet(), zone(&shell)), (None, "Europe/Berlin"));
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Back, or a tap outside, closes a list without a change; a list of a few values is a small
/// sheet, refreshed fast.
#[test]
fn back_cancels_a_list_of_values() {
    let root = card("settings-cancel");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    start(&mut shell, &mut renderer);
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    focus_in_settings(&mut shell, &mut renderer, SettingsAction::Cycle(Setting::LineSpacing));
    let spacing = |shell: &Shell| shell.ctx.shown_settings().index_of(Setting::LineSpacing);
    let before = spacing(&shell);
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Fast));
    press(&mut shell, &mut renderer, DOWN);
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Fast));
    assert_eq!((shell.settings_sheet(), spacing(&shell)), (None, before));
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Cycle(Setting::LineSpacing)));
    press(&mut shell, &mut renderer, POWER);
    press(&mut shell, &mut renderer, DOWN);
    tap(&mut shell, &mut renderer, 1, 1);
    assert_eq!((shell.settings_sheet(), spacing(&shell)), (None, before));
    // Back on the rows: the groups, on the reading group; nothing changed, nothing saved.
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Open(crate::screens::settings::Group::Reading)));
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.top(), Kind::Home);
    assert!(!shell.ctx.data_root.join("settings.txt").exists());
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The level of the front light by touch: a tap on a segment of the bar sets it, + and − step
/// it, the light follows at once; Done keeps it, a tap outside puts the level before back.
#[test]
fn the_stepper_sets_the_light_by_tap() {
    use paperust_ui::StepperHit;
    let root = card("settings-stepper");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    shell.set_touch_screen(true);
    shell.set_front_light(true);
    start(&mut shell, &mut renderer);
    shell.go_home(&mut renderer);
    shell.nav.push(Box::new(SettingsScreen::open(&mut shell.ctx)));
    let brightness = SettingsAction::Light(crate::settings::LightRow::Brightness);
    focus_in_settings(&mut shell, &mut renderer, brightness);
    let row = shell.menu_selection().unwrap();
    assert_eq!(tap_row(&mut shell, &mut renderer, row), Action::Refresh(RefreshMode::Fast));
    assert_eq!(tap_level(&mut shell, &mut renderer, StepperHit::Segment(6)), Action::Refresh(RefreshMode::Fast));
    assert_eq!(shell.front_light().brightness, 70, "the seventh segment, at once");
    tap_level(&mut shell, &mut renderer, StepperHit::Plus);
    tap_level(&mut shell, &mut renderer, StepperHit::Minus);
    tap_level(&mut shell, &mut renderer, StepperHit::Minus);
    assert_eq!(shell.front_light().brightness, 60);
    assert_eq!(tap_level(&mut shell, &mut renderer, StepperHit::Done), Action::Refresh(RefreshMode::Fast));
    assert_eq!((shell.settings_sheet(), shell.settings_focus()), (None, Some(brightness)));
    // Again: the bar full, then a tap outside; and Back.
    tap_row(&mut shell, &mut renderer, row);
    tap_level(&mut shell, &mut renderer, StepperHit::Segment(9));
    assert_eq!(shell.front_light().brightness, 100);
    tap(&mut shell, &mut renderer, 1, 1);
    assert_eq!((shell.settings_sheet(), shell.front_light().brightness), (None, 60));
    tap_row(&mut shell, &mut renderer, row);
    tap_level(&mut shell, &mut renderer, StepperHit::Segment(0));
    press(&mut shell, &mut renderer, Button::Back);
    assert_eq!(shell.front_light().brightness, 60);
    leave_settings(&mut shell, &mut renderer);
    assert_eq!(shell.ctx.settings.brightness(), 60);
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}

/// From the book menu the settings open on the reading group: a change there and Apply lay the
/// book out again; "All settings" leads to the groups, on the reading group, from where Back
/// applies as well.
#[test]
fn the_reading_group_opens_from_the_book_and_leads_to_all_settings() {
    let root = card("settings-from-book");
    let mut renderer = renderer();
    let mut shell = Shell::new(Arc::new(StdStorage), &root, "test");
    start(&mut shell, &mut renderer);
    press(&mut shell, &mut renderer, POWER);
    while shell.idle() {}
    let (_, total) = shell.reading_position().unwrap();
    press(&mut shell, &mut renderer, POWER);
    while shell.menu_selection() != Some(MENU_SETTINGS) {
        press(&mut shell, &mut renderer, DOWN);
    }
    press(&mut shell, &mut renderer, POWER);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Cycle(Setting::FontSize)), "on the font size");
    set_via_ui(&mut shell, &mut renderer, Setting::FontSize, 3);
    // Up from the first row wraps to the last: All settings.
    press(&mut shell, &mut renderer, UP);
    press(&mut shell, &mut renderer, UP);
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Groups));
    assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
    assert_eq!(shell.settings_focus(), Some(SettingsAction::Open(crate::screens::settings::Group::Reading)));
    assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
    while shell.idle() {}
    assert!(shell.top() == Kind::Reader, "applied and back to the book");
    let (_, large) = shell.reading_position().unwrap();
    assert!(large > total, "laid out again in the large font: {large} pages, {total} before");
    drop(shell);
    std::fs::remove_dir_all(&root).unwrap();
}
