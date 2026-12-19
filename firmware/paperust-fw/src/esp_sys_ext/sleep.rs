//! Deep sleep: its wake sources, its start, and what woke the chip.

use esp_idf_svc::sys;

/// `esp_sleep_get_wakeup_cause`: what ended the last deep sleep.
pub fn wakeup_cause() -> sys::esp_sleep_source_t {
    // SAFETY: a query without arguments.
    unsafe { sys::esp_sleep_get_wakeup_cause() }
}

/// `esp_sleep_enable_timer_wakeup`: a wake after `micros`.
pub fn enable_timer_wakeup(micros: u64) -> sys::esp_err_t {
    // SAFETY: a sleep setting from a plain value, which ESP-IDF checks.
    unsafe { sys::esp_sleep_enable_timer_wakeup(micros) }
}

/// `esp_sleep_enable_ext1_wakeup_io`: a wake by the RTC GPIOs of `mask`.
#[cfg(feature = "esp32s3")]
pub fn enable_ext1_wakeup_io(mask: u64, mode: sys::esp_sleep_ext1_wakeup_mode_t) -> sys::esp_err_t {
    // SAFETY: a sleep setting from plain values, which ESP-IDF checks against the RTC GPIOs.
    unsafe { sys::esp_sleep_enable_ext1_wakeup_io(mask, mode) }
}

/// `esp_deep_sleep_enable_gpio_wakeup`: a wake by the GPIOs of `mask`.
#[cfg(feature = "esp32c3")]
pub fn enable_gpio_wakeup(mask: u64, mode: sys::esp_deepsleep_gpio_wake_up_mode_t) -> sys::esp_err_t {
    // SAFETY: a sleep setting from plain values, which ESP-IDF checks against the wake GPIOs.
    unsafe { sys::esp_deep_sleep_enable_gpio_wakeup(mask, mode) }
}

/// `esp_deep_sleep_start`: deep sleep, from which the chip starts anew.
pub fn deep_sleep_start() -> ! {
    // SAFETY: no arguments; the call does not return, so nothing runs on a state it changed.
    unsafe { sys::esp_deep_sleep_start() }
}
