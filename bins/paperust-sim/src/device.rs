//! The simulated device: the loop of the firmware (paperust-runtime) on a simulated board,
//! whose "panel" keeps the frame shown last.

use std::path::Path;
use std::sync::Arc;

use paperust_app::{
    CalibreStatus, ClockFrame, FirmwareResult, LayoutThread, Light, NetEvent, NetRequest, ScannedNetwork, Service,
    Shell, TimeStatus, UpdateRequest,
};
use paperust_builtin_fonts as builtin;
use paperust_epd::gray::Plane;
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::storage::StdStorage;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::{Board, Button, Framebuffer, InputEvent};
use paperust_runtime::{Host, Power, Runtime, Screen};

pub struct Device {
    runtime: Runtime<SimBoard>,
}

/// The simulated board under the loop: the panel, the clocks and a radio that answers at once.
pub(crate) struct SimBoard {
    board: Board,
    /// What the panel shows: the framebuffer at the last refresh, seen in portrait, as the
    /// window and touch points see the device.
    shown: Renderer<'static>,
    /// How the application held the screen at the last refresh; PGM frames are turned so.
    shown_orientation: Orientation,
    /// The grayscale planes on top of [`SimBoard::shown`] after a frame with anti-aliased
    /// text: least and most significant, as frames in the panel's byte order.
    gray: Option<(Framebuffer, Framebuffer)>,
    last_refresh: Option<RefreshMode>,
    last_gray: bool,
    /// The level the loop gave the front light last.
    light: Light,
    asleep: bool,
    /// The clock given to the application, in milliseconds.
    clock_ms: u64,
    /// A frame was shown since the device was last called.
    changed: bool,
    /// Frames shown and replaced within one call, such as the progress of long work: the
    /// status and the PGM picture of each.
    passed: Vec<(String, Vec<u8>)>,
    /// UTC seconds when the clock reads 0, and whether external power is connected.
    wall_clock: Option<(i64, bool)>,
    /// The NTP servers a time sync asks; none: the sync fails.
    ntp_servers: Vec<String>,
    /// The folders an update over Wi-Fi is looked for in; none: no server answers.
    update_sources: Vec<String>,
    update: paperust_update::Driver,
    /// The requests to a book catalog, asked for real over `http`.
    catalog: paperust_net::opds::net::Driver,
    sd_root: std::path::PathBuf,
    /// Asleep on battery in "Power saving": the clock on the panel, which a timer wake moves
    /// on at every new minute, as the firmware does without the shell.
    sleep_clock: Option<ClockFrame>,
    /// The board runs the remote image: its update takes no unsigned image at all.
    remote_image: bool,
}

/// Checks the image at `path` for `board` as the firmware does, with the trusted keys of a
/// local build (the development key): from the settings screen (`settings`), where an
/// unsigned PapyriX image passes, or strictly, as the update at start and a web upload. The
/// image's facts, or why it is refused.
pub(crate) fn check_image(
    board: Board,
    path: &Path,
    settings: bool,
) -> Result<paperust_platform::firmware::ImageInfo, paperust_platform::firmware::ImageError> {
    use paperust_platform::firmware::{ImageError, ImageRules, board_tag, verify_image};
    let tag = board_tag(board);
    let rules = ImageRules::for_board(board, &tag).ok_or(ImageError::BadBoard)?;
    let rules = if settings { rules.allowing_unsigned_foreign() } else { rules };
    let file = std::fs::File::open(path).map_err(|error| ImageError::Read(error.kind()))?;
    let len = file.metadata().map_err(|error| ImageError::Read(error.kind()))?.len();
    verify_image(std::io::BufReader::new(file), len, &rules)
}

/// How the firmware would end the update of `request` for `board` from the settings screen
/// (`settings`; false in the remote image, which takes no unsigned image), and the image's size.
fn firmware_result(board: Board, request: &UpdateRequest, settings: bool) -> (FirmwareResult, u64) {
    let len = std::fs::metadata(&request.image).map_or(0, |meta| meta.len());
    match check_image(board, &request.image, settings) {
        Ok(info) if info.signed_by.is_none() && !request.unsigned_confirmed => (FirmwareResult::UnsignedForeign, len),
        Ok(info) => (FirmwareResult::Updated, info.len),
        Err(error) => (FirmwareResult::refused(error), len),
    }
}

impl SimBoard {
    /// Makes the board run the remote image: its update refuses every unsigned image.
    pub(crate) fn set_remote_image(&mut self) {
        self.remote_image = true;
    }

    /// Sets the clock of the board, in milliseconds: the remote image runs on real time.
    pub(crate) fn set_now(&mut self, now_ms: u64) {
        self.clock_ms = now_ms;
    }

    /// What the arguments of the simulator set: the servers of a time sync, the folders of an
    /// update and the wall clock with external power.
    pub(crate) fn set_sources(&mut self, ntp: Vec<String>, updates: Vec<String>, plugged: Option<i64>) {
        self.ntp_servers = ntp;
        self.update_sources = updates;
        self.wall_clock = plugged.map(|utc| (utc, true));
    }

