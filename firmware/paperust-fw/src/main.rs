//! Paperust firmware. Phase 1 bring-up for Xteink X4 Pro: power latch, SD card, panel, buttons.
// Every `unsafe` is in `esp_sys_ext` (architecture review P7).
#![deny(unsafe_code)]

mod app_desc;
mod battery;
mod cable;
mod clock;
mod clock_wake;
#[allow(unsafe_code)]
mod esp_sys_ext;
mod host;
mod i2c;
mod kept_frame;
mod light;
mod local_time;
mod net;
mod power;
mod probe_io;
#[cfg(feature = "remote")]
mod remote;
#[cfg(feature = "esp32s3")]
mod tls;
mod touch;
mod update;
mod wall_clock;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use cable::{SD_MOUNT, SD_ROOT};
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
use esp_sys_ext::image::PAPYRIX_BOARD_TAG;
use paperust_app::{LayoutThread, Shell};
use paperust_builtin_fonts as builtin;
use paperust_epd::probe::{self, BitBang};
use paperust_epd::{AnyPanel, Panel, PanelError, SpiPanelBus};
use paperust_gfx::Renderer;
use paperust_hal::Clock;
use paperust_hal::storage::StdStorage;
use paperust_platform::power::ExternalSign;
use paperust_platform::touch::{RawTouch, TouchConfig, TouchTracker};
use paperust_platform::{Board, Button, ButtonTracker, Chip, Framebuffer, InputEvent};
#[cfg(not(feature = "remote"))]
use paperust_runtime::Runtime;
use probe_io::{GpioProbeIo, ProbePins};

/// The board of this image: the one board of the ESP32-S3, so no choice at start (P6). Its
/// descriptor holds the pins, the panel, the capabilities and the power policy; a second S3
/// board fails this `const`, and the image must then find its board at start as the C3 image
/// does. The typed pins `main` gives the drivers (SDMMC, SPI, I2C, LEDC, buttons) are the
/// descriptor's.
const BOARD: Board = Chip::Esp32S3.only_board();

#[global_allocator]
static HEAP: esp_sys_ext::alloc::PsramForLargeBlocks = esp_sys_ext::alloc::PsramForLargeBlocks;

/// The `project_name` of the Paperust descriptor (`app_desc`, placed by `esp_sys_ext::image`):
/// the updater of Paperust accepts an image for this board by it.
const APP_NAME: &str = "paperust-x4pro";
const _: () = assert!(paperust_platform::firmware::app_name_names_board(APP_NAME.as_bytes(), BOARD));

/// The PapyriX board tag, which `esp_sys_ext::image` puts in the image as
/// [`PAPYRIX_BOARD_TAG`], its one occurrence: the code reads that static, never this constant.
const PAPYRIX_TAG: [u8; 23] = *b"PAPYRIX-BOARD-V1:x4pro;";
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_TAG, BOARD));

/// Display pins of X4 Pro. `PinDriver` and `SpiDriver` below take the same pins after the probe.
const DISPLAY_PINS: ProbePins = ProbePins::of(&BOARD.pins().display);

/// The typed pins `main` gives the drivers (`pins.gpioN`) are the descriptor's: a descriptor
/// that moves one fails the build until `main` follows.
const _: () = {
    let pins = BOARD.pins();
    let display = &pins.display;
    assert!(display.sclk.number() == 12 && display.mosi.number() == 11 && display.miso.is_none());
    assert!(display.cs.number() == 13 && display.dc.number() == 18 && display.reset.number() == 14);
    assert!(display.busy.number() == 6);
    assert!(pins.power_rail.number() == 1 && pins.power_button.number() == 3);
    assert!(matches!(pins.front_light, Some([cool, warm]) if cool.number() == 8 && warm.number() == 9));
    assert!(matches!(pins.i2c, Some(i2c) if i2c.sda.number() == 39 && i2c.scl.number() == 38));
    assert!(matches!(pins.card.power, Some(power) if power.number() == 5));
    assert!(matches!(pins.card.sleep_inputs, [clk, cmd, d0]
        if clk.number() == 41 && cmd.number() == 42 && d0.number() == 40));
    assert!(matches!(BOARD.power().external, ExternalSign::ChargeStatusPin(pin) if pin.number() == 21));
};

