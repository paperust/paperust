//! GPIOs by number, for the moments no driver owns them: the panel probe, the power button at
//! start, the rails and the holds of deep sleep.
//!
//! Every function is one ESP-IDF call with a pin number, which ESP-IDF checks against the chip
//! (an invalid number is an error, ignored here as by the callers before).

use esp_idf_svc::sys;

/// `gpio_set_level`.
pub fn set_level(pin: i32, high: bool) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_set_level(pin, u32::from(high)) };
}

/// `gpio_get_level`: true when the input reads high.
pub fn is_high(pin: i32) -> bool {
    // SAFETY: a register read for a checked pin number.
    unsafe { sys::gpio_get_level(pin) != 0 }
}

/// `gpio_set_direction` to output.
pub fn set_output(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_OUTPUT) };
}

/// `gpio_set_direction` to input.
pub fn set_input(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_INPUT) };
}

/// `gpio_set_pull_mode`: the pull-up only, or no pull.
pub fn set_pull(pin: i32, pull_up: bool) {
    let mode = if pull_up { sys::gpio_pull_mode_t_GPIO_PULLUP_ONLY } else { sys::gpio_pull_mode_t_GPIO_FLOATING };
    // SAFETY: a register write for a checked pin number and a valid mode.
    unsafe { sys::gpio_set_pull_mode(pin, mode) };
}

/// `gpio_pullup_en`.
#[cfg(feature = "esp32c3")]
pub fn enable_pullup(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_pullup_en(pin) };
}

/// `gpio_pullup_dis`.
pub fn disable_pullup(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_pullup_dis(pin) };
}

/// `gpio_pulldown_dis`.
pub fn disable_pulldown(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_pulldown_dis(pin) };
}

/// `gpio_reset_pin`: the pin back to a plain GPIO.
pub fn reset(pin: i32) {
    // SAFETY: register writes for a checked pin number.
    unsafe { sys::gpio_reset_pin(pin) };
}

/// `gpio_hold_en`: the pin keeps its level and direction, through deep sleep too.
pub fn hold(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_hold_en(pin) };
}

/// `gpio_hold_dis`.
pub fn release_hold(pin: i32) {
    // SAFETY: a register write for a checked pin number.
    unsafe { sys::gpio_hold_dis(pin) };
}

/// `gpio_deep_sleep_hold_en`: the held pins keep their levels through deep sleep.
pub fn hold_in_deep_sleep() {
    // SAFETY: a register write without arguments.
    unsafe { sys::gpio_deep_sleep_hold_en() };
}

/// `gpio_deep_sleep_hold_dis`: after a wake, the levels held through deep sleep go.
pub fn release_deep_sleep_holds() {
    // SAFETY: a register write without arguments.
    unsafe { sys::gpio_deep_sleep_hold_dis() };
}

/// `rtc_gpio_pulldown_dis`, for a wake pin of the RTC domain.
#[cfg(feature = "esp32s3")]
pub fn rtc_disable_pulldown(pin: i32) -> sys::esp_err_t {
    // SAFETY: a register write for a pin number ESP-IDF checks against the RTC GPIOs.
    unsafe { sys::rtc_gpio_pulldown_dis(pin) }
}

/// `rtc_gpio_pullup_en`, for a wake pin of the RTC domain.
#[cfg(feature = "esp32s3")]
pub fn rtc_enable_pullup(pin: i32) -> sys::esp_err_t {
    // SAFETY: a register write for a pin number ESP-IDF checks against the RTC GPIOs.
    unsafe { sys::rtc_gpio_pullup_en(pin) }
}
