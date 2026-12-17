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
mod tests;
