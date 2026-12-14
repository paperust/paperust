//! Paperust firmware. Phase 1 bring-up for Xteink X4 Pro: power latch, SD card, panel, buttons.

mod battery;
mod clock;
mod clock_wake;
mod heap;
mod light;
mod net;
mod power;
mod probe_io;
mod touch;
mod update;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::i2c::{I2cConfig, I2cDriver};
use esp_idf_svc::hal::ledc::config::TimerConfig;
use esp_idf_svc::hal::ledc::{LedcDriver, LedcTimerDriver, Resolution};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::sd::mmc::{SdMmcHostConfiguration, SdMmcHostDriver};
use esp_idf_svc::hal::sd::{SdCardConfiguration, SdCardDriver};
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{SpiBusDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::sys;
use paperust_app::{Action, Plane, Shell};
use paperust_epd::gray::{self, GrayStart, PlaneSource};
use paperust_epd::probe::{self, BitBang};
use paperust_epd::{Panel, RefreshMode, SpiPanelBus, X4ProDriver};
use paperust_fonts::builtin;
use paperust_gfx::Renderer;
use paperust_platform::touch::{TouchConfig, TouchTracker};
use paperust_platform::{Board, Button, ButtonTracker, Framebuffer, InputEvent};
use probe_io::{GpioProbeIo, ProbePins};

const BOARD: Board = Board::X4Pro;

#[global_allocator]
static HEAP: heap::PsramForLargeBlocks = heap::PsramForLargeBlocks;

/// Board tag scanned by the firmware updater (C++ and Rust) before it accepts an image.
/// Keep exactly one occurrence in the image.
#[used]
#[unsafe(no_mangle)]
static PAPYRIX_BOARD_TAG: [u8; 23] = *b"PAPYRIX-BOARD-V1:x4pro;";
// The same tag as the C++ image for this board, so each firmware's updater accepts the other's.
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_BOARD_TAG, BOARD));

/// Display pins of X4 Pro. `PinDriver` and `SpiDriver` below take the same pins after the probe.
const DISPLAY_PINS: ProbePins = ProbePins { sclk: 12, sda: 11, cs: 13, dc: 18, reset: 14, busy: 6 };
const DISPLAY_SPI_HZ: u32 = 20_000_000;

fn running_partition() -> String {
    // SAFETY: the returned pointer refers to a static partition table entry or is null.
    let partition = unsafe { sys::esp_ota_get_running_partition() };
    if partition.is_null() {
        return "unknown".into();
    }
    // SAFETY: non-null entries stay valid for the program lifetime; `label` is NUL-terminated.
    let partition = unsafe { &*partition };
    let label = unsafe { std::ffi::CStr::from_ptr(partition.label.as_ptr()) };
    format!("{} @ {:#x}", label.to_string_lossy(), partition.address)
}

/// Draws the planes of a page with anti-aliased text into the one framebuffer, each when the
/// panel needs it.
struct AppPlanes<'a, 'f> {
    app: &'a mut Shell,
    renderer: &'a mut Renderer<'f>,
}

