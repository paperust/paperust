//! Supported boards, described as data (architecture review P6).
//!
//! A [`Descriptor`] holds what differs between the boards: the chip, the panel, the
//! capabilities, the pins the firmware drives by number, the power policy and the memory
//! profile. The firmware, the simulator and the application read these values instead of
//! asking which board they run on, so a new board is a new descriptor (and a panel driver, if
//! its panel is new).
//!
//! One firmware image serves each chip family ([`Chip`]). The ESP32-C3 image tells the X3 from
//! the X4 at start ([`crate::xteink_c3::choose_board`]) and then reads that board's descriptor.
//! The ESP32-S3 image serves the one S3 board there is, the X4 Pro, and takes it from
//! [`Chip::only_board`] when it is built: a second S3 board makes that a build error of the S3
//! image, the point where it needs a choice at start as the C3 image has.

use crate::Profile;
use crate::power::{BatterySource, ExternalSign, FullBattery, PowerPolicy, SleepRail};

/// Boards Paperust runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Board {
    /// Xteink X4 Pro: ESP32-S3, 800x480, touch, front light.
    X4Pro,
    /// Xteink X4: ESP32-C3, 800x480.
    X4,
    /// Xteink X3: ESP32-C3, 792x528.
    X3,
}

/// The chip families, one firmware image each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Chip {
    /// ESP32-S3 with 8 MB of PSRAM.
    Esp32S3,
    /// ESP32-C3 without PSRAM.
    Esp32C3,
}

impl Chip {
    /// The boards one image for this chip serves.
    pub const fn boards(self) -> &'static [Board] {
        match self {
            Chip::Esp32S3 => &[Board::X4Pro],
            Chip::Esp32C3 => &[Board::X4, Board::X3],
        }
    }

    /// The board of a chip that only one board uses, for an image that needs no choice at
    /// start. Evaluated in a `const`, a chip with more boards fails the build.
    pub const fn only_board(self) -> Board {
        match self.boards() {
            [board] => *board,
            _ => panic!("more than one board uses this chip: the image must find its board at start"),
        }
    }
}

/// What a board is: everything the code needs to know of it, as values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Descriptor {
    /// The name on the command line and in the footer.
    pub name: &'static str,
    pub chip: Chip,
    /// Compatibility class of the application image: Paperust names it in its descriptor as
    /// `paperust-<tag>`, and PapyriX in the tag `PAPYRIX-BOARD-V1:<tag>;`, which Paperust images
    /// carry too so that the PapyriX updater installs them. The same for every board of a chip.
    pub firmware_tag: &'static str,
    /// Panel size in its native landscape orientation, in pixels.
    pub panel_size: (u16, u16),
    /// A touch screen (GT911).
    pub touch: bool,
    /// The row of buttons below the screen: Back, Confirm, Left and Right (the X3 and the X4;
    /// the X4 Pro has a touch Back key there).
    pub button_row: bool,
    /// A front light (`hasFrontLight` of the C++ profile).
    pub front_light: bool,
    /// The real-time clock that keeps time while the device is off, if any.
    pub rtc: Option<Rtc>,
    /// The memory profile, which sets the [`crate::Limits`].
    pub profile: Profile,
    pub pins: Pins,
    pub power: PowerPolicy,
}

/// The real-time clocks of the boards (drivers in paperust-drivers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rtc {
    Bm8563,
    Ds3231,
}

/// A GPIO number of a board. Only the descriptors below make them, so code that drives a pin by
/// number drives one a board names: never a line of the flash or the PSRAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Gpio(u8);

impl Gpio {
    pub const fn number(self) -> u8 {
        self.0
    }
}

/// The GPIOs the firmware drives by number: the panel probe, the power button, the rails and
/// the levels kept through deep sleep. The pins a driver takes as a typed peripheral (the
/// SDMMC or SPI card bus, the button inputs, the LEDC outputs, the ADC) are named in the
/// firmware's `main` of the chip family and must match these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pins {
    pub display: DisplayPins,
    /// The power button, active low; it wakes the chip from deep sleep.
    pub power_button: Gpio,
    /// Driven high first thing at start: the power latch, without which the board loses power
    /// on battery (X4 Pro, X4), or the card power (X3). [`SleepRail`] says what it holds in
    /// sleep.
    pub power_rail: Gpio,
    pub card: CardPins,
    /// The I2C bus of the board's chips (touch, gauge, clock), if it has one.
    pub i2c: Option<I2cPins>,
    pub touch: Option<TouchPins>,
    /// The cool and the warm LED strings of the front light.
    pub front_light: Option<[Gpio; 2]>,
    /// Pins whose pulls are switched off for deep sleep (`disableGpioPullsForSleep`).
    pub sleep_pull_free: &'static [Gpio],
}

