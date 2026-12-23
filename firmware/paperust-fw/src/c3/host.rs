//! Xteink X3 and X4 (ESP32-C3) under the loop of paperust-runtime: the panel on the SPI bus it
//! shares with the card, the buttons thread's channel, the radio driver started on demand, the
//! battery and power signs, the X3 wall clock and the sleep.

use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use esp_idf_svc::sys;
use paperust_app::{ClockFrame, FirmwareResult, Light, NetEvent, NetRequest, Shell, UpdateRequest};
use paperust_epd::{AnyPanel, FrameRef, Panel, PanelError};
use paperust_gfx::Orientation;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::battery::Status;
use paperust_platform::firmware::ImageRules;
use paperust_platform::power::PowerSigns;
use paperust_platform::{Board, InputEvent};
use paperust_runtime::{HeapMark, HeapMarks, Host, Power, Screen};

use crate::esp_sys_ext::heap;
use crate::{C3Clock, SD_ROOT, buttons, cable, clock_wake, log_heap, net, panel, power, spi, supply, update};

/// How often the heap is logged: the measurements of RAM on the device.
const REPORT_EVERY: Duration = Duration::from_secs(30);
/// Before the card is unmounted for sleep, or the radio driver dropped for the book closed for
/// the radio, a receiver thread gets this long to end.
const WORKERS_WAIT: Duration = Duration::from_secs(5);

/// Waits up to [`WORKERS_WAIT`] for the receiver threads to end; whether they did.
fn wait_for_workers() -> bool {
    let waited = Instant::now();
    while crate::net::workers_running() > 0 && waited.elapsed() < WORKERS_WAIT {
        std::thread::sleep(Duration::from_millis(10));
    }
    crate::net::workers_running() == 0
}

/// The board. `Card` is the mounted SD card, unmounted before the sleep.
pub struct XteinkC3<Card> {
    pub boot: Instant,
    pub board: Board,
    pub panel: AnyPanel,
    pub bus: panel::C3Bus,
    /// Closed after every panel operation, so the card gets the bus back.
    pub window: Rc<spi::Window>,
    pub card: Option<Card>,
    pub confirmation: update::Confirmation,
    /// The buttons, sampled on their own thread.
    pub events: mpsc::Receiver<InputEvent>,
    /// An event taken from `events` by [`Host::input_waiting`], given out next.
    pub waiting: Option<InputEvent>,
    /// The radio driver while a screen uses the radio: see [`Host::radio_demand`].
    pub radio: Option<net::Radio>,
    /// The printer's page: the screen in portrait.
    pub page: (i32, i32),
    /// The clock of X3; X4 has none.
    pub wall_clock: Option<C3Clock>,
    /// Also closes the gauge's capacity load before the sleep.
    pub sensors: supply::Sensors,
    pub external_power: supply::ExternalPower,
    /// External power now, for the levels GPIO13 keeps through a sleep.
    pub external_now: bool,
    /// The battery and the signs of power read last.
    pub read: (Status, PowerSigns),
    pub update_rules: ImageRules<'static>,
    /// The event given out last: being handled until the next one is asked for.
    pub handling: Option<InputEvent>,
    /// When the frame shown last began: the time of a clock drawn for the sleep was read just
    /// before it.
    pub shown_at: Instant,
    pub last_report: Instant,
    /// A book was open at the last pass: its opening and closing are logged with the heap.
    pub book_open: bool,
    /// The least free heap of each screen.
    pub heap_marks: HeapMarks,
}

/// Logs the least free heap of a screen, `when` after its name.
fn log_mark(when: &str, mark: &HeapMark) {
    let (visit, lowest) = (mark.visit, mark.lowest);
    log::info!(
        "heap screen {}{when}: lowest {} B, opening it {} B; since start {} B, {} B",
        mark.screen,
        visit.open,
        visit.opening,
        lowest.open,
        lowest.opening
    );
}

impl<Card> Clock for XteinkC3<Card> {
    fn now_ms(&self) -> u64 {
        self.boot.now_ms()
    }
}

impl<Card> Screen for XteinkC3<Card> {
    fn grayscale(&self) -> bool {
        self.panel.supports_grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, _: Orientation) -> Result<(), PanelError> {
        self.shown_at = Instant::now();
        let gray = match frame {
            FrameRef::Gray4 { pictures, .. } => Some(pictures),
            FrameRef::Mono(_) => None,
        };
        let shown = self.panel.show(&mut self.bus, frame, mode, true);
        // Whatever failed on the way, the card gets the bus back.
        self.window.close();
        let ms = self.shown_at.elapsed().as_millis();
        match gray {
            Some(pictures) => log::info!("gray refresh {mode:?}, pictures {pictures}: {shown:?}, {ms} ms"),
            None => log::info!("refresh {mode:?}: {shown:?}, {ms} ms"),
        }
        shown
    }

