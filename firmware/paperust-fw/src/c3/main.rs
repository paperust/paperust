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
// Every `unsafe` is in `esp_sys_ext` (architecture review P7).
#![deny(unsafe_code)]

#[path = "../app_desc.rs"]
mod app_desc;
#[path = "../cable.rs"]
mod cable;
#[path = "../esp_sys_ext/mod.rs"]
#[allow(unsafe_code)]
mod esp_sys_ext;
#[path = "../i2c.rs"]
mod i2c;
#[path = "../kept_frame.rs"]
mod kept_frame;
#[path = "../local_time.rs"]
mod local_time;
#[path = "../net.rs"]
mod net;
#[path = "../probe_io.rs"]
mod probe_io;
#[cfg(feature = "remote")]
#[path = "../remote.rs"]
mod remote;
#[path = "../update.rs"]
mod update;
#[path = "../wall_clock.rs"]
mod wall_clock;

mod board;
mod buttons;
mod clock_wake;
mod host;
mod panel;
mod power;
mod spi;
mod supply;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cable::{SD_MOUNT, SD_ROOT};
use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::sd::spi::SdSpiHostDriver;
use esp_idf_svc::hal::sd::{SdCardConfiguration, SdCardDriver};
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys;
use esp_sys_ext::image::PAPYRIX_BOARD_TAG;
use paperust_app::Shell;
use paperust_builtin_fonts as builtin;
use paperust_drivers::rtc::Ds3231;
use paperust_epd::Panel;
use paperust_epd::probe::{self, BitBang};
use paperust_epd::x3_controller::Controller;
use paperust_gfx::Renderer;
use paperust_hal::storage::StdStorage;
use paperust_platform::board::Pins;
use paperust_platform::power::{BatterySource, ExternalSign};
use paperust_platform::xteink_c3;
use paperust_platform::{Board, Chip, Framebuffer};
use paperust_runtime::HeapMarks;
#[cfg(not(feature = "remote"))]
use paperust_runtime::Runtime;
use probe_io::{GpioProbeIo, ProbePins};

/// The `project_name` of the Paperust descriptor (`app_desc`, placed by `esp_sys_ext::image`),
/// the same for X3 and X4: the updater of Paperust accepts an image for these boards by it.
const APP_NAME: &str = "paperust-xteink_c3";
const _: () = assert!(paperust_platform::firmware::app_name_names_board(APP_NAME.as_bytes(), Board::X4));
const _: () = assert!(paperust_platform::firmware::app_name_names_board(APP_NAME.as_bytes(), Board::X3));

/// The PapyriX board tag, the same for X3 and X4, which `esp_sys_ext::image` puts in the image
/// as [`PAPYRIX_BOARD_TAG`], its one occurrence: the code reads that static, never this constant.
const PAPYRIX_TAG: [u8; 27] = *b"PAPYRIX-BOARD-V1:xteink_c3;";
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_TAG, Board::X4));
const _: () = assert!(paperust_platform::firmware::tag_names_board(&PAPYRIX_TAG, Board::X3));

/// The pins the image drives before it knows the board: the panel, the power button, GPIO13,
/// the card and the sleep pulls, the same on X3 and X4 (a test of paperust-platform checks
/// it). The typed pins `main` gives the drivers are these too.
const C3_PINS: &Pins = Chip::Esp32C3.boards()[0].pins();

/// Display pins of X3 and X4 (`DisplayConfig` of both C++ profiles).
const DISPLAY_PINS: ProbePins = ProbePins::of(&C3_PINS.display);

