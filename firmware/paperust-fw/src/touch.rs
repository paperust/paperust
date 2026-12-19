//! GT911 touch controller of Xteink X4 Pro on I2C.
//!
//! Port of `enableTouch` and `TouchBackend::beginGt911` of the C++ firmware. The power rail and
//! the reset pin are also handled by `power::deep_sleep`, which switches the controller off.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use esp_idf_svc::hal::i2c::I2cDriver;
use paperust_drivers::gt911::{self, Gt911};
use paperust_platform::board::TouchPins;

use crate::esp_sys_ext::gpio;
use crate::i2c::SharedI2c;

/// The controller's pins in the board's descriptor.
const PINS: TouchPins = crate::BOARD.pins().touch.expect("the X4 Pro has a touch screen");
/// Rail of the controller, active low.
const POWER: i32 = PINS.power as i32;
const RESET: i32 = PINS.reset as i32;
/// Interrupt line; its level during reset selects the I2C address (`gt911::ADDRESSES`).
const INTERRUPT: i32 = PINS.interrupt as i32;
const TIMEOUT_MS: u64 = 10;

fn output(pin: i32, high: bool) {
    gpio::set_level(pin, high);
    gpio::set_output(pin);
    gpio::set_level(pin, high);
}

fn pause(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

/// Resets the controller with the interrupt line at a level, which selects its address.
fn reset(interrupt_high: bool) {
    output(RESET, false);
    output(INTERRUPT, interrupt_high);
    pause(10);
    output(RESET, true);
    pause(10);
    output(INTERRUPT, interrupt_high);
    pause(50);
    gpio::set_input(INTERRUPT);
    pause(50);
}

/// Powers the controller up and finds it on the bus, which it shares with the battery gauge.
/// `None` if it does not answer.
pub fn start(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Option<Gt911<SharedI2c<'_>>> {
    for pin in [POWER, RESET, INTERRUPT] {
        gpio::release_hold(pin);
        gpio::reset(pin);
    }
    output(POWER, false);
    pause(50);
    reset(false);

    let bus = SharedI2c::new(i2c, TIMEOUT_MS);
    let probe = || {
        gt911::ADDRESSES.into_iter().find_map(|address| {
            let mut controller = Gt911::new(bus.clone(), address);
            let id = controller.product_id().ok()?;
            log::info!("touch: GT{} at {address:#04x}", String::from_utf8_lossy(&id).trim_end_matches('\0'));
            Some(controller)
        })
    };
    // Some controllers only answer at the other address.
    let controller = probe().or_else(|| {
        reset(true);
        probe()
    });
    if controller.is_none() {
        log::warn!("touch: no controller answers; the touch screen is off");
        output(RESET, false);
        output(POWER, true);
    }
    controller
}
