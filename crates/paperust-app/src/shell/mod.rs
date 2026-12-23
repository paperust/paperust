//! The application: a home screen, a file browser and a book reader, driven by three buttons
//! and, on some boards, a touch screen.
//!
//! The shell keeps the screens on a stack ([`Nav`]) and gives the events of the platform to the
//! one on top ([`crate::screens`] tells what each does); what they share is the [`Ctx`]. It
//! carries out what the screen asks for ([`Transition`]) and draws the frame, and keeps for
//! itself what is not a screen's: long work ([`opening`]), sleep and the clock ([`power`]), the
//! panel's refreshes and the gray planes of a page. Holding Power sends the device to sleep from
//! anywhere. The open book and the page are remembered, so the device wakes up where the reader
//! stopped.
//!
//! On a board whose memory holds the book or the radio but not both (the C3, D8), the open book
//! closes before the radio goes on and opens again on its place when the radio is off: the
//! screens over it stay, and only one network service runs at a time.

mod opening;
mod power;

use std::path::PathBuf;
use std::sync::Arc;

use paperust_gfx::{Canvas, Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_hal::storage::Storage;
use paperust_platform::{Button, InputEvent, Profile};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::library::book_dir;
use crate::screens::home::Home;
use crate::screens::import_question::ImportQuestion;
use crate::screens::library::Library;
use crate::screens::message::{Message, Notice, Return};
use crate::screens::reading::Reading;
use crate::screens::{Drawn, Event, Kind, Nav, Screen, Transition};
use crate::strings::Text;
use crate::transfer::{CalibreStatus, LocalSendStatus, NetEvent, NetRequest, PrinterStatus, Service};
use crate::{Action, Plane};

pub(crate) use opening::{Opening, Work};
use power::{Activity, Power};

/// A half refresh replaces the fast one after this many page turns, to clear ghosting.
const TURNS_PER_CLEAN_REFRESH: u32 = 10;

/// A plane without anything on it: white, or no gray pixels.
fn empty_plane(plane: Plane) -> paperust_platform::Color {
    match plane {
        Plane::Bw | Plane::BwWithoutImages => paperust_platform::Color::White,
        Plane::GrayLsb | Plane::GrayMsb => paperust_platform::Color::Black,
    }
}

pub struct Shell {
    /// What the screens share.
    ctx: Ctx,
    /// Awake, the clock instead of sleep, or asleep.
    power: Power,
    /// When the device was last in use, for the auto-sleep and the light timer.
    activity: Activity,
    /// UTC seconds of the platform's clock, `None` without one, and whether external power is
    /// connected: with both, the clock shows instead of the sleep screen.
    wall_clock: Option<i64>,
    external_power: bool,
    /// The book whose thumbnail was last made or looked for in idle time.
    thumbnail_tried: Option<paperust_formats::BookSource>,
    /// Size of the screen in portrait, which bounds the cover.
    screen: (i32, i32),
    /// The screens, the one on top on the screen.
    nav: Nav,
    /// The long work the screen on top ([`Working`]) announces, which [`Shell::settle`] does.
    work: Option<Work>,
    /// Pages turned since the panel was last cleaned, across books.
    turns: u32,
    /// The framebuffer holds the black-and-white frame of the open page, as drawn last.
    bw_drawn: bool,
    /// The orientation of the frame drawn last, which is the one on the panel: touch points
    /// are mapped with it, the gray planes of a page are drawn in it, and the platform shows
    /// the frame in it ([`Shell::shown_orientation`]).
    shown: Orientation,
    /// The open book, closed with its place saved while the radio is on, on a board that does
    /// not keep it then ([`paperust_platform::Limits::book_with_radio`]); the screens over it
    /// stay on the stack, and it opens again under them when the radio is off.
    parked: Option<paperust_formats::BookSource>,
}

impl Shell {
    /// `sd_root` is the mount point of the SD card in `storage`, through which the shell reaches
    /// every file it reads or writes; working files go to [`crate::DATA_DIR`] on it.
    pub fn new(storage: Arc<dyn Storage>, sd_root: impl Into<PathBuf>, footer: impl Into<String>) -> Self {
        let sd_root = sd_root.into();
        crate::migrate_old_data(&*storage, &sd_root);
        crate::import::import(&storage, &sd_root);
        Self {
            ctx: Ctx::new(storage, sd_root, footer.into()),
            power: Power::Awake { light_off: false },
            activity: Activity::default(),
            wall_clock: None,
            external_power: false,
            thumbnail_tried: None,
            screen: (480, 800),
            nav: Nav::new(Box::new(Home)),
            work: None,
            turns: 0,
            bw_drawn: false,
            shown: Orientation::Portrait,
            parked: None,
        }
    }

    /// Gives the source of random bytes for the secrets the reader shows: the hotspot password
    /// and the access code of the web server. Without one they come from the operating
    /// system's generator ([`paperust_hal::SystemRng`]).
    pub fn set_random(&mut self, source: impl paperust_hal::Rng + 'static) {
        self.ctx.random = Box::new(source);
    }

    /// Gives the memory profile of the board, whose [`paperust_platform::Limits`] the shell
    /// keeps to; without it, [`Profile::Full`].
    pub fn set_profile(&mut self, profile: Profile) {
        self.ctx.set_limits(profile.limits());
    }

    /// Gives the size of the largest block the allocator can give now, which the custom sleep
    /// image needs before it is converted ([`paperust_platform::Limits::sleep_image_block`]),
    /// a note before it opens ([`paperust_platform::Limits::note_block`]) and a pattern file of
    /// hyphenation before it is read ([`paperust_platform::Limits::hyphen_reserve`]). Without it
    /// none is held back for memory.
    pub fn set_largest_free_block(&mut self, probe: impl Fn() -> usize + Send + Sync + 'static) {
        let probe: std::sync::Arc<dyn Fn() -> usize + Send + Sync> = std::sync::Arc::new(probe);
        self.ctx.hyphen.with(|patterns| patterns.set_largest_free_block(Some(std::sync::Arc::clone(&probe))));
        self.ctx.largest_free_block = Some(probe);
    }

    /// Lets an open book be laid out on a thread of its own in idle time, on a board with a
    /// second processor; without it, on the thread of the shell.
    pub fn set_layout_thread(&mut self, options: crate::LayoutThread) {
        self.ctx.layout_thread = Some(options);
    }

    /// Ends the layout thread of the open book, if there is one: before the card goes down or
    /// the device restarts. The next idle time starts it again.
    pub fn stop_layout(&mut self) {
        if let Some(reader) = &mut self.ctx.book {
            reader.stop_layout();
        }
    }

    /// The hotspot password kept on the card, if there is one.
    pub fn stored_hotspot_password(&self) -> Option<String> {
        crate::secrets::load_hotspot_password(&*self.ctx.storage, &self.ctx.data_root)
    }

    /// The password of the hotspot, made once and kept on the card; `None` when it cannot be
    /// kept (the platform then does not start the hotspot). The platform asks for it with the
    /// radio on, if [`Self::stored_hotspot_password`] has none, so that a new one is random.
    pub fn hotspot_password(&mut self) -> Option<String> {
        crate::secrets::hotspot_password(&*self.ctx.storage, &self.ctx.data_root, &mut *self.ctx.random).ok()
    }

    /// The private key of the LocalSend certificate, made once and kept on the card; `None` when
    /// it cannot be kept. The platform asks for it with the radio on, so that a new one is random.
    pub fn localsend_key(&mut self) -> Option<[u8; crate::secrets::KEY_LEN]> {
        crate::secrets::localsend_key(&*self.ctx.storage, &self.ctx.data_root, &mut *self.ctx.random).ok()
    }

    /// The access code the web server requires while the file transfer screen serves; made
    /// anew for every visit of the screen, when its link comes up.
    pub fn web_access_code(&self) -> Option<&str> {
        self.nav.active().web_access_code()
    }

    /// What a book catalog is asked for while [`Shell::service`] is [`Service::Catalog`]. The
    /// platform does it with `paperust_net::opds::net::Driver` and answers with
    /// [`NetEvent::Catalog`]; one with another number replaces it.
    pub fn catalog_request(&self) -> Option<&crate::CatalogRequest> {
        self.nav.active().catalog_request()
    }

    /// The orientation of the frame the shell drew last, which the platform shows it in.
    pub fn shown_orientation(&self) -> Orientation {
        self.shown
    }

    /// A canvas for a frame in `orientation`, which becomes the orientation of the frame on
    /// the panel.
    fn frame<'r, 'f>(&mut self, renderer: &'r mut Renderer<'f>, orientation: Orientation) -> Canvas<'r, 'f> {
        self.shown = orientation;
        renderer.canvas(orientation)
    }

    /// Tells whether input waits, before a step of long work ([`crate::Step::Settle`]): the
    /// search of the target of a link stops for it, the input then acting on the screen under
    /// its message.
    pub fn set_input_waiting(&mut self, waiting: bool) {
        self.ctx.input_waiting = waiting;
    }

    /// Tells whether the board has a touch screen.
    pub fn set_touch_screen(&mut self, present: bool) {
        self.ctx.has_touch = present;
    }

    /// Tells whether the board has a front light.
    pub fn set_front_light(&mut self, present: bool) {
        self.ctx.has_front_light = present;
    }

    /// The name of the screen on top, or of the clock asleep on external power over it, for the
    /// log of a board.
    pub fn screen_name(&self) -> &'static str {
        if self.shows_clock() { "clock" } else { self.nav.top().name() }
    }

    /// The local time at the UTC moment `utc` in the time zone of the settings, as Unix seconds
    /// of a clock without a zone.
    pub fn local_seconds(&self, utc: i64) -> i64 {
        utc.saturating_add(i64::from(self.ctx.settings.time_zone().offset_at(utc)))
    }

    /// Tells whether the board has the row of buttons below the screen (Back, Confirm, Left and
    /// Right): the hints name Confirm and Left/Right then.
    pub fn set_button_row(&mut self, present: bool) {
        self.ctx.has_button_row = present;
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
        self.release_card_font(renderer);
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
        self.ctx.now_ms = now_ms;
        self.activity.active_ms = now_ms;
        self.activity.input_ms = now_ms;
        self.power = Power::Awake { light_off: false };
        let (width, height) = (renderer.framebuffer().width().into(), renderer.framebuffer().height().into());
        self.screen = (i32::min(width, height), i32::max(width, height));
        // Asleep with the radio on and the book closed for it: the radio is off now.
        if let Some(action) = self.resume_parked(renderer, true) {
            return action;
        }
        // The question about the imported PapyriX files comes before anything else, until it is
        // answered.
        if self.nav.top().kind() == Kind::Home
            && !self.ctx.import_answered
            && !crate::import::pending(&*self.ctx.storage, &self.ctx.data_root).is_empty()
        {
            self.show_alone(Box::new(ImportQuestion { yes: false }));
        }
        if self.nav.top().kind() == Kind::Home {
            if let Some(source) = self.ctx.last_book.load() {
                match self.ctx.begin_reader(&source, renderer) {
                    Ok(reader) if reader.is_opening() => {
                        return self.show_work(renderer, Work::Open(Box::new(reader), Opening::Start));
                    }
                    Ok(mut reader) => match reader.open_step() {
                        Ok(_) => {
                            self.ctx.book = Some(Box::new(reader));
                            self.show_alone(Box::new(Reading));
                        }
                        Err(AppError::FontLost) => return self.reopen_with_builtin_font(renderer, source),
                        Err(_) => self.ctx.last_book.clear(),
                    },
                    // A book that no longer opens is forgotten; home shows instead.
                    Err(_) => self.ctx.last_book.clear(),
                }
            }
            if self.nav.top().kind() == Kind::Home {
                self.ctx.load_home();
            }
        }
        // Waking on a book left open: a new session.
        if let Some(reader) = &self.ctx.book
            && !self.ctx.session.is_active()
        {
            self.ctx.session.begin(reader.source(), now_ms);
        }
        self.redraw(renderer, RefreshMode::Full)
    }

    /// Uses time without input: lays out more of the open book. Returns whether calling again
    /// would do more work; the platform may rest when it does not.
    pub fn idle(&mut self) -> bool {
        self.idle_or_yield(&mut || false)
    }

    /// [`Self::idle`], stopping the home-screen thumbnail when `should_yield` tells that input
    /// waits; the thumbnail is made at a later idle time then.
    pub fn idle_or_yield(&mut self, should_yield: &mut dyn FnMut() -> bool) -> bool {
        // On a small heap the layout waits while the source of a search is open.
        if self.ctx.limits.note_block.is_some()
            && self.ctx.search.as_deref().is_some_and(|search| search.scan.is_some())
        {
            return false;
        }
        // A board that only shows sleep (the remote image) goes on with its loop.
        if matches!(self.power, Power::Asleep { .. }) {
            return false;
        }
        let Some(reader) = self.ctx.book.as_deref_mut() else { return false };
        if reader.idle().unwrap_or(false) {
            // Laying out keeps the device awake, as indexing does in C++.
            self.activity.worked = true;
            return true;
        }
        let source = reader.source().clone();
        // With the layout done, the thumbnail for the home screen, once per opened book, as
        // `ReaderState` makes it in idle time.
        if self.thumbnail_tried.as_ref() != Some(&source) {
            let (max_width, max_height) = self.screen;
            let zip = crate::book::zip_limits(&self.ctx.limits);
            let images = crate::book::image_budget(&self.ctx.limits);
            let request = crate::book::cover::CoverRequest { max_width, max_height, zip, images };
            let dir = book_dir(&self.ctx.data_root, &source);
            let outcome = crate::book::cover::book_thumbnail(&source, &dir, request, should_yield);
            if outcome == crate::book::cover::CoverOutcome::Cancelled {
                // Input came first: tried again at the next idle time.
                return true;
            }
            self.thumbnail_tried = Some(source);
        }
        false
    }

    /// Draws the screen on top and tells the platform how to show it; an error returns to the
    /// library.
    fn redraw(&mut self, renderer: &mut Renderer, mode: RefreshMode) -> Action {
        self.draw_top(renderer, mode, Return::Library)
    }

    /// Draws the screen on top and tells the platform how to show it; an error returns to
    /// `on_error`.
    fn draw_top(&mut self, renderer: &mut Renderer, mode: RefreshMode, on_error: Return) -> Action {
        self.bw_drawn = false;
        if self.ctx.library_stale && self.nav.top().kind() == Kind::Library {
            self.ctx.library_changed();
        }
        let orientation = self.nav.top().orientation(&self.ctx);
        let mut canvas = self.frame(renderer, orientation);
        match self.nav.top_mut().draw(&mut canvas, &mut self.ctx) {
            Ok(Drawn::Frame) => Action::Refresh(mode),
            // The screen changed all over: an application as it opens.
            Ok(Drawn::Full) => Action::Refresh(RefreshMode::Full),
            Ok(Drawn::Gray { pictures }) => {
                // The framebuffer holds the black-and-white plane the panel asks for first.
                self.bw_drawn = true;
                Action::RefreshGray { mode, pictures }
            }
            Err(error) => self.show_error(renderer, error, on_error),
        }
    }

    /// Puts a screen alone on the stack, in place of all the others. The open book goes with
    /// them unless the screen is its page.
    fn show_alone(&mut self, screen: Box<dyn Screen>) {
        if screen.kind() != Kind::Reader {
            self.ctx.book = None;
            self.parked = None;
        }
        // The settings are left only through their screen, which takes what was edited.
        debug_assert!(self.ctx.edited.is_none());
        self.ctx.edited = None;
        self.nav = Nav::new(screen);
    }

    /// Leaves settings being edited before a screen takes the place of every other: saved if
    /// changed, as from home; the book they were opened over, if still open, is left alone.
    fn leave_settings(&mut self) {
        if self.ctx.edited.is_some() {
            let book = self.ctx.book.take();
            crate::screens::settings::SettingsScreen::leave(&mut self.ctx);
            self.ctx.book = book;
        }
    }

    /// Shows an error message in place of every screen, which returns to `back`; the open book
    /// closes.
    fn show_error(&mut self, renderer: &mut Renderer, error: AppError, back: Return) -> Action {
        // Settings being edited over the book are kept as when they are left without one.
        let book = self.ctx.book.take();
        self.leave_settings();
        if matches!(error, AppError::FontLost) {
            self.ctx.forget_card_font(renderer);
            if let Some(reader) = book {
                reader.save_position();
                return self.reopen_with_builtin_font(renderer, reader.source().clone());
            }
        }
        // The reading session ends without the place of a book the error closed.
        drop(book);
        self.ctx.end_session();
        self.show_alone(Box::new(Message { error, back }));
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Opens the book again with the built-in font, after the file of the family from the card
    /// stopped reading ([`AppError::FontLost`]): laid out again as after a change of the font.
    pub(super) fn reopen_with_builtin_font(
        &mut self,
        renderer: &mut Renderer,
        source: paperust_formats::BookSource,
    ) -> Action {
        self.leave_settings();
        self.ctx.forget_card_font(renderer);
        self.show_work(renderer, Work::Reopen(source))
    }

    /// Shows the home screen, its book read again.
    fn go_home(&mut self, renderer: &mut Renderer) -> Action {
        self.ctx.load_home();
        self.show_alone(Box::new(Home));
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Acts on an input event; `now_ms` is the platform's clock, in milliseconds from any
    /// start, which times the reading.
    pub(crate) fn handle(&mut self, renderer: &mut Renderer, event: InputEvent, now_ms: u64) -> Action {
        self.ctx.now_ms = now_ms;
        self.activity.active_ms = now_ms;
        self.activity.input_ms = now_ms;
        // Any input brings the light back (`FrontLight::update`).
        if let Power::Awake { light_off } = &mut self.power {
            *light_off = false;
        }
        // A long handling (a library scan) counts to its end: the next look of the auto-sleep
        // takes its own clock.
        self.activity.worked = true;
        if let Power::Standby { .. } = self.power {
            // Only holding Power wakes, as from sleep.
            if event != InputEvent::LongPress(Button::Power) {
                return Action::None;
            }
            return self.start(renderer, now_ms);
        }
        if event == InputEvent::LongPress(Button::Power) {
            return self.go_to_sleep(renderer);
        }
        // Touch points are where the frame on the panel shows them.
        let view = renderer.view(self.shown);
        let event = match event {
            InputEvent::Tap { x, y } => match view.from_panel(i32::from(x), i32::from(y)) {
                Some((x, y)) => Event::Tap { x, y },
                None => return Action::None,
            },
            InputEvent::Swipe { from, to } => {
                let from = view.from_panel(i32::from(from.0), i32::from(from.1));
                let to = view.from_panel(i32::from(to.0), i32::from(to.1));
                match from.zip(to) {
                    Some((from, to)) => Event::Swipe { from, to },
                    None => return Action::None,
                }
            }
            InputEvent::Release { button: Button::Back, long: false } => Event::Back,
            event => Event::Button(event),
        };
        self.event(renderer, event)
    }

    /// Gives an event to the screen on top and carries out what it asks for.
    fn event(&mut self, renderer: &mut Renderer, event: Event) -> Action {
        // The screen hit-tests against the frame on the panel.
        let transition = self.nav.top_mut().event(event, &renderer.view(self.shown), &mut self.ctx);
        self.apply(renderer, transition)
    }

    /// Carries out what the screen on top asked for; a screen without a book holds no font
    /// files ([`Shell::release_card_font`]).
    fn apply(&mut self, renderer: &mut Renderer, transition: Transition) -> Action {
        let action = self.carry_out(renderer, transition);
        self.park_for_radio();
        self.release_card_font(renderer);
        self.release_search_source();
        action
    }

    /// On a small heap the second source of a search stays open only under the screen of the
    /// search: it goes before any other screen can have the layout read the book beside it.
    fn release_search_source(&mut self) {
        if self.ctx.limits.note_block.is_some()
            && !self.nav.top().keeps_search_source()
            && let Some(search) = self.ctx.search.as_deref_mut()
        {
            search.scan = None;
        }
    }

    /// Closes the open book before the radio goes on, on a board that does not keep it then
    /// ([`paperust_platform::Limits::book_with_radio`]): its place is saved, and the reader, its
    /// pages, pictures and the glyph cache of a family from the card go before the platform
    /// starts the radio, which it does after the step. [`Shell::resume_parked`] opens it again.
    fn park_for_radio(&mut self) {
        if self.ctx.limits.book_with_radio || !self.wants_radio() {
            return;
        }
        let Some(reader) = self.ctx.book.take() else { return };
        reader.save_position();
        crate::ctx::note_progress(&mut self.ctx.session, &reader);
        self.parked = Some(reader.source().clone());
        // The search goes with the book: the radio needs its memory.
        self.ctx.search = None;
    }

    /// Opens the book closed for the radio again, once no screen on the stack uses the radio:
    /// as long work, after the platform has turned the radio off (it does so after the step
    /// that asked), on the place saved, under the screens that were over it. `wake`: at a start
    /// after sleep, which shows the book's screen with a full refresh.
    fn resume_parked(&mut self, renderer: &mut Renderer, wake: bool) -> Option<Action> {
        if self.parked.is_none() || self.nav.holds(Kind::Transfer) {
            return None;
        }
        let source = self.parked.take()?;
        Some(self.show_work(renderer, Work::Resume { source, wake }))
    }

    /// After the transfer screens (`transfer`: one was on the stack and is gone), on a board that
    /// keeps the book open meanwhile: when a pattern file of the book was added, changed or
    /// removed over the network, the book opens again on its place and is laid out again.
    fn reopen_for_patterns(&mut self, renderer: &mut Renderer, transfer: bool) -> Option<Action> {
        if !transfer
            || self.nav.holds(Kind::Transfer)
            || !self.ctx.book.as_ref().is_some_and(|book| book.patterns_changed())
        {
            return None;
        }
        let reader = self.ctx.book.take()?;
        reader.save_position();
        let source = reader.source().clone();
        drop(reader);
        self.leave_settings();
        Some(self.show_work(renderer, Work::Reopen(source)))
    }

    /// No book, open or being opened: the family from the card closes its files before any
    /// other screen, the web server's among them, runs.
    fn release_card_font(&mut self, renderer: &mut Renderer) {
        if self.ctx.book.is_none() && self.work.is_none() {
            self.ctx.release_card_font(renderer);
        }
    }

    fn carry_out(&mut self, renderer: &mut Renderer, transition: Transition) -> Action {
        match transition {
            Transition::Stay => Action::None,
            Transition::Redraw(mode) => self.redraw(renderer, mode),
            // One network service at a time: the shell runs the service of the screen on top, and
            // the C3 has the memory for one.
            Transition::Push(screen, _) if screen.kind() == Kind::Transfer && self.nav.holds(Kind::Transfer) => {
                let notice = Notice { title: Text::OneNetworkService, hint: Text::LeaveTheRunningService };
                self.nav.push(Box::new(notice));
                self.redraw(renderer, RefreshMode::Half)
            }
            Transition::Push(screen, mode) => {
                self.nav.push(screen);
                self.redraw(renderer, mode)
            }
            Transition::Replace(screen, mode) => {
                self.nav.pop();
                self.nav.push(screen);
                self.redraw(renderer, mode)
            }
            Transition::Pop => {
                let transfer = self.nav.holds(Kind::Transfer);
                self.nav.pop();
                if let Some(action) = self.resume_parked(renderer, false) {
                    return action;
                }
                if let Some(action) = self.reopen_for_patterns(renderer, transfer) {
                    return action;
                }
                self.nav.top_mut().resume(&mut self.ctx);
                self.redraw(renderer, RefreshMode::Half)
            }
            Transition::PopToRoot => {
                let transfer = self.nav.holds(Kind::Transfer);
                self.nav.pop_to_root();
                if let Some(action) = self.resume_parked(renderer, false) {
                    return action;
                }
                if let Some(action) = self.reopen_for_patterns(renderer, transfer) {
                    return action;
                }
                self.redraw(renderer, RefreshMode::Half)
            }
            Transition::Turned { chapter } => {
                self.turns += 1;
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
            Transition::Home => self.go_home(renderer),
            Transition::Library { top } => {
                if top {
                    self.ctx.browser.show_root();
                }
                // Back at the top of the library returns home.
                self.show_alone(Box::new(Home));
                self.nav.push(Box::new(Library));
                self.redraw(renderer, RefreshMode::Half)
            }
            Transition::OpenBook { source } => {
                // The return of an error: home if the book was chosen there, or the library.
                let back = if self.nav.top().kind() == Kind::Home { Return::Home } else { Return::Library };
                self.open_book(renderer, source, back)
            }
            Transition::Error(error) => self.show_error(renderer, error, Return::Library),
            Transition::Work(work) => self.show_work(renderer, work),
            // Saved (or given up) after sleep was refused: sleep now, as asked.
            Transition::Sleep => self.fall_asleep(renderer),
            Transition::Start => {
                self.show_alone(Box::new(Home));
                self.start(renderer, self.ctx.now_ms)
            }
        }
    }

    /// The request to the radio made since the last call: [`crate::Effect::Radio`] of
    /// [`Shell::step`], which puts it before the step's frame, so that [`NetRequest::Stop`]
    /// comes before [`Action::Sleep`]. A newer request replaces one not taken yet.
    pub(crate) fn take_net_request(&mut self) -> Option<NetRequest> {
        self.ctx.net_request.take()
    }

    /// True if a request other than [`NetRequest::Stop`] waits for [`Shell::take_net_request`].
    fn wants_radio(&self) -> bool {
        self.ctx.net_request.as_ref().is_some_and(|request| !matches!(request, NetRequest::Stop))
    }

    /// News from the radio, for the file transfer screen; ignored elsewhere. Books Calibre
    /// and LocalSend sent and a catalog gave show in the library, and those Calibre deleted leave the recent
    /// list, wherever the news finds the shell.
    pub(crate) fn net_event(&mut self, renderer: &mut Renderer, event: NetEvent) -> Action {
        match &event {
            NetEvent::Calibre(CalibreStatus::Received)
            | NetEvent::LocalSend(LocalSendStatus::Received { .. })
            | NetEvent::Printer(PrinterStatus::Printed { .. })
            | NetEvent::Catalog { update: paperust_net::opds::net::Update::Saved { .. }, .. } => {
                self.ctx.library_stale = true
            }
            NetEvent::Calibre(CalibreStatus::Deleted { path }) => {
                self.ctx.forget(std::slice::from_ref(path));
                self.ctx.library_stale = true;
            }
            _ => {}
        }
        if self.ctx.library_stale && self.nav.top().kind() == Kind::Library {
            self.ctx.library_changed();
        }
        if self.nav.active().kind() != Kind::Transfer {
            return Action::None;
        }
        if self.nav.top().kind() != Kind::Notice {
            return self.event(renderer, Event::Net(event));
        }
        // Under a notice the network screen still hears its news; it shows once the notice is
        // gone, unless the screen asks for more than to be drawn again.
        let view = renderer.view(self.shown);
        let transition = self.nav.active_mut().event(Event::Net(event), &view, &mut self.ctx);
        match transition {
            Transition::Stay | Transition::Redraw(_) => self.apply(renderer, Transition::Stay),
            transition => {
                self.nav.pop();
                self.apply(renderer, transition)
            }
        }
    }

    /// The service the platform should run, if any: the HTTP server while the web server
    /// screen is up and so is the link; a Calibre session while the Calibre screen has a link
    /// and its session is not over; a LocalSend receiver while its screen has a link and the
    /// receiver did not fail. The platform reports the session with [`NetEvent::Calibre`] or
    /// [`NetEvent::LocalSend`] and stops it when this is no longer its service; a session that
    /// ended is not started again until this has been something else.
    pub fn service(&self) -> Option<Service> {
        self.nav.active().service()
    }

    /// The book closed for the radio waits to open again (`Work::Resume`): the platform
    /// settles that work only once its radio driver is gone and its memory back, and reads no
    /// input before.
    pub fn resume_pending(&self) -> bool {
        matches!(self.work, Some(Work::Resume { .. }))
    }

    /// The books folder as a path from the card's root (`/books`; `/` for the card itself):
    /// Calibre's books go there.
    pub fn books_folder(&self) -> String {
        format!("/{}", self.ctx.settings.books_folder())
    }

    /// The password Calibre asks of wireless devices, set in the settings; empty for none.
    pub fn calibre_password(&self) -> &crate::CalibrePassword {
        &self.ctx.calibre_password
    }

    /// The firmware image the settings asked to update from: [`crate::Effect::Update`]. The
    /// platform then verifies it while writing it to the spare slot, reports through
    /// [`crate::Step::FirmwareProgress`] and [`crate::Step::FirmwareFinished`], and restarts
    /// after [`crate::FirmwareResult::Updated`].
    pub(crate) fn take_firmware_update(&mut self) -> Option<crate::UpdateRequest> {
        self.ctx.firmware_request.take()
    }

    /// `done` of the `total` bytes of the update are written: the bar, now and then.
    pub(crate) fn firmware_progress(&mut self, renderer: &mut Renderer, done: u64, total: u64) -> Action {
        self.activity.worked = true;
        self.update_event(renderer, Event::FirmwareProgress { done, total })
    }

    /// The update ended: its result on the screen.
    pub(crate) fn firmware_finished(&mut self, renderer: &mut Renderer, result: crate::FirmwareResult) -> Action {
        self.activity.worked = true;
        self.update_event(renderer, Event::FirmwareFinished(result))
    }

    /// News of the update for its page of the settings, if it is on the screen.
    fn update_event(&mut self, renderer: &mut Renderer, event: Event) -> Action {
        if self.nav.top().kind() != Kind::Page {
            return Action::None;
        }
        self.event(renderer, event)
    }

    /// Draws the notice of the update at start from [`crate::FORCED_FIRMWARE_FILE`], which
    /// the platform does before anything else (`showEmergencyUpdateNotice`).
    pub(crate) fn draw_firmware_notice(&mut self, renderer: &mut Renderer) -> Action {
        let language = self.ctx.settings.language();
        crate::firmware_update::draw_notice(&mut self.frame(renderer, Orientation::Portrait), language);
        Action::Refresh(RefreshMode::Full)
    }

    /// Draws the message of [`crate::ForcedEnd::FileKept`], before [`Shell::start`].
    pub(crate) fn draw_firmware_file_kept(&mut self, renderer: &mut Renderer) -> Action {
        let language = self.ctx.settings.language();
        crate::firmware_update::draw_file_kept(&mut self.frame(renderer, Orientation::Portrait), language);
        Action::Refresh(RefreshMode::Full)
    }

    /// The web path (from the card's root, as the web server names files) of the open book, if
    /// one is open, for the web server to leave alone. A book in an archive names the archive.
    pub fn open_book_path(&self) -> Option<String> {
        let path = &self.ctx.book.as_deref()?.source().path;
        let relative = path.strip_prefix(&self.ctx.sd_root).ok()?;
        Some(format!("/{}", relative.to_string_lossy()))
    }

    /// Forgets books deleted through the web server (`RecentBooksStore::remove` in C++):
    /// `paths` are web paths from the card's root, as `Server::take_deleted` gives them. They
    /// leave the recent list, and the last book is cleared if it was one of them.
    pub fn forget_deleted(&mut self, paths: Vec<String>) {
        if self.ctx.forget(&paths) {
            self.ctx.browser.refresh();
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
        // A plane of the frame on the panel, in its orientation.
        let mut canvas = renderer.canvas(self.shown).with_mode(plane.render_mode());
        let reader = match self.ctx.book.as_deref_mut() {
            Some(reader) if self.nav.top().kind() == Kind::Reader => reader,
            _ => {
                canvas.clear_screen(empty_plane(plane));
                return;
            }
        };
        reader.battery = self.ctx.battery;
        if reader.draw_plane(&mut canvas, plane).is_err() {
            // The page was just drawn from the same file and is gone now: an empty plane
            // keeps the panel readable, and the page shows the error at the next turn.
            canvas.clear_screen(empty_plane(plane));
        }
        self.bw_drawn = plane == Plane::Bw;
    }

    /// The open book, while its page or a screen over it other than the statistics is on top.
    fn book_on_screen(&self) -> Option<&crate::reader::Reader> {
        self.ctx.book.as_deref().filter(|_| self.nav.top().kind() != Kind::Statistics)
    }

    /// True while the menu of the open book or its settings screen is on screen.
    pub fn in_book_menu(&self) -> bool {
        self.book_on_screen().is_some() && self.nav.top().kind() != Kind::Reader
    }

    /// Index of the chapter the open book is in.
    pub fn current_chapter(&self) -> Option<usize> {
        self.book_on_screen().and_then(|reader| reader.current_section())
    }

    /// True when the whole open book is laid out.
    pub fn book_is_complete(&self) -> bool {
        self.book_on_screen().is_some_and(|reader| reader.is_complete())
    }

    /// The counts of the glyph cache of the family from the card in use, or of the last one let
    /// go when no book is open.
    pub fn glyph_cache_stats(&self) -> Option<paperust_fonts::CacheStats> {
        match &self.ctx.card_font {
            Some((_, Some(font))) => font.cache.as_ref().map(paperust_fonts::GlyphCache::stats),
            Some((_, None)) => None,
            None => self.ctx.last_glyph_cache,
        }
    }

    /// Page shown by the reader and the number of pages laid out so far; `None` in the browser.
    pub fn reading_position(&self) -> Option<(usize, usize)> {
        self.book_on_screen().map(|reader| (reader.page_index(), reader.pages_known()))
    }

    /// The selected row of the list on top: the book menu, the settings, "Go to".
    #[cfg(test)]
    fn menu_selection(&self) -> Option<usize> {
        self.nav.top().selected_row()
    }

    /// Where the page shown starts in the source, and where the next one does.
    #[cfg(test)]
    fn page_bounds(&self) -> (paperust_doc::SourcePos, Option<paperust_doc::SourcePos>) {
        self.book_on_screen().expect("no book is open").page_bounds()
    }

    /// The words of the page shown, and the labels of the bookmarks.
    #[cfg(test)]
    fn page_and_bookmarks(&mut self) -> (String, Vec<String>) {
        match self.ctx.book.as_deref_mut() {
            Some(reader) if matches!(self.nav.top().kind(), Kind::Reader | Kind::BookMenu) => {
                (reader.page_text(), reader.bookmarks().iter().map(|bookmark| bookmark.label.clone()).collect())
            }
            _ => panic!("no book is open"),
        }
    }
}

#[cfg(test)]
mod tests;
