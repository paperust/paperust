//! The loop of the reader: one pass after another, it gives the application ([`Shell`]) the
//! input, the time and the news of the radio, and carries out the [`Effect`]s it returns on a
//! [`Host`]: the panel, the front light, the radio, the firmware update, sleep. The firmware of
//! each board and the simulator implement [`Host`]; the loop is the same for all of them.
//!
//! [`Runtime::run`] is the loop of the firmware, which never returns. Each pass is
//! [`Runtime::pass`]; the simulator, which is driven by a script instead of time, calls the
//! parts of a pass itself ([`Runtime::handle`], [`Runtime::drive_radio`], [`Runtime::clock`],
//! [`Runtime::auto_sleep`]), and the tests do the same with a scripted host.

use paperust_app::{
    Action, ClockFrame, Effect, FirmwareResult, Light, NetEvent, NetRequest, Plane, Shell, Step, UpdateRequest,
};
use paperust_epd::gray::{self, PlaneSource};
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::InputEvent;

/// News from the radio handled in one pass of the radio, at most, so that a flood of Calibre or
/// LocalSend progress cannot hold the loop. Requests of the application always go through.
pub const MAX_NET_EVENTS: usize = 8;

mod heap_marks;
pub use heap_marks::{HeapLow, HeapMark, HeapMarks};

/// The panel and the front light of a board: what a frame of the application needs. Every
/// [`Host`] is one; the progress of a firmware update is drawn on it ([`Host::ota`]).
pub trait Screen {
    /// Whether the panel has grayscale waveforms: [`Action::RefreshGray`] goes to it as
    /// [`FrameRef::Gray4`], to any other panel as [`FrameRef::Mono`] in its refresh mode.
    fn grayscale(&self) -> bool;

    /// Shows `frame` with the refresh `mode`; the planes of a [`FrameRef::Gray4`] are drawn as
    /// the panel asks for them. `orientation`: how the application holds the screen, for a host
    /// that turns the picture (the simulator). The sleep screen comes here too, before
    /// [`Host::sleep`].
    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError>;

    /// Gives the front light this level, before every frame but the sleep screen and after
    /// every step of the loop that may change it. A board without a light ignores it.
    fn light(&mut self, light: Light);
}

/// A screen lent by reference. A host gives the progress of [`Host::ota`] `&mut &mut *self`
/// rather than `self`: the `dyn Screen` is then made for a reference, whose drop does nothing,
/// and the drop glue of the board (some 2 KiB on the X4 Pro) stays out of a firmware that never
/// drops its board.
impl<S: Screen + ?Sized> Screen for &mut S {
    fn grayscale(&self) -> bool {
        (**self).grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError> {
        (**self).show(frame, mode, orientation)
    }

    fn light(&mut self, light: Light) {
        (**self).light(light);
    }
}

/// The board under the loop: the firmware of a chip, the simulator, or a test.
///
/// The methods are called from the one thread of the loop. [`Clock::now_ms`] is the clock the
/// application times the reading and the auto-sleep with.
pub trait Host: Clock + Screen {
    /// Sleeps after the sleep screen was shown: the light, already given the shell's level of
    /// sleep (off) before the screen, is made sure to be off, the panel and the card go down, and the device wakes as a new start when Power is held. With `clock` (the clock on
    /// battery in "Power saving", and only when the sleep screen was shown), a timer also wakes
    /// it at the next minute to draw the clock anew. The firmware never returns; the simulator
    /// does, asleep.
    fn sleep(&mut self, clock: Option<ClockFrame>);

    /// The next input event that waits, without waiting for one. Taking an event tells the
    /// host that the one before is handled.
    fn next_event(&mut self) -> Option<InputEvent>;

    /// Whether an input event waits, without taking it: long work in idle time (the home-screen
    /// thumbnail) stops for it. A host that cannot tell answers `false`.
    fn input_waiting(&mut self) -> bool {
        false
    }

    /// Nothing to do in this pass: no input, no work in idle time. The firmware sleeps for one
    /// sample of the buttons.
    fn rest(&mut self);

