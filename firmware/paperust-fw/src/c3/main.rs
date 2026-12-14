//! Paperust firmware for Xteink X3 and X4 (ESP32-C3, no PSRAM): one image for both boards, as
//! the `xteink_c3` image of C++, which tells them apart at start by the parts on the I2C bus.
//!
//! The panel and the SD card share one SPI bus ([`spi`]); the buttons are on two resistor
//! ladders ([`buttons`]); the radio driver starts when a screen asks for the radio and goes
//! again once nothing uses it, so its RAM is free while reading.
//!
//! Not in this image yet (C2, part 1): the battery (ADC on X4, BQ27220 on X3), the DS3231 clock
//! of X3 and the clock screens, USB detection, the clock asleep on battery. The shell sees no
//! battery, no time and no external power.

#[path = "../net.rs"]
mod net;
#[path = "../planes.rs"]
mod planes;
#[path = "../probe_io.rs"]
mod probe_io;
#[path = "../update.rs"]
mod update;

mod board;
mod buttons;
mod panel;
mod power;
mod spi;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::sd::spi::SdSpiHostDriver;
use esp_idf_svc::hal::sd::{SdCardConfiguration, SdCardDriver};
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{Dma, SpiDeviceDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys;
use paperust_app::{Action, Shell};
use paperust_epd::gray::{self, GrayStart};
use paperust_epd::probe::{self, BitBang};
use paperust_epd::x3_controller::Controller;
use paperust_epd::{Panel, RefreshMode, SpiPanelBus};
use paperust_fonts::builtin;
use paperust_gfx::Renderer;
use paperust_platform::xteink_c3;
use paperust_platform::{Board, Framebuffer, InputEvent};
use planes::AppPlanes;
use probe_io::{GpioProbeIo, ProbePins};

/// Board tag scanned by the firmware updater (C++ and Rust) before it accepts an image; the
/// same for X3 and X4. Keep exactly one occurrence in the image.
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
    let pins = peripherals.pins;

    // GPIO13 first: the battery latch of X4 (without it the board loses power on battery) and
    // the SD power of X3; high is right for both before the board is known.
    let mut latch = PinDriver::output(pins.gpio13)?;
    latch.set_high()?;
    power::release_sleep_holds();

    log::info!("Paperust {} for X3 and X4 (ESP32-C3)", env!("CARGO_PKG_VERSION"));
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
    let probed = if kept.is_none() { board::probe_i2c(peripherals.i2c0, pins.gpio20, pins.gpio0) } else { None };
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
        update::confirm_running();
        power::deep_sleep(Board::X4);
    };
    stored.keep_board(&selection);
    let board = selection.board;
    let (width, height) = board.panel_size();
    log::info!("board {} ({width}x{height}) from {:?}", board.name(), selection.source);

    // A short touch of the power button must not wake the device.
    if power::woke_by_power_button() && !power::wake_press_confirmed(boot, power::button_down) {
        log::info!("power button released too early; sleeping again");
        update::confirm_running();
        power::deep_sleep(board);
    }

    let events = buttons::start(
        buttons::Pins { adc: peripherals.adc1, ladder_1: pins.gpio1, ladder_2: pins.gpio2, power: pins.gpio3 },
        board,
        boot,
        power::HOLD_TO_TOGGLE.as_millis() as u64,
    );

    let x3 = if board == Board::X3 { stored.x3_controller(report.verdict) } else { Controller::Uc8253 };
    let mut panel = panel::C3Panel::new(board, x3);
    let timing = panel.timing();

    // The bus of the panel and the card: DMA, which the card driver needs for its blocks.
    let spi = Arc::new(SpiDriver::new(
        peripherals.spi2,
        pins.gpio8,
        pins.gpio10,
        Some(pins.gpio7),
        &DriverConfig::new().dma(Dma::Auto(spi::DMA_BYTES)),
    )?);
    let device = SpiDeviceDriver::new(
        spi.clone(),
        AnyIOPin::none(),
        &SpiConfig::new().baudrate(Hertz(timing.spi_hz)).polling(true),
    )?;
    let panel_spi = spi::PanelSpi::new(device);
    let panel_window = panel_spi.window();
    let panel_cs = spi::PanelCs::new(PinDriver::output(pins.gpio21)?, panel_spi.window());
    let mut bus = SpiPanelBus::new(
        panel_spi,
        panel_cs,
        PinDriver::output(pins.gpio4)?,
        PinDriver::output(pins.gpio5)?,
        PinDriver::input(pins.gpio6, Pull::Floating)?,
        Delay::new_default(),
        timing.reset_low_ms,
    );
    if timing.display_reset {
        bus = bus.with_display_reset();
    }
    if let Some(timeout_ms) = timing.busy_high_ms {
        bus = bus.with_busy_high(timeout_ms);
    }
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
    if sd.is_some() {
        let swept = paperust_net::card::sweep(std::path::Path::new(SD_ROOT));
        if swept != paperust_net::card::Swept::default() {
            log::info!("sd: interrupted receives cleared: {swept:?}");
        }
    }
    log_heap("with the shell");

    let card_mounted = sd.is_some();
    let mut apply = |action: Action, app: &mut Shell, renderer: &mut Renderer<'static>| {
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
            update::confirm_running();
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
            power::deep_sleep(board);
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

    let action = app.start(&mut renderer, boot.elapsed().as_millis() as u64);
    apply(action, &mut app, &mut renderer);
    loop {
        match app.settle(&mut renderer) {
            Action::None => break,
            action => apply(action, &mut app, &mut renderer),
        }
    }
    update::confirm_running();
    log_heap("with the first screen");

    let page = (i32::from(width.min(height)), i32::from(width.max(height)));
    // Reserved for the radio driver, which takes it through `Modem::steal` when it starts.
    let _modem = peripherals.modem;
    let mut radio: Option<net::Radio> = None;
    // No clock to keep a synced time: the shell hears it once.
    let drive_radio = |radio: &mut Option<net::Radio>, app: &mut Shell, renderer: &mut Renderer<'static>| {
        radio_on_demand(radio, app, page, boot);
        let shown = net::drive(radio, app, renderer, |unix_ms| unix_ms.div_euclid(1000));
        radio_on_demand(radio, app, page, boot);
        shown
    };

    let mut last_report = Instant::now();
    loop {
        let mut handled = false;
        let action = drive_radio(&mut radio, &mut app, &mut renderer);
        apply(action, &mut app, &mut renderer);
        while let Ok(event) = events.try_recv() {
            log::info!("{event:?}");
            let action = app.handle(&mut renderer, event, boot.elapsed().as_millis() as u64);
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer);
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
            let radio_action = drive_radio(&mut radio, &mut app, &mut renderer);
            apply(radio_action, &mut app, &mut renderer);
            apply(action, &mut app, &mut renderer);
        }

        if last_report.elapsed() >= REPORT_EVERY {
            last_report = Instant::now();
            log_heap(&format!("alive {}s", boot.elapsed().as_secs()));
        }
        if !handled && !app.idle() {
            std::thread::sleep(Duration::from_millis(buttons::SAMPLE_MS));
        }
    }
}