/// The panel's lines, as the probe of paperust-epd drives them before any driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayPins {
    pub sclk: Gpio,
    /// MOSI, the probe's SDA.
    pub mosi: Gpio,
    /// MISO, when the panel shares its bus with the card.
    pub miso: Option<Gpio>,
    pub cs: Gpio,
    pub dc: Gpio,
    pub reset: Gpio,
    pub busy: Gpio,
}

/// The SD card's lines the firmware drives by number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPins {
    /// The card's power rail, active low, when it has its own.
    pub power: Option<Gpio>,
    /// The card's chip select on a bus shared with the panel, held high while the panel is
    /// probed.
    pub chip_select: Option<Gpio>,
    /// The lines made inputs for deep sleep, so that an unpowered card is not fed.
    pub sleep_inputs: &'static [Gpio],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I2cPins {
    pub sda: Gpio,
    pub scl: Gpio,
}

/// The GT911's lines: its rail (active low), its reset, and its interrupt line, whose level
/// during reset selects its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPins {
    pub power: Gpio,
    pub reset: Gpio,
    pub interrupt: Gpio,
}

/// The pins of X4 Pro whose pulls are off in sleep: all button and rail pins but Power.
const S3_PULL_FREE: [Gpio; 13] = [
    Gpio(0),
    Gpio(1),
    Gpio(2),
    Gpio(4),
    Gpio(5),
    Gpio(6),
    Gpio(7),
    Gpio(8),
    Gpio(9),
    Gpio(10),
    Gpio(13),
    Gpio(20),
    Gpio(21),
];
/// The same on X3 and X4.
const C3_PULL_FREE: [Gpio; 13] = [
    Gpio(0),
    Gpio(1),
    Gpio(2),
    Gpio(4),
    Gpio(5),
    Gpio(6),
    Gpio(7),
    Gpio(8),
    Gpio(9),
    Gpio(10),
    Gpio(13),
    Gpio(20),
    Gpio(21),
];
/// The display pins of X3 and X4 (`DisplayConfig` of both C++ profiles); the panel shares its
/// SPI bus with the card.
const C3_DISPLAY: DisplayPins = DisplayPins {
    sclk: Gpio(8),
    mosi: Gpio(10),
    miso: Some(Gpio(7)),
    cs: Gpio(21),
    dc: Gpio(4),
    reset: Gpio(5),
    busy: Gpio(6),
};
/// The card of X3 and X4: chip select GPIO12 on the panel's bus (SCLK 8, MISO 7, MOSI 10).
const C3_CARD: CardPins =
    CardPins { power: None, chip_select: Some(Gpio(12)), sleep_inputs: &[Gpio(12), Gpio(8), Gpio(7), Gpio(10)] };
/// The power button of every board, GPIO3.
const POWER_BUTTON: Gpio = Gpio(3);
/// GPIO13 on X3 and X4: the battery latch of X4, the SD card power of X3.
const C3_RAIL: Gpio = Gpio(13);

const X4PRO: Descriptor = Descriptor {
    name: "x4pro",
    chip: Chip::Esp32S3,
    firmware_tag: "x4pro",
    panel_size: (800, 480),
    touch: true,
    button_row: false,
    front_light: true,
    rtc: Some(Rtc::Bm8563),
    profile: Profile::Full,
    pins: Pins {
        display: DisplayPins {
            sclk: Gpio(12),
            mosi: Gpio(11),
            miso: None,
            cs: Gpio(13),
            dc: Gpio(18),
            reset: Gpio(14),
            busy: Gpio(6),
        },
        power_button: POWER_BUTTON,
        power_rail: Gpio(1),
        // SDMMC slot 1 in 1-bit mode: CLK 41, CMD 42, D0 40.
        card: CardPins { power: Some(Gpio(5)), chip_select: None, sleep_inputs: &[Gpio(41), Gpio(42), Gpio(40)] },
        i2c: Some(I2cPins { sda: Gpio(39), scl: Gpio(38) }),
        touch: Some(TouchPins { power: Gpio(2), reset: Gpio(4), interrupt: Gpio(10) }),
        front_light: Some([Gpio(8), Gpio(9)]),
        sleep_pull_free: &S3_PULL_FREE,
    },
    power: PowerPolicy {
        battery: BatterySource::Cw2017,
        external: ExternalSign::ChargeStatusPin(Gpio(21)),
        sleep_rail: SleepRail::Latch,
        panel_reset_held_in_sleep: true,
        full_battery: Some(FullBattery { show_from: 99, keep_down_to: 95 }),
    },
};

