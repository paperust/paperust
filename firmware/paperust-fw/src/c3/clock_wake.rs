//! The clock asleep on battery on X3 (`runTimerWake` of `ClockStandby.cpp`): the frame drawn
//! before the sleep waits in RTC memory ([`kept_frame`]), and a timer wake draws it at the new
//! minute and sleeps again without the card, the radio, the input thread or the shell. X4 has
//! no real-time clock, so it never sleeps with the clock.
//!
//! GPIO13 (the X3 card power) stays high through this sleep: the chip needs it to start from
//! the timer ([`power::deep_sleep_with_timer`]).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::gpio::{Input, Output, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::EspError;
use paperust_app::{ClockFrame, draw_clock_frame};
use paperust_builtin_fonts as builtin;
use paperust_drivers::rtc::Ds3231;
use paperust_epd::probe::{self, BitBang};
use paperust_epd::{AnyPanel, FrameRef, Panel};
use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Board, Framebuffer, xteink_c3_power};

use crate::i2c::SharedI2c;
use crate::probe_io::GpioProbeIo;
use crate::wall_clock::{RTC_TIMEOUT_MS, WallClock};
use crate::{DISPLAY_PINS, board, kept_frame, panel, power, supply};

/// Sleeps with `frame` on the panel: until Power, and until the timer at the start of the
/// minute after `utc_seconds`, read `spent` ago.
pub fn sleep(board: Board, frame: &ClockFrame, utc_seconds: i64, spent: Duration) -> ! {
    kept_frame::keep(frame);
    power::deep_sleep_with_timer(board, kept_frame::timer_delay(utc_seconds, spent))
}

// A timer wake is never the first start of a new image (that is the restart after the update),
// so nothing here confirms it: see `update::Confirmation`.
/// A timer wake with the frame drawn before: the clock at the new minute, then sleep. A held
/// Power button, external power, or a clock without time starts the reader instead, as does
/// anything else that fails before the panel is touched.
pub fn run(peripherals: Peripherals, previous: ClockFrame, boot: Instant) -> ! {
    // GPIO13 stays driven high until the restart: a dropped driver would reset the pin.
    let mut card_power = None;
    if let Err(error) = draw_and_sleep(peripherals, previous, boot, &mut card_power) {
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
    power::deep_sleep(Board::X3, false)
}

/// `card_power` keeps the driver of GPIO13 for the caller.
fn draw_and_sleep(
    peripherals: Peripherals,
    previous: ClockFrame,
    boot: Instant,
    card_power: &mut Option<PinDriver<'static, Output>>,
) -> Result<(), EspError> {
    let pins = peripherals.pins;
    // GPIO13 first, high as at every start, before the holds of the sleep go.
    card_power.insert(PinDriver::output(pins.gpio13)?).set_high()?;
    power::release_sleep_holds();

    let power_button = PinDriver::input(pins.gpio3, Pull::Up)?;
    if power_held(&power_button) {
        log::info!("clock wake: Power is held");
        return Ok(());
    }
    let partition = EspDefaultNvsPartition::take().inspect_err(|error| log::warn!("nvs: not available: {error}")).ok();
    let stored = board::Stored::open(partition);
    if stored.board().is_none_or(|selection| selection.board != Board::X3) {
        log::warn!("clock wake: the stored board is not X3");
        return Ok(());
    }

    let i2c = Arc::new(Mutex::new(board::i2c_bus(peripherals.i2c0, pins.gpio20, pins.gpio0)?));
    let mut sensors = supply::Sensors::gauge(i2c.clone(), boot);
    let (battery, signs) = sensors.read(boot.elapsed().as_millis() as u32);
    // External power keeps the clock awake (`usbConnected` of C++): the reader starts and shows it.
    if xteink_c3_power::external_power(Board::X3, signs) {
        log::info!("clock wake: external power ({signs:?})");
        return Ok(());
    }
    let mut wall_clock = WallClock::new(Ds3231::new(SharedI2c::new(i2c, RTC_TIMEOUT_MS)));
    let read_at = Instant::now();
    let Some(utc) = wall_clock.now() else {
        log::warn!("clock wake: the clock lost its time");
        return Ok(());
    };
    // Woke early: the panel already shows this minute.
    if utc.div_euclid(60) == previous.utc_seconds.div_euclid(60) {
        log::info!("clock wake: {utc} is still the minute shown");
        sleep(Board::X3, &previous, utc, read_at.elapsed());
    }
    let percent = battery.percentage;
    let frame = previous.at(utc, percent);

    // The card's chip select stays high while the panel is probed, as at a start.
    power::deselect_card();
    let report = probe::run(&mut BitBang(GpioProbeIo::new(DISPLAY_PINS)));
    let mut panel = AnyPanel::for_x3(stored.x3_controller(report.verdict));
    let timing = panel.timing();
    let panel::Opened { mut bus, window, .. } = panel::open(
        panel::Pins {
            spi: peripherals.spi2,
            sclk: pins.gpio8,
            mosi: pins.gpio10,
            miso: pins.gpio7,
            cs: pins.gpio21,
            dc: pins.gpio4,
            reset: pins.gpio5,
            busy: pins.gpio6,
        },
        &timing,
    )?;
    let began = panel.begin(&mut bus);
    window.close();
    if let Err(error) = began {
        log::error!("clock wake: panel {} does not answer: {error}", panel.name());
        return Ok(());
    }
    let (width, height) = Board::X3.panel_size();
    let mut renderer = Renderer::new(Framebuffer::new(width, height));
    for (id, family) in builtin::families() {
        renderer.insert_font(*id, family.clone());
    }
    // The reset lost the picture the panel shows; UC8253 gets it back without a refresh
    // (`restoreMonochromeBaseline`), and the new minute is a fast refresh. UC8279 refreshes
    // fully, as in C++.
    draw_clock_frame(&mut renderer, &previous, false);
    let mode = if panel.restore_baseline(&mut bus, renderer.framebuffer().as_bytes()) {
        RefreshMode::Fast
    } else {
        RefreshMode::Full
    };
    window.close();
    // A minute that turns during the refresh is drawn once more, fast (`refreshAndSleep`).
    let mut shown = frame;
    for redraw in 0..2 {
        draw_clock_frame(&mut renderer, &shown, false);
        let frame = FrameRef::Mono(renderer.framebuffer().as_bytes());
        let refreshed = panel.show(&mut bus, frame, if redraw > 0 { RefreshMode::Fast } else { mode }, true);
        window.close();
        if let Err(error) = refreshed {
            log::error!("clock wake: refresh failed ({error}); sleeping without the clock");
            if let Err(error) = panel.deep_sleep(&mut bus) {
                log::warn!("clock wake: the panel did not sleep: {error}");
            }
            window.close();
            sleep_without_clock();
        }
        match wall_clock.now() {
            Some(now) if now.div_euclid(60) != shown.utc_seconds.div_euclid(60) => shown = shown.at(now, percent),
            _ => break,
        }
    }
    if let Err(error) = panel.deep_sleep(&mut bus) {
        log::warn!("clock wake: the panel did not sleep: {error}");
    }
    window.close();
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
    sleep(Board::X3, &shown, now, spent)
}
