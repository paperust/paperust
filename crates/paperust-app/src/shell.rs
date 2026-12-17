//! The application: a home screen, a file browser and a book reader, driven by three buttons.
//!
//! Home (the first screen without a book left open): the card of the last book with its cover,
//! and four buttons: Read, Library, Apps, Settings. A short Power press reads the book (opens
//! the library without one), Down opens the library, Up the settings, holding Down the
//! applications, Back reads the book; a tap works on the buttons and on the card. Back at the
//! top of the library returns home.
//!
//! Browser: Up and Down move the selection, a short Power press opens it. Reader: a short Up
//! or Down press turns the page, holding Up or Down jumps to the previous or next chapter, a
//! short Power press opens the book menu: back to reading, to the library, to the reading
//! settings, or to a chapter of the table of contents. Holding Power sends the device to sleep
//! from anywhere.
//!
//! Touch screen: in a book, a tap on the left third of the screen turns back, on the right
//! third forward, in the middle opens the book menu; a swipe to the left turns forward, to
//! the right back. In a list a tap opens the row under the finger and a swipe up or down
//! scrolls by a screenful. The touch key below the screen is Back: it opens the menu of a
//! book, returns from the menu to the page and from the settings to the menu (applying
//! changes), and goes up a folder in the browser. The open book and the page are remembered, so the device wakes up where
//! the reader stopped.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::rc::Rc;