const X4: Descriptor = Descriptor {
    name: "x4",
    chip: Chip::Esp32C3,
    firmware_tag: "xteink_c3",
    panel_size: (800, 480),
    touch: false,
    button_row: true,
    front_light: false,
    rtc: None,
    profile: Profile::Lite,
    pins: Pins {
        display: C3_DISPLAY,
        power_button: POWER_BUTTON,
        power_rail: C3_RAIL,
        card: C3_CARD,
        // GPIO20 and GPIO0, the I2C bus of X3, are the USB detection and the battery ADC here.
        i2c: None,
        touch: None,
        front_light: None,
        sleep_pull_free: &C3_PULL_FREE,
    },
    power: PowerPolicy {
        battery: BatterySource::Adc { pin: Gpio(0) },
        external: ExternalSign::DetectPin(Gpio(20)),
        sleep_rail: SleepRail::SwitchOffLatch,
        panel_reset_held_in_sleep: false,
        full_battery: None,
    },
};

const X3: Descriptor = Descriptor {
    name: "x3",
    chip: Chip::Esp32C3,
    firmware_tag: "xteink_c3",
    panel_size: (792, 528),
    touch: false,
    button_row: true,
    front_light: false,
    rtc: Some(Rtc::Ds3231),
    profile: Profile::Lite,
    pins: Pins {
        display: C3_DISPLAY,
        power_button: POWER_BUTTON,
        power_rail: C3_RAIL,
        card: C3_CARD,
        // The gauge, the clock and the motion sensor (`i2cHz` 400 kHz of the profile).
        i2c: Some(I2cPins { sda: Gpio(20), scl: Gpio(0) }),
        touch: None,
        front_light: None,
        sleep_pull_free: &C3_PULL_FREE,
    },
    power: PowerPolicy {
        // `designCapacityMah` of the X3 profile, loaded into the gauge.
        battery: BatterySource::Bq27220 { design_capacity_mah: 650 },
        external: ExternalSign::GaugeCharging,
        sleep_rail: SleepRail::CardPower,
        panel_reset_held_in_sleep: true,
        full_battery: None,
    },
};

impl Board {
    pub const ALL: [Board; 3] = [Board::X4Pro, Board::X4, Board::X3];

