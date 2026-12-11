//! Papyrust firmware. Phase 1 bring-up for Xteink X4 Pro: power latch, panel, buttons.

use std::time::Duration;

use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{SpiBusDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::sys;
use papyrust_epd::SpiPanelBus;
use papyrust_epd::uc8279_x4pro::{RefreshMode, Uc8279X4Pro};
use papyrust_platform::{Board, Framebuffer, testcard};

const BOARD: Board = Board::X4Pro;

/// Board tag scanned by the firmware updater (C++ and Rust) before it accepts an image.
/// Keep exactly one occurrence in the image.
#[used]
#[unsafe(no_mangle)]
static PAPYRIX_BOARD_TAG: [u8; 23] = *b"PAPYRIX-BOARD-V1:x4pro;";

/// Panel variant of the development unit: UC8279, LUT version 0x68 (from the C++ firmware log).
/// The panel probe is not ported yet; do not flash this build to a unit with another panel.
const PANEL_LUT_VERSION: u8 = 0x68;

/// Display pins of X4 Pro: SCLK 12, MOSI 11, CS 13, DC 18, RST 14, BUSY 6.
const DISPLAY_PINS: [i32; 6] = [12, 11, 13, 18, 14, 6];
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

fn main() -> Result<(), sys::EspError> {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;

    // Power latch: GPIO1, active high. Without it the board loses power on battery.
    let mut latch = PinDriver::output(pins.gpio1)?;
    latch.set_high()?;
    // SAFETY: plain GPIO configuration calls with valid pin numbers.
    unsafe {
        sys::gpio_hold_dis(1);
        // Deep sleep of the C++ firmware leaves the panel pins held.
        for pin in DISPLAY_PINS {
            sys::gpio_hold_dis(pin);
        }
    }

    let (width, height) = BOARD.panel_size();
    log::info!("Papyrust {} on {} ({width}x{height})", env!("CARGO_PKG_VERSION"), BOARD.name());
    log::info!("tag {}", String::from_utf8_lossy(&PAPYRIX_BOARD_TAG));
    log::info!("running from {}", running_partition());

    // Buttons are active low with pull-ups.
    let up = PinDriver::input(pins.gpio0, Pull::Up)?;
    let down = PinDriver::input(pins.gpio7, Pull::Up)?;
    let power = PinDriver::input(pins.gpio3, Pull::Up)?;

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
    let mut frame = Framebuffer::new(width, height);
    testcard::draw(&mut frame);

    let ok = panel.begin(&mut bus, PANEL_LUT_VERSION, true);
    log::info!("panel begin: {ok}, grayscale {}", panel.supports_grayscale());
    let mut show = |frame: &Framebuffer, mode: RefreshMode, name: &str| {
        let start = std::time::Instant::now();
        let ok = panel.display(&mut bus, frame.as_bytes(), mode, true);
        log::info!("refresh {name}: ok={ok}, {} ms, bus fault={}", start.elapsed().as_millis(), bus.faulted());
    };
    show(&frame, RefreshMode::Full, "full");

    // Up: invert and refresh fast. Down: half refresh. Power: full refresh.
    let mut pressed = [false; 3];
    let mut ticks = 0u32;
    loop {
        let now = [up.is_low(), down.is_low(), power.is_low()];
        if now[0] && !pressed[0] {
            log::info!("button up");
            frame.invert();
            show(&frame, RefreshMode::Fast, "fast");
        }
        if now[1] && !pressed[1] {
            log::info!("button down");
            show(&frame, RefreshMode::Half, "half");
        }
        if now[2] && !pressed[2] {
            log::info!("button power");
            show(&frame, RefreshMode::Full, "full");
        }
        pressed = now;

        ticks += 1;
        if ticks % 250 == 0 {
            // SAFETY: plain queries of allocator statistics.
            let (heap, psram) =
                unsafe { (sys::esp_get_free_heap_size(), sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM)) };
            log::info!("alive {}s, free heap {heap} B, free PSRAM {psram} B", ticks / 50);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
