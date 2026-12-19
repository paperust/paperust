//! Raw GPIO access for the panel probe. The probe runs before the SPI driver takes the pins.

use std::time::Duration;

use esp_idf_svc::sys;
use paperust_epd::probe::ProbeIo;
use paperust_platform::board::DisplayPins;

/// Display pin numbers.
#[derive(Debug, Clone, Copy)]
pub struct ProbePins {
    pub sclk: i32,
    pub sda: i32,
    pub cs: i32,
    pub dc: i32,
    pub reset: i32,
    pub busy: i32,
}

impl ProbePins {
    /// The probe's pins from a board's display pins; MOSI is the probe's SDA.
    pub const fn of(pins: &DisplayPins) -> Self {
        Self {
            sclk: pins.sclk as i32,
            sda: pins.mosi as i32,
            cs: pins.cs as i32,
            dc: pins.dc as i32,
            reset: pins.reset as i32,
            busy: pins.busy as i32,
        }
    }
}

pub struct GpioProbeIo {
    pins: ProbePins,
}

impl GpioProbeIo {
    pub fn new(pins: ProbePins) -> Self {
        // SAFETY: GPIO configuration calls with pin numbers that exist on the board. Nothing else
        // owns these pins yet.
        unsafe {
            for pin in [pins.sclk, pins.sda, pins.cs, pins.dc, pins.reset, pins.busy] {
                sys::gpio_hold_dis(pin);
                sys::gpio_reset_pin(pin);
                sys::gpio_set_pull_mode(pin, sys::gpio_pull_mode_t_GPIO_FLOATING);
            }
        }
        Self { pins }
    }

    fn output(pin: i32, high: bool) {
        // SAFETY: see `new`.
        unsafe {
            sys::gpio_set_level(pin, u32::from(high));
            sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_OUTPUT);
        }
    }

    fn input(pin: i32, pull_up: bool) {
        let pull = if pull_up { sys::gpio_pull_mode_t_GPIO_PULLUP_ONLY } else { sys::gpio_pull_mode_t_GPIO_FLOATING };
        // SAFETY: see `new`.
        unsafe {
            sys::gpio_set_direction(pin, sys::gpio_mode_t_GPIO_MODE_INPUT);
            sys::gpio_set_pull_mode(pin, pull);
        }
    }

    fn level(pin: i32, high: bool) {
        // SAFETY: see `new`.
        unsafe {
            sys::gpio_set_level(pin, u32::from(high));
        }
    }
}

impl ProbeIo for GpioProbeIo {
    fn configure(&mut self) {
        Self::output(self.pins.cs, true);
        Self::output(self.pins.sclk, false);
        Self::output(self.pins.dc, false);
        self.sda_output();
        Self::input(self.pins.busy, false);
    }

    fn set_cs(&mut self, high: bool) {
        Self::level(self.pins.cs, high);
    }

    fn set_sclk(&mut self, high: bool) {
        Self::level(self.pins.sclk, high);
    }

    fn set_dc(&mut self, high: bool) {
        Self::level(self.pins.dc, high);
    }

    fn set_reset(&mut self, high: bool) {
        Self::output(self.pins.reset, high);
    }

    fn sda_output(&mut self) {
        // SAFETY: see `new`.
        unsafe {
            sys::gpio_set_pull_mode(self.pins.sda, sys::gpio_pull_mode_t_GPIO_FLOATING);
            sys::gpio_set_direction(self.pins.sda, sys::gpio_mode_t_GPIO_MODE_OUTPUT);
        }
    }

    fn sda_input_pullup(&mut self) {
        Self::input(self.pins.sda, true);
    }

    fn set_sda(&mut self, high: bool) {
        Self::level(self.pins.sda, high);
    }

    fn read_sda(&mut self) -> bool {
        // SAFETY: see `new`.
        unsafe { sys::gpio_get_level(self.pins.sda) != 0 }
    }

    fn delay_us(&mut self, microseconds: u32) {
        // SAFETY: busy-wait in ROM code.
        unsafe { sys::esp_rom_delay_us(microseconds) }
    }

    fn delay_ms(&mut self, milliseconds: u32) {
        std::thread::sleep(Duration::from_millis(u64::from(milliseconds)));
    }

    fn release(&mut self) {
        for pin in [self.pins.sclk, self.pins.sda, self.pins.dc, self.pins.reset, self.pins.busy] {
            Self::input(pin, false);
        }
        Self::input(self.pins.cs, true);
    }
}