    /// What the board is.
    pub const fn descriptor(self) -> &'static Descriptor {
        match self {
            Board::X4Pro => &X4PRO,
            Board::X4 => &X4,
            Board::X3 => &X3,
        }
    }

    pub const fn chip(self) -> Chip {
        self.descriptor().chip
    }

    /// The pins the firmware drives by number.
    pub const fn pins(self) -> &'static Pins {
        &self.descriptor().pins
    }

    /// The power policy: battery, external power and the levels kept through sleep.
    pub const fn power(self) -> &'static PowerPolicy {
        &self.descriptor().power
    }

    /// The board has a touch screen.
    pub const fn has_touch(self) -> bool {
        self.descriptor().touch
    }

    /// The board has the row of buttons below the screen: Back, Confirm, Left and Right.
    pub const fn has_button_row(self) -> bool {
        self.descriptor().button_row
    }

    /// The board has a front light (`hasFrontLight` of the C++ profile).
    pub const fn has_front_light(self) -> bool {
        self.descriptor().front_light
    }

    /// The memory profile of the board: [`Profile::Lite`] on the ESP32-C3 boards, without
    /// PSRAM.
    pub const fn profile(self) -> Profile {
        self.descriptor().profile
    }

    /// Name used on the command line and in the firmware board tag.
    pub const fn name(self) -> &'static str {
        self.descriptor().name
    }

    pub fn from_name(name: &str) -> Option<Board> {
        Board::ALL.into_iter().find(|b| b.name() == name)
    }

    /// Panel size in its native landscape orientation, in pixels.
    pub const fn panel_size(self) -> (u16, u16) {
        self.descriptor().panel_size
    }

    /// Compatibility class of the application image (see [`Descriptor::firmware_tag`]).
    pub const fn firmware_tag(self) -> &'static str {
        self.descriptor().firmware_tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for board in Board::ALL {
            assert_eq!(Board::from_name(board.name()), Some(board));
        }
        assert_eq!(Board::from_name("sticky"), None);
    }

    #[test]
    fn c3_boards_share_one_image() {
        assert_eq!(Board::X3.firmware_tag(), Board::X4.firmware_tag());
        assert_ne!(Board::X4Pro.firmware_tag(), Board::X4.firmware_tag());
    }

    /// One image per chip: the boards of a chip are those whose descriptor names it, and they
    /// share the firmware tag. The S3 image needs no choice at start.
    #[test]
    fn one_image_per_chip() {
        for chip in [Chip::Esp32S3, Chip::Esp32C3] {
            let boards: Vec<Board> = Board::ALL.into_iter().filter(|board| board.chip() == chip).collect();
            assert_eq!(chip.boards(), boards.as_slice());
            assert!(boards.iter().all(|board| board.firmware_tag() == boards[0].firmware_tag()));
        }
        assert_eq!(Chip::Esp32S3.only_board(), Board::X4Pro);
        assert!(std::panic::catch_unwind(|| Chip::Esp32C3.only_board()).is_err());
    }

    /// The C3 image drives the panel probe, the power button, GPIO13, the card and the sleep
    /// pulls before it knows the board, so these are the same on X3 and X4.
    #[test]
    fn c3_boards_share_the_pins_used_before_the_choice() {
        let (x3, x4) = (Board::X3.pins(), Board::X4.pins());
        assert_eq!(x3.display, x4.display);
        assert_eq!(x3.power_button, x4.power_button);
        assert_eq!(x3.power_rail, x4.power_rail);
        assert_eq!(x3.card, x4.card);
        assert_eq!(x3.sleep_pull_free, x4.sleep_pull_free);
        // The probe of the X3 parts runs on the X4's detect and battery pins.
        let i2c = x3.i2c.unwrap();
        assert_eq!(
            Some(i2c.sda),
            match Board::X4.power().external {
                ExternalSign::DetectPin(pin) => Some(pin),
                _ => None,
            }
        );
        assert_eq!(Board::X4.power().battery, BatterySource::Adc { pin: i2c.scl });
    }

    /// The values the firmware had as constants before the descriptors (P6), frozen.
    #[test]
    fn the_descriptors_hold_the_values_of_before() {
        let pro = Board::X4Pro.descriptor();
        assert_eq!(
            pro.pins.display,
            DisplayPins {
                sclk: Gpio(12),
                mosi: Gpio(11),
                miso: None,
                cs: Gpio(13),
                dc: Gpio(18),
                reset: Gpio(14),
                busy: Gpio(6)
            }
        );
        assert_eq!((pro.pins.power_button, pro.pins.power_rail), (Gpio(3), Gpio(1)));
        assert_eq!(
            pro.pins.card,
            CardPins { power: Some(Gpio(5)), chip_select: None, sleep_inputs: &[Gpio(41), Gpio(42), Gpio(40)] }
        );
        assert_eq!(pro.pins.i2c, Some(I2cPins { sda: Gpio(39), scl: Gpio(38) }));
        assert_eq!(pro.pins.touch, Some(TouchPins { power: Gpio(2), reset: Gpio(4), interrupt: Gpio(10) }));
        assert_eq!(pro.pins.front_light, Some([Gpio(8), Gpio(9)]));
        assert_eq!(
            pro.pins.sleep_pull_free,
            &[
                Gpio(0),
                Gpio(1),
                Gpio(2),
                Gpio(4),
                Gpio(5),
                Gpio(6),
                Gpio(7),
                Gpio(8),
                Gpio(9),
                Gpio(10),
                Gpio(13),
                Gpio(20),
                Gpio(21)
            ]
        );
        assert_eq!((pro.panel_size, pro.touch, pro.front_light, pro.rtc), ((800, 480), true, true, Some(Rtc::Bm8563)));

        for board in [Board::X4, Board::X3] {
            let pins = board.pins();
            assert_eq!(
                pins.display,
                DisplayPins {
                    sclk: Gpio(8),
                    mosi: Gpio(10),
                    miso: Some(Gpio(7)),
                    cs: Gpio(21),
                    dc: Gpio(4),
                    reset: Gpio(5),
                    busy: Gpio(6)
                }
            );
            assert_eq!((pins.power_button, pins.power_rail), (Gpio(3), Gpio(13)));
            assert_eq!(
                pins.card,
                CardPins {
                    power: None,
                    chip_select: Some(Gpio(12)),
                    sleep_inputs: &[Gpio(12), Gpio(8), Gpio(7), Gpio(10)]
                }
            );
            assert_eq!(
                pins.sleep_pull_free,
                &[
                    Gpio(0),
                    Gpio(1),
                    Gpio(2),
                    Gpio(4),
                    Gpio(5),
                    Gpio(6),
                    Gpio(7),
                    Gpio(8),
                    Gpio(9),
                    Gpio(10),
                    Gpio(13),
                    Gpio(20),
                    Gpio(21)
                ]
            );
            assert!(!board.has_touch() && !board.has_front_light() && pins.touch.is_none());
        }
        assert_eq!(Board::X4.panel_size(), (800, 480));
        assert_eq!(Board::X3.panel_size(), (792, 528));
        assert_eq!(Board::X3.pins().i2c, Some(I2cPins { sda: Gpio(20), scl: Gpio(0) }));
        assert_eq!(Board::X3.power().battery, BatterySource::Bq27220 { design_capacity_mah: 650 });
        assert_eq!((Board::X4.descriptor().rtc, Board::X3.descriptor().rtc), (None, Some(Rtc::Ds3231)));
    }
}