/// The typed pins `main` gives the drivers (`pins.gpioN`) are the descriptors': a descriptor
/// that moves one fails the build until `main` follows.
const _: () = {
    let boards = Chip::Esp32C3.boards();
    let mut i = 0;
    while i < boards.len() {
        let pins = boards[i].pins();
        let display = &pins.display;
        assert!(display.sclk.number() == 8 && display.mosi.number() == 10);
        assert!(matches!(display.miso, Some(miso) if miso.number() == 7));
        assert!(display.cs.number() == 21 && display.dc.number() == 4 && display.reset.number() == 5);
        assert!(display.busy.number() == 6);
        assert!(pins.power_rail.number() == 13 && pins.power_button.number() == 3);
        assert!(matches!(pins.card.chip_select, Some(cs) if cs.number() == 12));
        i += 1;
    }
    assert!(matches!(Board::X3.pins().i2c, Some(i2c) if i2c.sda.number() == 20 && i2c.scl.number() == 0));
    assert!(matches!(Board::X4.power().battery, BatterySource::Adc { pin } if pin.number() == 0));
    assert!(matches!(Board::X4.power().external, ExternalSign::DetectPin(pin) if pin.number() == 20));
};

/// The wall clock of X3.
type C3Clock = wall_clock::WallClock<Ds3231<i2c::SharedI2c<'static>>>;

/// Free heap, the lowest it has been since start, and the largest free block, in bytes.
fn heap() -> (usize, usize, usize) {
    use esp_sys_ext::heap;
    (heap::free_size(sys::MALLOC_CAP_8BIT), heap::lowest_free_size(), heap::largest_free_block(sys::MALLOC_CAP_8BIT))
}

