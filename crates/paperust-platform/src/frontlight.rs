//! The front light of Xteink X4 Pro: two LED strings, cool on GPIO8 and warm on GPIO9, driven
//! by PWM (`FrontLightConfig {8, 9, 10000, 10, true}` and `FrontLightBackend` of C++). The
//! level is a brightness and a share of warm light, both in percent.

/// PWM frequency of the light.
pub const PWM_HZ: u32 = 10_000;
/// Bits of the duty.
pub const RESOLUTION_BITS: u8 = 10;
/// How long a smooth change takes (`kFadeDurationMs`).
pub const FADE_MS: u64 = 500;

/// Duties of the cool and the warm string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Duties {
    pub cool: u32,
    pub warm: u32,
}

/// The largest duty of `resolution_bits` (`frontLightMaxDuty`).
pub const fn max_duty(resolution_bits: u8) -> u32 {
    if resolution_bits >= 31 { 0x7FFF_FFFF } else { (1 << resolution_bits) - 1 }
}

/// `frontLightDuties`: the brightness on a square curve, from a duty of 1 at 1 % to full at
/// 100 %, split between the strings by `warmth`; inverted for a light that is on when low.
pub const fn duties(brightness: u8, warmth: u8, resolution_bits: u8, active_high: bool) -> Duties {
    let full = max_duty(resolution_bits);
    let brightness = if brightness > 100 { 100 } else { brightness } as u64;
    let warmth = if warmth > 100 { 100 } else { warmth } as u64;
    let total = if brightness == 0 { 0 } else { 1 + brightness * brightness * (full as u64 - 1) / 10_000 };
    let warm = ((total * warmth + 50) / 100) as u32;
    let cool = total as u32 - warm;
    if active_high { Duties { cool, warm } } else { Duties { cool: full - cool, warm: full - warm } }
}

/// The duty to give the hardware: the full duty of [`max_duty`] becomes `2^bits`, which keeps
/// the output on for the whole period, as `ledcWrite` and `ledcFade` of arduino-esp32 map it
/// (ESP-IDF takes duties up to `2^bits`).
pub const fn hardware_duty(duty: u32, resolution_bits: u8) -> u32 {
    let max = max_duty(resolution_bits);
    if duty == max && max != 1 { duty + 1 } else { duty }
}

/// What to do with the outputs: reach `duties` (hardware duties, see [`hardware_duty`]) at
/// once, or in `fade_ms` milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub duties: Duties,
    pub fade_ms: u64,
}

/// The level of a light over time, deciding as `FrontLight::driveOutput` of C++ when to fade:
/// with smoothing, a light turning on or off, or a change over a fade under way, takes
/// [`FADE_MS`]; anything else is at once. The hardware fades; this keeps when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    level: (u8, u8),
    smooth: bool,
    /// When the last fade ends, in milliseconds of the caller's clock.
    fade_until: u64,
}

impl Default for Output {
    /// Off, as `FrontLightBackend::begin` leaves the light.
    fn default() -> Self {
        Self { level: (0, 50), smooth: false, fade_until: 0 }
    }
}

impl Output {
    fn duties(level: (u8, u8)) -> Duties {
        let duties = duties(level.0, level.1, RESOLUTION_BITS, true);
        Duties { cool: hardware_duty(duties.cool, RESOLUTION_BITS), warm: hardware_duty(duties.warm, RESOLUTION_BITS) }
    }

    /// Asks for `brightness` and `warmth` at `now_ms`; the change to make, if any. Turning
    /// smoothing off during a fade ends it at its target at once (`FrontLight::setSmooth`).
    pub fn set(&mut self, brightness: u8, warmth: u8, smooth: bool, now_ms: u64) -> Option<Change> {
        let fading = self.fading(now_ms);
        let was_smooth = std::mem::replace(&mut self.smooth, smooth);
        if (brightness, warmth) == self.level {
            if was_smooth && !smooth && fading {
                self.fade_until = now_ms;
                return Some(Change { duties: Self::duties(self.level), fade_ms: 0 });
            }
            return None;
        }
        let was_off = self.level.0 == 0;
        self.level = (brightness, warmth);
        let fade_ms = if smooth && (fading || was_off != (brightness == 0)) { FADE_MS } else { 0 };
        self.fade_until = now_ms + fade_ms;
        Some(Change { duties: Self::duties(self.level), fade_ms })
    }