    /// No front light on X3 and X4.
    fn light(&mut self, _: Light) {}
}

impl<Card> XteinkC3<Card> {
    /// Counts the least free heap since the last look for `screen`, on top now, and logs that
    /// of the screen it replaced.
    fn note_heap(&mut self, screen: &'static str) {
        let lowest = heap::take_lowest();
        if let Some(left) = self.heap_marks.note(screen, lowest, heap::free_size(sys::MALLOC_CAP_8BIT)) {
            log_mark("", &left);
        }
    }

    /// Logs the least free heap of every screen since start, `last` among them: before a sleep
    /// or a restart, which start anew.
    fn log_marks(&mut self, last: &'static str) {
        self.note_heap(last);
        for (screen, lowest) in self.heap_marks.lowest() {
            log::info!("heap mark {screen}: lowest {} B, opening it {} B", lowest.open, lowest.opening);
        }
    }

    /// Logs the heap when a book opened or closed since the last look, with the counts of the
    /// glyph cache of a family from the card.
    fn note_book(&mut self, app: &Shell) {
        let book_open = app.reading_position().is_some();
        if book_open != self.book_open {
            self.book_open = book_open;
            log_heap(if book_open { "with a book open" } else { "with the book closed" });
            // The glyph cache of a font from the card (B8): how often a glyph came from it.
            if let Some(stats) = app.glyph_cache_stats() {
                log::info!(
                    "glyph cache: glyphs {} hits {} misses, bitmaps {} hits {} misses, kerning {} hits {} misses, {} reads ({} B)",
                    stats.glyph_hits,
                    stats.glyph_misses,
                    stats.bitmap_hits,
                    stats.bitmap_misses,
                    stats.kerning_hits,
                    stats.kerning_misses,
                    stats.reads,
                    stats.read_bytes
                );
            }
        }
    }
}

impl<Card> Host for XteinkC3<Card> {
    fn sleep(&mut self, clock: Option<ClockFrame>) {
        // A deep sleep is a start: a new image past its first screen is confirmed first.
        self.confirmation.before_restart();
        // The sleep screen, whose cover may need more than the screen under it, then the least
        // of every screen.
        self.log_marks("sleep");
        let slept = self.panel.deep_sleep(&mut self.bus);
        self.window.close();
        log::info!("panel deep sleep: {slept:?}, bus fault={}", self.bus.faulted());
        if !wait_for_workers() {
            log::warn!("net: a receiver still runs at sleep");
        }
        drop(self.card.take());
        // Wait for the release so the held button does not wake the device at once.
        while buttons::POWER_HELD.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        // The gauge sealed and out of CONFIG UPDATE before the sleep.
        self.sensors.finish_design_capacity();
        match clock {
            // On battery in "Power saving" (X3): the timer wakes at the next minute.
            Some(frame) => clock_wake::sleep(self.board, &frame, frame.utc_seconds, self.shown_at.elapsed()),
            None => match cable::wake_after() {
                // The test image, which nobody is there to wake: GPIO13 stays high for the timer.
                Some(delay) => power::deep_sleep_with_timer(self.board, delay),
                None => power::deep_sleep(self.board, self.external_now),
            },
        }
    }

    fn next_event(&mut self) -> Option<InputEvent> {
        if let Some(InputEvent::Repeat(_)) = self.handling.take() {
            buttons::REPEAT_WAITING.store(false, Ordering::Relaxed);
        }
        let event = match self.waiting.take() {
            Some(event) => event,
            None => self.events.try_recv().ok()?,
        };
        log::info!("{event:?}");
        self.handling = Some(event);
        Some(event)
    }

    fn input_waiting(&mut self) -> bool {
        if self.waiting.is_none() {
            self.waiting = self.events.try_recv().ok();
        }
        self.waiting.is_some()
    }

    fn rest(&mut self) {
        std::thread::sleep(Duration::from_millis(buttons::SAMPLE_MS));
    }

    fn local_time(&mut self, seconds: i64) {
        crate::local_time::keep(seconds);
    }

