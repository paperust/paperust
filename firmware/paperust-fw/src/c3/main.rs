//! Paperust firmware for Xteink X3 and X4 (ESP32-C3, no PSRAM): one image for both boards, as
//! the `xteink_c3` image of C++, which tells them apart at start by the parts on the I2C bus.
//!
//! The panel and the SD card share one SPI bus ([`spi`]); the buttons are on two resistor
//! ladders ([`buttons`]); the radio driver starts when a screen asks for the radio and goes
//! again once nothing uses it, so its RAM is free while reading.
//!
//! The battery and external power come from [`supply`]: on X4 the ADC of GPIO0 and USB on
//! GPIO20, on X3 the BQ27220 gauge. X3 keeps time in its DS3231 ([`wall_clock`]), which a time
//! sync sets; with it the shell shows the clock on external power and, on battery, the clock
//! asleep ([`clock_wake`]). X4 has no real-time clock: a synced time is not kept, as in C++.

#[path = "../app_desc.rs"]
mod app_desc;
#[path = "../kept_frame.rs"]
mod kept_frame;
#[path = "../net.rs"]
mod net;
#[path = "../planes.rs"]
mod planes;
#[path = "../probe_io.rs"]
mod probe_io;
#[path = "../update.rs"]
mod update;
#[path = "../wall_clock.rs"]
mod wall_clock;

mod board;
mod buttons;
mod clock_wake;
mod panel;
mod power;
mod spi;
mod supply;

use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::sd::spi::SdSpiHostDriver;
use esp_idf_svc::hal::sd::{SdCardConfiguration, SdCardDriver};
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys;
use paperust_app::{Action, Shell};
use paperust_epd::gray::{self, GrayStart};
use paperust_epd::probe::{self, BitBang};
use paperust_epd::x3_controller::Controller;
use paperust_epd::{Panel, RefreshMode};
use paperust_builtin_fonts as builtin;
use paperust_gfx::Renderer;
use paperust_platform::rtc::{DS3231_ADDRESS, Ds3231};
use paperust_platform::{Board, Framebuffer, InputEvent};
use paperust_platform::{xteink_c3, xteink_c3_power};
use planes::AppPlanes;
use probe_io::{GpioProbeIo, ProbePins};

/// The Paperust descriptor (`app_desc`), the same for X3 and X4: the updater of Paperust
/// accepts an image for these boards by its `project_name`.
const APP_NAME: &str = "paperust-xteink_c3";
const _: () = assert!(paperust_platform::firmware::app_name_names_board(APP_NAME.as_bytes(), Board::X4));
const _: () = assert!(paperust_platform::firmware::app_name_names_board(APP_NAME.as_bytes(), Board::X3));
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata_desc")]
#[allow(non_upper_case_globals)]
static esp_app_desc: sys::esp_app_desc_t = app_desc::app_desc(APP_NAME);

/// The PapyriX board tag, the same for X3 and X4: an install shim only, so that the PapyriX
/// updater accepts this image (architecture review D2). Keep exactly one occurrence in the image;
/// the updater of Paperust passes it as the rules' tag.
#[used]
#[unsafe(no_mangle)]
static PAPYRIX_BOARD_TAG: [u8; 27] = *b"PAPYRIX-BOARD-V1:xteink_c3;";
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_BOARD_TAG, Board::X4));
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_BOARD_TAG, Board::X3));

/// Display pins of X3 and X4 (`DisplayConfig` of both C++ profiles).
const DISPLAY_PINS: ProbePins = ProbePins { sclk: 8, sda: 10, cs: 21, dc: 4, reset: 5, busy: 6 };

/// Mount point of the SD card; `std::fs` works below it.
const SD_ROOT: &str = "/sd";
/// Before the card is unmounted for sleep, a receiver thread gets this long to end.
const WORKERS_WAIT: Duration = Duration::from_secs(5);
/// "Update complete" stays this long before the restart, as in C++.
const UPDATED_WAIT: Duration = Duration::from_secs(2);
/// The message that `force_update.bin` stayed is read before the reader starts.
const FILE_KEPT_WAIT: Duration = Duration::from_secs(5);
/// How often the heap is logged: the measurements of RAM on the device.
const REPORT_EVERY: Duration = Duration::from_secs(30);

