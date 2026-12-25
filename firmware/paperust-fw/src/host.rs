//! Xteink X4 Pro under the loop of paperust-runtime: the panel on its SPI bus, the front light,
//! the input thread's channel, the radio, the battery, the wall clock and the sleep.

use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{Input, Output, PinDriver};
use esp_idf_svc::hal::spi::{SpiBusDriver, SpiDriver};
use esp_idf_svc::sys;
use paperust_app::{ClockFrame, FirmwareResult, Light, NetEvent, NetRequest, Shell, UpdateRequest};
use paperust_epd::{AnyPanel, FrameRef, Panel, PanelError, SpiPanelBus};
use paperust_gfx::Orientation;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::InputEvent;
use paperust_platform::firmware::ImageRules;
use paperust_runtime::{Host, Power, Screen};

use crate::{BUTTON_SAMPLE_MS, POWER_HELD, REPEAT_WAITING, TOUCH_IGNORED};
use crate::{battery, cable, clock, clock_wake, esp_sys_ext, light, net, power, update};

/// The panel's bus: SPI2 with chip select, DC, RESET and BUSY as plain pins.
pub type PanelBus = SpiPanelBus<
    SpiBusDriver<'static, SpiDriver<'static>>,
    PinDriver<'static, Output>,
    PinDriver<'static, Output>,
    PinDriver<'static, Output>,
    PinDriver<'static, Input>,
    Delay,
>;

/// How often the free memory is logged: the measurements of RAM on the device.
const REPORT_EVERY: Duration = Duration::from_secs(30);
/// Before the card is unmounted for sleep, a receiver thread that a stop could not wait for
/// (held by a write to the card) gets this long to end.
const WORKERS_WAIT: Duration = Duration::from_secs(5);

/// The board. `Card` is the mounted SD card, unmounted before the sleep.
pub struct X4Pro<Card> {
    pub boot: Instant,
    pub panel: AnyPanel,
    pub bus: PanelBus,
    pub front_light: light::FrontLight<'static>,
    pub card: Option<Card>,
    pub confirmation: update::Confirmation,
    /// The buttons and the touch screen, sampled on their own thread.
    pub events: mpsc::Receiver<InputEvent>,
    /// An event taken from `events` by [`Host::input_waiting`], given out next.
    pub waiting: Option<InputEvent>,
    /// The radio of the file transfer screen, from the first screen on.
    pub radio: Option<net::Radio>,
    pub wall_clock: clock::Clock<'static>,
    pub external_power: clock::ExternalPower<'static>,
    pub update_rules: ImageRules<'static>,
    /// The event given out last: being handled until the next one is asked for.
    pub handling: Option<InputEvent>,
    /// When the frame shown last began: the time of a clock drawn for the sleep was read just
    /// before it.
    pub shown_at: Instant,
    pub last_report: Instant,
}

impl<Card> Clock for X4Pro<Card> {
    fn now_ms(&self) -> u64 {
        self.boot.now_ms()
    }
}

impl<Card> Screen for X4Pro<Card> {
    fn grayscale(&self) -> bool {
        self.panel.supports_grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, _: Orientation) -> Result<(), PanelError> {
        self.shown_at = Instant::now();
        match frame {
            FrameRef::Gray4 { planes, pictures } => {
                let shown = self.panel.show(&mut self.bus, FrameRef::Gray4 { planes, pictures }, mode, true);
                let ms = self.shown_at.elapsed().as_millis();
                log::info!("gray refresh {mode:?}, pictures {pictures}: {shown:?}, {ms} ms");
                shown
            }
            frame => {
                let shown = self.panel.show(&mut self.bus, frame, mode, true);
                log::info!("refresh {mode:?}: {shown:?}, {} ms", self.shown_at.elapsed().as_millis());
                shown
            }
        }
    }

    fn light(&mut self, light: Light) {
        self.front_light.show(light);
    }
}