use paperust_gfx::{Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_hal::storage::{Kind, Storage};
use paperust_platform::{Button, InputEvent, Limits, Profile};

use crate::browser::{Browser, Opened};
use crate::fonts::{self, ReaderFont};
use crate::library::{LastBook, RecentBook, RecentBooks, book_dir};
use crate::list::{ListState, Row};
use crate::reader::Reader;
use crate::screens::{draw_message, draw_working};
use crate::settings::{Settings, SleepScreen};
use crate::stats::{self, Session};
use crate::strings::Text;
use crate::transfer::{CalibreStatus, LocalSendStatus, NetEvent, NetRequest, PrinterStatus, Service, Transfer};
use crate::{Action, Plane};

/// Identifier of a reader font from the card in the renderer; the built-in ones are hashes.
const CARD_READER_FONT: i32 = 1;

/// A half refresh replaces the fast one after this many page turns, to clear ghosting.
const TURNS_PER_CLEAN_REFRESH: u32 = 10;

/// Rows of the book menu before the bookmarks, which come before the chapters.
const MENU_CONTINUE: usize = 0;
const MENU_LIBRARY: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_GO_TO: usize = 3;
const MENU_STATISTICS: usize = 4;
/// Without a front light; with one, its brightness and warmth come first (`MENU_BRIGHTNESS`,
/// `MENU_WARMTH`), the rows after them move down by [`MENU_LIGHT_ROWS`].
const MENU_BOOKMARK: usize = 5;
const MENU_FIRST_BOOKMARK: usize = 6;
const MENU_BRIGHTNESS: usize = 5;
const MENU_WARMTH: usize = 6;
const MENU_LIGHT_ROWS: usize = 2;

/// Rows the front light adds to the book menu before the bookmark row.
fn menu_light_rows(light: bool) -> usize {
    if light { MENU_LIGHT_ROWS } else { 0 }
}
/// Rows of the "Go to" screen: 0 % to 100 % in steps of this many percent.
const GO_TO_STEP_PERCENT: usize = 5;
const GO_TO_ROWS: usize = 100 / GO_TO_STEP_PERCENT + 1;

/// A picture converted for the sleep screen (a cover or the custom image), centred on white
/// over the whole portrait screen; false, drawing nothing, if it cannot be read.
fn draw_sleep_picture(storage: &dyn Storage, renderer: &mut Renderer, path: &std::path::Path) -> bool {
    let Some(mut bitmap) = storage
        .open(path)
        .ok()
        .and_then(|file| paperust_image::BmpReader::new(std::io::BufReader::new(file), false).ok())
    else {
        return false;
    };
    let (width, height) = (renderer.screen_width(), renderer.screen_height());
    let rect = paperust_ui::centered_rect(bitmap.width(), bitmap.height(), 0, 0, width, height);
    renderer.clear_screen(paperust_platform::Color::White);
    renderer.draw_bitmap(&mut bitmap, rect.x, rect.y, rect.width, rect.height);
    true
}

/// A plane without anything on it: white, or no gray pixels.
fn empty_plane(plane: Plane) -> paperust_platform::Color {
    match plane {
        Plane::Bw | Plane::BwWithoutImages => paperust_platform::Color::White,
        Plane::GrayLsb | Plane::GrayMsb => paperust_platform::Color::Black,
    }
}

/// First row of the chapters in the book menu.
fn first_chapter_row(reader: &Reader, light: bool) -> usize {
    MENU_FIRST_BOOKMARK + menu_light_rows(light) + reader.bookmarks().len()
}
/// First row of the settings screen; the settings follow it, then the font family.
const SETTINGS_BACK: usize = 0;

/// Row of the font family on the settings screen, the last one.
fn settings_font_row(settings: &Settings) -> usize {
    settings.len() + 1
}

/// Row of the books folder on the settings screen, after the font family.
fn settings_books_row(settings: &Settings) -> usize {
    settings_font_row(settings) + 1
}

/// Row of the time zone of the clock, after the books folder.
fn settings_time_zone_row(settings: &Settings) -> usize {
    settings_books_row(settings) + 1
}

/// Row of the time sync over the network, after the time zone (the "Sync Now" of the C++
/// clock app, which has no counterpart here).
fn settings_sync_time_row(settings: &Settings) -> usize {
    settings_time_zone_row(settings) + 1
}

/// Row of the saved Wi-Fi networks, after the time sync.
fn settings_wifi_row(settings: &Settings) -> usize {
    settings_sync_time_row(settings) + 1
}

/// Row of "File transfer" in the list of applications, after "Back" and the applications.
const TRANSFER_ROW: usize = crate::apps::APPS.len() + 1;
/// Row of "Calibre Sync", after "File transfer" as in C++.
const CALIBRE_ROW: usize = TRANSFER_ROW + 1;
/// Row of "LocalSend", after "Calibre Sync": the first application of C++ after its menu
/// entries.
const LOCALSEND_ROW: usize = CALIBRE_ROW + 1;
/// Row of "Printer", after "LocalSend" as in C++.
const PRINTER_ROW: usize = LOCALSEND_ROW + 1;
/// Rows of the list of applications.
const APPS_ROWS: usize = PRINTER_ROW + 1;

/// Rows of the settings screen.
fn settings_rows(settings: &Settings, light: bool) -> usize {
    settings_light_row(settings) + if light { crate::settings::LIGHT_ROWS } else { 0 }
}

/// Row of the Calibre password, after the saved networks.
fn settings_calibre_row(settings: &Settings) -> usize {
    settings_wifi_row(settings) + 1
}

/// Row of the firmware update, after the Calibre password (`Firmware Update` of the C++
/// settings menu).
fn settings_update_row(settings: &Settings) -> usize {
    settings_calibre_row(settings) + 1
}

/// First row of the front light, after the firmware update, on a board with one:
/// brightness, warmth, the timer and smoothing.
fn settings_light_row(settings: &Settings) -> usize {
    settings_update_row(settings) + 1
}

/// The top of the library: the books folder of the settings if the card has it, otherwise
/// the whole card.
fn library_root(storage: &dyn Storage, sd_root: &std::path::Path, settings: &Settings) -> PathBuf {
    let folder = sd_root.join(settings.books_folder());
    if storage.is_dir(&folder) { folder } else { sd_root.to_path_buf() }
}

/// Folders at the top of the card that can hold the books, by name.
fn card_folders(storage: &dyn Storage, sd_root: &std::path::Path) -> Vec<String> {
    // A card with more folders offers the first ones read; the entries are read with a bound.
    const MAX_FOLDERS: usize = 64;
    const MAX_ENTRIES: usize = 1024;
    let mut names: Vec<String> = Vec::new();
    let mut entries = 0;
    let _ = storage.list(sd_root, &mut |name, kind| {
        entries += 1;
        let name = name.to_str().filter(|name| crate::settings::valid_books_folder(name));
        if let Some(name) = name.filter(|_| kind == Kind::Dir) {
            names.push(name.to_string());
        }
        if entries < MAX_ENTRIES && names.len() < MAX_FOLDERS {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Notes how far into the book the reader is, once its length is known.
fn note_progress(session: &mut Session, reader: &Reader) {
    if reader.is_complete() && reader.pages_known() > 0 {
        let percent = (reader.page_index() + 1) * 100 / reader.pages_known();
        session.update_progress(u8::try_from(percent.min(100)).unwrap_or(100));
    }
}

/// Long work that a message on screen announces.
enum Work {
    /// Lay out the book again after the settings changed, and open it on the same place.
    Reopen(paperust_formats::BookSource),
    /// Find the place in a book being opened, which can mean laying out much of it.
    Open(Box<Reader>, Opening),
    /// Lay out the whole book and show the "Go to" screen, whose percents need all the pages.
    LayOut(Box<Reader>),
}

/// Why a book is being opened, which decides what follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opening {
    /// Chosen to read; from the home screen, an error returns there.
    Book { from_home: bool },
    /// The last book, at start.
    Start,
    /// Again, after the settings changed.
    Settings,
}

impl Work {
    /// Title and hint of the screen shown while the work goes on.
    fn texts(&self) -> (Text, Text) {
        match self {
            Work::Reopen(_) | Work::Open(_, Opening::Settings) => (Text::ApplyingSettings, Text::LayingOutAgain),
            Work::Open(..) => (Text::OpeningBook, Text::FindingThePlace),
            Work::LayOut(_) => (Text::GoTo, Text::LayingOutToEnd),
        }
    }

    /// How far the work got, as parts of a whole.
    fn progress(&self) -> (u64, u64) {
        match self {
            Work::Reopen(_) => (0, 1),
            Work::Open(reader, _) | Work::LayOut(reader) => reader.layout_progress(),
        }
    }
}

/// Least progress, in thousandths, worth showing on the panel during long work: each refresh
/// costs time of its own.
const PROGRESS_STEP: u64 = 50;
/// Most batches of layout between two refreshes of the progress bar.
const PROGRESS_BATCHES: usize = 64;

/// The book on the home screen: the last one read.
struct HomeBook {
    source: paperust_formats::BookSource,
    title: String,
    author: String,
    /// Size and change time of the book file the title and author were read from.
    stamp: Option<(u64, std::time::SystemTime)>,
    /// The thumbnail of its cover, if it has one.
    thumbnail: Option<PathBuf>,
}

/// Name at the top of the home screen.
const BRAND: &str = "Paperust";

/// A screen of its own behind a row of the settings.
#[derive(Debug)]
enum Page {
    /// The saved Wi-Fi networks.
    Networks(crate::networks::Networks),
    CalibrePassword(crate::calibre_password::PasswordScreen),
    FirmwareUpdate(crate::firmware_update::UpdateScreen),
}

impl Page {
    fn handle(&mut self, event: InputEvent, language: crate::strings::Language) -> crate::networks::Outcome {
        match self {
            Page::Networks(networks) => networks.handle(event, language),
            Page::CalibrePassword(screen) => screen.handle(event, language),
            Page::FirmwareUpdate(screen) => screen.handle(event),
        }
    }

    fn tap(
        &mut self,
        renderer: &Renderer,
        x: i32,
        y: i32,
        language: crate::strings::Language,
    ) -> crate::networks::Outcome {
        match self {
            Page::Networks(networks) => networks.tap(renderer, x, y, language),
            Page::CalibrePassword(screen) => screen.tap(renderer, x, y, language),
            Page::FirmwareUpdate(screen) => screen.tap(),
        }
    }

    fn back(&mut self, language: crate::strings::Language) -> crate::networks::Outcome {
        match self {
            Page::Networks(networks) => networks.back(language),
            Page::CalibrePassword(screen) => screen.back(),
            Page::FirmwareUpdate(screen) => screen.back(),
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, language: crate::strings::Language) {
        match self {
            Page::Networks(networks) => networks.draw(renderer, language),
            Page::CalibrePassword(screen) => screen.draw(renderer, language),
            Page::FirmwareUpdate(screen) => screen.draw(renderer, language),
        }
    }

    /// The row of the settings that opened it.
    fn row(&self, settings: &Settings) -> usize {
        match self {
            Page::Networks(_) => settings_wifi_row(settings),
            Page::CalibrePassword(_) => settings_calibre_row(settings),
            Page::FirmwareUpdate(_) => settings_update_row(settings),
        }
    }
}

enum State {
    /// The home screen.
    Home,
    Browser,
    Reader(Box<Reader>),
    /// The menu of the open book: continue, library, settings, table of contents.
    BookMenu(Box<Reader>, ListState),
    /// The reading settings being edited, from a book or from home; they apply when the
    /// screen is left.
    Settings(Option<Box<Reader>>, ListState, Settings),
    /// A screen opened from a row of the settings, which it returns to as they were.
    Page(Box<Page>, Option<Box<Reader>>, Settings),
    /// The place in the book to go to, in percent of its pages.
    GoTo(Box<Reader>, ListState),
    /// The reading statistics of the open book.
    Statistics(Box<Reader>, ListState),
    /// The list of applications, from home.
    Apps(ListState),
    /// An application on the screen; the number is its row in the list.
    App(Box<dyn crate::apps::MiniApp>, usize),
    /// Joining a network for a service: from the list of applications, or the time sync from
    /// the settings, which it returns to as they were.
    Transfer(Box<Transfer>, Option<Box<Reader>>, Option<Settings>),
    /// A message on screen announces long work; [`Shell::settle`] does it.
    Working(Work),
    /// An error message; any button returns to the browser, or home if the book was opened
    /// there.
    Message {
        home: bool,
    },
    /// Whether to erase the PapyriX files imported at the first start, with "Yes" or "No"
    /// selected; the answer goes on with the start.
    ImportQuestion {
        yes: bool,
    },
}

pub struct Shell {
    /// The card, with the reader's data folder on it.
    storage: Rc<dyn Storage>,
    /// Random bytes of the platform, for the hotspot password and the access codes.
    random: crate::secrets::Random,
    /// The largest block the platform's allocator can give now; `None` where a shortage is not
    /// a concern (a PC, PSRAM).
    largest_free_block: Option<Box<dyn Fn() -> usize>>,
    /// The limits of the board's memory profile.
    limits: Limits,
    sd_root: PathBuf,
    data_root: PathBuf,
    last_book: LastBook,
    recent: RecentBooks,
    stats: stats::Store,
    /// Time read in the open book.
    session: Session,
    /// The platform's clock at the event being handled, in milliseconds.
    now_ms: u64,
    /// The platform's clock at the last input or background work, for the auto-sleep
    /// (`lastActivityMs_` of C++).
    active_ms: u64,
    /// [`Shell::idle`] did work since [`Shell::idle_sleep`] last looked.
    worked: bool,
    /// A book is being opened from the home screen: an error about it returns there.
    home_opening: bool,
    settings: Settings,
    /// The reader font family from the card by name: in the renderer, or `None` if it did not
    /// load, so that it is not read again until the settings screen lists the fonts.
    card_font: Option<(String, Option<ReaderFont>)>,
    /// Families on the card, listed when the settings screen opens.
    fonts_available: Vec<String>,
    /// Folders at the top of the card, listed when the settings screen opens.
    folders_available: Vec<String>,
    footer: String,
    /// Battery charge from the platform: `None` without a gauge, `Some(None)` while unknown.
    battery: Option<Option<u16>>,
    /// UTC seconds of the platform's clock, `None` without one, and whether external power is
    /// connected: with both, the clock shows instead of the sleep screen.
    wall_clock: Option<i64>,
    external_power: bool,
    /// The clock is on the screen, showing this minute (UTC seconds / 60); the device stays awake.
    standby: Option<i64>,
    browser: Browser,
    /// The book of the home screen, read when it is entered.
    home: Option<HomeBook>,
    /// The book whose thumbnail was last made or looked for in idle time.
    thumbnail_tried: Option<paperust_formats::BookSource>,
    /// Size of the screen in portrait, which bounds the cover.
    screen: (i32, i32),
    state: State,
    turns: u32,
    /// The framebuffer holds the black-and-white frame of the open page, as drawn last.
    bw_drawn: bool,
    /// The board has a touch screen: games show their touch arrows.
    has_touch: bool,
    /// The board has a front light: its settings show, and so do its rows in the book menu.
    has_front_light: bool,
    /// The platform's clock at the last input (`lastUserActivityMs_` of C++), for the light
    /// timer.
    input_ms: u64,
    /// The light timer ran out: the light is off until the next input.
    light_timed_out: bool,
    /// [`Action::Sleep`] was given: the light is off until [`Shell::start`].
    sleeping: bool,
    /// A request to the radio, for [`Shell::take_net_request`].
    net_request: Option<NetRequest>,
    /// Calibre changed the books folder since the library was last listed: it is listed
    /// again when shown, once however many books came.
    library_stale: bool,
    /// The password Calibre asks for, read at start and kept in step with its page.
    calibre_password: crate::CalibrePassword,
    /// The firmware image to update from, for [`Shell::take_firmware_update`].
    firmware_request: Option<PathBuf>,
    /// The clock drawn for the sleep last asked for, on battery: see [`Shell::sleep_clock`].
    sleep_clock: Option<crate::ClockFrame>,
    /// The question about the imported PapyriX files was answered since `new`: it is not asked
    /// again, even when its list could not be removed from the card.
    import_answered: bool,
}

impl Shell {
    /// `sd_root` is the mount point of the SD card in `storage`, through which the shell reaches
    /// every file it reads or writes; working files go to [`crate::DATA_DIR`] on it.
    pub fn new(storage: Rc<dyn Storage>, sd_root: impl Into<PathBuf>, footer: impl Into<String>) -> Self {
        let sd_root = sd_root.into();
        crate::migrate_old_data(&*storage, &sd_root);
        crate::import::import(&storage, &sd_root);
        let data_root = sd_root.join(crate::DATA_DIR);
        let settings = Settings::load(&*storage, &data_root);
        let calibre_password = crate::CalibrePassword::load(&*storage, &data_root);
        let library = library_root(&*storage, &sd_root, &settings);
        Self {
            last_book: LastBook::new(Rc::clone(&storage), &data_root, &sd_root),
            browser: Browser::with_library(Rc::clone(&storage), &sd_root, &library, &data_root),
            settings,
            recent: RecentBooks::new(Rc::clone(&storage), &data_root, &sd_root),
            stats: stats::Store::new(Rc::clone(&storage), &data_root, &sd_root),
            storage,
            session: Session::default(),
            now_ms: 0,
            active_ms: 0,
            worked: false,
            home_opening: false,
            card_font: None,
            fonts_available: Vec::new(),
            folders_available: Vec::new(),
            sd_root,
            data_root,
            footer: footer.into(),
            battery: None,
            wall_clock: None,
            external_power: false,
            standby: None,
            home: None,
            thumbnail_tried: None,
            screen: (480, 800),
            state: State::Home,
            turns: 0,
            bw_drawn: false,
            has_touch: false,
            has_front_light: false,
            random: Box::new(crate::secrets::system_random),
            largest_free_block: None,
            limits: Profile::Full.limits(),
            input_ms: 0,
            light_timed_out: false,
            sleeping: false,
            net_request: None,
            library_stale: false,
            calibre_password,
            firmware_request: None,
            sleep_clock: None,
            import_answered: false,
        }
    }

    /// Tells whether the board has a touch screen.
    /// Gives the source of random bytes for the secrets the reader shows: the hotspot password
    /// and the access code of the web server. Without one they come from the standard library's
    /// hasher, keyed from the system's generator (`secrets::system_random`).
    pub fn set_random(&mut self, source: impl FnMut(&mut [u8]) + 'static) {
        self.random = Box::new(source);
    }

    /// Gives the memory profile of the board, whose [`Limits`] the shell keeps to; without it,
    /// [`Profile::Full`].
    pub fn set_profile(&mut self, profile: Profile) {
        self.limits = profile.limits();
    }

    /// Gives the size of the largest block the allocator can give now, which the custom sleep
    /// image needs before it is converted ([`Limits::sleep_image_block`]). Without it the
    /// conversion is never held back for memory.
    pub fn set_largest_free_block(&mut self, probe: impl Fn() -> usize + 'static) {
        self.largest_free_block = Some(Box::new(probe));
    }

    /// The hotspot password kept on the card, if there is one.
    pub fn stored_hotspot_password(&self) -> Option<String> {
        crate::secrets::load_hotspot_password(&*self.storage, &self.data_root)
    }

    /// The password of the hotspot, made once and kept on the card; `None` when it cannot be
    /// kept (the platform then does not start the hotspot). The platform asks for it with the
    /// radio on, if [`Self::stored_hotspot_password`] has none, so that a new one is random.
    pub fn hotspot_password(&mut self) -> Option<String> {
        crate::secrets::hotspot_password(&*self.storage, &self.data_root, &mut *self.random).ok()
    }

    /// The access code the web server requires while the file transfer screen serves; made
    /// anew for every visit of the screen, when its link comes up.
    pub fn web_access_code(&self) -> Option<&str> {
        match &self.state {
            State::Transfer(transfer, ..) if transfer.service() == Some(Service::Web) => {
                Some(transfer.access_code()).filter(|code| !code.is_empty())
            }
            _ => None,
        }
    }

    pub fn set_touch_screen(&mut self, present: bool) {
        self.has_touch = present;
    }

    /// Tells whether the board has a front light.
    pub fn set_front_light(&mut self, present: bool) {
        self.has_front_light = present;
    }

    /// The level the platform should give the front light now, as `FrontLight` of C++ drives
    /// it: the brightness and warmth of the settings (those being edited, so that a change
    /// shows at once), off after the light timer until the next input, while the clock shows
    /// asleep on external power (`ClockStandby` shuts the light down), and from
    /// [`Action::Sleep`] on. The platform asks after every call it makes and before carrying
    /// out the action, so that the light is off before the device sleeps.
    pub fn front_light(&self) -> crate::Light {
        let settings = self.light_settings();
        let off = !self.has_front_light || self.light_timed_out || self.sleeping || self.standby.is_some();
        crate::Light {
            brightness: if off { 0 } else { settings.brightness() },
            warmth: settings.warmth(),
            // The clock goes off at once (`shutdown(false)` in `ClockStandby`).
            smooth: settings.smooth_light() && self.standby.is_none(),
        }
    }

    /// Whether the platform shows the frame inverted, white on black: the dark theme of the
    /// settings (those being edited, so that a change shows at once). The sleep screen and the
    /// clock asleep keep their colours: a cover or a picture is not shown as a negative, and the
    /// clock of a timer wake is drawn on the sleep screen's frame. A grayscale frame
    /// ([`Action::RefreshGray`]) is then shown black and white: the gray waveforms only lighten
    /// black.
    pub fn inverted(&self) -> bool {
        self.light_settings().dark() && !self.sleeping && self.standby.is_none()
    }

    /// The settings the light and the theme follow: those being edited, so that a change shows
    /// at once.
    fn light_settings(&self) -> &Settings {
        match &self.state {
            State::Settings(_, _, edited) | State::Page(_, _, edited) => edited,
            State::Transfer(_, _, Some(edited)) => edited,
            _ => &self.settings,
        }
    }

    fn app_context(&self) -> crate::apps::Context<'_> {
        crate::apps::Context {
            storage: &*self.storage,
            data_root: &self.data_root,
            language: self.settings.language(),
            has_touch: self.has_touch,
        }
    }

    /// Takes a step: what the platform tells the shell, or asks it to go on with. Returns what
    /// the platform must do, in order: the request to the radio the step made, the frame it
    /// drew, the firmware update it asked for.
    pub fn step(&mut self, renderer: &mut Renderer, step: crate::Step) -> Vec<crate::Effect> {
        use crate::{Effect, Step};
        let action = match step {
            Step::Start { now_ms } => self.start(renderer, now_ms),
            Step::Input { event, now_ms } => self.handle(renderer, event, now_ms),
            Step::Settle => self.settle(renderer),
            Step::Tick => self.tick(renderer),
            Step::IdleSleep { now_ms } => self.idle_sleep(renderer, now_ms),
            Step::Net(event) => self.net_event(renderer, event),
            Step::FirmwareProgress { done, total } => self.firmware_progress(renderer, done, total),
            Step::FirmwareFinished(result) => self.firmware_finished(renderer, result),
            Step::FirmwareNotice => self.draw_firmware_notice(renderer),
            Step::FirmwareFileKept => self.draw_firmware_file_kept(renderer),
        };
        let mut effects = Vec::new();
        if let Some(request) = self.take_net_request() {
            effects.push(Effect::Radio(request));
        }
        if action != Action::None {
            effects.push(Effect::Show(action));
        }
        if let Some(file) = self.take_firmware_update() {
            effects.push(Effect::Update(file));
        }
        effects
    }

    /// Draws the first screen, also after waking from sleep: the book that was open, on its
    /// page, or the home screen.
    pub(crate) fn start(&mut self, renderer: &mut Renderer, now_ms: u64) -> Action {
        self.now_ms = now_ms;
        self.active_ms = now_ms;
        self.input_ms = now_ms;
        self.light_timed_out = false;
        self.sleeping = false;
        self.sleep_clock = None;
        let (width, height) = (renderer.framebuffer().width().into(), renderer.framebuffer().height().into());
        self.screen = (i32::min(width, height), i32::max(width, height));
        // The question about the imported PapyriX files comes before anything else, until it is
        // answered.
        if matches!(self.state, State::Home)
            && !self.import_answered
            && !crate::import::pending(&*self.storage, &self.data_root).is_empty()
        {
            self.state = State::ImportQuestion { yes: false };
        }
        if matches!(self.state, State::Home) {
            if let Some(source) = self.last_book.load() {
                match self.begin_reader(&source, renderer) {
                    Ok(reader) if reader.is_opening() => {
                        return self.show_work(renderer, Work::Open(Box::new(reader), Opening::Start));
                    }
                    Ok(mut reader) => match reader.open_step() {
                        Ok(_) => self.state = State::Reader(Box::new(reader)),
                        Err(_) => self.last_book.clear(),
                    },
                    // A book that no longer opens is forgotten; home shows instead.
                    Err(_) => self.last_book.clear(),
                }
            }
            if matches!(self.state, State::Home) {
                self.load_home();
            }
        }
        // Waking on a book left open: a new session.
        if let State::Reader(reader)
        | State::BookMenu(reader, _)
        | State::Settings(Some(reader), ..)
        | State::Page(_, Some(reader), _)
        | State::Transfer(_, Some(reader), _)
        | State::GoTo(reader, _)
        | State::Statistics(reader, _) = &self.state
            && !self.session.is_active()
        {
            self.session.begin(reader.source(), now_ms);
        }
        self.redraw(renderer, RefreshMode::Full)
    }

    /// Uses time without input: lays out more of the open book. Returns whether calling again
    /// would do more work; the platform may rest when it does not.
    pub fn idle(&mut self) -> bool {
        let source = match &mut self.state {
            State::Reader(reader)
            | State::BookMenu(reader, _)
            | State::Settings(Some(reader), ..)
            | State::Page(_, Some(reader), _)
            | State::Transfer(_, Some(reader), _)
            | State::GoTo(reader, _)
            | State::Statistics(reader, _) => {
                if reader.idle().unwrap_or(false) {
                    // Laying out keeps the device awake, as indexing does in C++.
                    self.worked = true;
                    return true;
                }
                reader.source().clone()
            }
            _ => return false,
        };
        // With the layout done, the thumbnail for the home screen, once per opened book, as
        // `ReaderState` makes it in idle time.
        if self.thumbnail_tried.as_ref() != Some(&source) {
            let (max_width, max_height) = self.screen;
            let request = paperust_formats::cover::CoverRequest { max_width, max_height };
            let dir = book_dir(&self.data_root, &source);
            let _ = paperust_formats::cover::book_thumbnail(&source, &dir, request, &mut || false);
            self.thumbnail_tried = Some(source);
        }
        false
    }

    fn redraw(&mut self, renderer: &mut Renderer, mode: RefreshMode) -> Action {
        self.bw_drawn = false;
        if self.library_stale && matches!(self.state, State::Browser) {
            self.library_changed();
        }
        // The page of a book turns with the reading orientation; lists stay in portrait. Touch
        // points are mapped with the orientation of the screen drawn last.
        let orientation = match self.state {
            State::Reader(_) => self.settings.orientation(),
            _ => Orientation::Portrait,
        };
        renderer.set_orientation(orientation);
        let language = self.settings.language();
        let t = |text: Text| text.get(language);
        let battery = self.battery;
        let mut mode = mode;
        let context = crate::apps::Context {
            storage: &*self.storage,
            data_root: &self.data_root,
            language,
            has_touch: self.has_touch,
        };
        let drawn = match &mut self.state {
            State::Home => {
                self.draw_home(renderer);
                Ok(())
            }
            State::Browser => {
                self.browser.draw(renderer, &self.footer, language);
                Ok(())
            }
            State::Reader(reader) => {
                reader.battery = battery;
                reader.draw(renderer)
            }
            State::BookMenu(reader, list) => {
                let mut rows = vec![
                    Row::with_note(t(Text::ContinueReading), format!("{}", reader.page_index() + 1)),
                    Row::new(t(Text::Library)),
                    Row::new(t(Text::Settings)),
                    Row::new(t(Text::GoToRow)),
                    Row::new(t(Text::Statistics)),
                ];
                if self.has_front_light {
                    for row in 0..MENU_LIGHT_ROWS {
                        let (label, value) = self.settings.light_row(row, language);
                        rows.push(Row::with_note(label, value));
                    }
                }
                rows.push(Row::new(if reader.bookmark_here().is_some() {
                    t(Text::RemoveBookmark)
                } else if reader.bookmarks_full() {
                    t(Text::BookmarksFull)
                } else {
                    t(Text::AddBookmark)
                }));
                rows.extend(reader.bookmarks().iter().map(|bookmark| {
                    // A page counted in another layout is only known once the bookmark is used.
                    let page = if bookmark.exact { format!("{}", bookmark.page + 1) } else { String::new() };
                    Row::with_note(format!("* {}", bookmark.label), page)
                }));
                rows.extend(reader.sections().iter().enumerate().map(|(index, section)| {
                    let title = if section.title.is_empty() {
                        format!("{} {}", t(Text::Section), index + 1)
                    } else {
                        section.title.clone()
                    };
                    Row::with_note(title, format!("{}", section.page + 1))
                }));
                let footer = if reader.is_complete() {
                    t(Text::HintOpen).to_string()
                } else {
                    format!("{}    {}", t(Text::HintOpen), t(Text::ChaptersStillFound))
                };
                list.draw(renderer, &reader.source().name(), &rows, "", &footer);
                Ok(())
            }
            State::Settings(from_book, list, edited) => {
                let changed = *edited != self.settings;
                // In the language being chosen, so that the choice shows at once.
                let language = edited.language();
                let t = |text: Text| text.get(language);
                let apply = if from_book.is_some() { Text::ApplyAndReturn } else { Text::ApplyAndReturnHome };
                let mut rows = vec![Row::new(t(if changed { apply } else { Text::Back }))];
                rows.extend((0..edited.len()).map(|index| {
                    let (label, value) = edited.row(index, language);
                    Row::with_note(label, value)
                }));
                let (label, value) = edited.font_row(language);
                rows.push(Row::with_note(label, value));
                let (label, value) = edited.books_row();
                rows.push(Row::with_note(t(label), value));
                let (label, value) = edited.time_zone_row();
                rows.push(Row::with_note(t(label), value));
                rows.push(Row::new(t(Text::SyncTime)));
                let saved = crate::wifi::saved_count(Rc::clone(&self.storage), &self.data_root);
                rows.push(Row::with_note(t(Text::WifiNetworks), format!("{saved}")));
                let calibre = if self.calibre_password.is_set() { Text::PasswordSet } else { Text::PasswordNotSet };
                rows.push(Row::with_note(t(Text::CalibrePassword), t(calibre)));
                rows.push(Row::new(t(Text::FirmwareUpdate)));
                if self.has_front_light {
                    for row in 0..crate::settings::LIGHT_ROWS {
                        let (label, value) = edited.light_row(row, language);
                        rows.push(Row::with_note(label, value));
                    }
                }
                list.draw(renderer, t(Text::ReadingSettings), &rows, "", t(Text::HintChange));
                Ok(())
            }
            State::Page(page, _, edited) => {
                page.draw(renderer, edited.language());
                Ok(())
            }
            State::GoTo(reader, list) => {
                let rows: Vec<Row> = (0..GO_TO_ROWS)
                    .map(|row| {
                        let percent = row * GO_TO_STEP_PERCENT;
                        Row::with_note(format!("{percent} %"), format!("{}", reader.page_at_percent(percent) + 1))
                    })
                    .collect();
                list.draw(renderer, t(Text::GoTo), &rows, "", t(Text::HintGo));
                Ok(())
            }
            State::Statistics(reader, list) => {
                let live = self.session.snapshot(self.now_ms);
                let record = self.stats.find(reader.source()).unwrap_or_default().with_live(&live);
                let units = [t(Text::SecondsUnit), t(Text::MinutesUnit), t(Text::HoursUnit)];
                let rows = [
                    Row::new(t(Text::Back)),
                    Row::with_note(
                        t(Text::Progress),
                        record.progress.map_or_else(|| "—".to_string(), |percent| format!("{percent}%")),
                    ),
                    Row::with_note(
                        t(Text::TimeRead),
                        stats::format_duration(record.seconds, units, language == crate::strings::Language::Russian),
                    ),
                    Row::with_note(t(Text::Sessions), format!("{}", record.sessions)),
                    Row::with_note(t(Text::PagesTurned), format!("{}", record.pages)),
                ];
                list.draw(renderer, &reader.source().name(), &rows, "", t(Text::HintReturn));
                Ok(())
            }
            State::Apps(list) => {
                let mut rows = vec![Row::new(t(Text::Back))];
                rows.extend(crate::apps::APPS.iter().map(|name| Row::new(*name)));
                rows.push(Row::new(t(Text::FileTransfer)));
                rows.push(Row::new(t(Text::CalibreSync)));
                rows.push(Row::new(t(Text::LocalSend)));
                rows.push(Row::new(t(Text::Printer)));
                list.draw(renderer, t(Text::Apps), &rows, "", t(Text::HintOpen));
                Ok(())
            }
            State::App(app, _) => {
                // The application chooses the refresh: full when it opens, fast for moves.
                let wanted = app.draw(renderer, &context);
                if wanted == RefreshMode::Full {
                    mode = wanted;
                }
                Ok(())
            }
            State::Transfer(transfer, _, edited) => {
                transfer.draw(renderer, edited.as_ref().unwrap_or(&self.settings).language());
                Ok(())
            }
            State::ImportQuestion { yes } => {
                renderer.clear_screen(paperust_platform::Color::White);
                paperust_ui::draw_dialog(
                    renderer,
                    &paperust_ui::Theme::light(),
                    t(Text::ImportedFromPapyrix),
                    t(Text::ErasePapyrixFiles),
                    if *yes { 0 } else { 1 },
                    t(Text::Yes),
                    t(Text::No),
                );
                Ok(())
            }
            State::Message { .. } | State::Working(_) => Ok(()),
        };
        match drawn {
            Ok(()) => match &self.state {
                State::Reader(reader) if self.settings.text_smoothing() && reader.font_is_antialiased() => {
                    // The framebuffer holds the black-and-white plane the panel asks for first.
                    self.bw_drawn = true;
                    Action::RefreshGray { mode, pictures: reader.page_has_pictures() }
                }
                _ => Action::Refresh(mode),
            },
            Err(message) => self.show_error(renderer, &message),
        }
    }

    /// The reader font of the settings: the family from the card chosen for the font size, put
    /// into the renderer, or the built-in font when there is none or it does not load.
    fn reader_font(&mut self, renderer: &mut Renderer) -> ReaderFont {
        // Called only with no book open: no reader draws with the family being replaced, and
        // the old and the new one are never in memory together.
        let name = self.settings.font_family().to_string();
        if self.card_font.as_ref().is_some_and(|(loaded, _)| *loaded != name) {
            // The family no longer chosen leaves memory.
            self.card_font = None;
            renderer.remove_font(CARD_READER_FONT);
        }
        if !name.is_empty() {
            if self.card_font.is_none() {
                let font = fonts::load(&*self.storage, &self.data_root, &name).ok().map(|loaded| {
                    let font = ReaderFont { id: CARD_READER_FONT, key: loaded.key, family: loaded.family };
                    renderer.insert_font(CARD_READER_FONT, font.family.clone());
                    font
                });
                self.card_font = Some((name, font));
            }
            if let Some((_, Some(font))) = &self.card_font {
                return font.clone();
            }
        }
        let id = self.settings.font_id();
        let family = paperust_builtin_fonts::families()
            .iter()
            .find(|(builtin, _)| *builtin == id)
            .map(|(_, family)| family.clone())
            .unwrap_or_else(|| paperust_builtin_fonts::families()[0].1.clone());
        ReaderFont { id, key: String::new(), family }
    }

    /// Starts opening a book; the rest is [`Reader::open_step`].
    fn begin_reader(
        &mut self,
        source: &paperust_formats::BookSource,
        renderer: &mut Renderer,
    ) -> Result<Reader, String> {
        let font = self.reader_font(renderer);
        Reader::begin(Rc::clone(&self.storage), source, &self.data_root, renderer, &self.settings, &font)
    }

    /// Shows the screen of long work, which [`Shell::settle`] then does.
    fn show_work(&mut self, renderer: &mut Renderer, work: Work) -> Action {
        let (title, hint) = work.texts();
        let language = self.settings.language();
        draw_working(renderer, title.get(language), hint.get(language), work.progress());
        self.state = State::Working(work);
        Action::Refresh(RefreshMode::Fast)
    }

    /// Puts the book first in the recent list, with the page it is on.
    fn record_recent(&self, reader: &Reader) {
        let total = if reader.is_complete() { reader.pages_known() } else { 0 };
        let book = RecentBook {
            source: reader.source().clone(),
            title: reader.source().name(),
            page: reader.page_index() + 1,
            total,
        };
        let _ = self.recent.record(book);
    }

    /// Ends the reading session of the open book and saves what was read.
    fn end_session(&mut self, reader: Option<&Reader>) {
        if let Some(reader) = reader {
            note_progress(&mut self.session, reader);
        }
        if let Some((book, session)) = self.session.end(self.now_ms) {
            let _ = self.stats.record(&book, &session);
        }
    }

    fn show_error(&mut self, renderer: &mut Renderer, message: &str) -> Action {
        self.end_session(None);
        draw_message(renderer, Text::CannotRead.get(self.settings.language()), message);
        self.state = State::Message { home: self.home_opening };
        Action::Refresh(RefreshMode::Half)
    }

    /// Leaves an error message: home if the book was opened there, otherwise the browser.
    fn leave_message(&mut self, renderer: &mut Renderer) -> Action {
        if matches!(self.state, State::Message { home: true }) {
            return self.go_home(renderer);
        }
        self.state = State::Browser;
        self.redraw(renderer, RefreshMode::Half)
    }

    fn open_selected(&mut self, renderer: &mut Renderer) -> Action {
        match self.browser.open_selected() {
            Opened::Nothing => Action::None,
            Opened::Folder => self.redraw(renderer, RefreshMode::Fast),
            Opened::Failed(message) => self.show_error(renderer, &message),
            Opened::Book(source) => self.open_book(renderer, source),
        }
    }

    /// Opens a book chosen in the library or at home.
    fn open_book(&mut self, renderer: &mut Renderer, source: paperust_formats::BookSource) -> Action {
        match self.begin_reader(&source, renderer) {
            Ok(reader) if reader.is_opening() => {
                let opening = Opening::Book { from_home: self.home_opening };
                self.show_work(renderer, Work::Open(Box::new(reader), opening))
            }
            Ok(reader) => {
                let opening = Opening::Book { from_home: self.home_opening };
                self.finish_opening(renderer, Box::new(reader), opening)
            }
            Err(message) => self.not_opened(renderer, &source, &message),
        }
    }

    /// A book that does not open is not offered again among the recent ones.
    fn not_opened(&mut self, renderer: &mut Renderer, source: &paperust_formats::BookSource, message: &str) -> Action {
        let _ = self.recent.forget(source);
        self.browser.refresh();
        self.show_error(renderer, message)
    }

    /// Ends the work of opening a book and shows its page.
    fn finish_opening(&mut self, renderer: &mut Renderer, mut reader: Box<Reader>, opening: Opening) -> Action {
        let opened = loop {
            match reader.open_step() {
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(message) => break Err(message),
            }
        };
        match opened {
            Ok(()) => self.opened(renderer, reader, opening),
            Err(message) => self.failed_opening(renderer, &reader, opening, &message),
        }
    }

    /// A book that did not open.
    fn failed_opening(&mut self, renderer: &mut Renderer, reader: &Reader, opening: Opening, message: &str) -> Action {
        match opening {
            Opening::Book { from_home } => {
                let source = reader.source().clone();
                self.home_opening = from_home;
                let action = self.not_opened(renderer, &source, message);
                self.home_opening = false;
                action
            }
            // A book that no longer opens is forgotten; home shows instead.
            Opening::Start => {
                self.last_book.clear();
                self.load_home();
                self.state = State::Home;
                self.redraw(renderer, RefreshMode::Full)
            }
            Opening::Settings => self.show_error(renderer, message),
        }
    }

    /// Shows the page of a book that opened.
    fn opened(&mut self, renderer: &mut Renderer, reader: Box<Reader>, opening: Opening) -> Action {
        let mut mode = RefreshMode::Half;
        match opening {
            Opening::Book { .. } => {
                // Remember the book first, so that even a power loss returns to it.
                let _ = self.last_book.save(reader.source());
                self.record_recent(&reader);
                self.session.begin(reader.source(), self.now_ms);
                self.turns = 0;
            }
            Opening::Start => {
                if !self.session.is_active() {
                    self.session.begin(reader.source(), self.now_ms);
                }
                // As every start: a clean panel.
                mode = RefreshMode::Full;
            }
            Opening::Settings => reader.save_position(),
        }
        self.state = State::Reader(reader);
        self.redraw(renderer, mode)
    }

    /// Turns the page, or with `chapter` jumps to the neighbouring chapter.
    fn turn_page(&mut self, renderer: &mut Renderer, forward: bool, chapter: bool) -> Action {
        let State::Reader(reader) = &mut self.state else { return Action::None };
        let moved = if chapter { reader.jump_chapter(forward) } else { reader.turn(forward) };
        match moved {
            Ok(false) => Action::None,
            Ok(true) => {
                self.session.on_activity(self.now_ms, !chapter);
                note_progress(&mut self.session, reader);
                self.turns += 1;
                // Saved on every turn, so that even a power loss keeps the place.
                reader.save_position();
                // A chapter start is a new scene: clean the panel.
                let clean = chapter || self.turns.is_multiple_of(TURNS_PER_CLEAN_REFRESH);
                let action = self.redraw(renderer, if clean { RefreshMode::Half } else { RefreshMode::Fast });
                if let Action::RefreshGray { pictures: true, .. } = action {
                    // Shown in two fast steps whatever the mode, a page with pictures does not
                    // count towards the clean refresh, as in the C++ firmware.
                    self.turns -= 1;
                }
                action
            }
            Err(message) => self.show_error(renderer, &message),
        }
    }

    /// Acts on an input event; `now_ms` is the platform's clock, in milliseconds from any
    /// start, which times the reading.
    pub(crate) fn handle(&mut self, renderer: &mut Renderer, event: InputEvent, now_ms: u64) -> Action {
        self.now_ms = now_ms;
        self.active_ms = now_ms;
        self.input_ms = now_ms;
        // Any input brings the light back (`FrontLight::update`).
        self.light_timed_out = false;
        // A long handling (a library scan) counts to its end: the next look of the auto-sleep
        // takes its own clock.
        self.worked = true;
        if self.standby.is_some() {
            // Only holding Power wakes, as from sleep.
            if event != InputEvent::LongPress(Button::Power) {
                return Action::None;
            }
            self.standby = None;
            return self.start(renderer, now_ms);
        }
        if event == InputEvent::LongPress(Button::Power) {
            return self.go_to_sleep(renderer);
        }
        match event {
            InputEvent::Tap { x, y } => {
                return match renderer.from_panel(i32::from(x), i32::from(y)) {
                    Some((x, y)) => self.tap(renderer, x, y),
                    None => Action::None,
                };
            }
            InputEvent::Swipe { from, to } => {
                let from = renderer.from_panel(i32::from(from.0), i32::from(from.1));
                let to = renderer.from_panel(i32::from(to.0), i32::from(to.1));
                return match from.zip(to) {
                    // An application gets where the swipe started, as in C++.
                    Some((from, to)) if matches!(self.state, State::App(..)) => {
                        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                        let direction = match (dx.abs() > dy.abs(), dx < 0, dy < 0) {
                            (true, true, _) => crate::apps::AppDirection::Left,
                            (true, false, _) => crate::apps::AppDirection::Right,
                            (false, _, true) => crate::apps::AppDirection::Up,
                            (false, _, false) => crate::apps::AppDirection::Down,
                        };
                        self.app_input(renderer, crate::apps::AppInput::Swipe { direction, x: from.0, y: from.1 })
                    }
                    Some((from, to)) => self.swipe(renderer, to.0 - from.0, to.1 - from.1),
                    None => Action::None,
                };
            }
            _ => {}
        }
        if event == (InputEvent::Release { button: Button::Back, long: false }) {
            return self.back(renderer);
        }
        let short_power = event == InputEvent::Release { button: Button::Power, long: false };
        match &mut self.state {
            State::Home => match event {
                _ if short_power => {
                    let hit =
                        if self.home.is_some() { paperust_ui::HomeHit::Read } else { paperust_ui::HomeHit::Browse };
                    self.home_choice(renderer, hit)
                }
                InputEvent::Release { button: Button::Down, long: false } => {
                    self.home_choice(renderer, paperust_ui::HomeHit::Browse)
                }
                InputEvent::Release { button: Button::Up, long: false } => {
                    self.home_choice(renderer, paperust_ui::HomeHit::Settings)
                }
                // Three buttons have no key of their own for Apps: holding Down opens them.
                InputEvent::LongPress(Button::Down) => self.home_choice(renderer, paperust_ui::HomeHit::Apps),
                _ => Action::None,
            },
            // Only presses: the repeats of the Down held on the home screen would move the list.
            State::Apps(list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, APPS_ROWS) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power || event == (InputEvent::Release { button: Button::Confirm, long: false }) => {
                    let row = list.selected;
                    self.choose_app(renderer, row)
                }
                _ => Action::None,
            },
            State::App(..) => {
                let input = match event {
                    InputEvent::Press(Button::Up) => crate::apps::AppInput::Up,
                    InputEvent::Press(Button::Down) => crate::apps::AppInput::Down,
                    InputEvent::Press(Button::Left) => crate::apps::AppInput::Left,
                    InputEvent::Press(Button::Right) => crate::apps::AppInput::Right,
                    _ if short_power || event == (InputEvent::Release { button: Button::Confirm, long: false }) => {
                        crate::apps::AppInput::Center
                    }
                    _ => return Action::None,
                };
                self.app_input(renderer, input)
            }
            State::Browser => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if self.browser.step(button == Button::Down) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => self.open_selected(renderer),
                _ => Action::None,
            },
            // Pages turn on release, so that holding a button can mean something else.
            State::Reader(_) => match event {
                InputEvent::Release { button: Button::Down, long: false } => self.turn_page(renderer, true, false),
                InputEvent::Release { button: Button::Up, long: false } => self.turn_page(renderer, false, false),
                InputEvent::LongPress(Button::Down) => self.turn_page(renderer, true, true),
                InputEvent::LongPress(Button::Up) => self.turn_page(renderer, false, true),
                _ if short_power => self.open_menu_of_book(renderer),
                _ => Action::None,
            },
            State::BookMenu(reader, list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    let rows = first_chapter_row(reader, self.has_front_light) + reader.sections().len();
                    if list.step(button == Button::Down, rows) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => {
                    let selected = list.selected;
                    self.choose_in_book_menu(renderer, selected)
                }
                _ => Action::None,
            },
            State::Settings(_, list, edited) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, settings_rows(edited, self.has_front_light)) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => {
                    let selected = list.selected;
                    self.choose_in_settings(renderer, selected)
                }
                _ => Action::None,
            },
            State::Page(page, _, edited) => {
                let outcome = page.handle(event, edited.language());
                self.after_networks(renderer, outcome)
            }
            State::Transfer(transfer, _, edited) => {
                let language = edited.as_ref().unwrap_or(&self.settings).language();
                let outcome = transfer.handle(event, language);
                self.after_transfer(renderer, outcome)
            }
            State::Statistics(..) => match event {
                _ if short_power => self.leave_statistics(renderer),
                _ => Action::None,
            },
            State::GoTo(_, list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, GO_TO_ROWS) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => {
                    let selected = list.selected;
                    self.choose_in_go_to(renderer, selected)
                }
                _ => Action::None,
            },
            State::ImportQuestion { yes } => match event {
                InputEvent::Press(button @ (Button::Up | Button::Left | Button::Down | Button::Right)) => {
                    *yes = matches!(button, Button::Up | Button::Left);
                    self.redraw(renderer, RefreshMode::Fast)
                }
                _ if short_power || event == (InputEvent::Release { button: Button::Confirm, long: false }) => {
                    let erase = *yes;
                    self.answer_import(renderer, erase)
                }
                _ => Action::None,
            },
            State::Message { .. } => match event {
                InputEvent::Press(Button::Up | Button::Down) => self.leave_message(renderer),
                _ if short_power => self.leave_message(renderer),
                _ => Action::None,
            },
            // The platform settles this state before it reads the next event.
            State::Working(_) => Action::None,
        }
    }

    /// A tap at a point of the screen, in logical coordinates.
    fn tap(&mut self, renderer: &mut Renderer, x: i32, y: i32) -> Action {
        match &mut self.state {
            State::Home => {
                let (width, height) = (renderer.screen_width(), renderer.screen_height());
                let hit = self.home_view(self.settings.language()).hit_test(x, y, width, height);
                self.home_choice(renderer, hit)
            }
            State::Browser => {
                if self.browser.select_at(y) {
                    self.open_selected(renderer)
                } else {
                    Action::None
                }
            }
            State::Reader(_) => {
                let third = renderer.screen_width() / 3;
                if x < third {
                    self.turn_page(renderer, false, false)
                } else if x >= renderer.screen_width() - third {
                    self.turn_page(renderer, true, false)
                } else {
                    self.open_menu_of_book(renderer)
                }
            }
            State::BookMenu(_, list) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose_in_book_menu(renderer, row)
                }
                None => Action::None,
            },
            State::Settings(_, list, _) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose_in_settings(renderer, row)
                }
                None => Action::None,
            },
            State::GoTo(_, list) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose_in_go_to(renderer, row)
                }
                None => Action::None,
            },
            State::Page(page, _, edited) => {
                let outcome = page.tap(renderer, x, y, edited.language());
                self.after_networks(renderer, outcome)
            }
            State::Statistics(..) => self.leave_statistics(renderer),
            State::Apps(list) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose_app(renderer, row)
                }
                None => Action::None,
            },
            State::App(..) => self.app_input(renderer, crate::apps::AppInput::Tap { x, y }),
            State::Transfer(transfer, _, edited) => {
                let language = edited.as_ref().unwrap_or(&self.settings).language();
                let outcome = transfer.tap(renderer, x, y, language);
                self.after_transfer(renderer, outcome)
            }
            State::Message { .. } => self.leave_message(renderer),
            State::ImportQuestion { .. } => {
                let theme = paperust_ui::Theme::light();
                let message = Text::ErasePapyrixFiles.get(self.settings.language());
                let layout = paperust_ui::confirmation_dialog_bounds(renderer, &theme, message);
                match layout.choices.iter().position(|choice| choice.contains(x, y)) {
                    Some(choice) => self.answer_import(renderer, choice == 0),
                    None => Action::None,
                }
            }
            State::Working(_) => Action::None,
        }
    }

    /// The answer to the question about the imported PapyriX files; either answer is final.
    /// The start the question held up goes on: the book left open, or home.
    fn answer_import(&mut self, renderer: &mut Renderer, erase: bool) -> Action {
        crate::import::answer(&*self.storage, &self.sd_root, &self.data_root, erase);
        self.import_answered = true;
        self.state = State::Home;
        self.start(renderer, self.now_ms)
    }

    /// A row of the list of applications: Back goes home, the others start.
    fn choose_app(&mut self, renderer: &mut Renderer, row: usize) -> Action {
        if row == 0 {
            return self.go_home(renderer);
        }
        let service = match row {
            TRANSFER_ROW => Some(Service::Web),
            CALIBRE_ROW => Some(Service::Calibre),
            LOCALSEND_ROW => Some(Service::LocalSend),
            PRINTER_ROW => Some(Service::Printer),
            _ => None,
        };
        if let Some(service) = service {
            self.state = State::Transfer(
                Box::new(Transfer::new(Rc::clone(&self.storage), &self.sd_root, &self.data_root, service)),
                None,
                None,
            );
            return self.redraw(renderer, RefreshMode::Half);
        }
        let seed = self.now_ms;
        match crate::apps::start(row - 1, &self.app_context(), seed) {
            Some(app) => {
                self.state = State::App(app, row);
                self.redraw(renderer, RefreshMode::Full)
            }
            None => Action::None,
        }
    }

    /// Sleep asked for by holding Power or by the auto-sleep. An application saves first; when
    /// it cannot, it asks what to do and the device stays awake (`requestSleep` in C++).
    fn go_to_sleep(&mut self, renderer: &mut Renderer) -> Action {
        let context = crate::apps::Context {
            storage: &*self.storage,
            data_root: &self.data_root,
            language: self.settings.language(),
            has_touch: self.has_touch,
        };
        if let State::App(app, _) = &mut self.state
            && !app.prepare_sleep(&context)
        {
            return self.redraw(renderer, RefreshMode::Fast);
        }
        self.fall_asleep(renderer)
    }

    /// The auto-sleep (`getAutoSleepTimeoutMs` in the loop of C++): after the time of the
    /// settings without input, the device goes to sleep as when Power is held, with the clock
    /// on external power. A joined network or a hotspot up under a service screen, long work
    /// ([`Shell::settle`]), laying out a book in [`Shell::idle`] and input count as activity
    /// up to the first look after them, as they reset the idle timer of C++. The platform
    /// asks with [`crate::Step::IdleSleep`] every pass of its loop, after the input of the
    /// pass, with its clock in milliseconds, then carries out the request to the radio and the
    /// action as after an input event.
    pub(crate) fn idle_sleep(&mut self, renderer: &mut Renderer, now_ms: u64) -> Action {
        if self.standby.is_some() {
            return Action::None;
        }
        // The light timer counts from the last input only, as `userIdleTimeMs` in C++: the
        // radio and long work keep the device awake, not the light on.
        let light = self.light_settings();
        if let Some(timer) = light.light_timer_ms()
            && light.brightness() > 0
            && now_ms.saturating_sub(self.input_ms) >= timer
        {
            self.light_timed_out = true;
        }
        let busy = std::mem::take(&mut self.worked)
            || matches!(self.state, State::Working(_))
            || matches!(&self.state, State::Transfer(transfer, ..) if transfer.link_up());
        if busy {
            self.active_ms = now_ms;
            return Action::None;
        }
        let Some(timeout) = self.settings.auto_sleep_ms() else { return Action::None };
        if now_ms.saturating_sub(self.active_ms) < timeout {
            return Action::None;
        }
        // An application that refused is asked again only after another wait.
        self.active_ms = now_ms;
        self.go_to_sleep(renderer)
    }

    /// Saves the open book and shows the sleep screen.
    fn fall_asleep(&mut self, renderer: &mut Renderer) -> Action {
        // The radio is still up in this step: it goes off only after it, so its memory (the
        // Wi-Fi driver and lwIP on the C3) is not back while the sleep screen is drawn.
        let radio_up = matches!(self.state, State::Transfer(..)) || self.net_request.is_some();
        // The radio goes off before the device sleeps; it wakes in the list of applications.
        if matches!(self.state, State::Transfer(..)) {
            self.leave_transfer();
        }
        let mut state = std::mem::replace(&mut self.state, State::Browser);
        if let State::Reader(reader)
        | State::BookMenu(reader, _)
        | State::Settings(Some(reader), ..)
        | State::Page(_, Some(reader), _)
        | State::Transfer(_, Some(reader), _)
        | State::GoTo(reader, _)
        | State::Statistics(reader, _) = &mut state
        {
            reader.save_position();
            self.end_session(Some(reader));
        }
        let sleeping_book = match &state {
            State::Reader(reader)
            | State::BookMenu(reader, _)
            | State::Settings(Some(reader), ..)
            | State::Page(_, Some(reader), _)
            | State::Transfer(_, Some(reader), _)
            | State::GoTo(reader, _)
            | State::Statistics(reader, _) => Some(reader.source().clone()),
            _ => self.home.as_ref().map(|book| book.source.clone()),
        };
        self.state = state;
        let time = self.wall_clock.filter(|utc| *utc >= paperust_platform::rtc::EARLIEST_VALID_UTC);
        if self.external_power
            && let Some(utc) = time
        {
            self.standby = Some(utc.div_euclid(60));
            self.draw_clock(renderer, utc);
            return Action::Refresh(RefreshMode::Full);
        }
        // On battery in the "Power saving" mode the clock is the sleep screen, and the platform
        // sleeps with a timer for the next minute (`enterStandby`).
        if self.settings.clock_on_battery()
            && let Some(utc) = time
        {
            let frame = self.clock_frame(utc);
            crate::draw_clock_frame(renderer, &frame, false);
            self.sleep_clock = Some(frame);
            self.sleeping = true;
            return Action::Sleep;
        }
        self.sleep_clock = None;
        // The custom image, without one the cover, without one the text.
        let screen = self.settings.sleep_screen();
        let drawn = (screen == SleepScreen::CustomImage && self.draw_sleep_image(renderer, !radio_up))
            || (screen != SleepScreen::Text
                && sleeping_book.is_some_and(|book| self.draw_sleep_cover(renderer, &book)));
        if !drawn {
            let language = self.settings.language();
            draw_message(renderer, Text::Sleeping.get(language), Text::HoldPowerToWake.get(language));
        }
        self.sleeping = true;
        Action::Sleep
    }

    /// Gives an input to the application on the screen.
    fn app_input(&mut self, renderer: &mut Renderer, input: crate::apps::AppInput) -> Action {
        let context = crate::apps::Context {
            storage: &*self.storage,
            data_root: &self.data_root,
            language: self.settings.language(),
            has_touch: self.has_touch,
        };
        let State::App(app, row) = &mut self.state else { return Action::None };
        match app.handle(input, renderer, &context) {
            crate::apps::AppAction::Nothing => Action::None,
            crate::apps::AppAction::Redraw => self.redraw(renderer, RefreshMode::Fast),
            crate::apps::AppAction::Exit => {
                self.state = State::Apps(ListState::at(*row));
                self.redraw(renderer, RefreshMode::Half)
            }
            // Saved (or given up) after sleep was refused: sleep now, as asked.
            crate::apps::AppAction::Sleep => self.fall_asleep(renderer),
        }
    }

    /// Opens the saved Wi-Fi networks from the settings.
    fn open_networks(&mut self, renderer: &mut Renderer) -> Action {
        let networks = crate::networks::Networks::new(Rc::clone(&self.storage), &self.data_root);
        self.open_page(renderer, Page::Networks(networks))
    }

    /// Opens a page from the settings.
    fn open_page(&mut self, renderer: &mut Renderer, page: Page) -> Action {
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Settings(reader, _, edited) => State::Page(Box::new(page), reader, edited),
            other => other,
        };
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Carries out what the networks screen asked for.
    fn after_networks(&mut self, renderer: &mut Renderer, outcome: crate::networks::Outcome) -> Action {
        // Every change of the password and every request of an update passes here, so the
        // page is never left with them unseen, however it is left.
        if let State::Page(page, ..) = &mut self.state {
            match &mut **page {
                Page::CalibrePassword(screen) => self.calibre_password = screen.password().clone(),
                Page::FirmwareUpdate(screen) => {
                    if let Some(file) = screen.take_request() {
                        self.firmware_request = Some(file);
                    }
                }
                Page::Networks(_) => {}
            }
        }
        match outcome {
            crate::networks::Outcome::Nothing => Action::None,
            crate::networks::Outcome::Redraw => self.redraw(renderer, RefreshMode::Fast),
            crate::networks::Outcome::Leave => {
                self.state = match std::mem::replace(&mut self.state, State::Browser) {
                    State::Page(page, reader, edited) => {
                        let row = page.row(&edited);
                        State::Settings(reader, ListState::at(row), edited)
                    }
                    other => other,
                };
                self.redraw(renderer, RefreshMode::Half)
            }
        }
    }

    /// Carries out what the file transfer screen asked for.
    fn after_transfer(&mut self, renderer: &mut Renderer, outcome: crate::transfer::Outcome) -> Action {
        if let State::Transfer(transfer, ..) = &mut self.state
            && let Some(request) = transfer.take_request()
        {
            self.net_request = Some(request);
        }
        match outcome {
            crate::transfer::Outcome::Nothing => Action::None,
            crate::transfer::Outcome::Redraw(mode) => self.redraw(renderer, mode),
            crate::transfer::Outcome::Leave => {
                self.leave_transfer();
                self.redraw(renderer, RefreshMode::Half)
            }
        }
    }

    /// Leaves the file transfer screen for where it was opened, on its row, turning the radio
    /// off.
    fn leave_transfer(&mut self) {
        self.net_request = Some(NetRequest::Stop);
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Transfer(_, reader, Some(edited)) => {
                let row = settings_sync_time_row(&edited);
                State::Settings(reader, ListState::at(row), edited)
            }
            State::Transfer(transfer, ..) => State::Apps(ListState::at(match transfer.purpose() {
                Service::Web | Service::Time => TRANSFER_ROW,
                Service::Calibre => CALIBRE_ROW,
                Service::LocalSend => LOCALSEND_ROW,
                Service::Printer => PRINTER_ROW,
            })),
            other => other,
        };
    }

    /// Opens the time sync from the settings screen: the networks to join for it.
    fn open_time_sync(&mut self, renderer: &mut Renderer) -> Action {
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Settings(reader, _, edited) => {
                let format = crate::transfer::ClockFormat {
                    utc_offset: edited.utc_offset(),
                    use_24h: edited.use_24h(),
                    date_format: edited.date_format(),
                };
                let transfer = Transfer::new(Rc::clone(&self.storage), &self.sd_root, &self.data_root, Service::Time)
                    .with_clock_format(format);
                State::Transfer(Box::new(transfer), reader, Some(edited))
            }
            other => other,
        };
        self.redraw(renderer, RefreshMode::Half)
    }

    /// The request to the radio made since the last call: [`crate::Effect::Radio`] of
    /// [`Shell::step`], which puts it before the step's frame, so that [`NetRequest::Stop`]
    /// comes before [`Action::Sleep`]. A newer request replaces one not taken yet.
    pub(crate) fn take_net_request(&mut self) -> Option<NetRequest> {
        self.net_request.take()
    }

    /// True if a request other than [`NetRequest::Stop`] waits for [`Shell::take_net_request`].
    #[cfg(test)]
    fn wants_radio(&self) -> bool {
        self.net_request.as_ref().is_some_and(|request| !matches!(request, NetRequest::Stop))
    }

    /// News from the radio, for the file transfer screen; ignored elsewhere. Books Calibre
    /// and LocalSend sent show in the library, and those Calibre deleted leave the recent
    /// list, wherever the news finds the shell.
    pub(crate) fn net_event(&mut self, renderer: &mut Renderer, event: NetEvent) -> Action {
        match &event {
            NetEvent::Calibre(CalibreStatus::Received)
            | NetEvent::LocalSend(LocalSendStatus::Received { .. })
            | NetEvent::Printer(PrinterStatus::Printed { .. }) => self.library_stale = true,
            NetEvent::Calibre(CalibreStatus::Deleted { path }) => {
                self.forget(std::slice::from_ref(path));
                self.library_stale = true;
            }
            _ => {}
        }
        if self.library_stale && matches!(self.state, State::Browser) {
            self.library_changed();
        }
        let State::Transfer(transfer, ..) = &mut self.state else { return Action::None };
        // The code of the web server is drawn when the link is up, as the radio's being on
        // makes the device's generator truly random; it holds for the rest of the screen.
        if transfer.access_code().is_empty()
            && matches!(event, NetEvent::Connected { .. } | NetEvent::HotspotStarted { .. })
        {
            transfer.set_access_code(crate::secrets::access_code(&mut *self.random));
        }
        let outcome = transfer.event(event);
        self.after_transfer(renderer, outcome)
    }

    /// The service the platform should run, if any: the HTTP server while the web server
    /// screen is up and so is the link; a Calibre session while the Calibre screen has a link
    /// and its session is not over; a LocalSend receiver while its screen has a link and the
    /// receiver did not fail. The platform reports the session with [`NetEvent::Calibre`] or
    /// [`NetEvent::LocalSend`] and stops it when this is no longer its service; a session that
    /// ended is not started again until this has been something else.
    pub fn service(&self) -> Option<Service> {
        match &self.state {
            State::Transfer(transfer, ..) => transfer.service(),
            _ => None,
        }
    }

    /// The books folder as a path from the card's root (`/books`; `/` for the card itself):
    /// Calibre's books go there.
    pub fn books_folder(&self) -> String {
        format!("/{}", self.settings.books_folder())
    }

    /// The password Calibre asks of wireless devices, set in the settings; empty for none.
    pub fn calibre_password(&self) -> &crate::CalibrePassword {
        &self.calibre_password
    }

    /// The firmware image the settings asked to update from: [`crate::Effect::Update`]. The
    /// platform then verifies it while writing it to the spare slot, reports through
    /// [`crate::Step::FirmwareProgress`] and [`crate::Step::FirmwareFinished`], and restarts
    /// after [`crate::FirmwareResult::Updated`].
    pub(crate) fn take_firmware_update(&mut self) -> Option<PathBuf> {
        self.firmware_request.take()
    }

    fn update_screen(&mut self) -> Option<&mut crate::firmware_update::UpdateScreen> {
        match &mut self.state {
            State::Page(page, ..) => match &mut **page {
                Page::FirmwareUpdate(screen) => Some(screen),
                _ => None,
            },
            _ => None,
        }
    }

    /// `done` of the `total` bytes of the update are written: the bar, now and then.
    pub(crate) fn firmware_progress(&mut self, renderer: &mut Renderer, done: u64, total: u64) -> Action {
        self.worked = true;
        let moved = self.update_screen().is_some_and(|screen| screen.progress(done, total));
        if moved { self.redraw(renderer, RefreshMode::Fast) } else { Action::None }
    }

    /// The update ended: its result on the screen.
    pub(crate) fn firmware_finished(&mut self, renderer: &mut Renderer, result: crate::FirmwareResult) -> Action {
        self.worked = true;
        match self.update_screen() {
            Some(screen) => {
                screen.finished(result);
                self.redraw(renderer, RefreshMode::Half)
            }
            None => Action::None,
        }
    }

    /// Draws the notice of the update at start from [`crate::FORCED_FIRMWARE_FILE`], which
    /// the platform does before anything else (`showEmergencyUpdateNotice`).
    pub(crate) fn draw_firmware_notice(&self, renderer: &mut Renderer) -> Action {
        crate::firmware_update::draw_notice(renderer, self.settings.language());
        Action::Refresh(RefreshMode::Full)
    }

    /// Draws the message of [`crate::ForcedEnd::FileKept`], before [`Shell::start`].
    pub(crate) fn draw_firmware_file_kept(&self, renderer: &mut Renderer) -> Action {
        crate::firmware_update::draw_file_kept(renderer, self.settings.language());
        Action::Refresh(RefreshMode::Full)
    }

    /// Books came or went in the books folder: the library lists them, from the books folder
    /// if the folder has just been made.
    fn library_changed(&mut self) {
        self.library_stale = false;
        let root = library_root(&*self.storage, &self.sd_root, &self.settings);
        if root == self.browser.root() {
            self.browser.refresh();
        } else {
            self.browser = Browser::with_library(Rc::clone(&self.storage), &self.sd_root, &root, &self.data_root);
        }
    }

    /// Forgets books deleted through the web server (`RecentBooksStore::remove` in C++):
    /// `paths` are web paths from the card's root, as `Server::take_deleted` gives them. They
    /// leave the recent list, and the last book is cleared if it was one of them.
    pub fn forget_deleted(&mut self, paths: Vec<String>) {
        if self.forget(&paths) {
            self.browser.refresh();
        }
    }

    /// The recent list, the last book and the home book without the deleted `paths`; false
    /// when no path is on the card.
    fn forget(&mut self, paths: &[String]) -> bool {
        let deleted: Vec<PathBuf> = paths
            .iter()
            .filter_map(|path| crate::library::on_card(&self.sd_root, path.trim_start_matches('/')))
            .collect();
        if deleted.is_empty() {
            return false;
        }
        let gone = |path: &std::path::Path| deleted.iter().any(|deleted| path.starts_with(deleted));
        let books = self.recent.load();
        let kept: Vec<RecentBook> = books.iter().filter(|book| !gone(&book.source.path)).cloned().collect();
        if kept.len() != books.len() {
            let _ = self.recent.save(&kept);
        }
        if self.last_book.stored().is_some_and(|path| gone(&path)) {
            self.last_book.clear();
        }
        if self.home.as_ref().is_some_and(|book| gone(&book.source.path)) {
            self.home = None;
        }
        true
    }

    /// Returns from the statistics to the book menu.
    fn leave_statistics(&mut self, renderer: &mut Renderer) -> Action {
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Statistics(reader, _) => State::BookMenu(reader, ListState::at(MENU_STATISTICS)),
            other => other,
        };
        self.redraw(renderer, RefreshMode::Half)
    }

    /// The Back key.
    fn back(&mut self, renderer: &mut Renderer) -> Action {
        match &self.state {
            State::Home => self.home_choice(renderer, paperust_ui::HomeHit::Read),
            State::Browser => {
                if self.browser.go_up() {
                    self.redraw(renderer, RefreshMode::Fast)
                } else {
                    self.go_home(renderer)
                }
            }
            State::Reader(_) => self.open_menu_of_book(renderer),
            State::Apps(_) => self.go_home(renderer),
            State::App(..) => self.app_input(renderer, crate::apps::AppInput::Back),
            State::BookMenu(..) => self.choose_in_book_menu(renderer, MENU_CONTINUE),
            State::Settings(..) => self.leave_settings(renderer),
            State::Page(..) => {
                let State::Page(page, _, edited) = &mut self.state else { return Action::None };
                let outcome = page.back(edited.language());
                self.after_networks(renderer, outcome)
            }
            State::Statistics(..) => self.leave_statistics(renderer),
            State::Transfer(..) => {
                let State::Transfer(transfer, ..) = &mut self.state else { return Action::None };
                let outcome = transfer.back();
                self.after_transfer(renderer, outcome)
            }
            State::GoTo(..) => {
                self.state = match std::mem::replace(&mut self.state, State::Browser) {
                    State::GoTo(reader, _) => State::BookMenu(reader, ListState::at(MENU_GO_TO)),
                    other => other,
                };
                self.redraw(renderer, RefreshMode::Half)
            }
            State::Message { .. } => self.leave_message(renderer),
            // Back keeps the files, as "No" does.
            State::ImportQuestion { .. } => self.answer_import(renderer, false),
            State::Working(_) => Action::None,
        }
    }

    /// A swipe by this much, in logical coordinates.
    fn swipe(&mut self, renderer: &mut Renderer, dx: i32, dy: i32) -> Action {
        let horizontal = dx.abs() > dy.abs();
        let scrolled = match &mut self.state {
            // Sliding the page to the left brings the next one.
            State::Reader(_) if horizontal => return self.turn_page(renderer, dx < 0, false),
            // Sliding a list up brings the rows below.
            State::Browser if !horizontal => self.browser.page(dy < 0),
            State::BookMenu(_, list) | State::Settings(_, list, _) | State::GoTo(_, list) if !horizontal => {
                list.page(dy < 0)
            }
            _ => false,
        };
        if scrolled { self.redraw(renderer, RefreshMode::Fast) } else { Action::None }
    }

    /// The sleep screen of `SleepCover`: the cover of the book on the whole screen, made from
    /// the book if it has none yet (`generateCoverBmp`). False, drawing nothing, without one.
    fn draw_sleep_cover(&self, renderer: &mut Renderer, book: &paperust_formats::BookSource) -> bool {
        renderer.set_orientation(Orientation::Portrait);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());
        let request = paperust_formats::cover::CoverRequest { max_width: width, max_height: height };
        let dir = book_dir(&self.data_root, book);
        let paperust_formats::cover::CoverOutcome::Ready(path) =
            paperust_formats::cover::book_cover(book, &dir, request, &mut || false)
        else {
            return false;
        };
        draw_sleep_picture(&*self.storage, renderer, &path)
    }

    /// The sleep screen of "Custom image": the picture from the web file manager on the whole
    /// screen, converted for it at a sleep with memory to spare ([`crate::sleep_image`]): not
    /// while the radio is up (`radio_off` false), and not without a block of
    /// [`Limits::sleep_image_block`]. False, drawing nothing, without a frame of the picture.
    fn draw_sleep_image(&self, renderer: &mut Renderer, radio_off: bool) -> bool {
        renderer.set_orientation(Orientation::Portrait);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());
        crate::sleep_image::frame(
            &*self.storage,
            &self.data_root,
            width,
            height,
            radio_off && self.sleep_image_memory(),
        )
        .is_some_and(|path| draw_sleep_picture(&*self.storage, renderer, &path))
    }

    /// Whether the allocator can give the block the custom sleep image needs for its conversion:
    /// always without a probe of the allocator or a limit of the profile.
    fn sleep_image_memory(&self) -> bool {
        match (&self.largest_free_block, self.limits.sleep_image_block) {
            (Some(probe), Some(block)) => probe() >= block,
            _ => true,
        }
    }

    /// Lists the fonts and folders the settings screen offers.
    fn prepare_settings(&mut self) {
        self.fonts_available = fonts::list(&*self.storage, &self.data_root);
        self.folders_available = card_folders(&*self.storage, &self.sd_root);
        // A family that did not load may have been fixed on the card: try it again.
        if self.card_font.as_ref().is_some_and(|(_, font)| font.is_none()) {
            self.card_font = None;
        }
    }

    /// Reads the book of the home screen: the newest recent one still on the card, with the
    /// thumbnail of its cover if one was made while the book was read (as `HomeState` only
    /// picks a thumbnail; [`Self::idle`] makes it).
    fn load_home(&mut self) {
        let previous = self.home.take();
        self.home = self.recent.first_present().map(|book| {
            let thumbnail = book_dir(&self.data_root, &book.source).join(paperust_formats::cover::THUMBNAIL_FILE);
            // The title and author are read from the book again only when it changed, as the C++
            // metadata cache is checked against the file.
            let stamp = self.storage.metadata(&book.source.path).ok().and_then(|meta| Some((meta.len, meta.modified?)));
            let (title, author) = match previous {
                Some(home) if home.source == book.source && home.stamp.is_some() && home.stamp == stamp => {
                    (home.title, home.author)
                }
                _ => {
                    let metadata = paperust_formats::cover::book_metadata(&book.source);
                    (metadata.title, metadata.author)
                }
            };
            HomeBook {
                source: book.source,
                title,
                author,
                stamp,
                thumbnail: self.storage.is_file(&thumbnail).then_some(thumbnail),
            }
        });
    }

    /// The home screen as drawn now.
    fn home_view(&self, language: crate::strings::Language) -> paperust_ui::HomeView<'static> {
        let t = |text: Text| text.get(language).as_bytes();
        let book = self.home.as_ref();
        paperust_ui::HomeView {
            brand: BRAND.as_bytes(),
            title: book.map_or_else(Vec::new, |book| {
                paperust_ui::copy_utf8_safe(book.title.as_bytes(), paperust_ui::MAX_TITLE_BYTES)
            }),
            author: book.map_or_else(Vec::new, |book| {
                paperust_ui::copy_utf8_safe(book.author.as_bytes(), paperust_ui::MAX_AUTHOR_BYTES)
            }),
            has_book: book.is_some(),
            has_cover: false,
            title_font_id: None,
            // Unknown or without a gauge: "--%", as C++ shows an unknown charge.
            battery_percent: self.battery.flatten().map_or(-1, i32::from),
            battery_charging: false,
            labels: [t(Text::Read), t(Text::Library), t(Text::Apps), t(Text::Settings)],
            no_book: t(Text::NoBookOpen),
            no_cover: t(Text::NoCover),
            hint: t(Text::PressLibraryToExplore),
            front_lrbc: false,
        }
    }

    /// Draws the home screen: the cover into the card first, as `HomeState` does.
    fn draw_home(&mut self, renderer: &mut Renderer) {
        let theme = paperust_ui::Theme::light();
        let mut view = self.home_view(self.settings.language());
        if let Some(path) = self.home.as_ref().and_then(|book| book.thumbnail.clone()) {
            let card = paperust_ui::CardDimensions::calculate(renderer.screen_width(), renderer.screen_height());
            let area = card.cover_area();
            renderer.clear_screen(theme.background());
            renderer.clear_area(area.x, area.y, area.width, area.height, 0xFF);
            let bitmap = self
                .storage
                .open(&path)
                .ok()
                .and_then(|file| paperust_image::BmpReader::new(std::io::BufReader::new(file), false).ok())
                .filter(|bitmap| {
                    bitmap.bpp() == 1
                        && bitmap.is_top_down()
                        && bitmap.has_complete_pixel_data()
                        && bitmap.width() <= area.width
                        && bitmap.height() <= area.height
                });
            if let Some(mut bitmap) = bitmap {
                let (width, height) = (bitmap.width(), bitmap.height());
                let x = area.x + (area.width - width) / 2;
                let y = area.y + (area.height - height) / 2;
                renderer.draw_bitmap(&mut bitmap, x, y, width, height);
                view.has_cover = true;
            } else if let Some(book) = &mut self.home {
                // A thumbnail that does not draw is not tried again until home is entered.
                book.thumbnail = None;
            }
        }
        paperust_ui::draw_home(renderer, &theme, &view);
    }

    /// Shows the home screen.
    fn go_home(&mut self, renderer: &mut Renderer) -> Action {
        self.load_home();
        self.state = State::Home;
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Acts on a button of the home screen.
    fn home_choice(&mut self, renderer: &mut Renderer, hit: paperust_ui::HomeHit) -> Action {
        match hit {
            paperust_ui::HomeHit::Read => {
                let Some(source) = self.home.as_ref().map(|book| book.source.clone()) else { return Action::None };
                self.home_opening = true;
                let action = self.open_book(renderer, source);
                self.home_opening = false;
                action
            }
            paperust_ui::HomeHit::Browse => self.open_library(renderer),
            paperust_ui::HomeHit::Apps => {
                self.state = State::Apps(ListState::at(1));
                self.redraw(renderer, RefreshMode::Half)
            }
            paperust_ui::HomeHit::Settings => {
                self.prepare_settings();
                self.state = State::Settings(None, ListState::at(SETTINGS_BACK + 1), self.settings.clone());
                self.redraw(renderer, RefreshMode::Half)
            }
            paperust_ui::HomeHit::None => Action::None,
        }
    }

    /// Shows the top of the library.
    fn open_library(&mut self, renderer: &mut Renderer) -> Action {
        self.browser.show_root();
        self.state = State::Browser;
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Opens the menu of the open book on the current chapter, or on "Continue reading".
    fn open_menu_of_book(&mut self, renderer: &mut Renderer) -> Action {
        let State::Reader(reader) = &self.state else { return Action::None };
        reader.save_position();
        let selected = reader
            .current_section()
            .map_or(MENU_CONTINUE, |index| first_chapter_row(reader, self.has_front_light) + index);
        self.open_book_menu(renderer, ListState::at(selected))
    }

    /// Acts on a row of the settings screen: leaves it, or switches a setting to its next
    /// value.
    fn choose_in_settings(&mut self, renderer: &mut Renderer, selected: usize) -> Action {
        if selected == SETTINGS_BACK {
            return self.leave_settings(renderer);
        }
        if let State::Settings(_, _, edited) = &mut self.state {
            let dark = edited.dark();
            if selected <= edited.len() {
                edited.cycle(selected - 1);
            } else if selected == settings_font_row(edited) {
                edited.cycle_font(&self.fonts_available);
            } else if selected == settings_books_row(edited) {
                edited.cycle_books_folder(&self.folders_available);
            } else if selected == settings_time_zone_row(edited) {
                edited.cycle_time_zone();
            } else if selected == settings_sync_time_row(edited) {
                return self.open_time_sync(renderer);
            } else if selected == settings_wifi_row(edited) {
                return self.open_networks(renderer);
            } else if selected == settings_calibre_row(edited) {
                let screen = crate::calibre_password::PasswordScreen::new(Rc::clone(&self.storage), &self.data_root);
                return self.open_page(renderer, Page::CalibrePassword(screen));
            } else if selected == settings_update_row(edited) {
                let screen = crate::firmware_update::UpdateScreen::new(Rc::clone(&self.storage), &self.sd_root);
                return self.open_page(renderer, Page::FirmwareUpdate(screen));
            } else if self.has_front_light
                && (settings_light_row(edited)..settings_rows(edited, true)).contains(&selected)
            {
                edited.step_light(selected - settings_light_row(edited));
            } else {
                return Action::None;
            }
            // The theme shows at once; the whole screen changes, so the refresh is full.
            let mode = if edited.dark() != dark { RefreshMode::Full } else { RefreshMode::Fast };
            return self.redraw(renderer, mode);
        }
        Action::None
    }

    /// Shows the "Go to" screen of a book laid out to its end, on the row of the current page.
    fn open_go_to(&mut self, renderer: &mut Renderer, mut reader: Box<Reader>) -> Action {
        if let Err(message) = reader.lay_out_all() {
            return self.show_error(renderer, &message);
        }
        let row = (reader.percent() + GO_TO_STEP_PERCENT / 2) / GO_TO_STEP_PERCENT;
        self.state = State::GoTo(reader, ListState::at(row.min(GO_TO_ROWS - 1)));
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Goes to a row of the "Go to" screen.
    fn choose_in_go_to(&mut self, renderer: &mut Renderer, selected: usize) -> Action {
        let State::GoTo(mut reader, list) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        if selected >= GO_TO_ROWS {
            self.state = State::GoTo(reader, list);
            return Action::None;
        }
        let before = reader.page_index();
        match reader.go_to_percent(selected * GO_TO_STEP_PERCENT) {
            Ok(()) => {
                reader.save_position();
                if reader.page_index() != before {
                    self.session.on_activity(self.now_ms, false);
                }
                note_progress(&mut self.session, &reader);
                self.state = State::Reader(reader);
                self.redraw(renderer, RefreshMode::Half)
            }
            Err(message) => self.show_error(renderer, &message),
        }
    }

    fn open_book_menu(&mut self, renderer: &mut Renderer, list: ListState) -> Action {
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Reader(reader) => State::BookMenu(reader, list),
            other => other,
        };
        self.redraw(renderer, RefreshMode::Half)
    }

    fn choose_in_book_menu(&mut self, renderer: &mut Renderer, selected: usize) -> Action {
        let State::BookMenu(mut reader, list) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        let page_before = reader.page_index();
        if selected == MENU_LIBRARY {
            reader.save_position();
            self.last_book.clear();
            self.record_recent(&reader);
            self.end_session(Some(&reader));
            self.browser.refresh();
            return self.redraw(renderer, RefreshMode::Half);
        }
        if selected == MENU_STATISTICS {
            note_progress(&mut self.session, &reader);
            self.state = State::Statistics(reader, ListState::at(0));
            return self.redraw(renderer, RefreshMode::Half);
        }
        if selected == MENU_SETTINGS {
            self.prepare_settings();
            self.state = State::Settings(Some(reader), ListState::at(SETTINGS_BACK + 1), self.settings.clone());
            return self.redraw(renderer, RefreshMode::Half);
        }
        if selected == MENU_GO_TO {
            if !reader.is_complete() {
                return self.show_work(renderer, Work::LayOut(reader));
            }
            return self.open_go_to(renderer, reader);
        }
        let light = self.has_front_light;
        if light && (selected == MENU_BRIGHTNESS || selected == MENU_WARMTH) {
            // Applied and kept at once, as the light controls of C++'s reader menu.
            self.settings.step_light(selected - MENU_BRIGHTNESS);
            let _ = self.settings.save(&*self.storage, &self.data_root);
            self.state = State::BookMenu(reader, list);
            return self.redraw(renderer, RefreshMode::Fast);
        }
        let selected = if light && selected > MENU_WARMTH { selected - MENU_LIGHT_ROWS } else { selected };
        if selected == MENU_BOOKMARK {
            match reader.toggle_bookmark() {
                Ok(true) => {}
                Err(message) => return self.show_error(renderer, &message),
                // Full: stay in the menu.
                Ok(false) => {
                    self.state = State::BookMenu(reader, list);
                    return Action::None;
                }
            }
        } else if (MENU_FIRST_BOOKMARK..first_chapter_row(&reader, false)).contains(&selected) {
            match reader.go_to_bookmark(selected - MENU_FIRST_BOOKMARK) {
                Ok(_) => reader.save_position(),
                Err(message) => return self.show_error(renderer, &message),
            }
        } else if selected >= first_chapter_row(&reader, false) {
            let page = reader
                .sections()
                .get(selected - first_chapter_row(&reader, false))
                .map(|section| section.page as usize);
            match page.map(|page| reader.go_to(page)) {
                Some(Ok(true)) => reader.save_position(),
                Some(Err(message)) => return self.show_error(renderer, &message),
                // The chapter is not there any more: stay in the menu.
                _ => {
                    self.state = State::BookMenu(reader, list);
                    return Action::None;
                }
            }
        }
        if reader.page_index() != page_before {
            // A bookmark or a chapter moved the reader.
            self.session.on_activity(self.now_ms, false);
            note_progress(&mut self.session, &reader);
        }
        self.state = State::Reader(reader);
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Leaves the settings screen. Changed settings are saved and the book is laid out again,
    /// opening on the same place; unchanged settings return to the book menu.
    fn leave_settings(&mut self, renderer: &mut Renderer) -> Action {
        let State::Settings(reader, _, edited) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        let Some(reader) = reader else {
            // From home: saved if changed, and home again.
            if edited != self.settings {
                let root = library_root(&*self.storage, &self.sd_root, &edited);
                if root != library_root(&*self.storage, &self.sd_root, &self.settings) {
                    self.browser =
                        Browser::with_library(Rc::clone(&self.storage), &self.sd_root, &root, &self.data_root);
                }
                self.settings = edited;
                let _ = self.settings.save(&*self.storage, &self.data_root);
            }
            return self.go_home(renderer);
        };
        if edited == self.settings {
            self.state = State::BookMenu(reader, ListState::at(MENU_SETTINGS));
            return self.redraw(renderer, RefreshMode::Half);
        }
        let root = library_root(&*self.storage, &self.sd_root, &edited);
        if root != library_root(&*self.storage, &self.sd_root, &self.settings) {
            // The library starts at the new folder.
            self.browser = Browser::with_library(Rc::clone(&self.storage), &self.sd_root, &root, &self.data_root);
        }
        if !edited.changes_layout(&self.settings) {
            // Only how the page is drawn changed: the pages stay.
            self.settings = edited;
            let _ = self.settings.save(&*self.storage, &self.data_root);
            self.state = State::Reader(reader);
            return self.redraw(renderer, RefreshMode::Half);
        }
        // The place is saved with its position in the chapter, which survives the new layout.
        reader.save_position();
        let source = reader.source().clone();
        drop(reader);
        self.settings = edited;
        // A failed write keeps the settings for this session only.
        let _ = self.settings.save(&*self.storage, &self.data_root);
        // Finding the place again can take a minute deep in a large book: say so first.
        self.show_work(renderer, Work::Reopen(source))
    }

    /// Goes on with work that the screen drawn by the last action announced. The platform
    /// calls this after showing every action, and again after showing what it returns, until
    /// it returns [`Action::None`]: long work comes back now and then with the progress bar.
    pub(crate) fn settle(&mut self, renderer: &mut Renderer) -> Action {
        if !matches!(self.state, State::Working(_)) {
            return Action::None;
        }
        // The platform runs the work to its end before it looks at the auto-sleep again, which
        // then counts the work as activity up to then.
        self.worked = true;
        let State::Working(mut work) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        if let Work::Reopen(source) = &work {
            let source = source.clone();
            work = match self.begin_reader(&source, renderer) {
                Ok(reader) => Work::Open(Box::new(reader), Opening::Settings),
                Err(message) => return self.show_error(renderer, &message),
            };
        }
        let thousandths =
            |(done, total): (u64, u64)| done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0);
        let shown = thousandths(work.progress());
        for _ in 0..PROGRESS_BATCHES {
            let step = match &mut work {
                Work::Open(reader, _) => reader.open_step(),
                Work::LayOut(reader) => reader.lay_out_step(),
                Work::Reopen(_) => Ok(false),
            };
            match step {
                Ok(true) if thousandths(work.progress()) >= shown + PROGRESS_STEP => {
                    return self.show_work(renderer, work);
                }
                Ok(true) => {}
                Ok(false) => return self.finish_work(renderer, work),
                Err(message) => {
                    return match work {
                        Work::Open(reader, opening) => self.failed_opening(renderer, &reader, opening, &message),
                        _ => self.show_error(renderer, &message),
                    };
                }
            }
        }
        self.show_work(renderer, work)
    }

    /// Ends long work: the book on its place, or the "Go to" screen.
    fn finish_work(&mut self, renderer: &mut Renderer, work: Work) -> Action {
        match work {
            Work::Open(reader, opening) => self.finish_opening(renderer, reader, opening),
            Work::LayOut(reader) => self.open_go_to(renderer, reader),
            Work::Reopen(_) => self.go_home(renderer),
        }
    }

    /// Draws a picture of the open page for [`Action::RefreshGray`]. The platform calls this
    /// only right after that action, for the planes the panel needs, in its order.
    pub fn draw_plane(&mut self, renderer: &mut Renderer, plane: Plane) {
        // The first plane is often the frame that is already in the buffer.
        let drawn = std::mem::take(&mut self.bw_drawn);
        if plane == Plane::Bw && drawn {
            self.bw_drawn = true;
            return;
        }
        let State::Reader(reader) = &mut self.state else {
            renderer.clear_screen(empty_plane(plane));
            return;
        };
        reader.battery = self.battery;
        if reader.draw_plane(renderer, plane).is_err() {
            // The page was just drawn from the same file and is gone now: an empty plane
            // keeps the panel readable, and the page shows the error at the next turn.
            renderer.clear_screen(empty_plane(plane));
        }
        self.bw_drawn = plane == Plane::Bw;
    }

    /// The selected row of the book menu.
    #[cfg(test)]
    fn menu_selection(&self) -> Option<usize> {
        match &self.state {
            State::BookMenu(_, list) | State::Settings(_, list, _) | State::GoTo(_, list) => Some(list.selected),
            _ => None,
        }
    }

    /// The words of the page shown, and the labels of the bookmarks.
    #[cfg(test)]
    fn page_and_bookmarks(&mut self) -> (String, Vec<String>) {
        match &mut self.state {
            State::Reader(reader) | State::BookMenu(reader, _) => {
                (reader.page_text(), reader.bookmarks().iter().map(|bookmark| bookmark.label.clone()).collect())
            }
            _ => panic!("no book is open"),
        }
    }

    /// True while the menu of the open book or its settings screen is on screen.
    pub fn in_book_menu(&self) -> bool {
        matches!(
            self.state,
            State::BookMenu(..)
                | State::Settings(Some(_), ..)
                | State::Page(_, Some(_), _)
                | State::Transfer(_, Some(_), _)
                | State::GoTo(..)
        )
    }

    /// Index of the chapter the open book is in.
    pub fn current_chapter(&self) -> Option<usize> {
        match &self.state {
            State::Reader(reader)
            | State::BookMenu(reader, _)
            | State::Settings(Some(reader), ..)
            | State::Page(_, Some(reader), _)
            | State::Transfer(_, Some(reader), _)
            | State::GoTo(reader, _) => reader.current_section(),
            _ => None,
        }
    }

    /// True when the whole open book is laid out.
    pub fn book_is_complete(&self) -> bool {
        match &self.state {
            State::Reader(reader)
            | State::BookMenu(reader, _)
            | State::Settings(Some(reader), ..)
            | State::Page(_, Some(reader), _)
            | State::Transfer(_, Some(reader), _)
            | State::GoTo(reader, _) => reader.is_complete(),
            _ => false,
        }
    }

    /// The time and the power supply, from the platform: UTC seconds (`None` without a set
    /// clock) and whether external power is connected. With both, sleep shows a clock instead of
    /// the sleep screen and the device stays awake: see [`crate::Step::Tick`].
    pub fn set_clock(&mut self, utc_seconds: Option<i64>, external_power: bool) {
        self.wall_clock = utc_seconds;
        self.external_power = external_power;
    }

    /// The clock is on the screen instead of sleep: the platform gives [`crate::Step::Tick`]
    /// every pass of its loop, and input as usual, which wakes on holding Power.
    pub fn shows_clock(&self) -> bool {
        self.standby.is_some()
    }

    /// Keeps the clock current after [`Shell::set_clock`]: a new minute redraws it; without
    /// external power the device goes to sleep as usual.
    pub(crate) fn tick(&mut self, renderer: &mut Renderer) -> Action {
        let Some(shown) = self.standby else { return Action::None };
        if !self.external_power {
            self.standby = None;
            return self.fall_asleep(renderer);
        }
        match self.wall_clock {
            Some(utc) if utc.div_euclid(60) != shown => {
                self.standby = Some(utc.div_euclid(60));
                self.draw_clock(renderer, utc);
                Action::Refresh(RefreshMode::Fast)
            }
            _ => Action::None,
        }
    }

    /// The clock at `utc` with the settings and the battery as they are.
    fn clock_frame(&self, utc: i64) -> crate::ClockFrame {
        let frame = crate::ClockFrame {
            utc_seconds: utc,
            utc_offset: self.settings.utc_offset(),
            use_24h: self.settings.use_24h(),
            date_format: self.settings.date_format(),
            russian: self.settings.language() == crate::strings::Language::Russian,
            battery_percent: -1,
        };
        frame.at(utc, self.battery.flatten())
    }

    /// The clock of the C++ clock app in its standby form, in the time zone of the settings.
    fn draw_clock(&self, renderer: &mut Renderer, utc: i64) {
        crate::draw_clock_frame(renderer, &self.clock_frame(utc), self.external_power);
    }

    /// After [`Action::Sleep`]: the clock it drew, when the device sleeps on battery in the
    /// "Power saving" mode. The platform then wakes at the next minute
    /// ([`crate::next_minute_delay`] of its time), draws the frame at the new time
    /// ([`crate::draw_clock_frame`] of [`crate::ClockFrame::at`]) without starting the shell,
    /// and sleeps again; the power button wakes as from any sleep. `None`: sleep until Power.
    pub fn sleep_clock(&self) -> Option<crate::ClockFrame> {
        if self.sleeping { self.sleep_clock } else { None }
    }

    /// The battery charge the status bar of a book shows from its next drawing; `None` while
    /// the gauge has no valid value.
    pub fn set_battery(&mut self, percentage: Option<u16>) {
        self.battery = Some(percentage.map(|percentage| percentage.min(100)));
    }

    /// Page shown by the reader and the number of pages laid out so far; `None` in the browser.
    pub fn reading_position(&self) -> Option<(usize, usize)> {
        match &self.state {
            State::Reader(reader)
            | State::BookMenu(reader, _)
            | State::Settings(Some(reader), ..)
            | State::Page(_, Some(reader), _)
            | State::Transfer(_, Some(reader), _)
            | State::GoTo(reader, _) => Some((reader.page_index(), reader.pages_known())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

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
        let section =
            "<section><title><p>Глава</p></title><p>Лорем <emphasis>ипсумом</emphasis> и долор.</p></section>";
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
        if matches!(shell.state, State::Home) {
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

    /// A tap at a point of the screen; the shell gets panel coordinates.
    fn tap(shell: &mut Shell, renderer: &mut Renderer, x: i32, y: i32) -> Action {
        let (x, y) = renderer.to_panel(x, y).unwrap();
        let shown = shell.handle(renderer, InputEvent::Tap { x: x as i16, y: y as i16 }, clock());
        settle(shell, renderer, shown)
    }

    /// A swipe between two points of the screen.
    fn swipe(shell: &mut Shell, renderer: &mut Renderer, from: (i32, i32), to: (i32, i32)) -> Action {
        let panel = |renderer: &Renderer, (x, y): (i32, i32)| {
            let (x, y) = renderer.to_panel(x, y).unwrap();
            (x as i16, y as i16)
        };
        let event = InputEvent::Swipe { from: panel(renderer, from), to: panel(renderer, to) };
        shell.handle(renderer, event, clock())
    }

    /// Height of the middle of a list row on screen, counted from the first row.
    fn row_y(renderer: &Renderer, row: usize) -> i32 {
        // As `ListState::draw` lays the rows out.
        let first = 12 + renderer.line_height(builtin::UI) + 4 + 8;
        let height = renderer.line_height(builtin::UI) + 6;
        first + height * row as i32 + height / 2
    }

    /// A tap on a row of the list on screen.
    fn tap_row(shell: &mut Shell, renderer: &mut Renderer, row: usize) -> Action {
        let y = row_y(renderer, row);
        tap(shell, renderer, 200, y)
    }

    #[test]
    fn the_touch_screen_turns_pages_and_opens_rows() {
        let root = card("touch");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        let (width, height) = (renderer.screen_width(), renderer.screen_height());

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

        // The middle opens the menu; a tap on "Settings" and then on "Font size" changes it.
        assert_eq!(tap(&mut shell, &mut renderer, width / 2, height / 2), Action::Refresh(RefreshMode::Half));
        assert!(shell.in_book_menu());
        tap_row(&mut shell, &mut renderer, MENU_SETTINGS);
        assert_eq!(tap_row(&mut shell, &mut renderer, 1), Action::Refresh(RefreshMode::Fast));
        // "Apply" lays the book out again and returns to it.
        assert_eq!(tap_row(&mut shell, &mut renderer, SETTINGS_BACK), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu());
        assert_eq!(shell.settings.row(0, crate::strings::Language::English).1, "Medium");

        // Menu again, "Library": back in the browser.
        tap(&mut shell, &mut renderer, width / 2, height / 2);
        tap_row(&mut shell, &mut renderer, MENU_LIBRARY);
        assert_eq!(shell.reading_position(), None);
        // A tap above the rows does nothing.
        assert_eq!(tap(&mut shell, &mut renderer, 200, 5), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_back_key_opens_the_menu_and_returns() {
        let root = card("back");
        std::fs::create_dir_all(root.join("shelf")).unwrap();
        std::fs::write(root.join("shelf/inner.txt"), "Text of a book in a folder. ".repeat(200)).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert!(matches!(shell.state, State::Home));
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
        assert_eq!(back(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu());
        assert_eq!(shell.settings.row(0, crate::strings::Language::English).1, "Medium");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_swipe_scrolls_a_long_list() {
        let root = card("scroll");
        for index in 0..60 {
            std::fs::write(root.join(format!("note-{index:02}.txt")), "text").unwrap();
        }
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        // No book was opened yet: no recent row.
        assert_eq!(shell.browser.row_names(), ["book.txt", "empty.txt", "novel.fb2"]);

        // book.txt, three pages on; then novel.fb2.
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..3 {
            press(&mut shell, &mut renderer, DOWN);
        }
        leave_book(&mut shell, &mut renderer);
        assert_eq!(shell.browser.row_names()[0], "", "the recent row comes first");
        while shell.browser.row_names()[shell.browser.selected()] != "novel.fb2" {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        leave_book(&mut shell, &mut renderer);

        let books = shell.recent.load();
        let shown: Vec<(&str, usize)> = books.iter().map(|book| (book.title.as_str(), book.page)).collect();
        assert_eq!(shown, [("novel.fb2", 1), ("book.txt", 4)]);
        // The short book was laid out to its end: its length is known.
        assert!(books[0].total > 0);

        // The list, newest first, with the newest selected; Back returns to the root.
        while shell.browser.selected() != 0 {
            press(&mut shell, &mut renderer, UP);
        }
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.browser.row_names(), ["..", "novel.fb2", "book.txt"]);
        assert_eq!(shell.browser.selected(), 1);
        // Opening book.txt from it returns to its page and moves it to the top.
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position().unwrap().0, 3);
        leave_book(&mut shell, &mut renderer);
        assert_eq!(shell.browser.row_names(), ["..", "book.txt", "novel.fb2"]);
        assert_eq!(shell.browser.selected(), 1, "the book stays selected");

        // A book removed from the card is dropped when the list is shown.
        std::fs::remove_file(root.join("novel.fb2")).unwrap();
        press(&mut shell, &mut renderer, Button::Back);
        assert_eq!(shell.browser.selected(), 0);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.browser.row_names(), ["..", "book.txt"]);
        assert_eq!(shell.recent.load().len(), 1);
        // One that no longer opens is dropped when it fails.
        std::fs::write(root.join("book.txt"), "").unwrap();
        assert_eq!(shell.browser.selected(), 1);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position(), None);
        assert!(shell.recent.load().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The statistics of the open book, as the screen shows them.
    fn statistics(shell: &mut Shell, renderer: &mut Renderer) -> stats::Record {
        press(shell, renderer, POWER);
        while shell.menu_selection() != Some(MENU_STATISTICS) {
            press(shell, renderer, DOWN);
        }
        press(shell, renderer, POWER);
        let State::Statistics(reader, _) = &shell.state else { panic!("the statistics are not shown") };
        let live = shell.session.snapshot(shell.now_ms);
        let record = shell.stats.find(reader.source()).unwrap_or_default().with_live(&live);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let saved = shell.stats.load();
        assert_eq!(saved.len(), 1);
        let (_, record) = &saved[0];
        assert_eq!((record.sessions, record.pages), (1, 3));
        assert!(record.seconds >= first.seconds);
        let progress = record.progress.expect("laid out to its end");
        assert!(progress > 0 && progress < 10, "{progress}");

        // Waking: a new session adds up with the saved one.
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        let second = statistics(&mut shell, &mut renderer);
        assert_eq!((second.sessions, second.pages), (2, 4));

        // Asleep in the menu and woken on the same shell, as the simulator does: a new session,
        // without the time asleep.
        press(&mut shell, &mut renderer, POWER);
        hold(&mut shell, &mut renderer, POWER);
        assert!(!shell.session.is_active());
        wait(3_600_000);
        start(&mut shell, &mut renderer);
        assert!(shell.session.is_active());
        assert_eq!(shell.session.snapshot(shell.now_ms).seconds, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn games_open_from_home_and_keep_the_device_awake_until_saved() {
        let root = card("apps");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.set_touch_screen(true);
        shell.start(&mut renderer, clock());
        // Holding Down on the home screen opens the applications, on the first one.
        shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock());
        shell.handle(&mut renderer, InputEvent::Release { button: DOWN, long: true }, clock());
        assert!(matches!(shell.state, State::Apps(_)));
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
        assert!(matches!(shell.state, State::App(..)));
        // Moves by buttons and by swipes; Power opens the game's menu, Back closes it.
        press(&mut shell, &mut renderer, UP);
        press(&mut shell, &mut renderer, DOWN);
        swipe(&mut shell, &mut renderer, (300, 400), (100, 400));
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::App(..)));
        // Sleep saves the game.
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
        let saved = crate::apps::game2048::save_path(&shell.data_root);
        assert!(saved.exists());
        // Back leaves for the list, and the list for home.
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Apps(_)));
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));

        // When the save cannot be written the device stays awake, asking.
        shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock());
        tap_row(&mut shell, &mut renderer, 1);
        assert!(matches!(shell.state, State::App(..)));
        press(&mut shell, &mut renderer, UP);
        press(&mut shell, &mut renderer, DOWN);
        std::fs::remove_dir_all(shell.data_root.join("apps")).unwrap();
        std::fs::write(shell.data_root.join("apps"), "").unwrap();
        let action = shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
        assert_eq!(action, Action::Refresh(RefreshMode::Fast));
    }

    #[test]
    fn the_settings_open_the_saved_networks_and_return() {
        let root = card("networks");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.start(&mut renderer, clock());
        press(&mut shell, &mut renderer, UP);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        let row = settings_wifi_row(edited);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert!(matches!(&shell.state, State::Page(page, ..) if matches!(**page, Page::Networks(_))));
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert!(matches!(shell.state, State::Settings(None, ..)));
        assert_eq!(shell.menu_selection(), Some(row), "back on the row of the networks");
    }

    #[test]
    fn the_settings_hand_a_firmware_update_to_the_platform() {
        let root = card("firmware");
        std::fs::write(root.join(crate::firmware_update::FILE), vec![0u8; 100_000]).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.start(&mut renderer, clock());
        press(&mut shell, &mut renderer, UP);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        let row = settings_update_row(edited);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_firmware_update(), None, "not before Power");

        // A failure: the boot slot stays, any button goes on, Down leaves.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_firmware_update(), Some(root.join(crate::firmware_update::FILE)));
        assert_eq!(shell.take_firmware_update(), None);
        assert_eq!(shell.firmware_progress(&mut renderer, 1000, 100_000), Action::None);
        assert_eq!(shell.firmware_progress(&mut renderer, 50_000, 100_000), Action::Refresh(RefreshMode::Fast));
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None, "held while it writes");
        let failed = shell.firmware_finished(&mut renderer, crate::FirmwareResult::WrongDevice);
        assert_eq!(failed, Action::Refresh(RefreshMode::Half));
        press(&mut shell, &mut renderer, UP);
        assert!(matches!(&shell.state, State::Page(..)));
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
        assert!(matches!(shell.state, State::Settings(None, ..)));
        assert_eq!(shell.menu_selection(), Some(row), "back on the row of the update");

        // A success: the screen says so and stays for the restart.
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.take_firmware_update().is_some());
        shell.firmware_finished(&mut renderer, crate::FirmwareResult::Updated);
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::None);
        assert!(matches!(&shell.state, State::Page(..)));
        assert_eq!(shell.draw_firmware_notice(&mut renderer), Action::Refresh(RefreshMode::Full));
        assert_eq!(shell.draw_firmware_file_kept(&mut renderer), Action::Refresh(RefreshMode::Full));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_step_returns_the_request_before_its_frame_and_the_update_after_it() {
        use crate::{Effect, Step};
        let root = card("step-effects");
        std::fs::write(root.join(crate::firmware_update::FILE), vec![0u8; 100_000]).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        let started = shell.step(&mut renderer, Step::Start { now_ms: clock() });
        assert_eq!(started, [Effect::Show(Action::Refresh(RefreshMode::Full))]);
        let release = |button| Step::Input { event: InputEvent::Release { button, long: false }, now_ms: clock() };

        // The update screen of the settings: Power hands the image over after its frame.
        press(&mut shell, &mut renderer, UP);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        let row = settings_update_row(edited);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        let effects = shell.step(&mut renderer, release(POWER));
        assert_eq!(
            effects.last(),
            Some(&Effect::Update(root.join(crate::firmware_update::FILE))),
            "after the frame: {effects:?}"
        );
        assert_eq!(shell.take_firmware_update(), None, "handed over once");
        let finished = shell.step(&mut renderer, Step::FirmwareFinished(crate::FirmwareResult::Failed));
        assert_eq!(finished, [Effect::Show(Action::Refresh(RefreshMode::Half))]);
        assert_eq!(shell.step(&mut renderer, Step::Settle), []);

        // A step that turns the radio off and sleeps: the stop comes first.
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_transfer(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
        let held = shell.step(&mut renderer, Step::Input { event: InputEvent::LongPress(POWER), now_ms: clock() });
        assert_eq!(held, [Effect::Radio(NetRequest::Stop), Effect::Show(Action::Sleep)]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_calibre_password_is_set_in_the_settings_and_refusal_is_shown() {
        let root = card("calibre-password");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        assert!(!shell.calibre_password().is_set());
        shell.start(&mut renderer, clock());
        press(&mut shell, &mut renderer, UP);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        let row = settings_calibre_row(edited);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
        // Its page opens on "Set": the masked keyboard.
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        press(&mut shell, &mut renderer, POWER);
        fn keyboard(shell: &mut Shell) -> &mut paperust_ui::KeyboardView {
            let State::Page(page, ..) = &mut shell.state else { panic!("not on the page") };
            let Page::CalibrePassword(screen) = &mut **page else { panic!("not the password") };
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
        assert_eq!(crate::CalibrePassword::load(&StdStorage, &shell.data_root).as_bytes(), b"ab");
        assert_eq!(shell.calibre_password().as_bytes(), b"ab");
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert!(matches!(shell.state, State::Settings(None, ..)));
        assert_eq!(shell.menu_selection(), Some(row), "back on the row of the password");
        assert_eq!(shell.calibre_password().as_bytes(), b"ab");
        assert!(!format!("{:?}", shell.calibre_password()).contains("ab"));
        assert_eq!(
            Shell::new(Rc::new(StdStorage), &root, "test").calibre_password().as_bytes(),
            b"ab",
            "read at start"
        );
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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        assert!(renderer.framebuffer() == &before, "the refusal is what the screen shows");
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.service(), Some(Service::Calibre));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn home_comes_first_and_leads_everywhere() {
        let root = card("home");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        assert_eq!(shell.start(&mut renderer, clock()), Action::Refresh(RefreshMode::Full));
        assert!(matches!(shell.state, State::Home));
        assert!(shell.home.is_none(), "nothing read yet");
        let empty = renderer.framebuffer().clone();
        // Back reads nothing without a book; Power opens the library, Back returns.
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::None);
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Browser));
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));
        assert!(renderer.framebuffer() == &empty);

        // Up: the settings, which return home.
        press(&mut shell, &mut renderer, UP);
        assert!(matches!(shell.state, State::Settings(None, ..)));
        assert!(!shell.in_book_menu());
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));

        // Read a book, leave it for the library and go home: its card is there, and Read,
        // Power and a tap on the card open it.
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.reading_position().is_some());
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Browser));
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));
        assert_eq!(shell.home.as_ref().map(|book| book.title.as_str()), Some("book"));
        assert!(renderer.framebuffer() != &empty);
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.reading_position().is_some());

        // The card under the finger, and the third button: the applications.
        let card = paperust_ui::CardDimensions::calculate(480, 800);
        let home = |shell: &mut Shell, renderer: &mut Renderer| {
            shell.handle(renderer, InputEvent::LongPress(POWER), clock());
            shell.last_book.clear();
            shell.state = State::Home;
            shell.go_home(renderer);
        };
        home(&mut shell, &mut renderer);
        tap(&mut shell, &mut renderer, card.x + card.width / 2, card.y + card.height / 2);
        assert!(shell.reading_position().is_some());
        home(&mut shell, &mut renderer);
        let apps = paperust_ui::button_bar_button_rect(2, 480, 800, paperust_ui::BUTTON_HINT_WIDTH);
        tap(&mut shell, &mut renderer, apps.x + 10, apps.y + 10);
        assert!(matches!(shell.state, State::Apps(_)));
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));

        // A book that no longer opens: the error, then home again, without it.
        home(&mut shell, &mut renderer);
        std::fs::write(root.join("book.txt"), "").unwrap();
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Message { home: true }));
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Home));
        assert!(shell.home.is_none(), "forgotten among the recent books");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        assert_eq!(crate::wifi::saved_count(Rc::new(StdStorage), &shell.data_root), 1);
        let mut store = crate::wifi::WifiStore::new(Rc::new(StdStorage), &shell.data_root);
        assert!(store.load());
        assert_eq!(store.find(b"Home").unwrap().password, b"pw");
        assert_eq!(shell.settings.orientation(), Orientation::LandscapeCounterClockwise);
        assert_eq!(shell.start(&mut renderer, clock()), Action::Refresh(RefreshMode::Full));
        assert!(matches!(shell.state, State::ImportQuestion { yes: false }), "\"No\" comes selected");
        assert_eq!(papyrix_files(&root), ["settings.bin", "state.bin", "wifi.bin"], "nothing erased unasked");

        // Switched off before the answer: asked again at the next start.
        drop(shell);
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::ImportQuestion { .. }));

        // "Yes" erases exactly the files read, then home.
        press(&mut shell, &mut renderer, UP);
        assert!(matches!(shell.state, State::ImportQuestion { yes: true }));
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Home));
        assert_eq!(papyrix_files(&root), ["state.bin"]);
        assert_eq!(crate::wifi::saved_count(Rc::new(StdStorage), &shell.data_root), 1, "the imported networks stay");

        // Not asked twice.
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::Home));

        // "No" keeps them, and is not asked again either.
        let kept = papyrix_card("papyrix-no");
        let mut shell = Shell::new(Rc::new(StdStorage), &kept, "test");
        shell.start(&mut renderer, clock());
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Home));
        assert_eq!(papyrix_files(&kept), ["settings.bin", "state.bin", "wifi.bin"]);
        let mut shell = Shell::new(Rc::new(StdStorage), &kept, "test");
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::Home));

        // A tap on "Yes" answers too.
        let tapped = papyrix_card("papyrix-tap");
        let mut shell = Shell::new(Rc::new(StdStorage), &tapped, "test");
        shell.start(&mut renderer, clock());
        let theme = paperust_ui::Theme::light();
        let message = Text::ErasePapyrixFiles.get(shell.settings.language());
        let yes = paperust_ui::confirmation_dialog_bounds(&renderer, &theme, message).choices[0];
        tap(&mut shell, &mut renderer, yes.x + yes.width / 2, yes.y + yes.height / 2);
        assert!(matches!(shell.state, State::Home));
        assert_eq!(papyrix_files(&tapped), ["state.bin"]);

        // A list that stays on the card (a folder in the way of its backup keeps it from being
        // removed or emptied) is not asked about again before the next start.
        let stuck = papyrix_card("papyrix-stuck");
        let mut shell = Shell::new(Rc::new(StdStorage), &stuck, "test");
        let mark = shell.data_root.join("papyrix-import.txt");
        std::fs::create_dir_all(paperust_hal::storage::backup_path(&mark).join("x")).unwrap();
        shell.start(&mut renderer, clock());
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Home));
        assert!(mark.is_file(), "the list could not go");
        shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::Home), "woken from sleep: not asked again");

        // Nothing imported, no question: a card without PapyriX data, and one that already has
        // Paperust's.
        let plain = card("papyrix-none");
        let mut shell = Shell::new(Rc::new(StdStorage), &plain, "test");
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::Home));
        let used = papyrix_card("papyrix-used");
        Settings::default().save(&StdStorage, &used.join(crate::DATA_DIR)).unwrap();
        let mut shell = Shell::new(Rc::new(StdStorage), &used, "test");
        shell.start(&mut renderer, clock());
        assert!(matches!(shell.state, State::Home));
        assert_eq!(crate::wifi::saved_count(Rc::new(StdStorage), &shell.data_root), 0);
        assert_eq!(papyrix_files(&used), ["settings.bin", "state.bin", "wifi.bin"]);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        let sleep = |shell: &mut Shell, renderer: &mut Renderer| {
            assert_eq!(shell.handle(renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
            renderer.framebuffer().clone()
        };
        // Nothing read yet: the text.
        start(&mut shell, &mut renderer);
        let text = sleep(&mut shell, &mut renderer);
        // In the book with a cover: the cover, and the same from home once the book is left.
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")));
        let cover = sleep(&mut shell, &mut renderer);
        assert!(cover != text);
        shell.last_book.clear();
        shell.go_home(&mut renderer);
        assert!(sleep(&mut shell, &mut renderer) == cover);
        // A book without a cover, or the setting on Text: the text.
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        assert_eq!(shell.settings.sleep_screen(), SleepScreen::Text);
        assert!(sleep(&mut shell, &mut renderer) == text);
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("novel.fb2")));
        assert!(sleep(&mut shell, &mut renderer) == text);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        let sleep = |shell: &mut Shell, renderer: &mut Renderer| {
            assert_eq!(shell.handle(renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
            assert!(!shell.inverted(), "the sleep screen keeps its colours");
            renderer.framebuffer().clone()
        };
        start(&mut shell, &mut renderer);
        let text = sleep(&mut shell, &mut renderer);
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")));
        let cover = sleep(&mut shell, &mut renderer);
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        assert_eq!(shell.settings.sleep_screen(), SleepScreen::CustomImage);
        // No picture yet: the cover, and the text without a book.
        assert!(sleep(&mut shell, &mut renderer) == cover);
        // A picture: converted once to fit the portrait screen, shown centred.
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(images.join("png_fixed.png"), &image).unwrap();
        let custom = sleep(&mut shell, &mut renderer);
        assert!(custom != cover && custom != text);
        let frame = folder.join(crate::SLEEP_FRAME_FILE);
        let bitmap =
            paperust_image::BmpReader::new(std::io::BufReader::new(std::fs::File::open(&frame).unwrap()), false)
                .unwrap();
        assert_eq!((bitmap.width(), bitmap.height()), (300, 200), "not enlarged");
        assert!(sleep(&mut shell, &mut renderer) == custom, "from the frame made before");
        // A picture the reader cannot read: the cover again, and no frame is kept.
        std::fs::write(&image, b"\xFF\xD8\xFF broken").unwrap();
        std::fs::remove_file(&frame).unwrap();
        assert!(sleep(&mut shell, &mut renderer) == cover);
        assert!(!frame.exists());
        shell.last_book.clear();
        shell.go_home(&mut renderer);
        shell.home = None;
        assert!(sleep(&mut shell, &mut renderer) == text, "no book: the text");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_custom_image_is_converted_only_with_the_radio_off_and_memory_to_spare() {
        let root = card("sleep-custom-later");
        let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
        let folder = root.join(crate::DATA_DIR).join(crate::SLEEP_DIR);
        std::fs::create_dir_all(&folder).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        shell.settings.cycle(SLEEP_SCREEN_ROW);
        shell.settings.cycle(SLEEP_SCREEN_ROW);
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_the_lite_profile_waits_for_a_block_for_the_custom_image() {
        let root = card("sleep-custom-profile");
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_dark_theme_inverts_the_screens_and_switches_with_a_full_refresh() {
        let root = card("theme");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert!(!shell.inverted(), "light by default");
        shell.go_home(&mut renderer);
        shell.state = State::Settings(None, ListState::at(0), shell.settings.clone());
        // The theme row: a full refresh at each switch, shown at once while being edited.
        assert_eq!(shell.choose_in_settings(&mut renderer, THEME_ROW + 1), Action::Refresh(RefreshMode::Full));
        assert!(shell.inverted());
        assert!(!shell.settings.dark(), "not applied yet");
        assert_eq!(shell.choose_in_settings(&mut renderer, THEME_ROW + 1), Action::Refresh(RefreshMode::Full));
        assert!(!shell.inverted());
        // Another row: fast, as before.
        assert_eq!(shell.choose_in_settings(&mut renderer, SLEEP_SCREEN_ROW + 1), Action::Refresh(RefreshMode::Fast));
        assert_eq!(shell.choose_in_settings(&mut renderer, THEME_ROW + 1), Action::Refresh(RefreshMode::Full));
        // Applied and saved; the screens stay inverted, asleep they are not.
        shell.choose_in_settings(&mut renderer, SETTINGS_BACK);
        assert!(shell.settings.dark() && shell.inverted());
        assert!(Settings::load(&StdStorage, &shell.data_root).dark());
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock()), Action::Sleep);
        assert!(!shell.inverted());
        let mut woken = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut woken, &mut renderer);
        assert!(woken.inverted(), "kept across a restart");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Index of the sleep screen among the settings.
    const SLEEP_SCREEN_ROW: usize = 9;
    /// Index of the theme among the settings.
    const THEME_ROW: usize = 14;

    #[test]
    fn home_shows_the_cover_of_the_last_book() {
        let root = card("home-cover");
        let images = std::path::Path::new(env!("PAPERUST_IMAGE_DIR")).join("testdata/images");
        // A picture named after the book is its cover.
        std::fs::copy(images.join("jpeg_progressive.jpg"), root.join("book.jpg")).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")));
        shell.last_book.clear();
        shell.go_home(&mut renderer);
        assert!(shell.home.as_ref().unwrap().thumbnail.is_none(), "made in idle time, not by home");
        shell.open_book(&mut renderer, paperust_formats::BookSource::file(root.join("book.txt")));
        while shell.idle() {}
        assert!(!shell.idle(), "made once");
        shell.last_book.clear();
        shell.go_home(&mut renderer);
        let with_cover = renderer.framebuffer().clone();
        let book = shell.home.as_ref().unwrap();
        let thumbnail = book.thumbnail.clone().expect("the book has a cover");
        assert!(thumbnail.starts_with(root.join(crate::DATA_DIR)));

        // Without the cover the placeholder shows instead.
        shell.home.as_mut().unwrap().thumbnail = None;
        shell.redraw(&mut renderer, RefreshMode::Half);
        assert!(renderer.framebuffer() != &with_cover);
        // A broken thumbnail falls back to the placeholder too, and is not tried again.
        std::fs::write(&thumbnail, b"BM broken").unwrap();
        shell.home.as_mut().unwrap().thumbnail = Some(thumbnail);
        let placeholder = renderer.framebuffer().clone();
        shell.redraw(&mut renderer, RefreshMode::Half);
        assert!(renderer.framebuffer() == &placeholder);
        assert!(shell.home.as_ref().unwrap().thumbnail.is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_status_bar_shows_the_battery_charge() {
        let root = card("battery");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let State::Reader(reader) = &shell.state else { panic!("not in the book") };
        assert_eq!(reader.battery, Some(Some(75)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_library_starts_at_the_books_folder() {
        let root = card("booksfolder");
        std::fs::create_dir_all(root.join("books/Фантастика")).unwrap();
        std::fs::write(root.join("books/Фантастика/story.txt"), "Text.\n\n".repeat(50)).unwrap();
        std::fs::write(root.join("books/note.txt"), "A note.").unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.browser.row_names(), ["Фантастика", "note.txt"], "/books, not the whole card");
        // Back at the top goes home; the library opens at its folder again.
        press(&mut shell, &mut renderer, Button::Back);
        assert!(matches!(shell.state, State::Home));
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.browser.row_names(), ["Фантастика", "note.txt"]);

        // In the settings of a book: the books folder row, from /books to the next folder of
        // the card, then to the whole card.
        while shell.browser.row_names()[shell.browser.selected()] != "note.txt" {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        while shell.menu_selection() != Some(settings_books_row(&shell.settings)) {
            press(&mut shell, &mut renderer, UP);
        }
        assert_eq!(shell.folders_available, ["books"], "hidden folders are not offered");
        press(&mut shell, &mut renderer, POWER);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        assert_eq!(edited.books_folder(), "", "after the last folder, the whole card");
        press(&mut shell, &mut renderer, Button::Back);
        leave_book(&mut shell, &mut renderer);
        let names = shell.browser.row_names();
        assert!(names.contains(&"books".to_string()) && names.contains(&"book.txt".to_string()), "{names:?}");
        let saved = std::fs::read_to_string(root.join(crate::DATA_DIR).join("settings.txt")).unwrap();
        assert!(saved.contains("books_folder=/\n"), "{saved}");

        // A books folder the card does not have: the whole card.
        std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "books_folder=/missing\n").unwrap();
        let shell = Shell::new(Rc::new(StdStorage), &root, "test");
        assert!(shell.browser.row_names().contains(&"book.txt".to_string()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_font_family_from_the_card_lays_the_book_out() {
        let root = card("cardfont");
        let family = root.join(crate::DATA_DIR).join("fonts/Big");
        std::fs::create_dir_all(&family).unwrap();
        let large = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../paperust-builtin-fonts/assets/reader_large.epdfont"
        ));
        std::fs::write(family.join("regular.epdfont"), large).unwrap();
        // Not a font: never offered as the size's family loads.
        std::fs::create_dir_all(root.join(crate::DATA_DIR).join("fonts/Broken")).unwrap();
        std::fs::write(root.join(crate::DATA_DIR).join("fonts/Broken/regular.epdfont"), b"EPDF").unwrap();

        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert_eq!(shell.fonts_available, ["Big", "Broken"]);
        while shell.menu_selection() != Some(settings_font_row(&shell.settings)) {
            press(&mut shell, &mut renderer, UP);
        }
        press(&mut shell, &mut renderer, POWER);
        let State::Settings(_, _, edited) = &shell.state else { panic!("not in the settings") };
        assert_eq!(edited.font_family(), "Big");
        while shell.menu_selection() != Some(SETTINGS_BACK) {
            press(&mut shell, &mut renderer, UP);
        }
        press(&mut shell, &mut renderer, POWER);
        while shell.idle() {}
        let big_pages = shell.reading_position().unwrap().1;
        assert!(big_pages > builtin_pages, "{big_pages} pages in the large font, {builtin_pages} before");
        assert!(matches!(&shell.card_font, Some((name, Some(_))) if name == "Big"));
        let saved = std::fs::read_to_string(root.join(crate::DATA_DIR).join("settings.txt")).unwrap();
        assert!(saved.contains("reader_font_small=Big"), "{saved}");

        // The same book on the next start: the family is loaded again, the pages are kept.
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position().unwrap().1, big_pages);

        // A broken family falls back to the built-in font.
        std::fs::write(root.join(crate::DATA_DIR).join("settings.txt"), "reader_font_small=Broken\n").unwrap();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        while shell.idle() {}
        assert_eq!(shell.reading_position().unwrap().1, builtin_pages);
        assert!(matches!(&shell.card_font, Some((name, None)) if name == "Broken"), "the failure is remembered");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        // The card lists book.txt, empty.txt and novel.fb2; the first is selected.
        let start = shell.browser.selected();
        shell.handle(&mut renderer, InputEvent::Press(DOWN), clock());
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(DOWN), clock()), Action::None);
        assert_eq!(shell.browser.selected(), start + 1, "the long press itself does not step");
        assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(DOWN), clock()), Action::Refresh(RefreshMode::Fast));
        assert_eq!(shell.browser.selected(), start + 2);
        shell.handle(&mut renderer, InputEvent::Release { button: DOWN, long: true }, clock());
        assert_eq!(shell.handle(&mut renderer, InputEvent::Repeat(UP), clock()), Action::Refresh(RefreshMode::Fast));
        assert_eq!(shell.browser.selected(), start + 1);

        // In a book a repeat turns no page: holding is the chapter jump, once.
        while shell.browser.selected() != start {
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn opens_a_book_and_turns_pages() {
        let root = card("read");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        assert_eq!(start(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Full));
        assert_eq!(shell.reading_position(), None);

        // The first entry is book.txt.
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_to_the_last_page_and_stops() {
        let root = card("end");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn opens_an_fb2_book() {
        let root = card("fb2");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        // Entries: book.txt, empty.txt, novel.fb2.
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        // Three sections, each on its own page.
        assert_eq!(shell.reading_position(), Some((0, 3)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn long_work_shows_how_far_it_got() {
        let root = card("progress");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let filled = |renderer: &Renderer| {
            let y = renderer.screen_height() / 2 + renderer.line_height(paperust_builtin_fonts::UI) + 24 + 10;
            (0..renderer.screen_width())
                .filter(|x| renderer.pixel(*x, y) == Some(paperust_platform::Color::Black))
                .count()
        };
        let mut bars = vec![filled(&renderer)];
        loop {
            match shell.settle(&mut renderer) {
                Action::Refresh(RefreshMode::Fast) => bars.push(filled(&renderer)),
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        let shown = shell.open_book(&mut renderer, source);
        assert!(matches!(shell.state, State::Working(_)), "the place is looked for as long work");
        settle(&mut shell, &mut renderer, shown);
        assert!(matches!(shell.state, State::Message { home: false }));
        assert!(shell.last_book.load().is_none(), "an empty book is not the last one");
    }

    #[test]
    fn remembers_the_book_and_the_page_across_restarts() {
        let root = card("resume");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position(), None, "the browser shows after the book was closed");
        // The root starts with the recent books; the book is the newest.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position(), None);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position(), Some((27, total)), "the book opens on its page, fully laid out");
        assert!(shell.book_is_complete());
        assert!(!shell.idle(), "nothing is left to lay out");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn holding_up_or_down_jumps_between_chapters() {
        let root = card("chapters");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>"
                    .repeat(60)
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        hold(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.reading_position().unwrap().0, second);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_book_menu_lists_chapters_and_jumps_to_them() {
        let root = card("menu");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>"
                    .repeat(60)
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position().unwrap().0, third);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens the settings from a book, presses Power on the given rows, and applies.
    fn change_settings(shell: &mut Shell, renderer: &mut Renderer, rows: &[usize]) -> Action {
        press(shell, renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(shell, renderer, UP);
        }
        press(shell, renderer, POWER);
        for row in rows {
            while shell.menu_selection() != Some(*row) {
                press(shell, renderer, DOWN);
            }
            assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Fast));
        }
        while shell.menu_selection() != Some(SETTINGS_BACK) {
            press(shell, renderer, DOWN);
        }
        press(shell, renderer, POWER)
    }

    #[test]
    fn changing_the_font_size_keeps_the_place_in_the_chapter() {
        let root = card("settings");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>"
                    .repeat(80)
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert_eq!(change_settings(&mut shell, &mut renderer, &[1, 1]), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu(), "applying returns to the book");
        while shell.idle() {}
        let (large_page, large_total) = shell.reading_position().unwrap();
        assert!(large_total > total, "larger type makes more pages: {large_total} after {total}");
        assert_eq!(shell.current_chapter(), Some(1), "still in the second chapter");
        let (before, after) = (page * 1000 / total, large_page * 1000 / large_total);
        assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");

        // The settings are saved: a restart uses them and opens on the same page.
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position(), Some((large_page, large_total)));

        // Back to Small: Large -> Extra small -> Small. The page is the old one, or next to it.
        change_settings(&mut shell, &mut renderer, &[1, 1]);
        while shell.idle() {}
        let (small_page, small_total) = shell.reading_position().unwrap();
        assert_eq!(small_total, total);
        assert!(small_page.abs_diff(page) <= 2, "page {small_page} after {page}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn changing_the_margins_keeps_the_place_in_the_chapter() {
        let root = card("margins");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Эиусмод циллум жюрем оккаекат нулла цыфэлю эа долоре лаборум дуис инцидидунт цыфэлю.</p>"
                    .repeat(80)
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert_eq!(change_settings(&mut shell, &mut renderer, &[6]), Action::Refresh(RefreshMode::Half));
        while shell.idle() {}
        let (wide_page, wide_total) = shell.reading_position().unwrap();
        assert!(wide_total > total, "wide margins make more pages: {wide_total} after {total}");
        assert_eq!(shell.current_chapter(), Some(1), "still in the second chapter");
        let (before, after) = (page * 1000 / total, wide_page * 1000 / wide_total);
        assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");

        // Wide -> Narrow: 8 pixels wider than at first, so no more pages.
        change_settings(&mut shell, &mut renderer, &[6]);
        while shell.idle() {}
        let (narrow_page, narrow_total) = shell.reading_position().unwrap();
        assert!(narrow_total <= total, "narrow margins make no more pages: {narrow_total} after {total}");
        assert_eq!(shell.current_chapter(), Some(1));
        let after = narrow_page * 1000 / narrow_total;
        assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unchanged_settings_return_to_the_menu() {
        let root = card("nosettings");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, DOWN);
        let page = shell.reading_position().unwrap();
        // Change a setting and change it back: alignment has two values.
        change_settings(&mut shell, &mut renderer, &[2, 2]);
        assert!(shell.in_book_menu());
        assert_eq!(shell.menu_selection(), Some(MENU_SETTINGS));
        assert_eq!(shell.reading_position().unwrap(), page);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_bookmark_finds_its_words_again_after_the_font_changes() {
        let root = card("bookmarks");
        write_three_chapters(&root);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        change_settings(&mut shell, &mut renderer, &[1]);
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
        let (text, _) = shell.page_and_bookmarks();
        assert!(text.split(' ').any(|word| word == first_word), "{first_word} is on the page: {text}");
        assert_eq!(shell.current_chapter(), Some(1));

        // On the bookmarked page the row removes it.
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
        assert!(shell.page_and_bookmarks().1.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_bookmark_without_a_chapter_is_found_again_and_can_be_removed() {
        let root = card("plainbookmark");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..5 {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
        // Another layout: the page is a guess until the bookmark is used, then it is exact
        // again and the menu offers to remove it.
        change_settings(&mut shell, &mut renderer, &[1]);
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_FIRST_BOOKMARK);
        press(&mut shell, &mut renderer, POWER);
        tap_row(&mut shell, &mut renderer, MENU_BOOKMARK);
        assert!(shell.page_and_bookmarks().1.is_empty(), "the bookmark is removed, not doubled");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn text_smoothing_asks_for_gray_planes_without_a_new_layout() {
        let root = card("smoothing");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Fast));
        let (page, total) = shell.reading_position().unwrap();

        // Text smoothing is the seventh setting; it changes no page, so the book is not laid
        // out again and no message is shown.
        assert_eq!(
            change_settings(&mut shell, &mut renderer, &[7]),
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_landscape_book_turns_by_touch_and_its_menu_stays_portrait() {
        let root = card("landscape");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..3 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let portrait_page = shell.reading_position().unwrap().0;
        assert_eq!(renderer.screen_width(), 480);

        // Reading orientation is the eighth setting: Portrait -> Landscape CW. The book is laid
        // out again for a screen 800 wide, near the same place.
        assert_eq!(change_settings(&mut shell, &mut renderer, &[8]), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu());
        assert_eq!((renderer.screen_width(), renderer.screen_height()), (800, 480));
        let page = shell.reading_position().unwrap().0;
        assert!(page <= portrait_page + 1, "near the same place: {page} after {portrait_page}");
        // The lines run past the width of a portrait screen.
        let inked =
            (600..780).any(|x| (20..400).any(|y| renderer.pixel(x, y) == Some(paperust_platform::Color::Black)));
        assert!(inked, "text reaches the right part of the landscape page");

        // Touch zones are thirds of the landscape screen.
        assert_eq!(tap(&mut shell, &mut renderer, 750, 240), Action::Refresh(RefreshMode::Fast));
        assert_eq!(shell.reading_position().unwrap().0, page + 1);
        assert_eq!(tap(&mut shell, &mut renderer, 50, 240), Action::Refresh(RefreshMode::Fast));
        assert_eq!(shell.reading_position().unwrap().0, page);

        // The menu is in portrait, and the page turns again when it closes.
        assert_eq!(tap(&mut shell, &mut renderer, 400, 240), Action::Refresh(RefreshMode::Half));
        assert!(shell.in_book_menu());
        assert_eq!(renderer.screen_width(), 480);
        press(&mut shell, &mut renderer, Button::Back);
        assert_eq!(renderer.screen_width(), 800);

        // Landscape CCW is the panel's own layout: a touch point is a screen point.
        change_settings(&mut shell, &mut renderer, &[8, 8]);
        assert_eq!(renderer.orientation(), Orientation::LandscapeCounterClockwise);
        let page = shell.reading_position().unwrap().0;
        assert_eq!(
            shell.handle(&mut renderer, InputEvent::Tap { x: 750, y: 240 }, clock()),
            Action::Refresh(RefreshMode::Fast)
        );
        assert_eq!(shell.reading_position().unwrap().0, page + 1);

        // Sleep and the wake-up screen are in portrait too.
        shell.handle(&mut renderer, InputEvent::LongPress(POWER), clock());
        assert_eq!(renderer.screen_width(), 480);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn russian_is_chosen_without_a_new_layout() {
        let root = card("language");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        let english_library = renderer.framebuffer().clone();
        press(&mut shell, &mut renderer, POWER);
        let position = shell.reading_position().unwrap();
        press(&mut shell, &mut renderer, POWER);
        let english_menu = renderer.framebuffer().clone();
        press(&mut shell, &mut renderer, Button::Back);

        // Language is the ninth setting; it changes no page.
        assert_eq!(change_settings(&mut shell, &mut renderer, &[9]), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu());
        assert_eq!(shell.reading_position().unwrap(), position);
        assert_eq!(shell.settings.language(), crate::strings::Language::Russian);
        press(&mut shell, &mut renderer, POWER);
        assert!(renderer.framebuffer() != &english_menu, "the menu is in Russian");
        tap_row(&mut shell, &mut renderer, MENU_LIBRARY);
        assert!(renderer.framebuffer() != &english_library, "the library is in Russian");
        // The choice is kept.
        assert_eq!(
            Shell::new(Rc::new(StdStorage), &root, "test").settings.language(),
            crate::strings::Language::Russian
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_book_without_chapters_has_a_menu_of_six_rows() {
        let root = card("plainmenu");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
        for _ in 0..MENU_FIRST_BOOKMARK {
            press(&mut shell, &mut renderer, DOWN);
        }
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE), "six rows wrap around");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_book_without_chapters_ignores_chapter_jumps() {
        let root = card("nochapters");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_lost_page_file_does_not_lose_the_place() {
        let root = card("lost");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..30 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let page_thirty = renderer.framebuffer().clone();
        drop(shell);

        // The page file is gone, as after a power loss before it reached the card.
        for book in std::fs::read_dir(root.join(".config/paperust/cache")).unwrap().flatten() {
            std::fs::write(book.path().join("pages.bin"), b"").unwrap();
        }
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.reading_position().map(|(page, _)| page), Some(30));
        // Only the page count in the status bar may differ; compare after it settles.
        while shell.idle() {}
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, UP);
        let restored = renderer.framebuffer().clone();
        let mut reference = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut reference, &mut renderer);
        assert!(renderer.framebuffer() == &restored, "a restart shows the same page");
        assert!(restored != page_thirty || shell.book_is_complete());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn asleep_on_external_power_the_clock_shows() {
        let root = card("clock");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert!(!shell.session.is_active());
        let mut expected = super::tests::renderer();
        let view = paperust_ui::ClockView {
            utc_seconds: 1_772_892_309,
            utc_offset: 0,
            use_24h: true,
            date_format: 0,
            battery_percent: -1,
            external_power: true,
            weekdays: [b"SUN", b"MON", b"TUE", b"WED", b"THU", b"FRI", b"SAT"],
            not_set: b"Time not synced",
            hint: b"Hold Power to wake",
        };
        paperust_ui::draw_clock(&mut expected, &paperust_ui::Theme::light(), &view);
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
        assert!(shell.session.is_active());
        assert!(shell.reading_position().is_some());

        // Unplugged while the clock shows: the usual sleep.
        assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Full));
        shell.set_clock(Some(1_772_892_400), false);
        assert_eq!(shell.tick(&mut renderer), Action::Sleep);
        assert!(!shell.shows_clock());
        assert_eq!(shell.tick(&mut renderer), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn asleep_on_battery_in_power_saving_the_clock_sleeps_with_a_timer() {
        let root = card("clock-battery");
        let data = root.join(crate::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.txt"), "clock_on_battery=Power saving\nlanguage=Russian\nutc_offset=3\n")
            .unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
                utc_offset: 3,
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_time_zone_is_a_setting() {
        let root = card("time-zone");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        // In the settings of the open book.
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        let row = settings_time_zone_row(&shell.settings);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
        for _ in 0..3 {
            press(&mut shell, &mut renderer, POWER);
        }
        while shell.menu_selection() != Some(SETTINGS_BACK) {
            press(&mut shell, &mut renderer, UP);
        }
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.settings.utc_offset(), 3);
        assert_eq!(Settings::load(&StdStorage, &shell.data_root).utc_offset(), 3);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Reader(_)));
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
        assert!(matches!(shell.state, State::Reader(_)), "wakes in the book");

        // Long work under way keeps it awake.
        let book = shell.reading_position();
        let reader = std::mem::replace(&mut shell.state, State::Browser);
        let source = paperust_formats::BookSource::file(root.join("book.txt"));
        shell.state = State::Working(Work::Reopen(source));
        assert_eq!(shell.idle_sleep(&mut renderer, pressed + 5 * TEN_MINUTES), Action::None);
        shell.state = reader;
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
        shell.settings = Settings::parse("auto_sleep=Never\n");
        assert_eq!(shell.idle_sleep(&mut renderer, now() + 100 * TEN_MINUTES), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_front_light_follows_its_settings_and_goes_off_to_sleep() {
        let root = card("front-light");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        let off = crate::Light { brightness: 0, warmth: 50, smooth: false };
        assert_eq!(shell.front_light(), off);
        shell.set_front_light(true);
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Reader(_)));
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
        assert_eq!(Settings::load(&StdStorage, &shell.data_root).brightness(), 30);
        // The bookmark row comes after them.
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert!(matches!(shell.state, State::Reader(_)));
        let State::Reader(reader) = &shell.state else { unreachable!() };
        assert!(reader.bookmark_here().is_some(), "the bookmark row added one");

        // The settings: the four rows after the saved networks; a change shows while editing.
        press(&mut shell, &mut renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        let first = settings_light_row(&shell.settings);
        while shell.menu_selection() != Some(first) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.front_light().brightness, 40, "shown while edited");
        for row in 1..4 {
            press(&mut shell, &mut renderer, DOWN);
            assert_eq!(shell.menu_selection(), Some(first + row));
            press(&mut shell, &mut renderer, POWER);
        }
        // The last row: down wraps to the top.
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.menu_selection(), Some(SETTINGS_BACK));
        press(&mut shell, &mut renderer, POWER);
        assert!(shell.settings.smooth_light());
        assert_eq!(shell.settings.light_timer_ms(), Some(30_000));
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
        let reader = std::mem::replace(&mut shell.state, State::Browser);
        let mut edited = shell.settings.clone();
        for _ in 0..4 {
            edited.step_light(2);
        }
        assert_eq!(edited.light_timer_ms(), None);
        let mut half_minute = edited.clone();
        half_minute.step_light(2);
        shell.state = State::Settings(None, ListState::at(0), edited);
        let typed = now();
        assert_eq!(shell.idle_sleep(&mut renderer, typed + 600_000), Action::None);
        assert_eq!(shell.front_light().brightness, 40, "no timer while edited");
        shell.state = State::Settings(None, ListState::at(0), half_minute);
        shell.idle_sleep(&mut renderer, typed + 600_001);
        assert_eq!(shell.front_light().brightness, 0, "the edited 30 s");
        shell.state = reader;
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_radio_keeps_the_device_awake() {
        const FIVE_MINUTES: u64 = 300_000;
        let root = card("auto-sleep-radio");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.settings = Settings::parse("auto_sleep=5 min\n");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn long_work_counts_to_its_end() {
        const TEN_MINUTES: u64 = 600_000;
        let root = card("auto-sleep-work");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        let started = now();
        assert_eq!(shell.idle_sleep(&mut renderer, started), Action::None);
        // Work that runs past the time of the auto-sleep within one pass of the loop.
        let source = paperust_formats::BookSource::file(root.join("book.txt"));
        shell.state = State::Working(Work::Reopen(source));
        while shell.settle(&mut renderer) != Action::None {}
        assert!(matches!(shell.state, State::Reader(_)));
        let done = started + 2 * TEN_MINUTES;
        assert_eq!(shell.idle_sleep(&mut renderer, done), Action::None, "not at once after the work");
        assert_eq!(shell.idle_sleep(&mut renderer, done + TEN_MINUTES - 1), Action::None);
        assert_eq!(shell.idle_sleep(&mut renderer, done + TEN_MINUTES), Action::Sleep);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_time_syncs_from_the_settings_over_a_station() {
        let root = card("time-sync");
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        // In the settings of the open book.
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(&mut shell, &mut renderer, DOWN);
        }
        press(&mut shell, &mut renderer, POWER);
        let row = settings_sync_time_row(&shell.settings);
        while shell.menu_selection() != Some(row) {
            press(&mut shell, &mut renderer, DOWN);
        }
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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        // The link drops: the sync stops, and runs again when it is back.
        shell.net_event(&mut renderer, NetEvent::Lost);
        assert_eq!(shell.service(), None);
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
        assert_eq!(shell.service(), Some(Service::Time));
        // A failure; Power tries again.
        let failed = shell.net_event(&mut renderer, NetEvent::Time(TimeStatus::Failed));
        assert_eq!(failed, Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), Some(Service::Time));
        let synced = NetEvent::Time(TimeStatus::Synced { utc_seconds: 1_797_206_400 });
        assert_eq!(shell.net_event(&mut renderer, synced.clone()), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None, "done");
        assert_eq!(shell.net_event(&mut renderer, synced), Action::None, "only once");
        for language in [crate::strings::Language::English, crate::strings::Language::Russian] {
            transfer(&mut shell).draw(&mut renderer, language);
        }
        // Power leaves for the settings, on the row, with the radio off.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert_eq!(shell.menu_selection(), Some(row));
        assert!(shell.in_book_menu());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_changed_book_is_laid_out_again() {
        let root = card("changed");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_empty_file_shows_a_message_and_returns() {
        let root = card("empty");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.reading_position(), None);
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half), "any button goes back");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_long_power_press_sleeps_from_anywhere() {
        let root = card("sleep");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power), clock()), Action::Sleep);
        // The release of a long press must not open the selected entry.
        let release = InputEvent::Release { button: Button::Power, long: true };
        assert_eq!(shell.handle(&mut renderer, release, clock()), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens "File transfer" from home through the list of applications.
    fn open_transfer(shell: &mut Shell, renderer: &mut Renderer) {
        shell.start(renderer, clock());
        shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
        while !matches!(&shell.state, State::Apps(list) if list.selected == TRANSFER_ROW) {
            press(shell, renderer, DOWN);
        }
        assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert!(matches!(shell.state, State::Transfer(..)));
        assert_eq!(shell.take_net_request(), None, "the radio stays off on the mode list");
    }

    fn saved_networks(root: &std::path::Path, networks: &[(&str, &str)]) {
        let mut store = crate::wifi::WifiStore::new(Rc::new(StdStorage), &root.join(crate::DATA_DIR));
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        let mut store = crate::wifi::WifiStore::new(Rc::new(StdStorage), &root.join(crate::DATA_DIR));
        store.load();
        let order: Vec<&[u8]> = store.credentials().iter().map(|credential| credential.ssid.as_slice()).collect();
        assert_eq!(order, [b"Second".as_slice(), b"First"], "the network that answered is promoted");

        // A late answer that does not fit the screen changes nothing.
        assert_eq!(shell.net_event(&mut renderer, NetEvent::HotspotFailed), Action::None);
        // The link drops: the server stops, the screen stays; it comes back, the server too.
        assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::Refresh(RefreshMode::Half));
        assert!(!serving(&shell));
        assert!(matches!(shell.state, State::Transfer(..)));
        assert_eq!(shell.net_event(&mut renderer, NetEvent::Lost), Action::None);
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "192.168.1.8".into() });
        assert!(serving(&shell));

        // Back stops the radio once and returns to the list of applications.
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert_eq!(shell.take_net_request(), None);
        assert!(!serving(&shell));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == TRANSFER_ROW));
        assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.1".into() }), Action::None);
        assert_eq!(shell.take_net_request(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn when_every_saved_network_fails_the_modes_return() {
        let root = card("transfer-failed");
        saved_networks(&root, &[("First", "one"), ("Second", "two")]);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_transfer(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), connect("First", "one"));
        shell.net_event(&mut renderer, NetEvent::Failed);
        assert_eq!(shell.take_net_request(), connect("Second", "two"));
        assert_eq!(shell.net_event(&mut renderer, NetEvent::Failed), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(!serving(&shell));
        assert!(matches!(shell.state, State::Transfer(..)));
        // Back on the mode list leaves; the radio is told to stop once more.
        press(&mut shell, &mut renderer, Button::Back);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(shell.state, State::Apps(_)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_hotspot_serves_until_the_device_sleeps() {
        let root = card("transfer-hotspot");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert!(matches!(shell.state, State::Apps(_)));
        assert_eq!(shell.take_net_request(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_connection_can_be_cancelled() {
        let root = card("transfer-cancel");
        saved_networks(&root, &[("Home", "secret")]);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_transfer(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), connect("Home", "secret"));
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(shell.state, State::Transfer(..)));
        // The answer to the cancelled request is ignored.
        assert_eq!(shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() }), Action::None);
        assert!(!serving(&shell));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn transfer(shell: &mut Shell) -> &mut Transfer {
        let State::Transfer(transfer, ..) = &mut shell.state else { panic!("not on the file transfer screen") };
        transfer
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
        let mut store = crate::wifi::WifiStore::new(Rc::new(StdStorage), &shell.data_root);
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
        let mut store = crate::wifi::WifiStore::new(Rc::new(StdStorage), &root.join(crate::DATA_DIR));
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_transfer(&mut shell, &mut renderer);
        // Without saved networks "Join Network" is the first choice.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
        assert!(transfer(&mut shell).listed().is_none(), "scanning");
        // An empty answer is asked again twice ("Initializing WiFi..."), then shown.
        for _ in 0..2 {
            assert_eq!(
                shell.net_event(&mut renderer, NetEvent::ScanDone(Vec::new())),
                Action::Refresh(RefreshMode::Half)
            );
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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

        // Back returns to the modes on "Join Network" and turns the radio off.
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        // Power on "Join Network" again: a new scan, while Power during it returns.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Scan));
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(shell.state, State::Transfer(..)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_secured_network_takes_a_typed_password_which_yes_saves() {
        let root = card("transfer-typed");
        saved_networks(&root, &[("Saved", "stored")]);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saved_and_open_networks_join_without_the_keyboard_and_no_keeps_nothing() {
        let root = card("transfer-join");
        saved_networks(&root, &[("Saved", "stored")]);
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        assert!(matches!(shell.state, State::Transfer(..)));
        assert!(!serving(&shell), "the link went down during the question");
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.7".into() });
        assert!(serving(&shell));
        assert_eq!(stored(&root), [("Saved".into(), "stored".into())]);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        shell.start(&mut renderer, clock());
        let recent = |path: PathBuf| RecentBook {
            title: path.file_name().unwrap().to_string_lossy().into_owned(),
            source: paperust_formats::BookSource { path, entry: None },
            page: 1,
            total: 0,
        };
        for path in [root.join("novel.fb2"), root.join("shelf/inner.txt"), root.join("book.txt")] {
            shell.recent.record(recent(path)).unwrap();
        }
        shell.last_book.save(&recent(root.join("book.txt")).source).unwrap();
        std::fs::remove_file(root.join("book.txt")).unwrap();
        std::fs::remove_file(root.join("shelf/inner.txt")).unwrap();
        std::fs::remove_dir(root.join("shelf")).unwrap();

        // Paths the server never gives change nothing.
        shell.forget_deleted(vec!["/../book.txt".into(), "/".into()]);
        assert_eq!(shell.recent.load().len(), 3);
        shell.forget_deleted(vec!["/book.txt".into(), "/shelf".into()]);
        let titles: Vec<String> = shell.recent.load().into_iter().map(|book| book.title).collect();
        assert_eq!(titles, ["novel.fb2"]);
        assert_eq!(shell.last_book.stored(), None, "the last book was deleted");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_the_server_screen_with_a_link_serves() {
        let root = card("transfer-serving");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens "Calibre Sync" from home through the list of applications.
    fn open_calibre(shell: &mut Shell, renderer: &mut Renderer) {
        shell.start(renderer, clock());
        shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
        while !matches!(&shell.state, State::Apps(list) if list.selected == CALIBRE_ROW) {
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        let recent = RecentBook {
            title: "book.txt".into(),
            source: paperust_formats::BookSource { path: root.join("book.txt"), entry: None },
            page: 1,
            total: 0,
        };
        shell.recent.record(recent).unwrap();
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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

        // The book made the books folder: the library starts there now.
        std::fs::create_dir_all(root.join("books")).unwrap();
        std::fs::write(root.join("books/a.epub"), "epub").unwrap();
        assert_eq!(calibre_event(&mut shell, &mut renderer, Received), Action::Refresh(RefreshMode::Half));
        assert_eq!(calibre_event(&mut shell, &mut renderer, Received), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.browser.root(), root, "listed again only when shown");
        // A deleted book leaves the recent list.
        std::fs::remove_file(root.join("book.txt")).unwrap();
        assert_eq!(calibre_event(&mut shell, &mut renderer, Deleted { path: "/book.txt".into() }), Action::None);
        assert!(shell.recent.load().is_empty());

        // Calibre closes after a book: complete; the session is over.
        assert_eq!(calibre_event(&mut shell, &mut renderer, Disconnected), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        assert_eq!(calibre_event(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
        // Power starts it again, without a word to the radio.
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), Some(Service::Calibre));
        assert_eq!(shell.take_net_request(), None);
        assert_eq!(calibre_event(&mut shell, &mut renderer, NotFound), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

        // Back leaves for its row and turns the radio off.
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == CALIBRE_ROW));
        assert_eq!(shell.service(), None);
        shell.open_library(&mut renderer);
        assert_eq!(shell.browser.root(), root.join("books"));
        assert_eq!(shell.browser.row_names(), ["a.epub"]);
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
        assert_eq!(shell.service(), Some(Service::Calibre));

        // A failure is shown; Power tries again.
        let failed = calibre(Failed(crate::CalibreFailure::Card));
        assert_eq!(shell.net_event(&mut renderer, failed), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.service(), Some(Service::Calibre));
        // Power while the session runs stops it, as Back does.
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == CALIBRE_ROW));

        // Sleep stops the radio before the device sleeps.
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        shell.take_net_request();
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.3".into() });
        assert_eq!(shell.service(), Some(Service::Calibre));
        assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert_eq!(shell.service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn calibre_news_elsewhere_only_keeps_the_library_current() {
        let root = card("calibre-elsewhere");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        start(&mut shell, &mut renderer);
        std::fs::create_dir_all(root.join("books")).unwrap();
        assert_eq!(calibre_event(&mut shell, &mut renderer, crate::CalibreStatus::Received), Action::None);
        assert_eq!(shell.browser.root(), root.join("books"));
        assert_eq!(calibre_event(&mut shell, &mut renderer, crate::CalibreStatus::NotFound), Action::None);
        assert_eq!(shell.service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens "LocalSend" from home through the list of applications.
    fn open_localsend(shell: &mut Shell, renderer: &mut Renderer) {
        shell.start(renderer, clock());
        shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
        while !matches!(&shell.state, State::Apps(list) if list.selected == LOCALSEND_ROW) {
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_localsend(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), connect("Home", "secret"));
        assert_eq!(localsend(&mut shell, &mut renderer, Ready), Action::None, "not yet");
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
        assert_eq!(shell.service(), Some(Service::LocalSend));
        assert_eq!(localsend(&mut shell, &mut renderer, Ready), Action::None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

        let receiving = |received| Receiving { name: "a.epub".into(), received, total: 10_000 };
        assert_eq!(localsend(&mut shell, &mut renderer, receiving(0)), Action::Refresh(RefreshMode::Half));
        assert_eq!(localsend(&mut shell, &mut renderer, receiving(5_000)), Action::Refresh(RefreshMode::Fast));
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        let received = Received { path: "/received/a.epub".into(), name: "a.epub".into() };
        assert_eq!(localsend(&mut shell, &mut renderer, received), Action::Refresh(RefreshMode::Half));
        assert!(shell.library_stale, "the library lists it when shown");
        assert_eq!(localsend(&mut shell, &mut renderer, Dropped), Action::Refresh(RefreshMode::Half));
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        assert_eq!(shell.service(), Some(Service::LocalSend), "a broken file does not stop the receiver");

        // The link drops and returns: the receiver stops and starts again. What it stored
        // before it stopped still counts.
        shell.net_event(&mut renderer, NetEvent::Lost);
        assert_eq!(shell.service(), None);
        assert_eq!(localsend(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
        let late = Received { path: "/received/b.epub".into(), name: "b.epub".into() };
        assert_eq!(localsend(&mut shell, &mut renderer, late), Action::Refresh(RefreshMode::Half));
        assert_eq!(transfer(&mut shell).localsend_files(), Some(2));
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
        assert_eq!(shell.service(), Some(Service::LocalSend));

        // A failed start is shown; Power tries again; Power while it runs leaves.
        assert_eq!(localsend(&mut shell, &mut renderer, Failed), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        assert_eq!(localsend(&mut shell, &mut renderer, receiving(1)), Action::None, "late news is ignored");
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.service(), Some(Service::LocalSend));
        assert_eq!(shell.take_net_request(), None);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == LOCALSEND_ROW));
        assert_eq!(shell.service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn localsend_serves_on_the_hotspot() {
        let root = card("localsend-hotspot");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_localsend(&mut shell, &mut renderer);
        // Without saved networks: Back, "Join Network", "Create Hotspot".
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::StartHotspot));
        let started = NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "192.168.4.1".into() };
        assert_eq!(shell.net_event(&mut renderer, started.clone()), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.service(), Some(Service::LocalSend), "LocalSend, not the web server");
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        shell.net_event(&mut renderer, NetEvent::Lost);
        assert_eq!(shell.service(), None);
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.9".into() });
        assert_eq!(shell.service(), None, "the hotspot comes back as the hotspot");
        shell.net_event(&mut renderer, started);
        assert_eq!(shell.service(), Some(Service::LocalSend));
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == LOCALSEND_ROW));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens "Printer" from home through the list of applications.
    fn open_printer(shell: &mut Shell, renderer: &mut Renderer) {
        shell.start(renderer, clock());
        shell.home_choice(renderer, paperust_ui::HomeHit::Apps);
        while !matches!(&shell.state, State::Apps(list) if list.selected == PRINTER_ROW) {
            press(shell, renderer, DOWN);
        }
        assert_eq!(PRINTER_ROW, APPS_ROWS - 1, "the last row");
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
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
        open_printer(&mut shell, &mut renderer);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), connect("Home", "secret"));
        shell.net_event(&mut renderer, NetEvent::Connected { ip: "10.0.0.2".into() });
        assert_eq!(shell.service(), Some(Service::Printer));
        assert_eq!(printer(&mut shell, &mut renderer, Ready), Action::None);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);

        // Paging from the details: the newest first, then older; the broken one says so.
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
        assert_eq!(transfer(&mut shell).printer_view(), Some((0, Some("print-000010.bmp".into()))));
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::None, "the newest");
        assert_eq!(press(&mut shell, &mut renderer, Button::Up), Action::Refresh(RefreshMode::Half));
        assert_eq!(transfer(&mut shell).printer_view(), Some((0, Some("print-000003.bmp".into()))));
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);
        // Back returns to the details, not out.
        assert_eq!(press(&mut shell, &mut renderer, Button::Back), Action::Refresh(RefreshMode::Half));
        assert_eq!(transfer(&mut shell).printer_view(), Some((0, None)));

        // A job: the page shows at once.
        assert_eq!(printer(&mut shell, &mut renderer, Printing), Action::Refresh(RefreshMode::Half));
        std::fs::write(root.join("printouts/print-000011.bmp"), white_bmp(480, 800)).unwrap();
        let printed = Printed { paths: vec!["/printouts/print-000011.bmp".into()] };
        assert_eq!(printer(&mut shell, &mut renderer, printed), Action::Refresh(RefreshMode::Full));
        assert_eq!(transfer(&mut shell).printer_view(), Some((1, Some("print-000011.bmp".into()))));
        assert!(shell.library_stale);
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        assert_eq!(printer(&mut shell, &mut renderer, PrintFailed), Action::None, "the page stays");
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(transfer(&mut shell).printer_view(), Some((1, None)), "Power: the details");
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::English);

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
        transfer(&mut shell).draw(&mut renderer, crate::strings::Language::Russian);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.service(), Some(Service::Printer));
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.take_net_request(), Some(NetRequest::Stop));
        assert!(matches!(&shell.state, State::Apps(list) if list.selected == PRINTER_ROW));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_printer_serves_on_the_hotspot() {
        let root = card("printer-hotspot");
        let mut renderer = renderer();
        let mut shell = Shell::new(Rc::new(StdStorage), &root, "test");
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
        std::fs::remove_dir_all(&root).unwrap();
    }
}
