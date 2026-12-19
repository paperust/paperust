//! Raw GPIO access for the panel probe. The probe runs before the SPI driver takes the pins.

use std::time::Duration;

use crate::esp_sys_ext::{gpio, system};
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
        // Nothing else owns these pins yet.
        for pin in [pins.sclk, pins.sda, pins.cs, pins.dc, pins.reset, pins.busy] {
            gpio::release_hold(pin);
            gpio::reset(pin);
            gpio::set_pull(pin, false);
        }
        Self { pins }
    }

    fn output(pin: i32, high: bool) {
        gpio::set_level(pin, high);
        gpio::set_output(pin);
    }

    fn input(pin: i32, pull_up: bool) {
        gpio::set_input(pin);
        gpio::set_pull(pin, pull_up);
    }

    fn level(pin: i32, high: bool) {
        gpio::set_level(pin, high);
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
        gpio::set_pull(self.pins.sda, false);
        gpio::set_output(self.pins.sda);
    }

    fn sda_input_pullup(&mut self) {
        Self::input(self.pins.sda, true);
    }

    fn set_sda(&mut self, high: bool) {
        Self::level(self.pins.sda, high);
    }

    fn read_sda(&mut self) -> bool {
        gpio::is_high(self.pins.sda)
    }

    fn delay_us(&mut self, microseconds: u32) {
        system::delay_us(microseconds);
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
