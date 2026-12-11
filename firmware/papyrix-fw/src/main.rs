//! PapyriX Rust firmware. Phase 0: boots, holds the power latch and reports system state over USB.

use std::time::Duration;

use esp_idf_svc::hal::gpio::PinDriver;
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::sys;
use papyrix_platform::Board;

const BOARD: Board = Board::X4Pro;

/// Board tag scanned by the firmware updater (C++ and Rust) before it accepts an image.
/// Keep exactly one occurrence in the image.
#[used]
#[unsafe(no_mangle)]
static PAPYRIX_BOARD_TAG: [u8; 23] = *b"PAPYRIX-BOARD-V1:x4pro;";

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

fn main() {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let peripherals = Peripherals::take().expect("peripherals are taken once");
    // X4 Pro power latch: GPIO1, active high. Without it the board loses power on battery.
    let mut latch = PinDriver::output(peripherals.pins.gpio1).expect("power latch pin");
    latch.set_high().expect("power latch");

    let (width, height) = BOARD.panel_size();
    log::info!("PapyriX-rs {} on {} ({width}x{height})", env!("CARGO_PKG_VERSION"), BOARD.name());
    log::info!("tag {}", String::from_utf8_lossy(&PAPYRIX_BOARD_TAG));
    log::info!("running from {}", running_partition());

    let mut seconds = 0u32;
    loop {
        // SAFETY: plain queries of allocator statistics.
        let (heap, psram) = unsafe {
            (sys::esp_get_free_heap_size(), sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM))
        };
        log::info!("alive {seconds}s, free heap {heap} B, free PSRAM {psram} B");
        std::thread::sleep(Duration::from_secs(2));
        seconds += 2;
    }
}
