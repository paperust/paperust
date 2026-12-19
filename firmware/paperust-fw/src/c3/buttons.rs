//! The buttons of X3 and X4: Back, Confirm, Left and Right on the resistor ladder of GPIO1, Up
//! and Down on that of GPIO2, Power on GPIO3 (active low). Port of `InputManager::getState` for
//! `InputStyle::AdcLadder` with its 20 ms debounce: raw 12-bit readings at the highest
//! attenuation (11 dB, `DB_12` in ESP-IDF 5), the first reading of a channel thrown away, and
//! on X4 a possible press read three times.
//!
//! On X4 the thread also reads the battery on GPIO0, since it owns ADC1 ([`supply::AdcSampler`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use esp_idf_svc::hal::adc::ADC1;
use esp_idf_svc::hal::adc::attenuation::DB_12;
use esp_idf_svc::hal::adc::oneshot::config::{AdcChannelConfig, Calibration};
use esp_idf_svc::hal::adc::oneshot::{AdcChannelDriver, AdcDriver};
use esp_idf_svc::hal::gpio::{Gpio0, Gpio1, Gpio2, Gpio3, PinDriver, Pull};
use esp_idf_svc::sys::EspError;
use paperust_hal::Clock;
use paperust_platform::xteink_c3::{self, ADC_NO_BUTTON, Debouncer};
use paperust_platform::{Board, Button, ButtonTracker, InputEvent};

use crate::esp_sys_ext::peripherals;
use crate::supply;

/// How often the thread samples the buttons.
pub const SAMPLE_MS: u64 = 10;

/// True while the power button is down.
pub static POWER_HELD: AtomicBool = AtomicBool::new(false);
/// True from the moment a repeat of a held button is sent until the main thread has acted on
/// it, so that repeats do not pile up behind a slow redraw.
pub static REPEAT_WAITING: AtomicBool = AtomicBool::new(false);

/// The ladder pins, the power button and, on X4, the battery.
pub struct Pins {
    pub adc: ADC1<'static>,
    pub ladder_1: Gpio1<'static>,
    pub ladder_2: Gpio2<'static>,
    pub power: Gpio3<'static>,
    pub battery: Option<Gpio0<'static>>,
}

/// Starts the sampling thread; events wait in the returned channel. A button held at start is
/// the press that woke the device, not a command.
pub fn start(pins: Pins, board: Board, boot: Instant, hold_ms: u64) -> mpsc::Receiver<InputEvent> {
    let (events_out, events) = mpsc::channel::<InputEvent>();
    let spawned = std::thread::Builder::new().name("input".into()).stack_size(4096).spawn(move || {
        if let Err(error) = sample(pins, board, boot, hold_ms, &events_out) {
            log::error!("buttons: {error}; the buttons stop");
        }
    });
    if let Err(error) = spawned {
        log::error!("buttons: no thread: {error}");
    }
    events
}

/// One ladder reading; a failed one counts as no button.
fn read_ladder(filter: bool, channel: &mut dyn FnMut() -> Result<u16, EspError>) -> u16 {
    // Discard the charge left by the other channel.
    let _ = channel();
    let first = channel().unwrap_or(u16::MAX);
    if filter && first <= ADC_NO_BUTTON {
        let second = channel().unwrap_or(u16::MAX);
        let third = channel().unwrap_or(u16::MAX);
        return xteink_c3::x4_filtered(first, second, third);
    }
    first
}

fn sample(
    pins: Pins,
    board: Board,
    boot: Instant,
    hold_ms: u64,
    events_out: &mpsc::Sender<InputEvent>,
) -> Result<(), EspError> {
    let adc = AdcDriver::new(pins.adc)?;
    let config = AdcChannelConfig { attenuation: DB_12, ..AdcChannelConfig::new() };
    let mut ladder_1 = AdcChannelDriver::new(&adc, pins.ladder_1, &config)?;
    let mut ladder_2 = AdcChannelDriver::new(&adc, pins.ladder_2, &config)?;
    let power = PinDriver::input(pins.power, Pull::Up)?;
    // Millivolts as `analogReadMilliVolts` gives them: calibrated, at 11 dB.
    let calibrated =
        AdcChannelConfig { attenuation: DB_12, calibration: Calibration::Curve, ..AdcChannelConfig::new() };
    let mut battery = pins.battery.and_then(|pin| match AdcChannelDriver::new(&adc, pin, &calibrated) {
        Ok(channel) => Some(channel),
        Err(error) => {
            // Without calibration in eFuse `analogReadMilliVolts` converts by the nominal
            // curve; so does the channel without calibration.
            log::warn!("battery: no ADC calibration ({error}); reading uncalibrated");
            // The driver that took GPIO0 failed to build and is gone; nothing else owns the pin.
            let pin = peripherals::gpio0_after_failed_driver();
            let uncalibrated = AdcChannelConfig { attenuation: DB_12, ..AdcChannelConfig::new() };
            AdcChannelDriver::new(&adc, pin, &uncalibrated)
                .inspect_err(|error| log::error!("battery: no ADC channel: {error}"))
                .ok()
        }
    });
    let mut sampler = supply::AdcSampler::new();
    let filter = board == Board::X4;
    let mut tracker = ButtonTracker::new(hold_ms);
    let mut debouncer: Option<Debouncer> = None;
    loop {
        let pressed_1 = xteink_c3::ladder_1(read_ladder(filter, &mut || ladder_1.read_raw()));
        let pressed_2 = xteink_c3::ladder_2(read_ladder(filter, &mut || ladder_2.read_raw()));
        let power_down = power.is_low();
        let raw = Button::ALL.map(|button| match button {
            Button::Power => power_down,
            Button::Up | Button::Down => pressed_2 == Some(button),
            _ => pressed_1 == Some(button),
        });
        let now_ms = boot.now_ms();
        if let Some(channel) = battery.as_mut() {
            sampler.poll(now_ms as u32, || channel.read().ok());
        }
        // A state counts once it held for the debounce time (`DEBOUNCE_DELAY`).
        let stable = match debouncer.as_mut() {
            Some(debouncer) => debouncer.update(raw, now_ms),
            None => {
                for (button, _) in Button::ALL.into_iter().zip(raw).filter(|(_, down)| *down) {
                    tracker.suppress_until_release(button);
                }
                debouncer.insert(Debouncer::new(raw, now_ms)).update(raw, now_ms)
            }
        };
        for (button, down) in Button::ALL.into_iter().zip(stable) {
            let Some(event) = tracker.update(button, down, now_ms) else { continue };
            if matches!(event, InputEvent::Repeat(_)) && REPEAT_WAITING.swap(true, Ordering::Relaxed) {
                continue;
            }
            if events_out.send(event).is_err() {
                return Ok(());
            }
        }
        let power_held = Button::ALL.into_iter().zip(stable).any(|(button, down)| button == Button::Power && down);
        POWER_HELD.store(power_held, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(SAMPLE_MS));
    }
}
