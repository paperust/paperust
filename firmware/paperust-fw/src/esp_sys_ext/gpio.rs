//! GPIOs by number, for the moments no driver owns them: the panel probe, the power button at
//! start, the rails and the holds of deep sleep.
//!
//! Every function is one ESP-IDF call with a pin number, which ESP-IDF checks against the chip
//! (an invalid number is an error, ignored here as by the callers before). The pins are
//! [`Gpio`]s, which only the board descriptors of paperust-platform make: so no call here can
//! reach a line of the flash or the PSRAM, whose reconfiguration would stop the chip reading its
//! code or its memory. A pin must also be free of drivers when it is driven here (a driver's
//! state would no longer match its pin): each caller says why it is.

use esp_idf_svc::sys;
use paperust_platform::board::Gpio;

fn number(pin: Gpio) -> i32 {
    i32::from(pin.number())
}

/// `gpio_set_level`.
pub fn set_level(pin: Gpio, high: bool) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_set_level(number(pin), u32::from(high)) };
}

/// `gpio_get_level`: true when the input reads high.
pub fn is_high(pin: Gpio) -> bool {
    // SAFETY: a register read for a checked pin number.
    unsafe { sys::gpio_get_level(number(pin)) != 0 }
}

/// `gpio_set_direction` to output.
pub fn set_output(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_set_direction(number(pin), sys::gpio_mode_t_GPIO_MODE_OUTPUT) };
}

/// `gpio_set_direction` to input.
pub fn set_input(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_set_direction(number(pin), sys::gpio_mode_t_GPIO_MODE_INPUT) };
}

/// `gpio_set_pull_mode`: the pull-up only, or no pull.
pub fn set_pull(pin: Gpio, pull_up: bool) {
    let mode = if pull_up { sys::gpio_pull_mode_t_GPIO_PULLUP_ONLY } else { sys::gpio_pull_mode_t_GPIO_FLOATING };
    // SAFETY: a register write for a checked pin number and a valid mode.
    unsafe { sys::gpio_set_pull_mode(number(pin), mode) };
}

/// `gpio_pullup_en`.
#[cfg(feature = "esp32c3")]
pub fn enable_pullup(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_pullup_en(number(pin)) };
}

/// `gpio_pullup_dis`.
pub fn disable_pullup(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_pullup_dis(number(pin)) };
}

/// `gpio_pulldown_dis`.
pub fn disable_pulldown(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_pulldown_dis(number(pin)) };
}

/// `gpio_reset_pin`: the pin back to a plain GPIO.
pub fn reset(pin: Gpio) {
    // SAFETY: register writes for a checked pin number.
    unsafe { sys::gpio_reset_pin(number(pin)) };
}

/// `gpio_hold_en`: the pin keeps its level and direction, through deep sleep too.
pub fn hold(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_hold_en(number(pin)) };
}

/// `gpio_hold_dis`.
pub fn release_hold(pin: Gpio) {
    // SAFETY: a register write for a pin number ESP-IDF checks.
    unsafe { sys::gpio_hold_dis(number(pin)) };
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
pub fn rtc_disable_pulldown(pin: Gpio) -> sys::esp_err_t {
    // SAFETY: a register write for a pin number ESP-IDF checks against the RTC GPIOs.
    unsafe { sys::rtc_gpio_pulldown_dis(number(pin)) }
}

/// `rtc_gpio_pullup_en`, for a wake pin of the RTC domain.
#[cfg(feature = "esp32s3")]
pub fn rtc_enable_pullup(pin: Gpio) -> sys::esp_err_t {
    // SAFETY: a register write for a pin number ESP-IDF checks against the RTC GPIOs.
    unsafe { sys::rtc_gpio_pullup_en(number(pin)) }
}
