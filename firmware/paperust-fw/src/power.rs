//! Power control of Xteink X4 Pro: deep sleep with the power button as the wake source.
//!
//! Port of `enterDeepSleepWithHardwareShutdown` and `prepareDeepSleepPins` of the C++ firmware
//! for the ESP32-S3 boards. The order matters: a wrong level on the latch cuts power on battery.

use std::time::{Duration, Instant};

use esp_idf_svc::sys;

const POWER_BUTTON: i32 = 3;
const POWER_LATCH: i32 = 1;
const SD_POWER: i32 = 5;
const SD_PINS: [i32; 3] = [41, 42, 40];
const TOUCH_RESET: i32 = 4;
const TOUCH_POWER: i32 = 2;
const DISPLAY_RESET: i32 = 14;
const FRONT_LIGHT: [i32; 2] = [8, 9];
/// Pins whose pulls are switched off for sleep (all button and rail pins except the power button).
const PULL_FREE_PINS: [i32; 13] = [0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 13, 20, 21];
/// Pins this module holds during deep sleep.
const HELD_PINS: [i32; 7] =
    [TOUCH_RESET, TOUCH_POWER, SD_POWER, DISPLAY_RESET, POWER_LATCH, FRONT_LIGHT[0], FRONT_LIGHT[1]];

/// How long the power button must be held to wake the device or to send it to sleep.
pub const HOLD_TO_TOGGLE: Duration = Duration::from_millis(400);

/// Releases the pin holds left by deep sleep. Call first thing after boot, once the latch pin
/// is driven.
pub fn release_sleep_holds() {
    // SAFETY: GPIO calls with pin numbers that exist on the board.
    unsafe {
        sys::gpio_deep_sleep_hold_dis();
        for pin in HELD_PINS {
            sys::gpio_hold_dis(pin);
        }
    }
}

/// Raw wake-up cause, for the log.
pub fn wake_cause() -> u32 {
    // SAFETY: plain query.
    unsafe { sys::esp_sleep_get_wakeup_cause() }
}

/// True if the power button woke the device from deep sleep.
pub fn woke_by_power_button() -> bool {
    // SAFETY: plain query.
    unsafe { sys::esp_sleep_get_wakeup_cause() == sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_EXT1 }
}

/// True if the timer woke the device from deep sleep: the clock asleep on battery.
pub fn woke_by_timer() -> bool {
    // SAFETY: plain query.
    unsafe { sys::esp_sleep_get_wakeup_cause() == sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_TIMER }
}

/// After a power-button wake: waits up to one second for the button and checks that it stays
/// pressed until [`HOLD_TO_TOGGLE`] since boot. A short touch must not wake the device.
pub fn wake_press_confirmed(boot: Instant, pressed: impl Fn() -> bool) -> bool {
    while !pressed() && boot.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
    while pressed() {
        if boot.elapsed() >= HOLD_TO_TOGGLE {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn hold_output(pin: i32, high: bool) {
    // SAFETY: GPIO calls with pin numbers that exist on the board.
    unsafe {
        sys::gpio_hold_dis(pin);
        sys::gpio_set_level(pin, u32::from(high));
        sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_OUTPUT);
        sys::gpio_set_level(pin, u32::from(high));
        sys::gpio_hold_en(pin);
    }
}

/// As [`deep_sleep`], and the timer wakes the device too, after `delay` (`enterClockDeepSleep`).
/// Without the timer, only the power button wakes.
pub fn deep_sleep_with_timer(delay: Duration) -> ! {
    let micros = u64::try_from(delay.as_micros()).unwrap_or(u64::MAX);
    // SAFETY: a sleep configuration call with a valid argument.
    let error = unsafe { sys::esp_sleep_enable_timer_wakeup(micros) };
    if error != sys::ESP_OK {
        log::error!("timer wake setup failed ({error}); sleeping until Power");
    }
    deep_sleep()
}

/// Powers the peripherals down and enters deep sleep until the power button is pressed.
///
/// The caller must have put the panel to sleep and unmounted the SD card. Restarts the chip if
/// sleep cannot be entered.
pub fn deep_sleep() -> ! {
    // SAFETY: GPIO and sleep configuration calls with valid arguments; nothing runs afterwards.
    unsafe {
        for pin in PULL_FREE_PINS {
            sys::gpio_pullup_dis(pin);
            sys::gpio_pulldown_dis(pin);
        }

        // EXT1 uses separate RTC pulls; the SDK holds them through deep sleep.
        let mut error = sys::rtc_gpio_pulldown_dis(POWER_BUTTON);
        if error == sys::ESP_OK {
            error = sys::rtc_gpio_pullup_en(POWER_BUTTON);
        }
        if error == sys::ESP_OK {
            error = sys::esp_sleep_enable_ext1_wakeup_io(
                1u64 << POWER_BUTTON,
                sys::esp_sleep_ext1_wakeup_mode_t_ESP_EXT1_WAKEUP_ANY_LOW,
            );
        }
        if error != sys::ESP_OK {
            log::error!("power wake setup failed ({error}); restarting");
            sys::esp_restart();
        }

        hold_output(TOUCH_RESET, false);
        // Touch and SD rails are active low: high switches them off.
        hold_output(TOUCH_POWER, true);
        for pin in SD_PINS {
            sys::gpio_hold_dis(pin);
            sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_INPUT);
        }
        hold_output(SD_POWER, true);
        hold_output(DISPLAY_RESET, true);
        // The latch stays asserted: deep sleep is the off state of this board.
        hold_output(POWER_LATCH, true);
        for pin in FRONT_LIGHT {
            hold_output(pin, false);
        }

        sys::gpio_deep_sleep_hold_en();
        sys::esp_deep_sleep_start();
    }
}
