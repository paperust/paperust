//! The clock asleep on battery (`runTimerWake` of `ClockStandby.cpp`): the frame drawn before
//! the sleep waits in RTC memory, and a timer wake draws it at the new minute and sleeps again
//! without the card, the radio, the buttons thread or the shell.
//!
//! RTC memory holds only [`FRAME_WORDS`] words, sealed by [`ClockFrame::to_words`] and checked
//! by [`ClockFrame::from_words`]; every start takes them out, so a stale frame never draws. They
//! sit at the start of `.rtc.data`, far from the block at the end of RTC memory that the Arduino
//! bootloader of the C++ build may keep for itself (`BOOTLOADER_RESERVE_RTC_MEM`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::Delay;
use esp_idf_svc::hal::gpio::{AnyIOPin, Input, PinDriver, Pull};
use esp_idf_svc::hal::i2c::{I2cConfig, I2cDriver};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{SpiBusDriver, SpiDriver};
use esp_idf_svc::hal::units::Hertz;
use esp_idf_svc::sys::EspError;
use paperust_app::{ClockFrame, FRAME_WORDS, draw_clock_frame, next_minute_delay};
use paperust_epd::probe::{self, BitBang};
use paperust_epd::{Panel, RefreshMode, SpiPanelBus, X4ProDriver};
use paperust_fonts::builtin;
use paperust_gfx::Renderer;
use paperust_platform::Framebuffer;

use crate::probe_io::GpioProbeIo;
use crate::{BOARD, DISPLAY_PINS, DISPLAY_SPI_HZ, battery, clock, power, update};

#[unsafe(link_section = ".rtc.data")]
static FRAME: [AtomicU32; FRAME_WORDS] = [const { AtomicU32::new(0) }; FRAME_WORDS];

/// Added to the timer delay: the RC timer of deep sleep may run a little fast.
const WAKE_MARGIN: Duration = Duration::from_secs(1);

/// Keeps `frame` for the timer wake.
pub fn keep(frame: &ClockFrame) {
    for (word, value) in FRAME.iter().zip(frame.to_words()) {
        word.store(value, Ordering::Relaxed);
    }
}

/// The frame kept before the sleep, if it is one; the words are cleared either way.
pub fn take() -> Option<ClockFrame> {
    let words: [u32; FRAME_WORDS] = std::array::from_fn(|index| FRAME[index].swap(0, Ordering::Relaxed));
    ClockFrame::from_words(&words)
}

/// Sleeps with `frame` on the panel: until Power, and until the timer at the start of the
/// minute after `utc_seconds`, read `spent` ago.
pub fn sleep(frame: &ClockFrame, utc_seconds: i64, spent: Duration) -> ! {
    keep(frame);
    // The RC timer drifts: a second of margin wakes after the minute turned, not before it.
    let delay = Duration::from_secs(next_minute_delay(utc_seconds).unwrap_or(60)) + WAKE_MARGIN;
    // At least a moment: a minute that passed meanwhile is drawn at once.
    power::deep_sleep_with_timer(delay.saturating_sub(spent).max(Duration::from_millis(100)))
}

/// A timer wake with the frame drawn before: the clock at the new minute, then sleep. A held
/// Power button, external power, or a clock without time starts the reader instead, as does
/// anything else that fails before the panel is touched.
pub fn run(peripherals: Peripherals, previous: ClockFrame, boot: Instant) -> ! {
    if let Err(error) = draw_and_sleep(peripherals, previous, boot) {
        log::error!("clock wake: {error}; starting the reader");
    }
    esp_idf_svc::hal::reset::restart();
}

/// A press that lasts [`power::HOLD_TO_TOGGLE`], as on a Power wake: a tap only shows the clock.
fn power_held(button: &PinDriver<'_, Input>) -> bool {
    button.is_low() && power::wake_press_confirmed(Instant::now(), || button.is_low())
}

/// After a failed refresh the panel may show anything: no clock waits for the timer, only Power
/// wakes, and the reader draws the screen anew.
fn sleep_without_clock() -> ! {
    update::confirm_running();
    power::deep_sleep()
}

