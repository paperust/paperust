//! GT911 touch controller of Xteink X4 Pro on I2C.
//!
//! Port of `enableTouch` and `TouchBackend::beginGt911` of the C++ firmware. The power rail and
//! the reset pin are also handled by `power::deep_sleep`, which switches the controller off.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use esp_idf_svc::hal::delay::TickType;
use esp_idf_svc::hal::i2c::I2cDriver;
use esp_idf_svc::sys;
use paperust_platform::touch::{Gt911, RegisterBus};

/// Rail of the controller, active low.
const POWER: i32 = 2;
const RESET: i32 = 4;
/// Interrupt line; its level during reset selects the I2C address.
const INTERRUPT: i32 = 10;
/// The address with the interrupt line low during reset, and the one with it high.
const ADDRESSES: [u8; 2] = [0x5D, 0x14];
/// Product identifier: four ASCII characters, "911" and a zero for GT911.
const PRODUCT_ID: u16 = 0x8140;
const TIMEOUT_MS: u64 = 10;

pub struct I2cBus<'d> {
    /// Shared with the battery gauge.
    i2c: Arc<Mutex<I2cDriver<'d>>>,
    address: u8,
}

impl RegisterBus for I2cBus<'_> {
    fn read(&mut self, register: u16, data: &mut [u8]) -> bool {
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write_read(self.address, &register.to_be_bytes(), data, timeout).is_ok()
    }

    fn write(&mut self, register: u16, data: &[u8]) -> bool {
        // Register number and data go in one transfer; frames here are a few bytes.
        let mut frame = [0u8; 8];
        let Some(payload) = frame.get_mut(2..2 + data.len()) else { return false };
        payload.copy_from_slice(data);
        frame[..2].copy_from_slice(&register.to_be_bytes());
        let Ok(mut i2c) = self.i2c.lock() else { return false };
        let timeout = TickType::new_millis(TIMEOUT_MS).ticks();
        i2c.write(self.address, &frame[..2 + data.len()], timeout).is_ok()
    }
}

fn output(pin: i32, high: bool) {
    // SAFETY: GPIO calls with pin numbers that exist on the board.
    unsafe {
        sys::gpio_set_level(pin, u32::from(high));
        sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_OUTPUT);
        sys::gpio_set_level(pin, u32::from(high));
    }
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
    // SAFETY: GPIO call with a pin number that exists on the board.
    unsafe { sys::gpio_set_direction(INTERRUPT, sys::gpio_mode_t_GPIO_MODE_INPUT) };
    pause(50);
}

/// Powers the controller up and finds it on the bus. `None` if it does not answer.
pub fn start(i2c: Arc<Mutex<I2cDriver<'_>>>) -> Option<Gt911<I2cBus<'_>>> {
    // SAFETY: GPIO calls with pin numbers that exist on the board.
    unsafe {
        for pin in [POWER, RESET, INTERRUPT] {
            sys::gpio_hold_dis(pin);
            sys::gpio_reset_pin(pin);
        }
    }
    output(POWER, false);
    pause(50);
    reset(false);

    let mut bus = I2cBus { i2c, address: ADDRESSES[0] };
    let probe = |bus: &mut I2cBus| {
        ADDRESSES.into_iter().any(|address| {
            bus.address = address;
            let mut id = [0u8; 4];
            let found = bus.read(PRODUCT_ID, &mut id);
            if found {
                log::info!("touch: GT{} at {address:#04x}", String::from_utf8_lossy(&id).trim_end_matches('\0'));
            }
            found
        })
    };
    if !probe(&mut bus) {
        // Some controllers only answer at the other address.
        reset(true);
        if !probe(&mut bus) {
            log::warn!("touch: no controller answers; the touch screen is off");
            output(RESET, false);
            output(POWER, true);
            return None;
        }
    }
    Some(Gt911::new(bus))
}
