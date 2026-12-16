//! The front light of Xteink X4 Pro on LEDC: cool on GPIO8 (channel 0), warm on GPIO9
//! (channel 1), one low-speed timer at 10 kHz with 10-bit duties, active high
//! (`FrontLightBackend` of C++). Fades run in the LEDC hardware, as `ledcFade` does, so they go
//! on while the main loop waits for the panel.

use std::time::{Duration, Instant};

use esp_idf_svc::hal::ledc::LedcDriver;
use esp_idf_svc::sys;
use paperust_app::Light;
use paperust_hal::Clock;
use paperust_platform::frontlight::{Change, Duties, Output};

const SPEED_MODE: sys::ledc_mode_t = sys::ledc_mode_t_LEDC_LOW_SPEED_MODE;

pub struct FrontLight<'d> {
    /// The configured channels; duties and fades go through the raw API, which `LedcDriver`
    /// lacks fades for. The fade service is installed by `LedcDriver::new`.
    cool: LedcDriver<'d>,
    warm: LedcDriver<'d>,
    output: Output,
    /// The change the outputs still have to make: one that failed is tried again on the
    /// next [`FrontLight::show`].
    pending: Option<Change>,
    boot: Instant,
}

impl<'d> FrontLight<'d> {
    /// The light off (`begin` writes 0).
    pub fn new(cool: LedcDriver<'d>, warm: LedcDriver<'d>, boot: Instant) -> Self {
        let mut light = Self {
            cool,
            warm,
            output: Output::default(),
            pending: Some(Change { duties: Duties::default(), fade_ms: 0 }),
            boot,
        };
        light.apply_pending();
        light
    }

    fn now_ms(&self) -> u64 {
        self.boot.now_ms()
    }

    /// Makes the pending change on both channels; it stays pending if either fails.
    fn apply_pending(&mut self) {
        let Some(change) = self.pending else { return };
        let channels = [(self.cool.channel(), change.duties.cool), (self.warm.channel(), change.duties.warm)];
        let mut ok = true;
        for (channel, duty) in channels {
            // SAFETY: LEDC calls on a channel configured by its `LedcDriver`, which lives as
            // long as `self`; the fade service was installed when the driver was made. A fade
            // under way is stopped before the next change, as `stopFades` does.
            let error = unsafe {
                sys::ledc_fade_stop(SPEED_MODE, channel);
                if change.fade_ms == 0 {
                    sys::ledc_set_duty_and_update(SPEED_MODE, channel, duty, 0)
                } else {
                    let error = sys::ledc_set_fade_with_time(SPEED_MODE, channel, duty, change.fade_ms as i32);
                    if error == sys::ESP_OK {
                        sys::ledc_fade_start(SPEED_MODE, channel, sys::ledc_fade_mode_t_LEDC_FADE_NO_WAIT)
                    } else {
                        error
                    }
                }
            };
            ok &= error == sys::ESP_OK;
        }
        if ok {
            self.pending = None;
        } else {
            log::warn!("light: {change:?} not made; tried again");
        }
    }

    /// Gives the light the level `light`, at once or as a hardware fade.
    pub fn show(&mut self, light: Light) {
        if let Some(change) = self.output.set(light.brightness, light.warmth, light.smooth, self.now_ms()) {
            log::info!("light: {} % warm {} %, fade {} ms", light.brightness, light.warmth, change.fade_ms);
            self.pending = Some(change);
        }
        self.apply_pending();
    }

    /// After the sleep frame, before deep sleep (`shutdown(true)` of `SleepState`): fades out
    /// with smoothing, waits for the fade, and leaves the outputs low, the level
    /// `power::deep_sleep` then holds. The light is usually off already: the shell's level of
    /// sleep was set before the sleep frame was drawn.
    pub fn off_for_sleep(&mut self) {
        let fade = self.output.off(true, self.now_ms());
        self.pending = Some(fade);
        self.apply_pending();
        if fade.fade_ms > 0 {
            std::thread::sleep(Duration::from_millis(fade.fade_ms));
        }
        self.pending = Some(Change { duties: Duties::default(), fade_ms: 0 });
        self.apply_pending();
    }
}