/// No driver for the panel, or no memory for it: sending commands of another controller is
/// unsafe, so the display stays off.
fn display_off(report: &probe::Report, error: PanelError) -> ! {
    loop {
        log::error!("panel {:?}: {error}; the display stays off", report.x4pro_panel());
        std::thread::sleep(Duration::from_secs(5));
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

/// The stack of the layout thread, in internal RAM from the first idle time of a book until it is
/// laid out. A chapter with PNG pictures needs 19 KB of it, one with a progressive JPEG 15 KB
/// (measured on the X4 Pro by `just cable-check`, which fails when less than 2 KB is left).
const LAYOUT_STACK: usize = 28 * 1024;

/// Logs how much of its stack the layout thread used, as it ends.
fn log_layout_stack() {
    let free = esp_sys_ext::system::stack_high_water_mark();
    log::info!("layout: thread ends, {free} B of its {LAYOUT_STACK} B stack never used");
}

/// Logs how much of its stack a thread that never ends has left so far, in the test image: `just
/// cable-check` looks for these lines.
fn log_stack(thread: &str) {
    if cfg!(feature = "cable") {
        log::info!("{thread}: {} B of its stack never used", esp_sys_ext::system::stack_high_water_mark());
    }
}
/// How often the input thread samples the buttons.
const BUTTON_SAMPLE_MS: u64 = 10;

/// Files open at once on the card. A book in a font from the card with a picture being converted
/// takes 7, and the layout thread lets the main loop open its own beside them: the place saved, a
/// note, a search, an upload. Within `CONFIG_FATFS_FS_LOCK` of sdkconfig.
const SD_OPEN_FILES: usize = 12;

/// Logs the capacity and the first entries of the SD card root.
fn report_sd() {
    let (info, total, free) = esp_sys_ext::system::vfs_fat_info(c"/sd");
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

/// What is left once the board is set up: the application, for ever.
type Reader = Box<dyn FnOnce() -> Result<(), sys::EspError>>;

fn main() -> Result<(), sys::EspError> {
    // The frame of `set_up` is over 8 KB. It must be gone from the stack of the main task before
    // the reader runs, or opening a book overflows what is left of it.
    let reader = set_up()?;
    reader()
}

/// Sets the board up; the result owns all that has to stay.
#[inline(never)]
fn set_up() -> Result<Reader, sys::EspError> {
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
    log::info!("Paperust {} on {} ({width}x{height})", app_desc::version!(), BOARD.name());
    log::info!("image {APP_NAME}, tag {}", String::from_utf8_lossy(&PAPYRIX_BOARD_TAG));
    let reset_reason = esp_sys_ext::system::reset_reason();
    log::info!(
        "running from {}, reset reason {reset_reason}, wake cause {}",
        update::running_partition(),
        power::wake_cause()
    );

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
            power::deep_sleep_with_timer(Duration::from_secs(1));
        }
        // Not confirmed: the first start of a new image is the restart after its update, not a
        // wake. A pending image gets here only if the power went between the update and that
        // restart; it then goes back to the previous slot at the next start, as one that
        // never showed its first screen.
        power::deep_sleep();
    }

    // The front light, off until the shell asks for it.
    let light_timer = Arc::new(LedcTimerDriver::new(
        peripherals.ledc.timer0,
        &TimerConfig::new().frequency(Hertz(paperust_platform::frontlight::PWM_HZ)).resolution(Resolution::Bits10),
    )?);
    let front_light = light::FrontLight::new(
        LedcDriver::new(peripherals.ledc.channel0, light_timer.clone(), pins.gpio8)?,
        LedcDriver::new(peripherals.ledc.channel1, light_timer, pins.gpio9)?,
        boot,
    );

    // Touch controller (GT911) and battery gauge (CW2017) on one I2C bus: SDA GPIO39, SCL GPIO38.
    let i2c_config = I2cConfig::new().baudrate(Hertz(100_000));
    let i2c = Arc::new(Mutex::new(I2cDriver::new(peripherals.i2c0, pins.gpio39, pins.gpio38, &i2c_config)?));
    let mut touch = touch::start(i2c.clone());
    let has_touch = touch.is_some();
    let wall_clock = clock::wall_clock(i2c.clone());
    let external_power = clock::ExternalPower::new(PinDriver::input(pins.gpio21, Pull::Floating)?);
    let mut gauge = battery::gauge(i2c);
    // The gauge has its own thread: setting it up again can wait about a second, which must
    // not hold up the buttons. The bus is locked per transfer, never across a wait.
    std::thread::Builder::new()
        .name("battery".into())
        // A reading of a gauge that works uses 2 KB; a repair of the gauge was not measured.
        .stack_size(6 * 1024)
        .spawn(move || {
            loop {
                battery::publish(gauge.read_status(boot.elapsed().as_millis() as u32));
                log_stack("battery");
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
            let mut next_report_ms = 5_000;
            loop {
                let now_ms = boot.now_ms();
                if now_ms >= next_report_ms {
                    next_report_ms = now_ms + BATTERY_POLL_MS;
                    log_stack("input");
                }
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
                    if let Some(event) = taps.update(RawTouch::from_gt911(touch.poll()), now_ms, enabled)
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
    .and_then(|fatfs| MountedFatfs::mount(fatfs, SD_MOUNT, SD_OPEN_FILES));
    let sd = match sd {
        Ok(mounted) => {
            cable::make_root();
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
    let mut panel = AnyPanel::for_x4pro(&report).unwrap_or_else(|error| display_off(&report, error));
    let timing = panel.timing();
    let spi = SpiDriver::new(peripherals.spi2, pins.gpio12, pins.gpio11, AnyIOPin::none(), &DriverConfig::new())?;
    let spi_config = SpiConfig::new().baudrate(Hertz(timing.spi_hz));
    let spi = SpiBusDriver::new(spi, &spi_config)?;
    let mut bus = SpiPanelBus::new(
        spi,
        PinDriver::output(pins.gpio13)?,
        PinDriver::output(pins.gpio18)?,
        PinDriver::output(pins.gpio14)?,
        PinDriver::input(pins.gpio6, Pull::Floating)?,
        Delay::new_default(),
        timing.reset_low_ms,
    );

    if let Err(error) = panel.begin(&mut bus) {
        display_off(&report, error);
    }
    log::info!("panel driver: {}, grayscale {}", panel.name(), panel.supports_grayscale());

    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    let footer = format!("Paperust {} {}", app_desc::version!(), BOARD.name());
    // The card through the FAT file system the VFS mounts at `SD_MOUNT`.
    let mut app = Shell::new(std::sync::Arc::new(StdStorage), SD_ROOT, footer);
    app.set_touch_screen(has_touch);
    app.set_front_light(BOARD.has_front_light());
    app.set_profile(BOARD.profile());
    app.set_random(crate::esp_sys_ext::system::HardwareRng);
    // Books are laid out on the second core, which the main task does not use. The threads the
    // main task starts from here on run at its priority, not at ESP-IDF's default above it.
    let configured = esp_sys_ext::system::spawn_at_own_priority();
    if configured != sys::ESP_OK {
        log::warn!("layout: thread priority not set ({configured})");
    }
    app.set_layout_thread(LayoutThread { stack_size: LAYOUT_STACK, at_end: Some(log_layout_stack) });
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
    let update_rules =
        paperust_platform::firmware::ImageRules::for_board(BOARD, &PAPYRIX_BOARD_TAG).expect("the tag names the board");
    // The same application and loop run in the simulator; here the loop drives the panel, the
    // light, the radio and power.
    let board = host::X4Pro {
        boot,
        panel,
        bus,
        front_light,
        card: sd,
        confirmation: update::Confirmation::new(),
        events,
        radio: None,
        wall_clock,
        external_power,
        update_rules,
        handling: None,
        waiting: None,
        shown_at: Instant::now(),
        last_report: Instant::now(),
    };
    // The remote image: the radio once the update at start is done, for the link it holds
    // (docs/REMOTE.md).
    #[cfg(feature = "remote")]
    {
        let page = (i32::from(width.min(height)), i32::from(width.max(height)));
        let radio = move || {
            net::Radio::new(peripherals.modem, SD_ROOT, page, boot)
                .inspect_err(|error| log::error!("wifi: no driver: {error}"))
                .ok()
        };
        app.set_battery(battery::last().percentage);
        let options = remote::Options {
            board: BOARD,
            image: APP_NAME,
            remote_mode: true,
            planes: Box::new(paperust_remote::MemoryPlanes::default()),
            card_mounted,
        };
        let running = remote::prepare(board, app, renderer, &update_rules, options, radio);
        Ok(Box::new(move || {
            // Dropped, the pins would let go the power of the board and of the card.
            let _kept = (latch, sd_power);
            running()
        }))
    }
    #[cfg(not(feature = "remote"))]
    {
        let mut runtime = Box::new(Runtime::new(cable::wrap(board, BOARD, APP_NAME), app, renderer));
        if card_mounted {
            update::forced_at_start(&mut runtime, std::path::Path::new(SD_ROOT), &update_rules);
        }
        runtime.app_mut().set_battery(battery::last().percentage);
        Ok(Box::new(move || {
            // Dropped, the pins would let go the power of the board and of the card.
            let _kept = (latch, sd_power);
            // The first screen, and long work at start, such as finding the place in the last book,
            // with its progress.
            runtime.start();
            // The reader is up and drew its first screen; a new image is confirmed a while later.
            cable::board(runtime.host_mut()).confirmation.first_screen();

            // The radio of the file transfer screen; off until the screen asks for it.
            // The printer's page is the screen in portrait.
            let page = (i32::from(width.min(height)), i32::from(width.max(height)));
            match net::Radio::new(peripherals.modem, SD_ROOT, page, boot) {
                Ok(radio) => cable::board(runtime.host_mut()).radio = Some(radio),
                Err(error) => log::error!("wifi: no driver: {error}"),
            }
            cable::board(runtime.host_mut()).last_report = Instant::now();
            runtime.run()
        }))
    }
}