impl PlaneSource for AppPlanes<'_, '_> {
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

/// True while the power button is down; kept current by the input thread.
static POWER_HELD: AtomicBool = AtomicBool::new(false);
/// True while the main thread acts on an event: the screen is about to change, so a touch now
/// is aimed at what is no longer there.
static TOUCH_IGNORED: AtomicBool = AtomicBool::new(false);
/// True from the moment the input thread sends a repeat of a held button until the main thread
/// has acted on it (and redrawn): repeats that come meanwhile are dropped, so that a redraw
/// slower than the repeat interval does not pile them up in the channel.
static REPEAT_WAITING: AtomicBool = AtomicBool::new(false);
/// How often the battery thread reads the gauge.
const BATTERY_POLL_MS: u64 = 30_000;
/// How often the input thread samples the buttons.
const BUTTON_SAMPLE_MS: u64 = 10;

/// "Update complete" stays this long before the restart, as in C++.
const UPDATED_WAIT: Duration = Duration::from_secs(2);
/// The message that `force_update.bin` stayed is read before the reader starts.
const FILE_KEPT_WAIT: Duration = Duration::from_secs(5);

/// Mount point of the SD card; `std::fs` works below it.
const SD_ROOT: &str = "/sd";

/// Logs the capacity and the first entries of the SD card root.
fn report_sd() {
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: the path is a NUL-terminated literal and both outputs are valid for writes.
    let info = unsafe { sys::esp_vfs_fat_info(c"/sd".as_ptr(), &mut total, &mut free) };
    log::info!("sd: info={info}, total {} MiB, free {} MiB", total >> 20, free >> 20);
    match std::fs::read_dir(SD_ROOT) {
        Ok(entries) => {
            for entry in entries.flatten().take(20) {
                let kind = match entry.metadata() {
                    Ok(meta) if meta.is_dir() => "dir".to_string(),
                    Ok(meta) => format!("{} B", meta.len()),
                    Err(error) => format!("metadata error: {error}"),
                };
                log::info!("sd: {:?} ({kind})", entry.file_name());
            }
        }
        Err(error) => log::error!("sd: cannot list {SD_ROOT}: {error}"),
    }
}

/// Logs the reader's working files on the card, to diagnose what was saved.
fn report_reader_state() {
    let root = std::path::Path::new(SD_ROOT).join(paperust_app::DATA_DIR);
    match std::fs::read_to_string(root.join("last-book.txt")) {
        Ok(text) => log::info!("state: last-book.txt = {text:?}"),
        Err(error) => log::info!("state: no last-book.txt ({error})"),
    }
    let Ok(books) = std::fs::read_dir(root.join("cache")) else {
        log::info!("state: no cache folder");
        return;
    };
    for book in books.flatten() {
        let dir = book.path();
        let files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| {
                format!("{}:{}", file.file_name().to_string_lossy(), file.metadata().map_or(0, |meta| meta.len()))
            })
            .collect();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|error| format!("<{error}>"));
        log::info!(
            "state: {:?} files={files:?} position={:?} cache={:?}",
            book.file_name(),
            read("position.txt"),
            read("cache.txt")
        );
        for line in read("sections.txt").lines() {
            log::info!("state: section {line:?}");
        }
    }
}

/// News from the radio handled in one pass of the main loop, at most.
const MAX_NET_EVENTS: usize = 8;
/// Before the card is unmounted for sleep, a receiver thread that a stop could not wait for
/// (held by a write to the card) gets this long to end.
const WORKERS_WAIT: Duration = Duration::from_secs(5);

/// The refresh for two screens drawn one after the other and shown once: the last, with the
/// stronger of two refreshes (a fast refresh after a half one would leave ghosts).
fn merged(first: Action, then: Action) -> Action {
    let rank = |mode: paperust_platform::RefreshMode| match mode {
        paperust_platform::RefreshMode::Fast => 0,
        paperust_platform::RefreshMode::Half => 1,
        paperust_platform::RefreshMode::Full => 2,
    };
    match (first, then) {
        (first, Action::None) => first,
        (Action::Refresh(a), Action::Refresh(b)) => Action::Refresh(if rank(a) > rank(b) { a } else { b }),
        (_, then) => then,
    }
}