    /// The battery, the time of day and external power, read once a pass; `clock_shown`: the
    /// clock is on the screen (asleep on external power).
    fn power(&mut self, clock_shown: bool) -> Power;

    /// The local time of the time zone of the settings, as Unix seconds of a clock without a
    /// zone, after each look at the clock ([`Host::power`]) that has the time: a board whose
    /// file system stamps files with the system clock keeps that clock on it. Without a default,
    /// so that a host around another one forwards it.
    fn local_time(&mut self, seconds: i64);

    /// The screen on top ([`Shell::screen_name`]) after the first screen, after every input
    /// event and after every pass: a board short of memory keeps the least free heap of each
    /// ([`HeapMarks`]). Without a default, as [`Host::local_time`].
    fn screen(&mut self, name: &'static str);

    /// Before and after each pass of the radio ([`Runtime::drive_radio`]): `wanted` tells
    /// whether a request other than [`NetRequest::Stop`] waits. A host that starts its radio
    /// driver only when it is needed and drops it when nothing uses it (the ESP32-C3) does so
    /// here; `app` tells whether a service still runs ([`Shell::service`]).
    fn radio_demand(&mut self, wanted: bool, app: &Shell) {
        let _ = (wanted, app);
    }

    /// The radio driver is gone and its memory back. A host that drops its driver only once
    /// every receiver thread has ended (the ESP32-C3) may still hold it after the pass that
    /// turned the radio off: the book closed for the radio ([`Shell::resume_pending`]) then
    /// opens on a later pass. Hosts that keep the driver, or have none, answer `true`.
    fn radio_released(&self) -> bool {
        true
    }

    /// Carries out a request of the application; the answer if there already is one. Without a
    /// radio a request fails at once: [`NetEvent::Failed`], or an empty scan.
    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent>;

    /// The next news of the radio and of the service the application wants
    /// ([`Shell::service`]), if any.
    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent>;

    /// Serves the web server's clients while the application serves
    /// ([`Shell::web_access_code`]); at the end of every pass of the radio.
    fn serve(&mut self, app: &mut Shell);

    /// Updates the firmware from the image at `image`: verifies it while writing it to the spare
    /// slot, calling `progress` with the screen to draw it on (the host itself, or what a
    /// decorating host puts in front of it), the bytes written and the total. The simulator
    /// only verifies it.
    fn ota(&mut self, request: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult;

    /// Restarts into the image [`Host::ota`] wrote, once its result was read. The simulator
    /// goes on.
    fn restart(&mut self);

    /// At the start of every pass of [`Runtime::pass`]: work of the host's own, such as the
    /// confirmation of a new image and the log of the free memory.
    fn pass(&mut self) {}

    /// The device must stay awake however long it goes without input: no auto-sleep
    /// ([`Runtime::auto_sleep`]). The remote image, which a browser or a test drives over the
    /// network, says so; holding Power still puts the application to sleep.
    fn keeps_awake(&self) -> bool {
        false
    }
}

/// What [`Host::power`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Power {
    /// The battery charge in percent, `None` while the gauge has no valid value; `None` as a
    /// whole on a board without a gauge, which leaves the application without a battery.
    pub battery: Option<Option<u16>>,
    /// The time of day in UTC seconds; `None` without a set clock.
    pub utc_seconds: Option<i64>,
    /// External power is connected.
    pub external: bool,
}

/// The application, its renderer and what it asked for that waits.
struct Core {
    app: Shell,
    renderer: Renderer<'static>,
    /// The request to the radio not carried out yet: a newer one replaces it.
    request: Option<NetRequest>,
    /// The firmware image an update was asked from, carried out after the input or the news of the
    /// radio that asked.
    update: Option<UpdateRequest>,
}

impl Core {
    /// Takes a step of the application: its request and update wait in `self`, its frame is
    /// returned.
    fn step(&mut self, step: Step) -> Action {
        let mut shown = Action::None;
        for effect in self.app.step(&mut self.renderer, step) {
            match effect {
                Effect::Radio(request) => self.request = Some(request),
                Effect::Show(action) => shown = action,
                Effect::Update(request) => self.update = Some(request),
            }
        }
        shown
    }