fn log_heap(when: &str) {
    let (free, lowest, block) = heap();
    log::info!("heap {when}: free {free} B, lowest {lowest} B, largest block {block} B");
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

    log::info!("Paperust {} for X3 and X4 (ESP32-C3), image {APP_NAME}", app_desc::version!());
    let reset_reason = esp_sys_ext::system::reset_reason();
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
    let (mut sensors, wall_clock, battery_pin) = match board.power().battery {
        BatterySource::Bq27220 { design_capacity_mah } => match board::i2c_bus(i2c0, sda, scl) {
            Ok(driver) => {
                let i2c = Arc::new(Mutex::new(driver));
                let clock: C3Clock = wall_clock::WallClock::new(Ds3231::new(i2c::SharedI2c::new(
                    i2c.clone(),
                    wall_clock::RTC_TIMEOUT_MS,
                )));
                (supply::Sensors::configured_gauge(i2c, boot, design_capacity_mah), Some(clock), None)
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
    let (_, signs) = sensors.read(boot.elapsed().as_millis() as u32);
    // External power now, for the levels GPIO13 keeps through a sleep.
    let external_now = board.power().external_power(signs);
    log::info!("power signs at start: {signs:?}");

    // USB plugged into a switched-off device starts the chip: back to sleep, the X4 latch on.
    if power::usb_cold_boot(external_now) {
        log::info!("started by USB; sleeping again");
        // Not confirmed: the first start of a new image is the restart after its update, not a
        // wake. A pending image gets here only if the power went between the update and that
        // restart; it then goes back to the previous slot at the next start, as one that
        // never showed its first screen.
        power::deep_sleep(board, true);
    }
    // A short touch of the power button must not wake the device.
    if power::woke_by_power_button(external_now) && !power::wake_press_confirmed(boot, power::button_down) {
        log::info!("power button released too early; sleeping again");
        sensors.finish_design_capacity();
        // Asleep with the clock: back to it, and the timer redraws it at once.
        if let Some(frame) = kept_clock {
            kept_frame::keep(&frame);
            power::deep_sleep_with_timer(board, Duration::from_secs(1));
        }
        power::deep_sleep(board, external_now);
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
    let mut panel = panel::driver(board, x3);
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
    if let Err(error) = began {
        log::error!("panel {} does not answer: {error}", panel.name());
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
    .and_then(|fatfs| MountedFatfs::mount(fatfs, SD_MOUNT, 8));
    let sd = match sd {
        Ok(mounted) => {
            cable::make_root();
            Some(mounted)
        }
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
    let footer = format!("Paperust {} {}", app_desc::version!(), board.name());
    // The card through the FAT file system the VFS mounts at `SD_MOUNT`.
    let mut app = Shell::new(std::sync::Arc::new(StdStorage), SD_ROOT, footer);
    app.set_touch_screen(false);
    app.set_front_light(false);
    app.set_button_row(true);
    app.set_profile(board.profile());
    app.set_random(crate::esp_sys_ext::system::HardwareRng);
    // No PSRAM: the custom sleep image is converted only with a block of the profile's limit.
    app.set_largest_free_block(|| heap().2);
    if sd.is_some() {
        let swept = paperust_net::card::sweep(std::path::Path::new(SD_ROOT));
        if swept != paperust_net::card::Swept::default() {
            log::info!("sd: interrupted receives cleared: {swept:?}");
        }
    }
    log_heap("with the shell");

    let card_mounted = sd.is_some();
    let update_rules =
        paperust_platform::firmware::ImageRules::for_board(board, &PAPYRIX_BOARD_TAG).expect("the tag names the board");
    let host = host::XteinkC3 {
        boot,
        board,
        panel,
        bus,
        window: panel_window,
        card: sd,
        confirmation: update::Confirmation::new(),
        events,
        radio: None,
        page: (i32::from(width.min(height)), i32::from(width.max(height))),
        wall_clock,
        sensors,
        external_power: supply::ExternalPower::new(board),
        external_now,
        read: Default::default(),
        update_rules,
        handling: None,
        waiting: None,
        shown_at: Instant::now(),
        last_report: Instant::now(),
        book_open: false,
        heap_marks: HeapMarks::default(),
    };
    // The remote image, display mode only: the radio once the update at start is done, so that
    // the two never compete for memory, for the link it holds (docs/REMOTE.md). Display mode
    // never asks for the radio, so the board keeps it.
    #[cfg(feature = "remote")]
    {
        let mut host = host;
        let page = host.page;
        esp_sys_ext::peripherals::give_up_modem(peripherals.modem);
        let radio = move || {
            log_heap("before the radio");
            let radio = net::Radio::on_lent_modem(SD_ROOT, page, boot)
                .inspect_err(|error| log::error!("wifi: no driver: {error}"))
                .ok();
            log_heap("with the radio");
            radio
        };
        host.read = host.sensors.read(boot.elapsed().as_millis() as u32);
        app.set_battery(host.read.0.percentage);
        // Gray planes wait on the card: no PSRAM for three planes.
        let planes = std::path::Path::new(SD_ROOT).join(paperust_app::DATA_DIR).join("remote-planes.bin");
        let options = remote::Options {
            board,
            image: APP_NAME,
            remote_mode: false,
            planes: Box::new(paperust_remote::CardPlanes::new(planes)),
            card_mounted,
        };
        let running = remote::prepare(host, app, renderer, &update_rules, options, radio);
        Ok(Box::new(move || {
            // The latch pin and NVS stay as they are for as long as the reader runs.
            let _kept = (latch, stored);
            running()
        }))
    }
    #[cfg(not(feature = "remote"))]
    {
        let mut runtime = Box::new(Runtime::new(cable::wrap(host, board, APP_NAME), app, renderer));
        // The update at start from `force_update.bin`, as on X4 Pro.
        if card_mounted {
            update::forced_at_start(&mut runtime, std::path::Path::new(SD_ROOT), &update_rules);
        }
        let host = cable::board(runtime.host_mut());
        host.read = host.sensors.read(boot.elapsed().as_millis() as u32);
        let battery = host.read.0.percentage;
        runtime.app_mut().set_battery(battery);
        Ok(Box::new(move || {
            // The latch pin and NVS stay as they are for as long as the reader runs.
            let _kept = (latch, stored);
            // The first screen is opened from here: the boot before it is not its use.
            esp_sys_ext::heap::take_lowest();
            runtime.start();
            // A new image is confirmed a while after its first screen.
            cable::board(runtime.host_mut()).confirmation.first_screen();
            log_heap("with the first screen");

            // For the radio driver, which `esp_sys_ext` lends it each time it starts.
            esp_sys_ext::peripherals::give_up_modem(peripherals.modem);
            cable::board(runtime.host_mut()).last_report = Instant::now();
            runtime.run()
        }))
    }
}
