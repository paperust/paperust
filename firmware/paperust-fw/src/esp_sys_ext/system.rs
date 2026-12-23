//! The system: the reset, the USB port, the random generator, busy waits, the radio's signal
//! and the card's file system.

use std::ffi::CStr;

use esp_idf_svc::sys;

/// `esp_reset_reason`: why the chip started.
pub fn reset_reason() -> sys::esp_reset_reason_t {
    // SAFETY: a query without arguments.
    unsafe { sys::esp_reset_reason() }
}

/// `esp_restart`.
pub fn restart() -> ! {
    // SAFETY: no arguments; the call does not return.
    unsafe { sys::esp_restart() }
}

/// `usb_serial_jtag_is_connected`: a computer on the USB Serial/JTAG port.
pub fn usb_serial_jtag_is_connected() -> bool {
    // SAFETY: a query of the controller without arguments.
    unsafe { sys::usb_serial_jtag_is_connected() }
}

/// `usb_serial_jtag_driver_install` with buffers of `rx` and `tx` bytes, then
/// `esp_vfs_usb_serial_jtag_use_driver`: the console goes through the driver, which the test image
/// reads its requests from. The error of the first, or `ESP_OK`.
#[cfg(feature = "cable")]
pub fn usb_serial_jtag_install(rx: usize, tx: usize) -> sys::esp_err_t {
    let mut config = sys::usb_serial_jtag_driver_config_t { tx_buffer_size: tx as u32, rx_buffer_size: rx as u32 };
    // SAFETY: `config` is a local the call only reads. The console switches to the driver only
    // once it is installed, and nothing uninstalls it.
    unsafe {
        let error = sys::usb_serial_jtag_driver_install(&mut config);
        if error == sys::ESP_OK {
            sys::esp_vfs_usb_serial_jtag_use_driver();
        }
        error
    }
}

/// `usb_serial_jtag_read_bytes`: the bytes read into `out` within `wait`, 0 when none came.
#[cfg(feature = "cable")]
pub fn usb_serial_jtag_read(out: &mut [u8], wait: std::time::Duration) -> usize {
    let ticks = (wait.as_millis() as u32).saturating_mul(sys::configTICK_RATE_HZ) / 1000;
    // SAFETY: a query without arguments.
    if !unsafe { sys::usb_serial_jtag_is_driver_installed() } {
        return 0;
    }
    // SAFETY: the driver is there, and nothing uninstalls it; ESP-IDF writes at most `out.len()`
    // bytes to `out`, borrowed mutably for the call.
    let read = unsafe { sys::usb_serial_jtag_read_bytes(out.as_mut_ptr().cast(), out.len() as u32, ticks) };
    usize::try_from(read).unwrap_or(0).min(out.len())
}

/// `esp_fill_random`: `out` filled from the hardware generator.
pub fn fill_random(out: &mut [u8]) {
    // SAFETY: ESP-IDF writes exactly `out.len()` bytes to `out`, which is borrowed mutably for
    // the call.
    unsafe { sys::esp_fill_random(out.as_mut_ptr().cast(), out.len()) }
}

/// The hardware generator as the application's [`paperust_hal::Rng`]: the hotspot password,
/// the access codes, and through `paperust_net` (whose `getrandom` calls the same
/// `esp_fill_random`) the mDNS delays, tokens and uuids.
///
/// It is truly random only while the radio is on: its noise comes from the RF subsystem, and
/// the SAR ADC entropy the second-stage bootloader enables (`bootloader_random_enable`) is
/// disabled before the application starts; this firmware does not enable it again, as it
/// would take the ADC the X4 battery reads. With the radio off the numbers are pseudo-random,
/// so every secret is drawn with the radio on: the hotspot password once the driver started
/// (`Radio::start_hotspot`), the access code once the link is up, the services' tokens while
/// they run.
#[derive(Debug, Clone, Copy, Default)]
pub struct HardwareRng;

impl paperust_hal::Rng for HardwareRng {
    fn fill(&mut self, out: &mut [u8]) {
        fill_random(out);
    }
}

/// `settimeofday`: the system clock set to `seconds`, the local time (`local_time.rs`); 0, or -1 when it was refused.
pub fn set_system_time(seconds: i64) -> i32 {
    let time = sys::timeval { tv_sec: seconds, tv_usec: 0 };
    // SAFETY: `time` is a local that lives through the call, which copies it; no time zone.
    unsafe { sys::settimeofday(&time, std::ptr::null()) }
}

/// `time`: the system clock in seconds.
pub fn system_time() -> i64 {
    // SAFETY: a null pointer asks only for the return value.
    unsafe { sys::time(std::ptr::null_mut()) }
}

/// `esp_rom_delay_us`: a busy wait in ROM code.
pub fn delay_us(microseconds: u32) {
    // SAFETY: a wait without memory access.
    unsafe { sys::esp_rom_delay_us(microseconds) }
}

/// `esp_wifi_sta_get_rssi`: the signal of the network the station is connected to, written to
/// `rssi`, which stays as it is when there is none (the error the call then returns).
pub fn wifi_sta_get_rssi(rssi: &mut i32) -> sys::esp_err_t {
    // SAFETY: ESP-IDF writes one integer to `rssi`, borrowed mutably for the call.
    unsafe { sys::esp_wifi_sta_get_rssi(rssi) }
}

/// `esp_vfs_fat_info`: the result, and the total and free bytes of the FAT volume mounted at
/// `path` (0 when the call fails).
pub fn vfs_fat_info(path: &CStr) -> (sys::esp_err_t, u64, u64) {
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: `path` is NUL-terminated and outlives the call, which only writes the two locals.
    let error = unsafe { sys::esp_vfs_fat_info(path.as_ptr(), &mut total, &mut free) };
    (error, total, free)
}

/// `esp_pthread_set_cfg` with the default configuration at the priority of the calling task
/// (`uxTaskPriorityGet`): the threads the calling thread spawns from now on run no higher than
/// it. ESP-IDF gives a thread priority 5 by default, above the main task's 1, so a service
/// thread would otherwise take the processor from the main loop. Their stack size and name
/// still come from `std::thread::Builder`. The result of the call.
pub fn spawn_at_own_priority() -> sys::esp_err_t {
    // SAFETY: `esp_pthread_get_default_config` only fills a value; `uxTaskPriorityGet` with a
    // null handle reads the calling task's priority; `esp_pthread_set_cfg` copies the
    // configuration, borrowed for the call, into the calling thread's storage.
    unsafe {
        let mut config = sys::esp_pthread_get_default_config();
        config.prio = sys::uxTaskPriorityGet(std::ptr::null_mut()) as _;
        sys::esp_pthread_set_cfg(&config)
    }
}

/// `uxTaskGetStackHighWaterMark` of the calling task: the fewest bytes of its stack that were
/// ever free.
pub fn stack_high_water_mark() -> u32 {
    // SAFETY: a null handle names the calling task, whose stack this only reads the mark of.
    unsafe { sys::uxTaskGetStackHighWaterMark(std::ptr::null_mut()) as u32 }
}