    /// Carries out a frame of the application: the light, then the panel; after the sleep
    /// screen, sleep.
    fn apply<H: Host>(&mut self, host: &mut H, action: Action) {
        let shown = self.frame(host, action);
        if action == Action::Sleep {
            // After a failed refresh the panel may not show the clock, so only Power wakes.
            host.sleep(self.app.sleep_clock().filter(|_| shown.is_ok()));
        }
    }

    /// The light, then the panel, for a frame of the application; whether the panel took it
    /// (`Ok` when there was nothing to show).
    /// Generic, so that the frames of the loop go to the board's own methods; only the progress
    /// of an update comes through `dyn Screen`.
    fn frame<S: Screen + ?Sized>(&mut self, host: &mut S, action: Action) -> Result<(), PanelError> {
        // The light follows the application before the frame. The sleep screen does not set it,
        // but the shell is asleep by then and the radio's pass before the screen has already
        // given the light its level of sleep (off, or a fade to off with smooth light); the
        // light is not on while the sleep screen is drawn. `Host::sleep` makes sure it is off.
        if action != Action::Sleep {
            host.light(self.app.front_light());
        }
        let orientation = self.app.shown_orientation();
        let inverted = self.app.inverted();
        let mode = match action {
            Action::None => return Ok(()),
            Action::Refresh(mode) => mode,
            Action::Sleep => RefreshMode::Full,
            // Inverted, a page with anti-aliased text goes black and white: the grayscale
            // waveforms only lighten black pixels.
            Action::RefreshGray { mode, pictures } if host.grayscale() && !inverted => {
                let planes = &mut Planes { app: &mut self.app, renderer: &mut self.renderer };
                // A failed frame is logged by the host; the next one goes on as usual.
                return host.show(FrameRef::Gray4 { planes, pictures }, mode, orientation);
            }
            Action::RefreshGray { mode, .. } => mode,
        };
        // The dark theme inverts the frame on its way to the panel and back after it, so that
        // the application keeps drawing on white: two passes over some 50 KB, next to a refresh
        // of hundreds of milliseconds, and every panel and the simulator see the same frame.
        if inverted {
            self.renderer.framebuffer_mut().invert();
        }
        let shown = host.show(FrameRef::Mono(self.renderer.framebuffer().as_bytes()), mode, orientation);
        if inverted {
            self.renderer.framebuffer_mut().invert();
        }
        shown
    }
}

/// Draws the planes of a page with anti-aliased text into the one framebuffer, each when the
/// panel asks for it.
struct Planes<'a> {
    app: &'a mut Shell,
    renderer: &'a mut Renderer<'static>,
}

impl PlaneSource for Planes<'_> {
    fn plane(&mut self, plane: gray::Plane) -> &[u8] {
        let plane = match plane {
            gray::Plane::Bw => Plane::Bw,
            gray::Plane::BwWithoutImages => Plane::BwWithoutImages,
            gray::Plane::GrayLsb => Plane::GrayLsb,
            gray::Plane::GrayMsb => Plane::GrayMsb,
        };
        self.app.draw_plane(self.renderer, plane);
        self.renderer.framebuffer().as_bytes()
    }
}

/// The refresh for two screens drawn one after the other and shown once: the last, with the
/// stronger of two refreshes (a fast refresh after a half one would leave ghosts).
fn merged(first: Action, then: Action) -> Action {
    let rank = |mode: RefreshMode| match mode {
        RefreshMode::Fast => 0,
        RefreshMode::Half => 1,
        RefreshMode::Full => 2,
    };
    match (first, then) {
        (first, Action::None) => first,
        (Action::Refresh(a), Action::Refresh(b)) => Action::Refresh(if rank(a) > rank(b) { a } else { b }),
        (_, then) => then,
    }
}

/// The loop of the reader over a [`Host`].
pub struct Runtime<H> {
    host: H,
    core: Core,
}

