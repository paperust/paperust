//! Power of X3 and X4: the power button on GPIO3 (active low) wakes the chip from deep sleep,
//! and GPIO13 is the battery latch of X4 and the SD card power of X3, both active high. Port of
//! the ESP32-C3 branch of `enterDeepSleepWithHardwareShutdown` and `prepareDeepSleepPins`.
//!
//! On battery the X4 latch goes low for sleep, which switches the board off; the power button
//! switches it on again and the chip starts cold (`ESP_RST_POWERON`), so a cold start without
//! USB counts as a power-button wake, as in C++. With external power, and for the clock's timer
//! wake, the latch stays high (`prepareSleepPins`). The clock's timer wake keeps the X3 card
//! power on GPIO13 high too, which the chip needs to start from the timer.

use std::time::{Duration, Instant};

use esp_idf_svc::sys;
use paperust_platform::Board;

use crate::C3_PINS;
use crate::esp_sys_ext::{gpio, sleep, system};

pub const POWER_BUTTON: i32 = C3_PINS.power_button as i32;
/// X4 battery latch, X3 SD card power.
pub const LATCH_OR_SD_POWER: i32 = C3_PINS.power_rail as i32;
const DISPLAY_RESET: i32 = C3_PINS.display.reset as i32;
const SD_CHIP_SELECT: i32 = C3_PINS.card.chip_select.expect("the card shares the panel's bus") as i32;
/// SD chip select, SCLK, MISO and MOSI: inputs for sleep, so the unpowered card is not fed.
const SD_PINS: &[u8] = C3_PINS.card.sleep_inputs;
/// Pins whose pulls are switched off for sleep (`disableGpioPullsForSleep`), all but Power.
const PULL_FREE_PINS: &[u8] = C3_PINS.sleep_pull_free;

/// How long the power button must be held to wake the device or to send it to sleep.
pub const HOLD_TO_TOGGLE: Duration = Duration::from_millis(400);

/// Releases the pin holds left by deep sleep. Call once GPIO13 is driven high.
pub fn release_sleep_holds() {
    gpio::release_deep_sleep_holds();
    for pin in [LATCH_OR_SD_POWER, DISPLAY_RESET] {
        gpio::release_hold(pin);
    }
}

/// True while the power button is down; for the start, before the input thread owns the pin.
pub fn button_down() -> bool {
    // Nothing else owns the pin yet.
    gpio::set_input(POWER_BUTTON);
    gpio::enable_pullup(POWER_BUTTON);
    !gpio::is_high(POWER_BUTTON)
}

/// Drives the SD card's chip select (GPIO12) high, so the card ignores the panel probe
/// (`prepareSdForDisplayProbe`); the card driver takes the pin afterwards.
pub fn deselect_card() {
    // Nothing else owns the pin yet.
    gpio::release_hold(SD_CHIP_SELECT);
    gpio::set_level(SD_CHIP_SELECT, true);
    gpio::set_output(SD_CHIP_SELECT);
    gpio::set_level(SD_CHIP_SELECT, true);
}

/// Raw wake-up cause, for the log.
pub fn wake_cause() -> u32 {
    sleep::wakeup_cause()
}

fn cold_start() -> bool {
    let (cause, reason) = (sleep::wakeup_cause(), system::reset_reason());
    cause == sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_UNDEFINED && reason == sys::esp_reset_reason_t_ESP_RST_POWERON
}

/// True if the power button started the chip: a GPIO wake from deep sleep, or a cold start
/// without external power, which on X4 is the button switching the board on (`getWakeupInfo`).
/// A restart or a reset by the USB port is not.
pub fn woke_by_power_button(external_power: bool) -> bool {
    let (cause, reason) = (sleep::wakeup_cause(), system::reset_reason());
    (cause == sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_GPIO && reason == sys::esp_reset_reason_t_ESP_RST_DEEPSLEEP)
        || (!external_power && cold_start())
}

/// A cold start with external power: USB plugged into a switched-off device starts the chip
/// without a press (`usbColdBoot`), and it goes back to sleep.
pub fn usb_cold_boot(external_power: bool) -> bool {
    external_power && cold_start()
}

/// True if the deep-sleep timer started the chip.
pub fn woke_by_timer() -> bool {
    let (cause, reason) = (sleep::wakeup_cause(), system::reset_reason());
    cause == sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_TIMER && reason == sys::esp_reset_reason_t_ESP_RST_DEEPSLEEP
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

/// Enters deep sleep until the power button is pressed; on X4 on battery the latch switches
/// the board off instead, with `external_power` it stays on.
///
/// The caller must have put the panel to sleep and unmounted the SD card. Restarts the chip if
/// sleep cannot be entered.
pub fn deep_sleep(board: Board, external_power: bool) -> ! {
    sleep(board, board.power().rail_high_in_sleep(external_power, false), false)
}

/// Enters deep sleep until the power button is pressed or `delay` passed (`enterClockDeepSleep`
/// with `prepareClockSleepPins`): GPIO13 stays high, so the board keeps power.
pub fn deep_sleep_with_timer(board: Board, delay: Duration) -> ! {
    let micros = u64::try_from(delay.as_micros()).unwrap_or(u64::MAX);
    let error = sleep::enable_timer_wakeup(micros);
    if error != sys::ESP_OK {
        log::error!("timer wake setup failed ({error}); sleeping until Power");
        // Only Power wakes: the card loses its power as at any other sleep.
        deep_sleep(board, false);
    }
    sleep(board, board.power().rail_high_in_sleep(false, true), true)
}

/// `gpio13_high`: the X4 latch or the X3 card power stays on; `clock`: a timer wake follows, for
/// which the panel stays out of reset.
fn sleep(board: Board, gpio13_high: bool, clock: bool) -> ! {
    for &pin in PULL_FREE_PINS {
        gpio::disable_pullup(i32::from(pin));
        gpio::disable_pulldown(i32::from(pin));
    }
    gpio::enable_pullup(POWER_BUTTON);
    let error = sleep::enable_gpio_wakeup(
        1u64 << POWER_BUTTON,
        sys::esp_deepsleep_gpio_wake_up_mode_t_ESP_GPIO_WAKEUP_GPIO_LOW,
    );
    if error != sys::ESP_OK {
        log::error!("power wake setup failed ({error}); restarting");
        system::restart();
    }

    // The card loses power on X3 unless the timer wakes the chip; on X4 the same low
    // releases the latch.
    for &pin in SD_PINS {
        gpio::set_input(i32::from(pin));
    }
    hold_output(LATCH_OR_SD_POWER, gpio13_high);
    if board.power().panel_reset_held_in_sleep || clock {
        hold_output(DISPLAY_RESET, true);
    }

    gpio::hold_in_deep_sleep();
    sleep::deep_sleep_start()
}

fn hold_output(pin: i32, high: bool) {
    gpio::release_hold(pin);
    gpio::set_level(pin, high);
    gpio::set_output(pin);
    gpio::set_level(pin, high);
    gpio::hold(pin);
}