fn draw_and_sleep(peripherals: Peripherals, previous: ClockFrame, boot: Instant) -> Result<(), EspError> {
    let pins = peripherals.pins;
    // Power latch first: without it the board loses power on battery. The front light and the
    // rails get their sleep levels before the holds go, so no pin floats meanwhile: the light
    // off, the card and touch rails off (active low), the touch in reset.
    let mut latch = PinDriver::output(pins.gpio1)?;
    latch.set_high()?;
    let mut light_cool = PinDriver::output(pins.gpio8)?;
    light_cool.set_low()?;
    let mut light_warm = PinDriver::output(pins.gpio9)?;
    light_warm.set_low()?;
    let mut sd_power = PinDriver::output(pins.gpio5)?;
    sd_power.set_high()?;
    let mut touch_power = PinDriver::output(pins.gpio2)?;
    touch_power.set_high()?;
    let mut touch_reset = PinDriver::output(pins.gpio4)?;
    touch_reset.set_low()?;
    power::release_sleep_holds();

    let power_button = PinDriver::input(pins.gpio3, Pull::Up)?;
    if power_held(&power_button) {
        log::info!("clock wake: Power is held");
        return Ok(());
    }
    // External power keeps the clock awake (`usbConnected` of C++): the reader starts and shows it.
    let (charging, host) = clock::ExternalPower::new(PinDriver::input(pins.gpio21, Pull::Floating)?).signals();
    if charging || host {
        log::info!("clock wake: external power (charging={charging}, usb={host})");
        return Ok(());
    }

    let i2c_config = I2cConfig::new().baudrate(Hertz(100_000));
    let i2c = Arc::new(Mutex::new(I2cDriver::new(peripherals.i2c0, pins.gpio39, pins.gpio38, &i2c_config)?));
    let mut wall_clock = clock::WallClock::new(i2c.clone());
    let read_at = Instant::now();
    let Some(utc) = wall_clock.now() else {
        log::warn!("clock wake: the clock lost its time");
        return Ok(());
    };
    // Woke early: the panel already shows this minute.
    if utc.div_euclid(60) == previous.utc_seconds.div_euclid(60) {
        log::info!("clock wake: {utc} is still the minute shown");
        update::confirm_running();
        sleep(&previous, utc, read_at.elapsed());
    }
    let percent = battery::quick_gauge(i2c).read_status(boot.elapsed().as_millis() as u32).percentage;
    let frame = previous.at(utc, percent);

    let report = probe::run(&mut BitBang(GpioProbeIo::new(DISPLAY_PINS)));
    let spi = SpiDriver::new(peripherals.spi2, pins.gpio12, pins.gpio11, AnyIOPin::none(), &DriverConfig::new())?;
    let spi = SpiBusDriver::new(spi, &SpiConfig::new().baudrate(Hertz(DISPLAY_SPI_HZ)))?;
    let mut bus = SpiPanelBus::new(
        spi,
        PinDriver::output(pins.gpio13)?,
        PinDriver::output(pins.gpio18)?,
        PinDriver::output(pins.gpio14)?,
        PinDriver::input(pins.gpio6, Pull::Floating)?,
        Delay::new_default(),
        10,
    );
    let Some(mut panel) = X4ProDriver::begin(&mut bus, &report) else {
        log::error!("clock wake: no panel driver");
        return Ok(());
    };
    let (width, height) = BOARD.panel_size();
    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    // The reset lost the picture the panel shows; UC8279 gets it back without a refresh
    // (`restoreMonochromeBaseline`), and the new minute is a fast refresh. Other panels refresh
    // fully, as in C++.
    let mut mode = RefreshMode::Full;
    if matches!(panel, X4ProDriver::Uc8279(_)) {
        draw_clock_frame(&mut renderer, &previous, false);
        if panel.cleanup_grayscale(&mut bus, renderer.framebuffer().as_bytes()) {
            mode = RefreshMode::Fast;
        }
    }
    // A minute that turns during the refresh is drawn once more, fast (`refreshAndSleep`).
    let mut shown = frame;
    for redraw in 0..2 {
        draw_clock_frame(&mut renderer, &shown, false);
        if !panel.display(
            &mut bus,
            renderer.framebuffer().as_bytes(),
            if redraw > 0 { RefreshMode::Fast } else { mode },
            true,
        ) {
            log::error!("clock wake: refresh failed; sleeping without the clock");
            if !panel.deep_sleep(&mut bus) {
                log::warn!("clock wake: the panel did not sleep");
            }
            sleep_without_clock();
        }
        match wall_clock.now() {
            Some(now) if now.div_euclid(60) != shown.utc_seconds.div_euclid(60) => shown = shown.at(now, percent),
            _ => break,
        }
    }
    if !panel.deep_sleep(&mut bus) {
        log::warn!("clock wake: the panel did not sleep");
    }
    // A press during the refresh (`PowerWatch`): held, it starts the reader.
    if power_held(&power_button) {
        log::info!("clock wake: Power is held after the refresh");
        return Ok(());
    }
    let read_at = Instant::now();
    let now = wall_clock.now().unwrap_or(shown.utc_seconds);
    // A minute that turned since the last pass wakes at once to be drawn.
    let spent = if now.div_euclid(60) == shown.utc_seconds.div_euclid(60) { read_at.elapsed() } else { Duration::MAX };
    log::info!("clock wake: {} drawn in {} ms", shown.utc_seconds, boot.elapsed().as_millis());
    update::confirm_running();
    sleep(&shown, now, spent)
}