impl<H: Host> Runtime<H> {
    /// The loop of `app`, which draws into `renderer`, on `host`. Nothing is shown before
    /// [`Runtime::start`].
    pub fn new(host: H, app: Shell, renderer: Renderer<'static>) -> Self {
        Self { host, core: Core { app, renderer, request: None, update: None } }
    }

    /// The host, the application and the renderer back: the remote image takes them apart
    /// after the update at start, to bring its link up or to run display mode instead.
    pub fn into_parts(self) -> (H, Shell, Renderer<'static>) {
        (self.host, self.core.app, self.core.renderer)
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    pub fn app(&self) -> &Shell {
        &self.core.app
    }

    /// The application, for what the host tells it outside the loop (the battery at start).
    pub fn app_mut(&mut self) -> &mut Shell {
        &mut self.core.app
    }

    pub fn renderer(&self) -> &Renderer<'static> {
        &self.core.renderer
    }

    /// The renderer, for a frame the host draws without the application (the clock of a timer
    /// wake in the simulator).
    pub fn renderer_mut(&mut self) -> &mut Renderer<'static> {
        &mut self.core.renderer
    }

    /// The loop of the firmware: [`Runtime::pass`] for ever.
    pub fn run(&mut self) -> ! {
        loop {
            self.pass();
        }
    }

    /// One pass of the loop: the radio, the clock, every input event that waits, the
    /// auto-sleep, and a rest when there was no input and no work in idle time.
    pub fn pass(&mut self) {
        self.host.pass();
        self.drive_radio();
        self.note_screen();
        if self.core.app.resume_pending() {
            // The book closed for the radio, its message on the screen, opens once the driver
            // is gone; input waits until then.
            self.settle();
            self.note_screen();
            if self.core.app.resume_pending() {
                self.host.rest();
                return;
            }
        }
        self.clock();
        let mut handled = false;
        while let Some(event) = self.host.next_event() {
            self.handle(event);
            handled = true;
        }
        self.auto_sleep();
        // Time without input goes to laying out the open book, one short step at a time.
        let more = handled || self.idle();
        self.note_screen();
        if !more {
            self.host.rest();
        }
    }

    /// Tells the host the screen on top ([`Host::screen`]).
    fn note_screen(&mut self) {
        self.host.screen(self.core.app.screen_name());
    }

    /// Draws and shows the first screen, also after waking from sleep, and the long work it
    /// announced (finding the place in the last book) with its progress.
    pub fn start(&mut self) {
        let now_ms = self.host.now_ms();
        let shown = self.core.step(Step::Start { now_ms });
        self.core.apply(&mut self.host, shown);
        self.settle();
        self.note_screen();
    }

    /// Draws a screen outside the loop and shows it: the notices of the update at start
    /// ([`Step::FirmwareNotice`], [`Step::FirmwareFileKept`]).
    pub fn show(&mut self, step: Step) {
        let shown = self.core.step(step);
        self.core.apply(&mut self.host, shown);
    }

    /// Acts on an input event: the request it made to the radio goes first (such as turning
    /// the radio off before sleep), then its frame, then the long work it announced, then a
    /// firmware update it asked for.
    pub fn handle(&mut self, event: InputEvent) {
        let now_ms = self.host.now_ms();
        let shown = self.core.step(Step::Input { event, now_ms });
        let news = self.radio_pass();
        self.core.apply(&mut self.host, news);
        self.core.apply(&mut self.host, shown);
        self.settle();
        self.run_update();
        self.note_screen();
    }

    /// Carries out the request to the radio that waits and shows the news of the radio, then
    /// installs an image that came over it, with the radio off.
    pub fn drive_radio(&mut self) {
        let news = self.radio_pass();
        self.core.apply(&mut self.host, news);
        self.run_update();
    }

    /// The firmware update the application asked for, if any: written with its progress on the
    /// screen, then a restart after the result was shown.
    fn run_update(&mut self) {
        if let Some(request) = self.core.update.take() {
            self.update(&request);
        }
    }

    /// Gives the application the battery, the time and external power; while the clock shows,
    /// keeps it current (a new minute, or sleep once external power is gone).
    pub fn clock(&mut self) {
        let app = &mut self.core.app;
        let power = self.host.power(app.shows_clock());
        if let Some(utc) = power.utc_seconds {
            self.host.local_time(app.local_seconds(utc));
        }
        // Shown from the next drawing of a page.
        if let Some(battery) = power.battery {
            app.set_battery(battery);
        }
        // Asleep on external power, the clock shows and keeps the time.
        app.set_clock(power.utc_seconds, power.external);
        if app.shows_clock() {
            let shown = self.core.step(Step::Tick);
            self.core.apply(&mut self.host, shown);
        }
    }

    /// Sleep after the time of the settings without input, as holding Power does: the radio
    /// goes off first. Looked at after the input of the pass, so a press at the deadline keeps
    /// the device awake; never while the host keeps it awake ([`Host::keeps_awake`]).
    pub fn auto_sleep(&mut self) {
        if self.host.keeps_awake() {
            return;
        }
        let now_ms = self.host.now_ms();
        let shown = self.core.step(Step::IdleSleep { now_ms });
        if shown != Action::None {
            log::info!("auto-sleep");
            let news = self.radio_pass();
            self.core.apply(&mut self.host, news);
            self.core.apply(&mut self.host, shown);
        }
    }

    /// Gives the application idle time, which an input event cuts short; whether it has more
    /// work for idle time.
    pub fn idle(&mut self) -> bool {
        let host = &mut self.host;
        self.core.app.idle_or_yield(&mut || host.input_waiting())
    }

    /// Long work that the screen just announced, showing its progress as it goes.
    fn settle(&mut self) {
        // The book closed for the radio opens in the memory of the radio driver: not before the
        // host has dropped it (see `pass`).
        if self.core.app.resume_pending() && !self.host.radio_released() {
            return;
        }
        loop {
            // Work that can stop for input (the search of a link's target) looks at this.
            let waiting = self.host.input_waiting();
            self.core.app.set_input_waiting(waiting);
            match self.core.step(Step::Settle) {
                Action::None => break,
                shown => self.core.apply(&mut self.host, shown),
            }
        }
    }

    /// Carries out every request of the application and gives it the news of the radio, at
    /// most [`MAX_NET_EVENTS`] pieces of it, then serves the web server's clients. The screens
    /// drawn on the way are shown once, with the strongest refresh any of them asked for: the
    /// frame returned.
    fn radio_pass(&mut self) -> Action {
        let Self { host, core } = self;
        let wanted = core.request.as_ref().is_some_and(|request| !matches!(request, NetRequest::Stop));
        host.radio_demand(wanted, &core.app);
        let mut shown = Action::None;
        let mut news = 0;
        loop {
            let event = match core.request.take() {
                Some(request) => host.radio(request, &mut core.app),
                None if news >= MAX_NET_EVENTS => break,
                None => match host.radio_news(&mut core.app) {
                    Some(event) => Some(event),
                    None => break,
                },
            };
            if let Some(event) = event {
                news += 1;
                shown = merged(shown, core.step(Step::Net(event)));
            }
        }
        host.serve(&mut core.app);
        // Every request was carried out.
        host.radio_demand(false, &core.app);
        shown
    }

    /// The firmware update from `image`, with its progress and result on the screen, then the
    /// restart into it.
    fn update(&mut self, request: &UpdateRequest) {
        let Self { host, core } = self;
        // The update reads the card and ends in a restart: nothing else is on the card meanwhile.
        core.app.stop_layout();
        let result = host.ota(request, &mut |screen, done, total| {
            let shown = core.step(Step::FirmwareProgress { done, total });
            // A progress frame never sleeps; a failed one is logged by the host.
            let _ = core.frame(screen, shown);
        });
        let shown = core.step(Step::FirmwareFinished(result));
        core.apply(host, shown);
        if result == FirmwareResult::Updated {
            host.restart();
        }
    }
}

#[cfg(test)]
mod tests;