impl<Card> Host for X4Pro<Card> {
    fn sleep(&mut self, clock: Option<ClockFrame>) {
        // A deep sleep is a start: a new image past its first screen is confirmed first.
        self.confirmation.before_restart();
        // The picture of the sleep screen was decoded on this stack, and the mark goes with the sleep.
        crate::log_stack("main");
        self.front_light.off_for_sleep();
        let slept = self.panel.deep_sleep(&mut self.bus);
        log::info!("panel deep sleep: {slept:?}, bus fault={}", self.bus.faulted());
        // Unmount the card before its rail goes off, once no receiver writes to it.
        let waited = Instant::now();
        while crate::net::workers_running() > 0 && waited.elapsed() < WORKERS_WAIT {
            std::thread::sleep(Duration::from_millis(10));
        }
        if crate::net::workers_running() > 0 {
            log::warn!("net: a receiver still runs at sleep");
        }
        drop(self.card.take());
        // Wait for the release so the held button does not wake the device at once.
        while POWER_HELD.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        match clock {
            // On battery in "Power saving": the timer wakes at the next minute.
            Some(frame) => clock_wake::sleep(&frame, frame.utc_seconds, self.shown_at.elapsed()),
            None => match cable::wake_after() {
                // The test image, which nobody is there to wake.
                Some(delay) => power::deep_sleep_with_timer(delay),
                None => power::deep_sleep(),
            },
        }
    }

    fn next_event(&mut self) -> Option<InputEvent> {
        if let Some(handled) = self.handling.take() {
            TOUCH_IGNORED.store(false, Ordering::Relaxed);
            if matches!(handled, InputEvent::Repeat(_)) {
                REPEAT_WAITING.store(false, Ordering::Relaxed);
            }
        }
        let event = match self.waiting.take() {
            Some(event) => event,
            None => self.events.try_recv().ok()?,
        };
        log::info!("{event:?}");
        // The screen is about to change: a touch now is aimed at what is no longer there.
        TOUCH_IGNORED.store(true, Ordering::Relaxed);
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
        std::thread::sleep(Duration::from_millis(BUTTON_SAMPLE_MS));
    }

    fn power(&mut self, clock_shown: bool) -> Power {
        let battery = battery::last().percentage;
        let utc_seconds = self.wall_clock.now();
        Power { battery: Some(battery), external: self.external_power.connected(battery, clock_shown), utc_seconds }
    }

    fn local_time(&mut self, seconds: i64) {
        crate::local_time::keep(seconds);
    }

    /// 8 MB of PSRAM: only the C3 keeps the heap by screen.
    fn screen(&mut self, _: &'static str) {}

    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
        net::request(self.radio.as_mut(), request, app)
    }

    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent> {
        // A time sync sets the wall clock before the shell hears of it.
        net::news(self.radio.as_mut(), app, |unix_ms| self.wall_clock.set(unix_ms))
    }

    fn serve(&mut self, app: &mut Shell) {
        net::serve(self.radio.as_mut(), app);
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
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            let (heap, psram, psram_block) = (
                esp_sys_ext::heap::free_size(sys::MALLOC_CAP_INTERNAL),
                esp_sys_ext::heap::free_size(sys::MALLOC_CAP_SPIRAM),
                esp_sys_ext::heap::largest_free_block(sys::MALLOC_CAP_SPIRAM),
            );
            let charge = battery::last();
            log::info!(
                "alive {}s, free internal RAM {heap} B, free PSRAM {psram} B (largest block {psram_block} B), battery {:?}% {:?} mV, utc {:?}, charging and USB host {:?}",
                self.boot.elapsed().as_secs(),
                charge.percentage,
                charge.millivolts,
                self.wall_clock.now(),
                self.external_power.signals()
            );
        }
    }
}

#[cfg(feature = "remote")]
impl<Card> crate::remote::RemoteBoard for X4Pro<Card> {
    fn radio_slot(&mut self) -> &mut Option<net::Radio> {
        &mut self.radio
    }

    fn first_screen(&self) {
        self.confirmation.first_screen();
    }
}