    /// Off for deep sleep (`FrontLight::shutdown`): faded with `allow_fade` and smoothing when
    /// the light is on or fading, otherwise at once.
    pub fn off(&mut self, allow_fade: bool, now_ms: u64) -> Change {
        let fade = allow_fade && self.smooth && (self.level.0 != 0 || self.fading(now_ms));
        self.level.0 = 0;
        let fade_ms = if fade { FADE_MS } else { 0 };
        self.fade_until = now_ms + fade_ms;
        Change { duties: Duties::default(), fade_ms }
    }

    /// Whether a fade is under way at `now_ms`.
    pub fn fading(&self, now_ms: u64) -> bool {
        now_ms < self.fade_until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duties_follow_the_curve_of_cpp() {
        // 10 bits: full is 1023.
        assert_eq!(duties(0, 50, 10, true), Duties { cool: 0, warm: 0 });
        assert_eq!(duties(1, 0, 10, true), Duties { cool: 1, warm: 0 });
        assert_eq!(duties(100, 0, 10, true), Duties { cool: 1023, warm: 0 });
        assert_eq!(duties(100, 100, 10, true), Duties { cool: 0, warm: 1023 });
        // 1 + 50 * 50 * 1022 / 10000 = 256, half of it warm.
        assert_eq!(duties(50, 50, 10, true), Duties { cool: 128, warm: 128 });
        // 1 + 400 * 1022 / 10000 = 41; 20 % cool as the characterization's "cool 20%".
        assert_eq!(duties(20, 0, 10, true), Duties { cool: 41, warm: 0 });
        assert_eq!(duties(200, 200, 10, true), duties(100, 100, 10, true));
        assert_eq!(duties(0, 0, 10, false), Duties { cool: 1023, warm: 1023 });
        assert_eq!(max_duty(31), 0x7FFF_FFFF);
    }

    #[test]
    fn full_brightness_is_on_for_the_whole_period() {
        assert_eq!(hardware_duty(1023, 10), 1024);
        assert_eq!(hardware_duty(1022, 10), 1022);
        assert_eq!(hardware_duty(1, 1), 1);
        let mut output = Output::default();
        let full = output.set(100, 0, false, 0).unwrap();
        assert_eq!(full.duties, Duties { cool: 1024, warm: 0 });
    }

    #[test]
    fn smooth_changes_fade_only_on_and_off() {
        let mut output = Output::default();
        let on = output.set(100, 0, true, 1000).unwrap();
        assert_eq!(on.fade_ms, FADE_MS);
        assert!(output.fading(1499) && !output.fading(1500));
        // On to on: at once, unless a fade runs.
        assert_eq!(output.set(50, 0, true, 1200).unwrap().fade_ms, FADE_MS, "over a fade");
        assert_eq!(output.set(60, 0, true, 2000).unwrap(), Change { duties: Output::duties((60, 0)), fade_ms: 0 });
        assert_eq!(output.set(60, 0, true, 2000), None);
        // Smoothing off during a fade: the target at once.
        output.set(0, 0, true, 3000);
        assert_eq!(output.set(0, 0, false, 3100), Some(Change { duties: Duties::default(), fade_ms: 0 }));
        assert!(!output.fading(3100));
        assert_eq!(output.set(0, 0, false, 3200), None);
        // Off without smoothing: at once.
        output.set(40, 50, false, 4000);
        assert_eq!(output.off(true, 4000).fade_ms, 0);
    }

    #[test]
    fn sleep_fades_out_only_when_allowed() {
        let mut output = Output::default();
        output.set(40, 50, true, 0);
        assert_eq!(output.off(false, 1000), Change { duties: Duties::default(), fade_ms: 0 });
        output.set(40, 50, true, 2000);
        assert_eq!(output.off(true, 3000).fade_ms, FADE_MS);
        let mut dark = Output::default();
        assert_eq!(dark.off(true, 0).fade_ms, 0);
    }
}