    /// A time sync with [`paperust_net::sntp`], waited for: the wall clock is set to its time.
    fn sync_time(&mut self) -> TimeStatus {
        if self.ntp_servers.is_empty() {
            return TimeStatus::Failed;
        }
        let options = paperust_net::sntp::Options {
            servers: self.ntp_servers.clone(),
            total_wait: paperust_net::sntp::TOTAL_WAIT,
        };
        let Ok(mut link) = paperust_net::sntp::Link::start(options) else {
            return TimeStatus::Failed;
        };
        let update = loop {
            if let Some(update) = link.poll() {
                break update;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        match update {
            paperust_net::sntp::Update::Synced { unix_ms } => {
                let utc_seconds = unix_ms.div_euclid(1000);
                let plugged = self.wall_clock.is_some_and(|(_, plugged)| plugged);
                self.wall_clock = Some((utc_seconds - (self.clock_ms / 1000) as i64, plugged));
                TimeStatus::Synced { utc_seconds }
            }
            paperust_net::sntp::Update::Failed => TimeStatus::Failed,
        }
    }

    /// The next news of the update over Wi-Fi, waited for while its thread runs.
    fn catalog_news(&mut self, app: &Shell) -> Option<NetEvent> {
        let request = app.catalog_request();
        let job = || {
            let request = request?;
            let options = paperust_net::opds::net::Options {
                card: self.sd_root.clone(),
                books_dir: app.books_folder(),
                free_space: None,
                connect: Arc::new(paperust_net::fetch::Plain),
                agent: concat!("Paperust/", env!("CARGO_PKG_VERSION")).into(),
                credentials: request.credentials(),
                stack_size: 256 * 1024,
                at_end: None,
            };
            Some((options, request.job.clone()))
        };
        loop {
            if let Some((id, update)) = self.catalog.step(request.map(|request| request.id), job) {
                return Some(NetEvent::Catalog { id, update });
            }
            if !self.catalog.running() {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn release_news(&mut self, service: Option<Service>) -> Option<NetEvent> {
        let options = || paperust_update::Options {
            sources: self.update_sources.clone(),
            connect: Arc::new(paperust_net::fetch::Plain),
            keys: paperust_platform::firmware::signature::TRUSTED_KEYS,
            board: if self.board == Board::X4Pro { "x4pro" } else { "xteink_c3" },
            running: env!("CARGO_PKG_VERSION"),
            folder: self.sd_root.join(paperust_app::DATA_DIR),
            stack_size: 256 * 1024,
            at_end: None,
        };
        loop {
            if let Some(status) = self.update.step(service, options) {
                return Some(NetEvent::Release(status));
            }
            if !self.update.running() {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The frame on the panel as a PGM image, with the gray levels of anti-aliased text.
    fn shown_pgm(&self) -> Vec<u8> {
        // As the reader holds the device: a landscape page comes out landscape.
        let plane = |frame: &Framebuffer| {
            let mut renderer = Renderer::new(frame.clone());
            renderer.canvas(self.shown_orientation).to_pgm()
        };
        let mut pgm = plane(self.shown.framebuffer());
        let Some((lsb, msb)) = &self.gray else {
            return pgm;
        };
        let (lsb, msb) = (plane(lsb), plane(msb));
        // The three images share their header, which holds no zero byte, so the header stays.
        for ((pixel, lsb), msb) in pgm.iter_mut().zip(&lsb).zip(&msb) {
            // A gray pixel is black in the frame and marked (white) in the most significant
            // plane; the least significant one marks the darker of the two levels.
            if *pixel == 0 && *msb == 255 {
                *pixel = if *lsb == 255 { 85 } else { 170 };
            }
        }
        pgm
    }

    /// The last refresh, sleep and the front light at `light` when it is on, as the frames
    /// are named.
    fn status(&self, light: Light) -> String {
        let refresh = self.last_refresh.map_or("none".to_string(), |mode| format!("{mode:?}").to_lowercase());
        let gray = if self.last_gray { " gray" } else { "" };
        let light = if light.brightness > 0 {
            format!(", light {} % warm {} %", light.brightness, light.warmth)
        } else {
            String::new()
        };
        let asleep = match (self.asleep, self.sleep_clock) {
            (true, Some(_)) => ", asleep with the clock",
            (true, None) => ", asleep",
            _ => "",
        };
        format!("refresh {refresh}{gray}{asleep}{light}")
    }

    /// A frame of `bytes` in the panel's byte order, as the framebuffer holds it.
    fn frame(&self, bytes: &[u8]) -> Framebuffer {
        let shown = self.shown.framebuffer();
        let mut frame = Framebuffer::new(shown.width(), shown.height());
        frame.as_bytes_mut().copy_from_slice(bytes);
        frame
    }
}

impl Clock for SimBoard {
    fn now_ms(&self) -> u64 {
        self.clock_ms
    }
}

impl Screen for SimBoard {
    /// The simulated panel has grayscale waveforms.
    fn grayscale(&self) -> bool {
        true
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError> {
        // A frame shown before in the same call is passed.
        if self.changed {
            self.passed.push((self.status(self.light), self.shown_pgm()));
        }
        self.changed = true;
        let (bw, gray) = match frame {
            FrameRef::Mono(bytes) => (self.frame(bytes), None),
            // The planes are drawn as the firmware asks for them, the black-and-white frame
            // last.
            FrameRef::Gray4 { planes, .. } => {
                let lsb = self.frame(planes.plane(Plane::GrayLsb));
                let msb = self.frame(planes.plane(Plane::GrayMsb));
                (self.frame(planes.plane(Plane::Bw)), Some((lsb, msb)))
            }
        };
        self.last_gray = gray.is_some();
        self.gray = gray;
        *self.shown.framebuffer_mut() = bw;
        self.shown_orientation = orientation;
        self.last_refresh = Some(mode);
        Ok(())
    }

    fn light(&mut self, light: Light) {
        self.light = light;
    }
}

impl Host for SimBoard {
    fn sleep(&mut self, clock: Option<ClockFrame>) {
        self.asleep = true;
        self.sleep_clock = clock;
        // The light goes out after the sleep screen, as on the device.
        self.light.brightness = 0;
    }

    /// The script gives the events to [`Device::handle`].
    fn next_event(&mut self) -> Option<InputEvent> {
        None
    }

    fn rest(&mut self) {}

    /// No battery gauge.
    fn power(&mut self, _: bool) -> Power {
        let utc_seconds = self.wall_clock.map(|(utc_at_zero, _)| utc_at_zero + (self.clock_ms / 1000) as i64);
        Power { battery: None, utc_seconds, external: self.wall_clock.is_some_and(|(_, plugged)| plugged) }
    }

    /// The card is a directory of the PC, whose files the PC stamps.
    fn local_time(&mut self, _: i64) {}

    /// The heap of the PC is measured by `tools/heap`.
    fn screen(&mut self, _: &'static str) {}

    /// The simulated radio answers every request at once, on 127.0.0.1, and hears three fixed
    /// networks; it has nothing to stop.
    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
        Some(match request {
            NetRequest::Connect { .. } => NetEvent::Connected { ip: "127.0.0.1".into() },
            NetRequest::StartHotspot => match app.hotspot_password() {
                Some(_) => NetEvent::HotspotStarted { ssid: paperust_app::HOTSPOT_SSID.into(), ip: "127.0.0.1".into() },
                None => NetEvent::HotspotFailed,
            },
            // One open network, one secured and one weak, all heard at once.
            NetRequest::Scan => NetEvent::ScanDone(vec![
                ScannedNetwork { ssid: b"Paperust Cafe".to_vec(), rssi: -55, secured: false },
                ScannedNetwork { ssid: b"Home".to_vec(), rssi: -40, secured: true },
                ScannedNetwork { ssid: b"Neighbour".to_vec(), rssi: -92, secured: true },
            ]),
            NetRequest::Stop => return None,
        })
    }

    /// No Calibre is on the simulated network: a Calibre session is over at once with "not
    /// found" (the session itself is tested against a fake Calibre in `paperust-net`). Nor is a
    /// LocalSend sender: the LocalSend screen waits for files that never come (the receiver is
    /// tested against a fake sender in `paperust-net`), nor a printing client: the printer
    /// screen waits (tested against a fake client there too). A time sync asks the servers of
    /// [`Device::set_ntp_servers`] and waits for them.
    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent> {
        match app.service() {
            Some(Service::Calibre) => Some(NetEvent::Calibre(CalibreStatus::NotFound)),
            Some(Service::Time) => Some(NetEvent::Time(self.sync_time())),
            Some(Service::Catalog) => self.catalog_news(app),
            service => self.release_news(service),
        }
    }

    /// The web server of the simulator runs on its own, after the script (`--web`).
    fn serve(&mut self, _: &mut Shell) {}

    /// The image is verified as the firmware verifies it, but nothing is written.
    fn ota(&mut self, request: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        let (result, len) = firmware_result(self.board, request, !self.remote_image);
        progress(self, len, len);
        result
    }

    /// Nothing restarts.
    fn restart(&mut self) {}
}

/// The stack of the layout thread: ample for a build without optimization.
const LAYOUT_STACK: usize = 2 * 1024 * 1024;

/// The line at the foot of the screens that show the version.
pub(crate) fn footer(board: Board) -> String {
    format!("simulator, {}", board.name())
}

/// The board, the application and the renderer of a device started when the clock reads
/// `now_ms`. With `layout_thread`, books are laid out on a thread in idle time, as on the X4 Pro;
/// without, on the thread of the loop, where a script always meets the same pages.
pub(crate) fn parts(
    board: Board,
    sd_root: &Path,
    now_ms: u64,
    layout_thread: bool,
    footer: String,
) -> (SimBoard, Shell, Renderer<'static>) {
    let (width, height) = board.panel_size();
    let new_renderer = || {
        let mut renderer = Renderer::new(Framebuffer::new(width, height));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        renderer
    };
    let host = SimBoard {
        board,
        shown: new_renderer(),
        shown_orientation: Orientation::Portrait,
        gray: None,
        last_refresh: None,
        last_gray: false,
        light: Light { brightness: 0, warmth: 0, smooth: false },
        asleep: false,
        clock_ms: now_ms,
        changed: false,
        passed: Vec::new(),
        wall_clock: None,
        ntp_servers: Vec::new(),
        update_sources: Vec::new(),
        update: paperust_update::Driver::default(),
        catalog: paperust_net::opds::net::Driver::default(),
        sd_root: sd_root.to_path_buf(),
        sleep_clock: None,
        remote_image: false,
    };
    let mut app = Shell::new(Arc::new(StdStorage), sd_root, footer);
    app.set_touch_screen(board.has_touch());
    app.set_front_light(board.has_front_light());
    app.set_button_row(board.has_button_row());
    app.set_profile(board.profile());
    if layout_thread {
        app.set_layout_thread(LayoutThread { stack_size: LAYOUT_STACK, at_end: None });
    }
    (host, app, new_renderer())
}

impl Device {
    #[cfg(test)]
    pub fn new(board: Board, sd_root: &Path) -> Self {
        Self::new_at(board, sd_root, 0, false)
    }

    /// A device started when the clock reads `now_ms`, with or without a layout thread.
    pub fn new_at(board: Board, sd_root: &Path, now_ms: u64, layout_thread: bool) -> Self {
        let (host, app, renderer) = parts(board, sd_root, now_ms, layout_thread, footer(board));
        let mut device = Self { runtime: Runtime::new(host, app, renderer) };
        device.runtime.start();
        device.runtime.auto_sleep();
        device
    }

    fn host(&mut self) -> &mut SimBoard {
        self.runtime.host_mut()
    }

    /// Starts a call of the device, at whose end [`Device::changed`] tells whether it showed
    /// a frame.
    fn begin(&mut self) {
        self.host().changed = false;
    }

    fn changed(&self) -> bool {
        self.runtime.host().changed
    }

    /// Sets the clock that times the reading, in milliseconds, and runs a pass of the
    /// firmware's loop without input: the radio, the clock, the auto-sleep. With a wall clock,
    /// also the time of day: the clock shown asleep on external power moves on. The device
    /// falls asleep after the auto-sleep time of the settings without input. Returns true if
    /// the panel changed.
    pub fn set_clock(&mut self, now_ms: u64) -> bool {
        self.begin();
        let host = self.host();
        host.clock_ms = now_ms;
        if host.asleep {
            return match host.wall_clock {
                Some((utc_at_zero, _)) => self.timer_wake(utc_at_zero + (now_ms / 1000) as i64),
                None => false,
            };
        }
        self.runtime.drive_radio();
        self.runtime.clock();
        self.auto_sleep();
        self.changed()
    }

    /// The timer wake of the clock asleep on battery at `utc`: a new minute is drawn from the
    /// kept frame, with a fast refresh, and the device sleeps on. Returns true if the panel
    /// changed.
    fn timer_wake(&mut self, utc: i64) -> bool {
        let Some(frame) = self.host().sleep_clock else {
            return false;
        };
        if utc.div_euclid(60) == frame.utc_seconds.div_euclid(60) {
            return false;
        }
        let battery = u16::try_from(frame.battery_percent).ok();
        let frame = frame.at(utc, battery);
        let renderer = self.runtime.renderer_mut();
        paperust_app::draw_clock_frame(renderer, &frame, false);
        // The clock is drawn in portrait.
        let (drawn, orientation) = (renderer.framebuffer().clone(), Orientation::Portrait);
        let host = self.host();
        *host.shown.framebuffer_mut() = drawn;
        host.shown_orientation = orientation;
        host.last_refresh = Some(RefreshMode::Fast);
        host.last_gray = false;
        host.gray = None;
        host.sleep_clock = Some(frame);
        true
    }

    /// The auto-sleep at the current clock, as the firmware looks at it once a pass after the
    /// input.
    fn auto_sleep(&mut self) {
        if !self.host().asleep {
            self.runtime.auto_sleep();
        }
    }

    /// Gives the device a wall clock reading `utc_at_zero` when the clock reads 0, and the
    /// state of external power.
    pub fn set_wall_clock(&mut self, utc_at_zero: i64, plugged: bool) {
        self.host().wall_clock = Some((utc_at_zero, plugged));
    }

    /// The NTP servers a time sync asks, for real, as the firmware does.
    pub fn set_ntp_servers(&mut self, servers: Vec<String>) {
        self.host().ntp_servers = servers;
    }

    /// The folders an update over Wi-Fi is looked for in, over `http`, each ending in `/`.
    pub fn set_update_sources(&mut self, sources: Vec<String>) {
        self.host().update_sources = sources;
    }

    /// Disconnects external power.
    pub fn unplug(&mut self) {
        if let Some((_, plugged)) = &mut self.host().wall_clock {
            *plugged = false;
        }
    }

    /// Feeds an input event to the loop, as a pass of the firmware does with each event that
    /// waits, then looks at the auto-sleep. Returns true if the panel changed.
    pub fn handle(&mut self, event: InputEvent) -> bool {
        self.begin();
        let host = self.host();
        if host.asleep {
            // Only a long press of Power wakes the device, as the firmware's wake check does.
            if event != InputEvent::LongPress(Button::Power) {
                return false;
            }
            host.asleep = false;
            host.sleep_clock = None;
            self.runtime.start();
            return self.changed();
        }
        self.runtime.handle(event);
        self.auto_sleep();
        self.changed()
    }

    /// The frames shown and replaced since the last call, oldest first.
    pub fn take_passed(&mut self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.host().passed)
    }

    /// A touch-screen event for points given in screen coordinates; the application gets
    /// panel coordinates, as from a touch controller. `None` if a point is off the screen.
    pub fn touch_event(&self, from: (i32, i32), to: Option<(i32, i32)>) -> Option<InputEvent> {
        // Points are in the window's portrait coordinates whatever the frame on the panel, so a
        // click reaches the panel point a touch there would on the device; a scripted
        // `Step::Tap` gives the same coordinates, while scripted swipes follow the frame.
        let shown = self.runtime.host().shown.view(Orientation::Portrait);
        let panel = |(x, y): (i32, i32)| shown.to_panel(x, y).map(|(x, y)| (x as i16, y as i16));
        let from = panel(from)?;
        Some(match to {
            Some(to) => InputEvent::Swipe { from, to: panel(to)? },
            None => InputEvent::Tap { x: from.0, y: from.1 },
        })
    }

    /// A swipe across a third of the screen through its middle, in a direction as the reader
    /// sees the screen shown: on a landscape page, to the left of the landscape page.
    pub fn swipe_event(&self, dx: i32, dy: i32) -> Option<InputEvent> {
        let host = self.runtime.host();
        let screen = host.shown.view(host.shown_orientation);
        let (width, height) = (screen.screen_width(), screen.screen_height());
        let (reach_x, reach_y) = (dx * width / 6, dy * height / 6);
        let panel = |(x, y): (i32, i32)| screen.to_panel(x, y).map(|(x, y)| (x as i16, y as i16));
        let from = panel((width / 2 - reach_x, height / 2 - reach_y))?;
        let to = panel((width / 2 + reach_x, height / 2 + reach_y))?;
        Some(InputEvent::Swipe { from, to })
    }

    /// Gives the application idle time. Returns whether it has more background work.
    pub fn idle(&mut self) -> bool {
        !self.runtime.host().asleep && self.runtime.idle()
    }

    /// The frame on the panel.
    #[cfg(feature = "window")]
    pub fn shown(&self) -> &Renderer<'static> {
        &self.runtime.host().shown
    }

    /// The frame on the panel as a PGM image, with the gray levels of anti-aliased text.
    pub fn shown_pgm(&self) -> Vec<u8> {
        self.runtime.host().shown_pgm()
    }

    /// The last refresh, sleep and the front light when it is on, as the frames are named.
    /// The web path of the book the reader has open, which the web server leaves alone.
    pub fn open_book_path(&self) -> Option<String> {
        self.runtime.app().open_book_path()
    }

    pub fn status(&self) -> String {
        self.runtime.host().status(self.runtime.app().front_light())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn press(button: Button) -> [InputEvent; 2] {
        [InputEvent::Press(button), InputEvent::Release { button, long: false }]
    }

    #[test]
    fn sleeps_and_wakes_only_on_a_long_power_press() {
        let root = std::env::temp_dir().join(format!("paperust-sim-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("paperust.txt"), "hello").unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        let first = device.shown_pgm();
        assert_eq!(device.status(), "refresh full");

        assert!(!device.handle(InputEvent::Press(Button::Power)));
        assert!(device.handle(InputEvent::LongPress(Button::Power)));
        assert_eq!(device.status(), "refresh full, asleep");
        assert_ne!(device.shown_pgm(), first, "the sleep screen is shown");
        device.handle(InputEvent::Release { button: Button::Power, long: true });

        for event in press(Button::Up).into_iter().chain(press(Button::Power)) {
            assert!(!device.handle(event), "{event:?} must not wake the device");
        }
        assert!(device.handle(InputEvent::LongPress(Button::Power)));
        assert_eq!(device.shown_pgm(), first, "waking shows the first screen again");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_simulated_radio_answers_at_once() {
        let root = std::env::temp_dir().join(format!("paperust-sim-radio-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // Home, hold Down: the applications; down to "File transfer", open, "Create Hotspot"
        // after "Join Network".
        device.handle(InputEvent::LongPress(Button::Down));
        for event in press(Button::Down).into_iter().chain(press(Button::Power)).chain(press(Button::Down)) {
            device.handle(event);
        }
        let modes = device.shown_pgm();
        device.take_passed();
        for event in press(Button::Power) {
            device.handle(event);
        }
        // As the firmware does: the answer of the radio, which comes at once, shows before the
        // frame of the press, which then shows the framebuffer the answer drew.
        assert_eq!(device.take_passed().len(), 1, "the answer, then the press");
        assert_ne!(device.shown_pgm(), modes, "the server screen is shown");
        assert!(device.runtime.app().service() == Some(Service::Web));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_simulated_scan_lists_three_networks_and_joins_the_open_one() {
        let root = std::env::temp_dir().join(format!("paperust-sim-scan-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        device.handle(InputEvent::LongPress(Button::Down));
        for event in press(Button::Down).into_iter().chain(press(Button::Power)) {
            device.handle(event);
        }
        // "Join Network" is the first choice: the list, as the scan answers at once.
        device.take_passed();
        for event in press(Button::Power) {
            device.handle(event);
        }
        assert_eq!(device.take_passed().len(), 1, "the answer, then the press");
        assert_ne!(device.runtime.app().service(), Some(Service::Web));
        // Strongest first: "Home" (secured), then "Paperust Cafe" (open).
        for event in press(Button::Down).into_iter().chain(press(Button::Power)) {
            device.handle(event);
        }
        assert!(device.runtime.app().service() == Some(Service::Web), "the open network joins without a password");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn auto_sleep_after_ten_minutes_without_input() {
        let root = std::env::temp_dir().join(format!("paperust-sim-auto-sleep-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        assert!(!device.set_clock(599_999));
        device.handle(InputEvent::Press(Button::Down));
        assert!(!device.set_clock(1_199_998), "input starts the wait again");
        assert!(device.set_clock(1_199_999));
        assert!(device.status().ends_with("asleep"), "{}", device.status());
        assert!(!device.set_clock(10_000_000));
        // Holding Power wakes it, and the wait starts again.
        device.handle(InputEvent::LongPress(Button::Power));
        assert!(!device.status().ends_with("asleep"));
        assert!(!device.set_clock(10_599_999));
        assert!(device.set_clock(10_600_000));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn laying_out_counts_up_to_its_end() {
        let root = std::env::temp_dir().join(format!("paperust-sim-auto-sleep-book-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let paragraph = "Lorem ipsum dolor sit amet consectetur adipiscing, elit sed do eiusmod.\n\n";
        std::fs::write(root.join("book.txt"), paragraph.repeat(3000)).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // Home: the library, then the book.
        for event in press(Button::Power).into_iter().chain(press(Button::Power)) {
            device.handle(event);
        }
        device.set_clock(500_000);
        let mut worked = false;
        while device.idle() {
            worked = true;
        }
        assert!(worked, "the book is laid out in idle time");
        // The firmware looks at the auto-sleep as the layout ends: the wait starts there.
        assert!(!device.set_clock(500_000));
        assert!(!device.set_clock(1_099_999));
        assert!(device.set_clock(1_100_000));
        assert!(device.status().ends_with("asleep"));
        // The book's page file stays open while the device lives.
        drop(device);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_front_light_shows_in_the_status() {
        let root = std::env::temp_dir().join(format!("paperust-sim-light-{}", std::process::id()));
        let data = root.join(paperust_app::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.txt"), "light_brightness=40\nlight_warmth=20\n").unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        assert_eq!(device.status(), "refresh full, light 40 % warm 20 %");
        device.handle(InputEvent::LongPress(Button::Power));
        assert_eq!(device.status(), "refresh full, asleep");
        // A board without a light.
        let other = Device::new(Board::X4, &root);
        assert_eq!(other.status(), "refresh full");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A 24-bit BMP of `width` × `height`, a gray ramp from left to right.
    fn ramp_bmp(width: u32, height: u32) -> Vec<u8> {
        let row = (width * 3).div_ceil(4) * 4;
        let mut bmp = b"BM".to_vec();
        for value in [54 + row * height, 0, 54, 40, width, height] {
            bmp.extend_from_slice(&value.to_le_bytes());
        }
        bmp.extend_from_slice(&[1, 0, 24, 0]);
        bmp.extend_from_slice(&[0; 24]);
        for _ in 0..height {
            let start = bmp.len();
            bmp.extend((0..width).flat_map(|x| [(x * 255 / width) as u8; 3]));
            bmp.resize(start + row as usize, 0);
        }
        bmp
    }

    /// The share of black pixels of a frame as PGM, whose header ends with its third newline.
    fn black_share(pgm: &[u8]) -> f32 {
        let body = pgm.iter().enumerate().filter(|(_, byte)| **byte == b'\n').nth(2).map_or(0, |(at, _)| at + 1);
        let pixels = &pgm[body..];
        pixels.iter().filter(|pixel| **pixel == 0).count() as f32 / pixels.len() as f32
    }

    #[test]
    fn the_custom_sleep_image_fits_each_board_and_the_dark_theme_spares_it() {
        // Portrait screens: X4 Pro 480 × 800, X3 528 × 792.
        for (board, frame_size) in [(Board::X4Pro, (480, 768)), (Board::X3, (495, 792))] {
            let root = std::env::temp_dir().join(format!("paperust-sim-sleep-image-{}-{board:?}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let data = root.join(paperust_app::DATA_DIR);
            let folder = data.join(paperust_app::SLEEP_DIR);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(data.join("settings.txt"), "sleep_screen=Custom image\ntheme=Dark\n").unwrap();
            std::fs::write(folder.join(paperust_app::SLEEP_IMAGE_FILE), ramp_bmp(1000, 1600)).unwrap();
            let mut device = Device::new(board, &root);
            assert!(black_share(&device.shown_pgm()) > 0.5, "{board:?}: the home screen is white on black");
            device.handle(InputEvent::LongPress(Button::Power));
            assert_eq!(device.status(), "refresh full, asleep");
            let frame = folder.join(paperust_app::SLEEP_FRAME_FILE);
            // The width and the (top-down, negative) height of the BMP header.
            let header = std::fs::read(&frame).unwrap();
            let field = |at: usize| i32::from_le_bytes(header[at..at + 4].try_into().unwrap());
            assert_eq!((field(18), -field(22)), frame_size, "{board:?}: scaled to fit the screen");
            // The ramp, dithered, on white: as drawn, not inverted.
            let asleep = device.shown_pgm();
            let share = black_share(&asleep);
            assert!((0.3..0.7).contains(&share), "{board:?}: {share}");
            // Without the picture: the text, as the default sleep screen without a book.
            std::fs::remove_file(folder.join(paperust_app::SLEEP_IMAGE_FILE)).unwrap();
            device.handle(InputEvent::LongPress(Button::Power));
            device.handle(InputEvent::LongPress(Button::Power));
            assert_eq!(device.status(), "refresh full, asleep");
            assert!(black_share(&device.shown_pgm()) < 0.1, "{board:?}: the text on white");
            std::fs::remove_dir_all(&root).unwrap();
        }
    }

    /// An image as the ESP-IDF tools lay it out: one segment of `size` bytes holding `tag`, the
    /// checksum, no SHA-256.
    fn image(chip: u16, tag: &[u8]) -> Vec<u8> {
        image_with(chip, tag, None)
    }

    /// An image whose first segment starts with the `esp_app_desc_t` of `name`, if any.
    fn image_with(chip: u16, tag: &[u8], name: Option<&str>) -> Vec<u8> {
        let size = 70_000usize;
        let mut img = vec![0u8; 24];
        img[0] = 0xE9;
        img[1] = 1;
        img[12..14].copy_from_slice(&chip.to_le_bytes());
        img.extend_from_slice(&[0, 0, 0, 0]);
        img.extend_from_slice(&(size as u32).to_le_bytes());
        let start = img.len();
        img.extend((0..size).map(|i| (i % 251) as u8));
        if let Some(name) = name {
            img[start..start + 256].fill(0);
            img[start..start + 4].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
            img[start + 16..start + 21].copy_from_slice(b"1.2.3");
            img[start + 48..start + 48 + name.len()].copy_from_slice(name.as_bytes());
        }
        img[start + 300..start + 300 + tag.len()].copy_from_slice(tag);
        let checksum = img[start..].iter().fold(0xEFu8, |acc, byte| acc ^ byte);
        img.resize(((img.len() + 16) & !15) - 1, 0);
        img.push(checksum);
        img
    }

    #[test]
    fn a_timer_wake_moves_the_clock_asleep_on_battery() {
        let root = std::env::temp_dir().join(format!("paperust-sim-clock-sleep-{}", std::process::id()));
        let data = root.join(".config/paperust");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.txt"), "clock_on_battery=Power saving\n").unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // 2026-03-07 14:05:09 UTC at the clock's zero, on battery.
        device.set_wall_clock(1_772_892_309, false);
        device.set_clock(1000);
        device.handle(InputEvent::LongPress(Button::Power));
        assert_eq!(device.status(), "refresh full, asleep with the clock");
        let first = device.shown_pgm();
        // The same minute: nothing; the next one: a fast refresh, still asleep.
        assert!(!device.set_clock(40_000));
        assert!(device.set_clock(51_000));
        assert_eq!(device.status(), "refresh fast, asleep with the clock");
        assert_ne!(device.shown_pgm(), first);
        // Power wakes as from any sleep; the timer is gone.
        device.handle(InputEvent::LongPress(Button::Power));
        assert!(!device.runtime.host().asleep);
        assert_eq!(device.runtime.host().sleep_clock, None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The settings' update of the image at `path`, confirmed for an unsigned foreign image or not.
    fn settings_update(board: Board, path: &Path, unsigned_confirmed: bool) -> (FirmwareResult, u64) {
        firmware_result(board, &UpdateRequest { image: path.to_path_buf(), unsigned_confirmed }, true)
    }

    #[test]
    fn the_simulated_update_only_verifies() {
        use paperust_platform::firmware::{CHIP_ID_ESP32_C3, CHIP_ID_ESP32_S3, board_tag};
        let root = std::env::temp_dir().join(format!("paperust-sim-firmware-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("firmware.bin");
        // A foreign image with this board's tag, unsigned, as PapyriX releases are: it asks
        // for the second confirmation, then passes.
        let good = image(CHIP_ID_ESP32_S3, &board_tag(Board::X4Pro));
        std::fs::write(&path, &good).unwrap();
        assert_eq!(settings_update(Board::X4Pro, &path, false), (FirmwareResult::UnsignedForeign, good.len() as u64));
        assert_eq!(settings_update(Board::X4Pro, &path, true), (FirmwareResult::Updated, good.len() as u64));
        assert_eq!(std::fs::read(&path).unwrap(), good, "the image stays");
        std::fs::write(&path, image(CHIP_ID_ESP32_C3, &board_tag(Board::X4Pro))).unwrap();
        assert_eq!(settings_update(Board::X4Pro, &path, true).0, FirmwareResult::WrongDevice);
        std::fs::write(&path, image(CHIP_ID_ESP32_S3, &board_tag(Board::X4))).unwrap();
        assert_eq!(settings_update(Board::X4Pro, &path, true).0, FirmwareResult::WrongDevice);
        // Untagged and unsigned: not even confirmed.
        std::fs::write(&path, image(CHIP_ID_ESP32_S3, b"")).unwrap();
        assert_eq!(settings_update(Board::X4Pro, &path, true).0, FirmwareResult::Unsigned);
        let mut damaged = good.clone();
        damaged[5000] ^= 1;
        std::fs::write(&path, damaged).unwrap();
        assert_eq!(settings_update(Board::X4Pro, &path, true).0, FirmwareResult::Failed);
        assert_eq!(settings_update(Board::X4Pro, &root.join("none.bin"), true).0, FirmwareResult::Failed);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `img` signed with the key in the PEM file `key`.
    fn signed_with(mut img: Vec<u8>, key: &str) -> Vec<u8> {
        use paperust_platform::firmware::signature::{KeyId, sign_image};
        let pair = ed25519_compact::KeyPair::from_pem(key).unwrap();
        sign_image(&mut img, KeyId::of(&pair.pk), |message| *pair.sk.sign(message, None)).unwrap();
        img
    }

    const DEV_KEY_PEM: &str =
        include_str!("../../../crates/paperust-platform/keys/paperust-development-signing-key.pem");

    /// Every update path checks the signature: the settings screen (and the remote image's
    /// update, with the strict rules), the update at start and a web upload (the strict rules).
    /// Only the settings screen lets an unsigned PapyriX image in, with its tag and a second
    /// confirmation.
    #[test]
    fn every_update_path_refuses_unsigned_images() {
        use paperust_platform::firmware::{CHIP_ID_ESP32_C3, CHIP_ID_ESP32_S3, ImageError, board_tag};
        let root = std::env::temp_dir().join(format!("paperust-sim-signed-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("firmware.bin");
        let other_key = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([9; 32])).sk.to_pem();
        let cases =
            [(Board::X4Pro, CHIP_ID_ESP32_S3, "paperust-x4pro"), (Board::X3, CHIP_ID_ESP32_C3, "paperust-xteink_c3")];
        for (board, chip, name) in cases {
            let tag = board_tag(board);
            let unsigned = image_with(chip, &tag, Some(name));
            let check = |img: &[u8], settings: bool| {
                std::fs::write(&path, img).unwrap();
                check_image(board, &path, settings).map(|_| ())
            };
            let signed = signed_with(unsigned.clone(), DEV_KEY_PEM);
            assert_eq!(check(&signed, true), Ok(()), "{board:?}");
            assert_eq!(check(&signed, false), Ok(()), "{board:?}");
            assert_eq!(settings_update(board, &path, false).0, FirmwareResult::Updated);
            for settings in [true, false] {
                assert_eq!(check(&unsigned, settings), Err(ImageError::Unsigned), "{board:?}");
                assert_eq!(check(&signed_with(unsigned.clone(), &other_key), settings), Err(ImageError::UnknownKey));
                let mut changed = signed.clone();
                changed[5000] ^= 1;
                assert!(check(&changed, settings).is_err());
                // Truncated: its last segment runs past the end.
                assert_eq!(check(&signed[..signed.len() - 100], settings), Err(ImageError::BadSegments));
            }
            assert_eq!(check(&unsigned, true), Err(ImageError::Unsigned));
            assert_eq!(settings_update(board, &path, true).0, FirmwareResult::Unsigned, "confirmed or not");
            // PapyriX with this board's tag, without a Paperust descriptor: back through the
            // card's settings only, after the second confirmation; never in the remote image.
            let papyrix = image_with(chip, &tag, Some("arduino-lib-builder"));
            assert_eq!(check(&papyrix, true), Ok(()));
            assert_eq!(settings_update(board, &path, false).0, FirmwareResult::UnsignedForeign);
            assert_eq!(settings_update(board, &path, true).0, FirmwareResult::Updated);
            let remote = UpdateRequest { image: path.clone(), unsigned_confirmed: true };
            assert_eq!(firmware_result(board, &remote, false).0, FirmwareResult::Unsigned, "remote image");
            assert_eq!(check(&papyrix, false), Err(ImageError::Unsigned));
            assert_eq!(check(&signed_with(papyrix, DEV_KEY_PEM), false), Ok(()));
            // Untagged, as releases before the tag: not even on the settings screen.
            assert_eq!(check(&image_with(chip, b"", Some("arduino-lib-builder")), true), Err(ImageError::Unsigned));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_simulated_network_has_no_calibre() {
        let root = std::env::temp_dir().join(format!("paperust-sim-calibre-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // The applications; down past "File transfer" to "Calibre Sync", open, "Join Network",
        // then the open network.
        device.handle(InputEvent::LongPress(Button::Down));
        for event in press(Button::Down).into_iter().chain(press(Button::Down)).chain(press(Button::Power)) {
            device.handle(event);
        }
        for event in press(Button::Power).into_iter().chain(press(Button::Down)) {
            device.handle(event);
        }
        device.take_passed();
        for event in press(Button::Power) {
            device.handle(event);
        }
        // The connection and Calibre's absence come in one pass of the radio, shown once.
        assert_eq!(device.take_passed().len(), 1, "the answers, then the press");
        assert_eq!(device.runtime.app().service(), None, "not found: the session is over");
        // Power tries again, and again finds none.
        for event in press(Button::Power) {
            device.handle(event);
        }
        assert_eq!(device.runtime.app().service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_time_sync_asks_the_ntp_server_and_sets_the_wall_clock() {
        let root = std::env::temp_dir().join(format!("paperust-sim-ntp-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new_at(Board::X4Pro, &root, 5000, false);
        assert_eq!(device.host().sync_time(), TimeStatus::Failed, "no server");
        // A server on loopback at 2026-12-14 00:00:00 UTC.
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap().to_string();
        let answer = std::thread::spawn(move || {
            let mut request = [0u8; 48];
            let (_, from) = server.recv_from(&mut request).unwrap();
            let mut packet = [0u8; 48];
            packet[0] = 0x24;
            packet[1] = 1;
            packet[24..32].copy_from_slice(&request[40..48]);
            packet[40..44].copy_from_slice(&((1_797_206_400i64 + 2_208_988_800) as u32).to_be_bytes());
            server.send_to(&packet, from).unwrap();
        });
        device.set_ntp_servers(vec![address]);
        assert_eq!(device.host().sync_time(), TimeStatus::Synced { utc_seconds: 1_797_206_400 });
        assert_eq!(device.runtime.host().wall_clock, Some((1_797_206_395, false)));
        answer.join().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn localsend_waits_on_the_simulated_hotspot() {
        let root = std::env::temp_dir().join(format!("paperust-sim-localsend-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // The applications; down past "Calibre Sync" to "LocalSend", open, "Create Hotspot".
        device.handle(InputEvent::LongPress(Button::Down));
        for _ in 0..3 {
            for event in press(Button::Down) {
                device.handle(event);
            }
        }
        for event in press(Button::Power).into_iter().chain(press(Button::Down)).chain(press(Button::Power)) {
            device.handle(event);
        }
        assert_eq!(device.runtime.app().service(), Some(Service::LocalSend), "waiting for files on the hotspot");
        for event in press(Button::Power) {
            device.handle(event);
        }
        assert_eq!(device.runtime.app().service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_printer_waits_on_the_simulated_network() {
        let root = std::env::temp_dir().join(format!("paperust-sim-printer-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // The applications; down past "LocalSend" to "Printer", open, "Create Hotspot".
        device.handle(InputEvent::LongPress(Button::Down));
        for _ in 0..4 {
            for event in press(Button::Down) {
                device.handle(event);
            }
        }
        for event in press(Button::Power).into_iter().chain(press(Button::Down)).chain(press(Button::Power)) {
            device.handle(event);
        }
        assert_eq!(device.runtime.app().service(), Some(Service::Printer), "waiting for print on the hotspot");
        for event in press(Button::Back) {
            device.handle(event);
        }
        assert_eq!(device.runtime.app().service(), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A book of a catalog served on the loopback comes to the books folder.
    #[test]
    fn a_book_comes_from_a_catalog() {
        use std::io::{BufRead, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let feed = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Home</title><entry><title>Tale</title>
            <author><name>Anna</name></author><link rel="http://opds-spec.org/acquisition" href="/tale.fb2"
            type="application/fb2+xml"/></entry></feed>"#;
        let book = "<?xml version=\"1.0\"?><FictionBook><body><section><p>Once</p></section></body></FictionBook>";
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = std::io::BufReader::new(stream.unwrap());
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") && stream.read_line(&mut request).is_ok_and(|count| count > 0) {}
                let body = if request.starts_with("GET /tale.fb2") { book } else { feed };
                let _ = write!(stream.get_mut(), "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            }
        });
        let root = std::env::temp_dir().join(format!("paperust-sim-catalog-{}", std::process::id()));
        let data = root.join(".config/paperust");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("catalogs.txt"), format!("catalog=http://{address}/opds\n")).unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        // The applications, "Book catalogs"; the catalog, "Open", "Join Network", the open
        // network; the book, its format.
        device.handle(InputEvent::LongPress(Button::Down));
        let (down, power) = (Button::Down, Button::Power);
        for button in [down, down, down, down, down, power, power, power, power, down, power, power, power] {
            for event in press(button) {
                device.handle(event);
            }
        }
        assert_eq!(std::fs::read_to_string(root.join("books/Anna - Tale.fb2")).ok().as_deref(), Some(book));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