fn main() -> Result<(), sys::EspError> {
    sys::link_patches();
    let boot = Instant::now();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    // The clock asleep on battery: a timer wake draws the new minute and sleeps again. Every
    // start takes the kept frame out, so only the wake right after its sleep draws it.
    let kept_clock = clock_wake::take();
    if power::woke_by_timer()
        && let Some(frame) = kept_clock
    {
        clock_wake::run(peripherals, frame, boot);
    }
    let pins = peripherals.pins;

    // Power latch: GPIO1, active high. Without it the board loses power on battery.
    let mut latch = PinDriver::output(pins.gpio1)?;
    latch.set_high()?;
    power::release_sleep_holds();

    let (width, height) = BOARD.panel_size();
    log::info!("Paperust {} on {} ({width}x{height})", env!("CARGO_PKG_VERSION"), BOARD.name());
    log::info!("tag {}", String::from_utf8_lossy(&PAPYRIX_BOARD_TAG));
    // SAFETY: a plain query.
    let reset_reason = unsafe { sys::esp_reset_reason() };
    log::info!("running from {}, reset reason {reset_reason}, wake cause {}", running_partition(), power::wake_cause());

    // Buttons are active low with pull-ups.
    let up = PinDriver::input(pins.gpio0, Pull::Up)?;
    let down = PinDriver::input(pins.gpio7, Pull::Up)?;
    let power = PinDriver::input(pins.gpio3, Pull::Up)?;

    // A short touch of the power button must not wake the device.
    if power::woke_by_power_button() && !power::wake_press_confirmed(boot, || power.is_low()) {
        log::info!("power button released too early; sleeping again");
        // Asleep with the clock: back to it, and the timer redraws it at once.
        if let Some(frame) = kept_clock {
            clock_wake::keep(&frame);
            update::confirm_running();
            power::deep_sleep_with_timer(Duration::from_secs(1));
        }
        // Confirmed before any sleep: a wake that sleeps at once must not leave it pending.
        update::confirm_running();
        power::deep_sleep();
    }

    // The front light, off until the shell asks for it.
    let light_timer = Arc::new(LedcTimerDriver::new(
        peripherals.ledc.timer0,
        &TimerConfig::new().frequency(Hertz(paperust_platform::frontlight::PWM_HZ)).resolution(Resolution::Bits10),
    )?);
    let mut front_light = light::FrontLight::new(
        LedcDriver::new(peripherals.ledc.channel0, light_timer.clone(), pins.gpio8)?,
        LedcDriver::new(peripherals.ledc.channel1, light_timer, pins.gpio9)?,
        boot,
    );

    // Touch controller (GT911) and battery gauge (CW2017) on one I2C bus: SDA GPIO39, SCL GPIO38.
    let i2c_config = I2cConfig::new().baudrate(Hertz(100_000));
    let i2c = Arc::new(Mutex::new(I2cDriver::new(peripherals.i2c0, pins.gpio39, pins.gpio38, &i2c_config)?));
    let mut touch = touch::start(i2c.clone());
    let has_touch = touch.is_some();
    let mut wall_clock = clock::WallClock::new(i2c.clone());
    let mut external_power = clock::ExternalPower::new(PinDriver::input(pins.gpio21, Pull::Floating)?);
    let mut gauge = battery::gauge(i2c);
    // The gauge has its own thread: setting it up again can wait about a second, which must
    // not hold up the buttons. The bus is locked per transfer, never across a wait.
    std::thread::Builder::new()
        .name("battery".into())
        .stack_size(4096)
        .spawn(move || {
            loop {
                battery::publish(gauge.read_status(boot.elapsed().as_millis() as u32));
                std::thread::sleep(Duration::from_millis(BATTERY_POLL_MS));
            }
        })
        .expect("the battery thread starts");

    // The buttons and the touch screen are sampled on their own thread, so that no press is
    // lost while the main thread refreshes the panel or lays out pages. Events wait in the
    // channel.
    let (events_out, events) = mpsc::channel::<InputEvent>();
    std::thread::Builder::new()
        .name("input".into())
        .stack_size(8192)
        .spawn(move || {
            let mut tracker = ButtonTracker::new(power::HOLD_TO_TOGGLE.as_millis() as u64);
            let mut taps = TouchTracker::new(TouchConfig::X4PRO, width, height);
            let sample = |button| match button {
                Button::Up => up.is_low(),
                Button::Down => down.is_low(),
                _ => power.is_low(),
            };
            let buttons = [Button::Up, Button::Down, Button::Power];
            // A button held now is the press that woke the device, not a command.
            for button in buttons.into_iter().filter(|button| sample(*button)) {
                tracker.suppress_until_release(button);
            }
            loop {
                let now_ms = boot.elapsed().as_millis() as u64;
                for button in buttons {
                    let Some(event) = tracker.update(button, sample(button), now_ms) else { continue };
                    if matches!(event, InputEvent::Repeat(_)) && REPEAT_WAITING.swap(true, Ordering::Relaxed) {
                        continue;
                    }
                    if events_out.send(event).is_err() {
                        return;
                    }
                }
                POWER_HELD.store(sample(Button::Power), Ordering::Relaxed);
                if let Some(touch) = touch.as_mut() {
                    let enabled = !TOUCH_IGNORED.load(Ordering::Relaxed);
                    if let Some(event) = taps.update(touch.poll(), now_ms, enabled)
                        && events_out.send(event).is_err()
                    {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(BUTTON_SAMPLE_MS));
            }
        })
        .expect("the input thread starts");

    // SD card: SDMMC slot 1 in 1-bit mode (CLK 41, CMD 42, D0 40); power rail on GPIO5, active low.
    let mut sd_power = PinDriver::output(pins.gpio5)?;
    sd_power.set_high()?;
    std::thread::sleep(Duration::from_millis(50));
    sd_power.set_low()?;
    std::thread::sleep(Duration::from_millis(50));
    let sd = SdMmcHostDriver::new_1bit(
        peripherals.sdmmc1,
        pins.gpio42,
        pins.gpio41,
        pins.gpio40,
        AnyIOPin::none(),
        AnyIOPin::none(),
        &SdMmcHostConfiguration::new(),
    )
    .and_then(|host| SdCardDriver::new_mmc(host, &SdCardConfiguration::new()))
    .and_then(|card| Fatfs::new_sdcard(0, card))
    .and_then(|fatfs| MountedFatfs::mount(fatfs, SD_ROOT, 8));
    let mut sd = match sd {
        Ok(mounted) => {
            report_sd();
            Some(mounted)
        }
        Err(error) => {
            log::error!("sd: mount failed: {error}");
            None
        }
    };

    // Identify the panel before any driver sends commands to it.
    let report = probe::run(&mut BitBang(GpioProbeIo::new(DISPLAY_PINS)));
    log::info!(
        "panel probe: VER1={:02X?} FLG1={:02X} VER2={:02X?} FLG2={:02X} mtp_valid={} -> {:?}, {:?}, LUT={:02X}",
        report.pass1.ver,
        report.pass1.flg,
        report.pass2.ver,
        report.pass2.flg,
        report.mtp_valid,
        report.verdict,
        report.x4pro_panel(),
        report.lut_version()
    );
    let spi = SpiDriver::new(peripherals.spi2, pins.gpio12, pins.gpio11, AnyIOPin::none(), &DriverConfig::new())?;
    let spi_config = SpiConfig::new().baudrate(Hertz(DISPLAY_SPI_HZ));
    let spi = SpiBusDriver::new(spi, &spi_config)?;
    let mut bus = SpiPanelBus::new(
        spi,
        PinDriver::output(pins.gpio13)?,
        PinDriver::output(pins.gpio18)?,
        PinDriver::output(pins.gpio14)?,
        PinDriver::input(pins.gpio6, Pull::Floating)?,
        Delay::new_default(),
        10,
    );

    let Some(mut panel) = X4ProDriver::begin(&mut bus, &report) else {
        // No driver for this panel, or no memory for it. Sending commands of another controller
        // is unsafe, so the display stays off.
        loop {
            log::error!("no driver for panel {:?}; the display stays off", report.x4pro_panel());
            std::thread::sleep(Duration::from_secs(5));
        }
    };
    log::info!("panel driver: {}, grayscale {}", panel.name(), panel.supports_grayscale());

    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    let footer = format!("Paperust {} {}", env!("CARGO_PKG_VERSION"), BOARD.name());
    let mut app = Shell::new(SD_ROOT, footer);
    app.set_touch_screen(has_touch);
    app.set_front_light(BOARD.has_front_light());
    // After `Shell::new`, which moves the data folder of earlier versions.
    if sd.is_some() {
        report_reader_state();
        // What interrupted receives left goes before anything receives again.
        let swept = paperust_net::card::sweep(std::path::Path::new(SD_ROOT));
        if swept != paperust_net::card::Swept::default() {
            log::info!("sd: interrupted receives cleared: {swept:?}");
        }
    }

    let card_mounted = sd.is_some();
    // The same application runs in the simulator; here its actions drive the panel and power.
    let mut apply = |action: Action, app: &mut Shell, renderer: &mut Renderer<'static>| {
        // The time of a clock drawn for the sleep was read just before this.
        let started = Instant::now();
        let refresh_mode = |mode| match mode {
            paperust_platform::RefreshMode::Full => RefreshMode::Full,
            paperust_platform::RefreshMode::Half => RefreshMode::Half,
            paperust_platform::RefreshMode::Fast => RefreshMode::Fast,
        };
        // The light follows the shell before the frame; the sleep frame shows first, then the
        // light fades out (`SleepState`).
        if action != Action::Sleep {
            front_light.show(app.front_light());
        }
        let mode = match action {
            Action::None => return,
            Action::Refresh(mode) => refresh_mode(mode),
            Action::Sleep => RefreshMode::Full,
            Action::RefreshGray { mode, pictures } if panel.supports_grayscale() => {
                let start = Instant::now();
                let start_with =
                    if pictures { GrayStart::PicturesInTwoSteps } else { GrayStart::Refresh(refresh_mode(mode)) };
                let mut planes = AppPlanes { app, renderer };
                let ok = gray::show_gray_frame(&mut panel, &mut bus, &mut planes, start_with, true);
                log::info!("gray refresh {start_with:?}: ok={ok}, {} ms", start.elapsed().as_millis());
                return;
            }
            Action::RefreshGray { mode, .. } => refresh_mode(mode),
        };
        let start = Instant::now();
        let ok = panel.display(&mut bus, renderer.framebuffer().as_bytes(), mode, true);
        log::info!("refresh {mode:?}: ok={ok}, {} ms", start.elapsed().as_millis());
        if action == Action::Sleep {
            // A sleep before the first screen was confirmed (from `start` or `settle`) confirms
            // the image here; confirming again is harmless.
            update::confirm_running();
            front_light.off_for_sleep();
            let slept = panel.deep_sleep(&mut bus);
            log::info!("panel deep sleep: {slept}, bus fault={}", bus.faulted());
            // Unmount the card before its rail goes off, once no receiver writes to it.
            let waited = Instant::now();
            while paperust_net::workers_running() > 0 && waited.elapsed() < WORKERS_WAIT {
                std::thread::sleep(Duration::from_millis(10));
            }
            if paperust_net::workers_running() > 0 {
                log::warn!("net: a receiver still runs at sleep");
            }
            drop(sd.take());
            // Wait for the release so the held button does not wake the device at once.
            while POWER_HELD.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(50));
            match app.sleep_clock() {
                // On battery in "Power saving": the timer wakes at the next minute. After a failed
                // refresh the panel may not show the frame, so only Power wakes.
                Some(frame) if ok => clock_wake::sleep(&frame, frame.utc_seconds, started.elapsed()),
                _ => power::deep_sleep(),
            }
        }
    };
    let update_rules =
        paperust_platform::firmware::ImageRules::for_board(BOARD, &PAPYRIX_BOARD_TAG).expect("the tag names the board");
    // The update at start from `force_update.bin` (`earlyInit` of C++): before anything else, with
    // a notice once the image passed; the file goes whatever the result, and a success restarts.
    let forced = std::path::Path::new(SD_ROOT).join(paperust_app::FORCED_FIRMWARE_FILE);
    if card_mounted && forced.is_file() {
        log::info!("update: {} at start", forced.display());
        let result = update::run(
            &forced,
            &update_rules,
            || {
                let action = app.draw_firmware_notice(&mut renderer);
                apply(action, &mut app, &mut renderer);
            },
            |_, _| {},
        );
        let removed = match std::fs::remove_file(&forced) {
            Ok(()) => true,
            Err(error) => {
                log::warn!("update: {} stays: {error}", forced.display());
                false
            }
        };
        match paperust_app::forced_end(result, removed) {
            paperust_app::ForcedEnd::Restart => {
                std::thread::sleep(UPDATED_WAIT);
                esp_idf_svc::hal::reset::restart();
            }
            paperust_app::ForcedEnd::Boot => log::warn!("update at start: {result:?}; the reader starts as it was"),
            paperust_app::ForcedEnd::FileKept => {
                // Restarting would update from the file again at every start; any later reset
                // (a wake from sleep) must not reach the new image either.
                if result == paperust_app::FirmwareResult::Updated {
                    update::boot_running();
                }
                let action = app.draw_firmware_file_kept(&mut renderer);
                apply(action, &mut app, &mut renderer);
                std::thread::sleep(FILE_KEPT_WAIT);
            }
        }
    }
    app.set_battery(battery::last().percentage);
    let action = app.start(&mut renderer, boot.elapsed().as_millis() as u64);
    apply(action, &mut app, &mut renderer);
    // Long work at start, such as finding the place in the last book, with its progress.
    loop {
        match app.settle(&mut renderer) {
            Action::None => break,
            action => apply(action, &mut app, &mut renderer),
        }
    }
    // The reader is up and drew its first screen: this image works.
    update::confirm_running();

    // The radio of the file transfer screen; off until the screen asks for it.
    // The printer's page is the screen in portrait.
    let page = (i32::from(width.min(height)), i32::from(width.max(height)));
    let mut radio = match net::Radio::new(peripherals.modem, SD_ROOT, page, boot) {
        Ok(radio) => Some(radio),
        Err(error) => {
            log::error!("wifi: no driver: {error}");
            None
        }
    };
    // Carries out what the shell asks of the radio and gives it the answers: every request,
    // and at most `MAX_NET_EVENTS` pieces of news a pass, so a flood of Calibre or LocalSend progress
    // cannot hold the loop. The screens drawn on the way are shown once, with the strongest
    // refresh any of them asked for.
    // A time sync sets `wall_clock` before the shell hears of it.
    let drive_radio = |radio: &mut Option<net::Radio>,
                       app: &mut Shell,
                       renderer: &mut Renderer<'static>,
                       wall_clock: &mut clock::WallClock<'_>| {
        let mut shown = Action::None;
        let Some(radio) = radio else {
            while let Some(request) = app.take_net_request() {
                let event = match request {
                    paperust_app::NetRequest::Stop => continue,
                    paperust_app::NetRequest::Scan => paperust_app::NetEvent::ScanDone(Vec::new()),
                    _ => paperust_app::NetEvent::Failed,
                };
                shown = merged(shown, app.net_event(renderer, event));
            }
            return shown;
        };
        let mut news = 0;
        loop {
            let event = match app.take_net_request() {
                Some(request) => radio.request(request),
                None if news >= MAX_NET_EVENTS => break,
                None => match radio.poll() {
                    Some(event) => Some(event),
                    None => {
                        let service = app.service();
                        let calibre = service == Some(paperust_app::Service::Calibre);
                        let localsend = service == Some(paperust_app::Service::LocalSend);
                        let printer = service == Some(paperust_app::Service::Printer);
                        let time = service == Some(paperust_app::Service::Time);
                        let news = radio
                            .calibre(calibre, || (app.books_folder(), app.calibre_password().clone()))
                            .or_else(|| radio.localsend(localsend))
                            .or_else(|| radio.printer(printer))
                            .or_else(|| {
                                let status = match radio.time(time)? {
                                    paperust_net::sntp::Update::Synced { unix_ms } => {
                                        let utc_seconds = wall_clock.set(unix_ms);
                                        paperust_app::TimeStatus::Synced { utc_seconds }
                                    }
                                    paperust_net::sntp::Update::Failed => paperust_app::TimeStatus::Failed,
                                };
                                Some(paperust_app::NetEvent::Time(status))
                            });
                        match news {
                            Some(event) => Some(event),
                            None => break,
                        }
                    }
                },
            };
            if let Some(event) = event {
                news += 1;
                shown = merged(shown, app.net_event(renderer, event));
            }
        }
        let deleted = radio.serve(app.service() == Some(paperust_app::Service::Web));
        if !deleted.is_empty() {
            app.forget_deleted(deleted);
        }
        shown
    };

    let mut last_report = Instant::now();
    loop {
        let mut handled = false;
        let action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
        apply(action, &mut app, &mut renderer);
        // Shown from the next drawing of a page.
        app.set_battery(battery::last().percentage);
        // Asleep on external power, the clock shows and keeps the time.
        let powered = external_power.connected(battery::last().percentage, app.shows_clock());
        app.set_clock(wall_clock.now(), powered);
        if app.shows_clock() {
            let action = app.tick(&mut renderer);
            apply(action, &mut app, &mut renderer);
        }
        while let Ok(event) = events.try_recv() {
            log::info!("{event:?}");
            TOUCH_IGNORED.store(true, Ordering::Relaxed);
            let action = app.handle(&mut renderer, event, boot.elapsed().as_millis() as u64);
            // A request of the screen (such as turning the radio off before sleep) goes first.
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
            apply(radio_action, &mut app, &mut renderer);
            apply(action, &mut app, &mut renderer);
            // Long work that the screen just announced, showing its progress as it goes.
            loop {
                match app.settle(&mut renderer) {
                    Action::None => break,
                    action => apply(action, &mut app, &mut renderer),
                }
            }
            // An update the settings asked for: written with its progress on the screen, then a
            // restart after the result was shown (`firmwareCompleteMs_`).
            if let Some(file) = app.take_firmware_update() {
                log::info!("update: {}", file.display());
                let result = update::run(
                    &file,
                    &update_rules,
                    || {},
                    |done, total| {
                        let action = app.firmware_progress(&mut renderer, done, total);
                        apply(action, &mut app, &mut renderer);
                    },
                );
                let action = app.firmware_finished(&mut renderer, result);
                apply(action, &mut app, &mut renderer);
                if result == paperust_app::FirmwareResult::Updated {
                    std::thread::sleep(UPDATED_WAIT);
                    esp_idf_svc::hal::reset::restart();
                }
            }
            TOUCH_IGNORED.store(false, Ordering::Relaxed);
            if matches!(event, InputEvent::Repeat(_)) {
                REPEAT_WAITING.store(false, Ordering::Relaxed);
            }
            handled = true;
        }

        // Sleep after the time of the settings without input, as holding Power does: the radio
        // goes off first. Looked at after the input of the pass, so a press at the deadline
        // keeps the device awake.
        let action = app.idle_sleep(&mut renderer, boot.elapsed().as_millis() as u64);
        if action != Action::None {
            log::info!("auto-sleep");
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
            apply(radio_action, &mut app, &mut renderer);
            apply(action, &mut app, &mut renderer);
        }

        if last_report.elapsed() >= Duration::from_secs(30) {
            last_report = Instant::now();
            // SAFETY: plain queries of allocator statistics.
            let (heap, psram, psram_block) = unsafe {
                (
                    sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL),
                    sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM),
                    sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_SPIRAM),
                )
            };
            let charge = battery::last();
            log::info!(
                "alive {}s, free internal RAM {heap} B, free PSRAM {psram} B (largest block {psram_block} B), battery {:?}% {:?} mV, utc {:?}, charging and USB host {:?}",
                boot.elapsed().as_secs(),
                charge.percentage,
                charge.millivolts,
                wall_clock.now(),
                external_power.signals()
            );
        }
        // Time without input goes to laying out the open book, one short step at a time.
        if !handled && !app.idle() {
            std::thread::sleep(Duration::from_millis(BUTTON_SAMPLE_MS));
        }
    }
}