    fn screen(&mut self, name: &'static str) {
        self.note_heap(name);
    }

    fn power(&mut self, _: bool) -> Power {
        let now_ms = self.boot.elapsed().as_millis() as u32;
        // One short step of the gauge's capacity load per pass (X3).
        self.sensors.service_design_capacity(now_ms);
        self.read = self.sensors.read(now_ms);
        let (battery, signs) = self.read;
        self.external_now = self.board.power().external_power(signs);
        let utc_seconds = self.wall_clock.as_mut().and_then(|clock| clock.now());
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            // The screen on top, of which nothing is logged until it is left.
            if let Some(mark) = self.heap_marks.current() {
                log_mark(" so far", &mark);
            }
            log_heap(&format!(
                "alive {}s, battery {:?}% {:?} mV, utc {utc_seconds:?}, power {signs:?}",
                self.boot.elapsed().as_secs(),
                battery.percentage,
                battery.millivolts,
            ));
        }
        Power { battery: Some(battery.percentage), external: self.external_power.connected(signs), utc_seconds }
    }

    /// Starts the radio driver when the shell asks for the radio, and drops it, so its RAM
    /// comes back, once no screen uses the radio and it is off.
    fn radio_demand(&mut self, wanted: bool, app: &Shell) {
        match &self.radio {
            None if wanted => {
                // The book closed for the radio (D8) shows in the heap before the driver starts.
                self.note_book(app);
                log_heap("before the radio");
                match net::Radio::on_lent_modem(SD_ROOT, self.page, self.boot) {
                    Ok(started) => self.radio = Some(started),
                    Err(error) => log::error!("wifi: no driver: {error}"),
                }
                log_heap("with the radio");
            }
            Some(on) if !wanted && app.service().is_none() && on.is_stopped() => {
                // The book closed for the radio opens only without the driver (the runtime asks
                // `radio_released`): a receiver thread still ending gets a while first.
                if app.resume_pending() && !on.is_off() && !wait_for_workers() {
                    log::warn!("net: a receiver still runs; the book waits for it");
                }
                if on.is_off() {
                    self.radio = None;
                    log_heap("without the radio");
                }
            }
            _ => {}
        }
    }

    fn radio_released(&self) -> bool {
        self.radio.is_none()
    }

    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
        net::request(self.radio.as_mut(), request, app)
    }

    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent> {
        // A time sync sets the X3 clock before the shell hears of it; X4 has no clock to keep
        // it, so the shell hears it once.
        net::news(self.radio.as_mut(), app, |unix_ms| match self.wall_clock.as_mut() {
            Some(clock) => clock.set(unix_ms),
            None => unix_ms.div_euclid(1000),
        })
    }

    fn serve(&mut self, app: &mut Shell) {
        net::serve(self.radio.as_mut(), app);
        // Once a pass, with the shell at hand: the heap with a book open (D8).
        self.note_book(app);
    }

    fn ota(&mut self, request: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        log::info!("update: {}", request.image.display());
        // ESP-IDF refuses an update from a pending image.
        self.confirmation.before_restart();
        // The update from the settings screen, which the user starts on the device: an
        // unsigned PapyriX image may go back onto the reader from the card after a second
        // confirmation (docs/RELEASE.md). Never in the remote image, which a browser drives.
        let rules =
            if cfg!(feature = "remote") { self.update_rules } else { self.update_rules.allowing_unsigned_foreign() };
        // Lent by reference: see `impl Screen for &mut S` of paperust-runtime.
        update::run(&request.image, &rules, request.unsigned_confirmed, || {}, |done, total| {
            progress(&mut &mut *self, done, total)
        })
    }

    fn restart(&mut self) {
        self.log_marks("restart");
        std::thread::sleep(update::UPDATED_WAIT);
        esp_idf_svc::hal::reset::restart();
    }

    fn pass(&mut self) {
        self.confirmation.poll();
        // The held link of the remote image.
        #[cfg(feature = "remote")]
        if let Some(radio) = self.radio.as_mut() {
            radio.tend();
        }
        // The mDNS name and the services that run.
        if let Some(radio) = self.radio.as_mut() {
            radio.advertise();
        }
    }
}

#[cfg(feature = "remote")]
impl<Card> crate::remote::RemoteBoard for XteinkC3<Card> {
    fn radio_slot(&mut self) -> &mut Option<net::Radio> {
        &mut self.radio
    }

    fn first_screen(&self) {
        self.confirmation.first_screen();
    }
}