/// The wall clock of X3.
type C3Clock = wall_clock::WallClock<Ds3231<wall_clock::RtcI2c<'static>>>;

/// Free heap, the lowest it has been since start, and the largest free block, in bytes.
fn heap() -> (usize, usize, usize) {
    // SAFETY: plain queries of allocator statistics.
    unsafe {
        (
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_8BIT),
            sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_8BIT),
            sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_8BIT),
        )
    }
}

fn log_heap(when: &str) {
    let (free, lowest, block) = heap();
    log::info!("heap {when}: free {free} B, lowest {lowest} B, largest block {block} B");
}

/// Starts the radio driver when the shell asks for the radio, and drops it, so its RAM comes
/// back, once no screen uses the radio and it is off. Called after [`net::drive`] has passed
/// the news of the radio to the shell.
fn radio_on_demand(radio: &mut Option<net::Radio>, app: &Shell, page: (i32, i32), boot: Instant) {
    match radio {
        None if app.wants_radio() => {
            log_heap("before the radio");
            // SAFETY: `main` keeps the modem peripheral and never uses it; only one driver owns
            // the modem at a time, and a dropped driver has released it.
            let modem = unsafe { Modem::steal() };
            match net::Radio::new(modem, SD_ROOT, page, boot) {
                Ok(started) => *radio = Some(started),
                Err(error) => log::error!("wifi: no driver: {error}"),
            }
            log_heap("with the radio");
        }
        Some(on) if !app.wants_radio() && app.service().is_none() && on.is_off() => {
            *radio = None;
            log_heap("without the radio");
        }
        _ => {}
    }
}

