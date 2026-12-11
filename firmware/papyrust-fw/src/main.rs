//! Papyrust firmware. Phase 1 bring-up for Xteink X4 Pro: power latch, SD card, panel, buttons.

mod power;
mod probe_io;

use std::time::{Duration, Instant};

use esp_idf_svc::fs::fatfs::Fatfs;
use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::sd::mmc::{SdMmcHostConfiguration, SdMmcHostDriver};
use esp_idf_svc::hal::sd::{SdCardConfiguration, SdCardDriver};
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{SpiBusDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::io::vfs::MountedFatfs;
use esp_idf_svc::sys;
use papyrust_app::bringup;
use papyrust_epd::SpiPanelBus;
use papyrust_epd::probe::{self, BitBang, X4ProPanel};
use papyrust_epd::uc8279_x4pro::{RefreshMode, Uc8279X4Pro};
use papyrust_fonts::builtin;
use papyrust_gfx::Renderer;
use papyrust_platform::{Board, Framebuffer};
use probe_io::{GpioProbeIo, ProbePins};

const BOARD: Board = Board::X4Pro;

/// Board tag scanned by the firmware updater (C++ and Rust) before it accepts an image.
/// Keep exactly one occurrence in the image.
#[used]
#[unsafe(no_mangle)]
static PAPYRIX_BOARD_TAG: [u8; 23] = *b"PAPYRIX-BOARD-V1:x4pro;";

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

fn main() -> Result<(), sys::EspError> {
    sys::link_patches();
    let boot = Instant::now();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;

    // Power latch: GPIO1, active high. Without it the board loses power on battery.
    let mut latch = PinDriver::output(pins.gpio1)?;
    latch.set_high()?;
    power::release_sleep_holds();

    let (width, height) = BOARD.panel_size();
    log::info!("Papyrust {} on {} ({width}x{height})", env!("CARGO_PKG_VERSION"), BOARD.name());
    log::info!("tag {}", String::from_utf8_lossy(&PAPYRIX_BOARD_TAG));
    // SAFETY: plain queries; marking the running image valid has no preconditions.
    let (reset_reason, marked) = unsafe { (sys::esp_reset_reason(), sys::esp_ota_mark_app_valid_cancel_rollback()) };
    log::info!(
        "running from {}, reset reason {reset_reason}, wake cause {}, mark valid {marked}",
        running_partition(),
        power::wake_cause()
    );

    // Buttons are active low with pull-ups.
    let up = PinDriver::input(pins.gpio0, Pull::Up)?;
    let down = PinDriver::input(pins.gpio7, Pull::Up)?;
    let power = PinDriver::input(pins.gpio3, Pull::Up)?;

    // A short touch of the power button must not wake the device.
    if power::woke_by_power_button() && !power::wake_press_confirmed(boot, || power.is_low()) {
        log::info!("power button released too early; sleeping again");
        power::deep_sleep();
    }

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
    if report.x4pro_panel() != X4ProPanel::Uc8279 {
        // Only the UC8279 driver is ported. Sending its commands to another controller is unsafe.
        log::error!("unsupported panel; the display stays off");
        loop {
            std::thread::sleep(Duration::from_secs(5));
            log::error!("unsupported panel: {:?}", report.x4pro_panel());
        }
    }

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

    let mut panel = Uc8279X4Pro::new();
    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, *family);
    }
    let footer = format!("firmware {}, {}, {}", env!("CARGO_PKG_VERSION"), BOARD.name(), running_partition());
    bringup::draw(&mut renderer, std::path::Path::new(SD_ROOT), &footer);

    let ok = panel.begin(&mut bus, report.lut_version(), true);
    log::info!("panel begin: {ok}, grayscale {}", panel.supports_grayscale());
    let show = |panel: &mut Uc8279X4Pro, bus: &mut _, frame: &Framebuffer, mode: RefreshMode, name: &str| {
        let start = Instant::now();
        let ok = panel.display(bus, frame.as_bytes(), mode, true);
        log::info!("refresh {name}: ok={ok}, {} ms", start.elapsed().as_millis());
    };
    show(&mut panel, &mut bus, renderer.framebuffer(), RefreshMode::Full, "full");

    // Up: invert and refresh fast. Down: half refresh. Power: short press refreshes fully,
    // holding it sends the device to deep sleep.
    let mut pressed = [false; 3];
    let mut power_since: Option<Instant> = None;
    let mut ticks = 0u32;
    loop {
        let now = [up.is_low(), down.is_low(), power.is_low()];
        if now[0] && !pressed[0] {
            log::info!("button up");
            renderer.framebuffer_mut().invert();
            show(&mut panel, &mut bus, renderer.framebuffer(), RefreshMode::Fast, "fast");
        }
        if now[1] && !pressed[1] {
            log::info!("button down");
            show(&mut panel, &mut bus, renderer.framebuffer(), RefreshMode::Half, "half");
        }
        match (now[2], power_since) {
            (true, None) => power_since = Some(Instant::now()),
            (true, Some(since)) if since.elapsed() >= power::HOLD_TO_TOGGLE => {
                log::info!("power held: going to sleep");
                bringup::draw_message(&mut renderer, "Sleeping", "Hold Power to wake");
                show(&mut panel, &mut bus, renderer.framebuffer(), RefreshMode::Full, "sleep screen");
                let slept = panel.deep_sleep(&mut bus);
                log::info!("panel deep sleep: {slept}, bus fault={}", bus.faulted());
                // Unmount the card before its rail goes off.
                drop(sd.take());
                // Wait for the release so the held button does not wake the device at once.
                while power.is_low() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                std::thread::sleep(Duration::from_millis(50));
                power::deep_sleep();
            }
            (false, Some(_)) => {
                power_since = None;
                log::info!("button power");
                bringup::draw(&mut renderer, std::path::Path::new(SD_ROOT), &footer);
                show(&mut panel, &mut bus, renderer.framebuffer(), RefreshMode::Full, "full");
            }
            _ => {}
        }
        pressed = now;

        ticks += 1;
        if ticks.is_multiple_of(250) {
            // SAFETY: plain queries of allocator statistics.
            let (heap, psram) =
                unsafe { (sys::esp_get_free_heap_size(), sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM)) };
            log::info!("alive {}s, free heap {heap} B, free PSRAM {psram} B", ticks / 50);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
