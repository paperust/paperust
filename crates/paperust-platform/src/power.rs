//! The power policy of a board, part of its [`crate::board::Descriptor`]: where the battery
//! reading comes from, what counts as external power, and the levels kept through deep sleep.
//! Ported from `UsbPolicy.h` and the GPIO13 levels of `PowerPolicy.cpp` of the C++ firmware,
//! with their tests.

use crate::board::Gpio;

/// Where the battery reading comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatterySource {
    /// The CW2017 gauge on the I2C bus ([`crate::battery::Cw2017Monitor`]).
    Cw2017,
    /// The BQ27220 gauge on the I2C bus ([`crate::battery::GaugeMonitor`]), loaded with the
    /// design capacity of the cell.
    Bq27220 { design_capacity_mah: u16 },
    /// The battery voltage on an ADC pin behind a halving divider
    /// ([`crate::battery_estimate::AdcBattery`]).
    Adc { pin: Gpio },
}

/// The board's own sign of external power; a computer on the USB port counts on every board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalSign {
    /// The charger's charge status on a pin, high while it charges (X4 Pro).
    ChargeStatusPin(Gpio),
    /// USB detected on a pin, high with power (X4).
    DetectPin(Gpio),
    /// The gauge reports a charge current (X3); a charger that stopped at a full battery does
    /// not count.
    GaugeCharging,
}

/// What [`crate::board::Pins::power_rail`] holds through deep sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepRail {
    /// A power latch kept high: deep sleep is the off state of the board (X4 Pro).
    Latch,
    /// A battery latch whose low switches the board off: high only with external power and for
    /// a timer wake, as the board would lose power otherwise (X4).
    SwitchOffLatch,
    /// The card power: high only for a timer wake, which needs it to start the chip (X3).
    CardPower,
}

/// How a board is powered and sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerPolicy {
    pub battery: BatterySource,
    pub external: ExternalSign,
    pub sleep_rail: SleepRail,
    /// The panel's reset line is held high through every deep sleep; on the other boards only
    /// for a timer wake, for which the panel stays out of reset.
    pub panel_reset_held_in_sleep: bool,
    /// A full battery counts as external power too, where nothing tells a charger that stopped
    /// at a full battery from none (X4 Pro).
    pub full_battery: Option<FullBattery>,
}

/// The charge from which a battery counts as kept full by a charger: [`Self::show_from`] to show
/// the clock on external power, down to [`Self::keep_down_to`] to keep it, below which a
/// connected charger starts again. A clock left on an unplugged full battery stays until then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullBattery {
    pub show_from: u16,
    pub keep_down_to: u16,
}

/// The signs of external power a board has (`UsbPolicy::Inputs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerSigns {
    /// The sign pin high: USB detected (X4), or the charger charging.
    pub detect_pin_high: bool,
    /// X3: the gauge reports a charge current.
    pub gauge_charging: Option<bool>,
    /// A computer on the USB Serial/JTAG port.
    pub usb_host: bool,
}

impl PowerPolicy {
    /// External power (`UsbPolicy::evaluate`): the board's sign, or a computer on the USB port.
    pub const fn external_power(&self, signs: PowerSigns) -> bool {
        let board_sign = match self.external {
            ExternalSign::GaugeCharging => matches!(signs.gauge_charging, Some(true)),
            ExternalSign::DetectPin(_) | ExternalSign::ChargeStatusPin(_) => signs.detect_pin_high,
        };
        board_sign || signs.usb_host
    }

    /// External power with the battery's charge: the signs, or a battery the policy counts as
    /// kept full (`battery` in percent, if known; `clock_shown`: the clock is on the screen,
    /// which keeps it down to the lower threshold).
    pub const fn external_power_or_full(&self, signs: PowerSigns, battery: Option<u16>, clock_shown: bool) -> bool {
        let full = match (self.full_battery, battery) {
            (Some(full), Some(percent)) => percent >= if clock_shown { full.keep_down_to } else { full.show_from },
            _ => false,
        };
        self.external_power(signs) || full
    }

    /// The level the power rail holds through deep sleep (`prepareSleepPins`).
    pub const fn rail_high_in_sleep(&self, external_power: bool, timer_wake: bool) -> bool {
        match self.sleep_rail {
            SleepRail::Latch => true,
            SleepRail::SwitchOffLatch => external_power || timer_wake,
            SleepRail::CardPower => timer_wake,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Board;

    #[test]
    fn external_power_as_in_cpp() {
        let (x3, x4) = (Board::X3.power(), Board::X4.power());
        let host = PowerSigns { usb_host: true, ..PowerSigns::default() };
        let pin = PowerSigns { detect_pin_high: true, ..PowerSigns::default() };
        let charging = PowerSigns { gauge_charging: Some(true), ..PowerSigns::default() };
        assert!(x3.external_power(host) && x4.external_power(host));
        assert!(x4.external_power(pin) && !x3.external_power(pin), "X3 has no detect pin");
        assert!(x3.external_power(charging) && !x4.external_power(charging), "X4 has no gauge");
        assert!(!x3.external_power(PowerSigns { gauge_charging: Some(false), ..PowerSigns::default() }));
        assert!(!x4.external_power(PowerSigns::default()));
    }

    /// The X4 Pro counted a full battery as external power in its firmware's `clock.rs` before
    /// the policy held the rule: from 99 % to show the clock, down to 95 % to keep it.
    #[test]
    fn a_full_battery_counts_on_the_x4_pro_only() {
        let pro = Board::X4Pro.power();
        let none = PowerSigns::default();
        assert!(!pro.external_power_or_full(none, None, false));
        assert!(!pro.external_power_or_full(none, Some(98), false));
        assert!(pro.external_power_or_full(none, Some(99), false));
        assert!(!pro.external_power_or_full(none, Some(95), false), "not enough to show the clock");
        assert!(pro.external_power_or_full(none, Some(95), true), "enough to keep it");
        assert!(!pro.external_power_or_full(none, Some(94), true));
        let charging = PowerSigns { detect_pin_high: true, ..PowerSigns::default() };
        assert!(pro.external_power_or_full(charging, Some(10), false));
        assert!(pro.external_power_or_full(PowerSigns { usb_host: true, ..none }, None, false));
        for board in [Board::X3, Board::X4] {
            assert!(!board.power().external_power_or_full(none, Some(100), true), "{board:?}");
        }
    }

    #[test]
    fn gpio13_as_in_cpp() {
        let (x3, x4) = (Board::X3.power(), Board::X4.power());
        assert!(!x4.rail_high_in_sleep(false, false), "on battery the latch switches X4 off");
        assert!(x4.rail_high_in_sleep(true, false), "external power keeps the latch");
        assert!(x4.rail_high_in_sleep(false, true));
        assert!(!x3.rail_high_in_sleep(true, false), "the X3 card loses power");
        assert!(x3.rail_high_in_sleep(false, true), "the timer wake needs it high");
    }

    /// The X4 Pro keeps its latch asserted and the panel out of reset through every sleep, as
    /// its firmware did before the policy was data; the C3 boards hold the panel reset on X3,
    /// and on X4 only for the clock's timer wake.
    #[test]
    fn sleep_levels_of_each_board() {
        let pro = Board::X4Pro.power();
        for (external, timer) in [(false, false), (true, false), (false, true), (true, true)] {
            assert!(pro.rail_high_in_sleep(external, timer));
        }
        assert!(pro.panel_reset_held_in_sleep);
        assert!(Board::X3.power().panel_reset_held_in_sleep);
        assert!(!Board::X4.power().panel_reset_held_in_sleep);
    }
}