fn main() -> Result<(), sys::EspError> {
    sys::link_patches();
    let boot = Instant::now();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    // The clock asleep on battery (X3): a timer wake draws the new minute and sleeps again.
    // Every start takes the kept frame out, so only the wake right after its sleep draws it.
    let kept_clock = kept_frame::take();
    if power::woke_by_timer()
        && let Some(frame) = kept_clock
    {
        clock_wake::run(peripherals, frame, boot);
    }
    let pins = peripherals.pins;

    // GPIO13 first: the battery latch of X4 (without it the board loses power on battery) and
    // the SD power of X3; high is right for both before the board is known.
    let mut latch = PinDriver::output(pins.gpio13)?;
    latch.set_high()?;
    power::release_sleep_holds();

    log::info!("Paperust {} for X3 and X4 (ESP32-C3), image {APP_NAME}", env!("CARGO_PKG_VERSION"));
    // SAFETY: a plain query.
    let reset_reason = unsafe { sys::esp_reset_reason() };
    log::info!(
        "running from {}, reset reason {reset_reason}, wake cause {}",
        update::running_partition(),
        power::wake_cause()
    );
    log_heap("at start");

    // The board: the choice kept in NVS, else the I2C probe, checked against the panel.
    let partition = EspDefaultNvsPartition::take().inspect_err(|error| log::warn!("nvs: not available: {error}")).ok();
    let stored = board::Stored::open(partition);
    let kept = stored.board();
    let (mut i2c0, mut sda, mut scl) = (peripherals.i2c0, pins.gpio20, pins.gpio0);
    let probed = if kept.is_none() { board::probe_i2c(&mut i2c0, &mut sda, &mut scl) } else { None };
    // The card's chip select stays high while the panel is probed (`preparePanelProbe`).
    power::deselect_card();
    std::thread::sleep(Duration::from_millis(10));
    let report = probe::run(&mut BitBang(GpioProbeIo::new(DISPLAY_PINS)));
    let busy_high = board::busy_idle_high();
    let looks = board::panel_looks(&report, busy_high);
    log::info!("panel probe: {:?}, BUSY idle {}, -> {looks:?}", report.verdict, if busy_high { "high" } else { "low" });
    let Some(selection) = xteink_c3::choose_board(kept, probed, looks) else {
        // Waveforms of the wrong controller can harm the panel: no guess. Power tries again.
        log::error!("board unknown (stored {kept:?}, probe {probed:?}, panel {looks:?}); the panel stays off");
        std::thread::sleep(Duration::from_secs(5));
        // Not confirmed: a new image that cannot tell the board goes back at the next start.
        power::deep_sleep(Board::X4, supply::usb_host());
    };
    stored.keep_board(&selection);
    let board = selection.board;
    let (width, height) = board.panel_size();
    log::info!("board {} ({width}x{height}) from {:?}", board.name(), selection.source);

    // The battery and the signs of power: on X3 the I2C bus of the gauge and the clock (GPIO20
    // and GPIO0), on X4 USB on GPIO20 and the battery on the ADC of GPIO0.
    let (sensors, mut wall_clock, battery_pin) = match board {
        Board::X3 => match board::i2c_bus(i2c0, sda, scl) {
            Ok(driver) => {
                let i2c = Arc::new(Mutex::new(driver));
                let clock: C3Clock =
                    wall_clock::WallClock::new(Ds3231::new(wall_clock::RtcI2c::new(i2c.clone(), DS3231_ADDRESS)));
                (supply::Sensors::configured_gauge(i2c, boot), Some(clock), None)
            }
            Err(error) => {
                log::error!("i2c: no bus for the gauge and the clock: {error}");
                (supply::Sensors::Absent, None, None)
            }
        },
        _ => match PinDriver::input(sda, Pull::Floating) {
            Ok(detect) => (supply::Sensors::Detect(detect), None, Some(scl)),
            Err(error) => {
                log::error!("usb: no detect pin: {error}");
                (supply::Sensors::Absent, None, Some(scl))
            }
        },
    };
    // Shared with the sleep in `apply`, which closes the gauge's capacity load.
    let sensors = RefCell::new(sensors);
    let (_, signs) = sensors.borrow_mut().read(boot.elapsed().as_millis() as u32);
    // External power now, for the levels GPIO13 keeps through a sleep.
    let external_now = Cell::new(xteink_c3_power::external_power(board, signs));
    log::info!("power signs at start: {signs:?}");

    // USB plugged into a switched-off device starts the chip: back to sleep, the X4 latch on.
    if power::usb_cold_boot(external_now.get()) {
        log::info!("started by USB; sleeping again");
        // Not confirmed: the first start of a new image is the restart after its update, not a
        // wake. A pending image gets here only if the power went between the update and that
        // restart; it then goes back to the previous slot at the next start, as one that
        // never showed its first screen.
        power::deep_sleep(board, true);
    }
    // A short touch of the power button must not wake the device.
    if power::woke_by_power_button(external_now.get()) && !power::wake_press_confirmed(boot, power::button_down) {
        log::info!("power button released too early; sleeping again");
        sensors.borrow_mut().finish_design_capacity();
        // Asleep with the clock: back to it, and the timer redraws it at once.
        if let Some(frame) = kept_clock {
            kept_frame::keep(&frame);
            power::deep_sleep_with_timer(board, Duration::from_secs(1));
        }
        power::deep_sleep(board, external_now.get());
    }

    let events = buttons::start(
        buttons::Pins {
            adc: peripherals.adc1,
            ladder_1: pins.gpio1,
            ladder_2: pins.gpio2,
            power: pins.gpio3,
            battery: battery_pin,
        },
        board,
        boot,
        power::HOLD_TO_TOGGLE.as_millis() as u64,
    );

    let x3 = if board == Board::X3 { stored.x3_controller(report.verdict) } else { Controller::Uc8253 };
    let mut panel = panel::C3Panel::new(board, x3);
    let timing = panel.timing();

    let panel::Opened { spi, mut bus, window: panel_window } = panel::open(
        panel::Pins {
            spi: peripherals.spi2,
            sclk: pins.gpio8,
            mosi: pins.gpio10,
            miso: pins.gpio7,
            cs: pins.gpio21,
            dc: pins.gpio4,
            reset: pins.gpio5,
            busy: pins.gpio6,
        },
        &timing,
    )?;
    let began = panel.begin(&mut bus);
    panel_window.close();
    if !began {
        log::error!("panel {} does not answer", panel.name());
    }
    log::info!("panel driver: {}, grayscale {}", panel.name(), panel.supports_grayscale());

    // The SD card on the same bus, chip select GPIO12.
    let sd = SdSpiHostDriver::new(
        spi.clone(),
        Some(pins.gpio12),
        AnyIOPin::none(),
        AnyIOPin::none(),
        AnyIOPin::none(),
        None,
    )
    .and_then(|host| SdCardDriver::new_spi(host, &SdCardConfiguration::new()))
    .and_then(|card| Fatfs::new_sdcard(0, card))
    .and_then(|fatfs| MountedFatfs::mount(fatfs, SD_ROOT, 8));
    let mut sd = match sd {
        Ok(mounted) => Some(mounted),
        Err(error) => {
            log::error!("sd: mount failed: {error}");
            None
        }
    };
    log_heap("with the panel and the card");

    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    let footer = format!("Paperust {} {}", env!("CARGO_PKG_VERSION"), board.name());
    let mut app = Shell::new(SD_ROOT, footer);
    app.set_touch_screen(false);
    app.set_front_light(false);
    app.set_random(net::hardware_random);
    if sd.is_some() {
        let swept = paperust_net::card::sweep(std::path::Path::new(SD_ROOT));
        if swept != paperust_net::card::Swept::default() {
            log::info!("sd: interrupted receives cleared: {swept:?}");
        }
    }
    log_heap("with the shell");

    let card_mounted = sd.is_some();
    let confirmation = update::Confirmation::new();
    let mut apply = |action: Action, app: &mut Shell, renderer: &mut Renderer<'static>| {
        // The time of a clock drawn for the sleep was read just before this.
        let started = Instant::now();
        let refresh_mode = |mode| match mode {
            paperust_platform::RefreshMode::Full => RefreshMode::Full,
            paperust_platform::RefreshMode::Half => RefreshMode::Half,
            paperust_platform::RefreshMode::Fast => RefreshMode::Fast,
        };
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
                // Whatever failed on the way, the card gets the bus back.
                panel_window.close();
                log::info!("gray refresh {start_with:?}: ok={ok}, {} ms", start.elapsed().as_millis());
                return;
            }
            Action::RefreshGray { mode, .. } => refresh_mode(mode),
        };
        let start = Instant::now();
        let ok = panel.display(&mut bus, renderer.framebuffer().as_bytes(), mode, true);
        panel_window.close();
        log::info!("refresh {mode:?}: ok={ok}, {} ms", start.elapsed().as_millis());
        if action == Action::Sleep {
            // A deep sleep is a start: a new image past its first screen is confirmed first.
            confirmation.before_restart();
            let slept = panel.deep_sleep(&mut bus);
            panel_window.close();
            log::info!("panel deep sleep: {slept}, bus fault={}", bus.faulted());
            let waited = Instant::now();
            while paperust_net::workers_running() > 0 && waited.elapsed() < WORKERS_WAIT {
                std::thread::sleep(Duration::from_millis(10));
            }
            if paperust_net::workers_running() > 0 {
                log::warn!("net: a receiver still runs at sleep");
            }
            drop(sd.take());
            // Wait for the release so the held button does not wake the device at once.
            while buttons::POWER_HELD.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(50));
            // The gauge sealed and out of CONFIG UPDATE before the sleep.
            sensors.borrow_mut().finish_design_capacity();
            match app.sleep_clock() {
                // On battery in "Power saving" (X3): the timer wakes at the next minute. After a
                // failed refresh the panel may not show the frame, so only Power wakes.
                Some(frame) if ok => clock_wake::sleep(board, &frame, frame.utc_seconds, started.elapsed()),
                _ => power::deep_sleep(board, external_now.get()),
            }
        }
    };

    let update_rules =
        paperust_platform::firmware::ImageRules::for_board(board, &PAPYRIX_BOARD_TAG).expect("the tag names the board");
    // The update at start from `force_update.bin`, as on X4 Pro.
    let forced = std::path::Path::new(SD_ROOT).join(paperust_app::FORCED_FIRMWARE_FILE);
    // An image that waits for its confirmation cannot start an update: the file stays for the
    // next start, which comes after this one is confirmed.
    let forced_waits = card_mounted && forced.is_file() && update::pending_verify();
    if forced_waits {
        log::info!("update: {} waits for a confirmed start", forced.display());
    }
    if card_mounted && forced.is_file() && !forced_waits {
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
                if result == paperust_app::FirmwareResult::Updated {
                    update::boot_running();
                }
                let action = app.draw_firmware_file_kept(&mut renderer);
                apply(action, &mut app, &mut renderer);
                std::thread::sleep(FILE_KEPT_WAIT);
            }
        }
    }

    app.set_battery(sensors.borrow_mut().read(boot.elapsed().as_millis() as u32).0.percentage);
    let action = app.start(&mut renderer, boot.elapsed().as_millis() as u64);
    apply(action, &mut app, &mut renderer);
    loop {
        match app.settle(&mut renderer) {
            Action::None => break,
            action => apply(action, &mut app, &mut renderer),
        }
    }
    // A new image is confirmed a while after its first screen.
    confirmation.first_screen();
    log_heap("with the first screen");

    let page = (i32::from(width.min(height)), i32::from(width.max(height)));
    // Reserved for the radio driver, which takes it through `Modem::steal` when it starts.
    let _modem = peripherals.modem;
    let mut radio: Option<net::Radio> = None;
    // A time sync sets the X3 clock before the shell hears of it; X4 has no clock to keep it,
    // so the shell hears it once.
    let drive_radio = |radio: &mut Option<net::Radio>,
                       app: &mut Shell,
                       renderer: &mut Renderer<'static>,
                       wall_clock: &mut Option<C3Clock>| {
        radio_on_demand(radio, app, page, boot);
        let shown = net::drive(radio, app, renderer, |unix_ms| match wall_clock.as_mut() {
            Some(clock) => clock.set(unix_ms),
            None => unix_ms.div_euclid(1000),
        });
        radio_on_demand(radio, app, page, boot);
        shown
    };

    let mut external_power = supply::ExternalPower::new(board);
    let mut last_report = Instant::now();
    loop {
        let mut handled = false;
        confirmation.poll();
        let action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
        apply(action, &mut app, &mut renderer);
        let now_ms = boot.elapsed().as_millis() as u32;
        let (battery, signs) = {
            let mut sensors = sensors.borrow_mut();
            // One short step of the gauge's capacity load per pass (X3).
            sensors.service_design_capacity(now_ms);
            sensors.read(now_ms)
        };
        external_now.set(xteink_c3_power::external_power(board, signs));
        // Shown from the next drawing of a page.
        app.set_battery(battery.percentage);
        // Asleep on external power, the clock shows and keeps the time.
        let powered = external_power.connected(signs);
        app.set_clock(wall_clock.as_mut().and_then(|clock| clock.now()), powered);
        if app.shows_clock() {
            let action = app.tick(&mut renderer);
            apply(action, &mut app, &mut renderer);
        }
        while let Ok(event) = events.try_recv() {
            log::info!("{event:?}");
            let action = app.handle(&mut renderer, event, boot.elapsed().as_millis() as u64);
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
            apply(radio_action, &mut app, &mut renderer);
            apply(action, &mut app, &mut renderer);
            loop {
                match app.settle(&mut renderer) {
                    Action::None => break,
                    action => apply(action, &mut app, &mut renderer),
                }
            }
            if let Some(file) = app.take_firmware_update() {
                log::info!("update: {}", file.display());
                // ESP-IDF refuses an update from a pending image.
                confirmation.before_restart();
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
            if matches!(event, InputEvent::Repeat(_)) {
                buttons::REPEAT_WAITING.store(false, Ordering::Relaxed);
            }
            handled = true;
        }

        let action = app.idle_sleep(&mut renderer, boot.elapsed().as_millis() as u64);
        if action != Action::None {
            log::info!("auto-sleep");
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer, &mut wall_clock);
            apply(radio_action, &mut app, &mut renderer);
            apply(action, &mut app, &mut renderer);
        }

        if last_report.elapsed() >= REPORT_EVERY {
            last_report = Instant::now();
            log_heap(&format!(
                "alive {}s, battery {:?}% {:?} mV, utc {:?}, power {signs:?}",
                boot.elapsed().as_secs(),
                battery.percentage,
                battery.millivolts,
                wall_clock.as_mut().and_then(|clock| clock.now()),
            ));
        }
        if !handled && !app.idle() {
            std::thread::sleep(Duration::from_millis(buttons::SAMPLE_MS));
        }
    }
}
