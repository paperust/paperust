//! LEDC duties and hardware fades, which `LedcDriver` lacks, for the front light of X4 Pro.
//!
//! ESP-IDF checks the speed mode and the channel, and that the channel was configured and the
//! fade service installed (both done by `LedcDriver::new`); anything else is an error.

use esp_idf_svc::sys;

/// `ledc_fade_stop`: a fade under way ends where it is.
pub fn fade_stop(mode: sys::ledc_mode_t, channel: sys::ledc_channel_t) -> sys::esp_err_t {
    // SAFETY: register writes for a checked mode and channel.
    unsafe { sys::ledc_fade_stop(mode, channel) }
}

/// `ledc_set_duty_and_update`: the duty at once.
pub fn set_duty_and_update(
    mode: sys::ledc_mode_t,
    channel: sys::ledc_channel_t,
    duty: u32,
    hpoint: u32,
) -> sys::esp_err_t {
    // SAFETY: register writes for a checked mode and channel.
    unsafe { sys::ledc_set_duty_and_update(mode, channel, duty, hpoint) }
}

/// `ledc_set_fade_with_time`: a fade to `duty` over `milliseconds`, started by [`fade_start`].
pub fn set_fade_with_time(
    mode: sys::ledc_mode_t,
    channel: sys::ledc_channel_t,
    duty: u32,
    milliseconds: i32,
) -> sys::esp_err_t {
    // SAFETY: register writes for a checked mode and channel.
    unsafe { sys::ledc_set_fade_with_time(mode, channel, duty, milliseconds) }
}

/// `ledc_fade_start`.
pub fn fade_start(mode: sys::ledc_mode_t, channel: sys::ledc_channel_t, fade: sys::ledc_fade_mode_t) -> sys::esp_err_t {
    // SAFETY: register writes for a checked mode and channel; the fade runs in the hardware.
    unsafe { sys::ledc_fade_start(mode, channel, fade) }
}
