//! Battery gauge: the CW2017 of Xteink X4 Pro on I2C.
//!
//! Ported from `Cw2017Backend.cpp` and `Cw2017Policy.h` of the C++ firmware, with its tests. The
//! gauge keeps a battery profile in its own memory; writing it (and restarting the gauge) is
//! allowed only with `allow_configuration`, which the firmware leaves off.

/// I2C address of the gauge.
pub const CW2017_ADDRESS: u8 = 0x63;

/// Battery profile of X4 Pro, as `kCw2017BatteryProfile`.
pub const X4PRO_PROFILE: [u8; 80] = [
    0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xaa, 0xbf, 0xb5, 0xb4, 0xa4, 0x9c, 0xeb, 0xe2, //
    0xdf, 0xe5, 0xca, 0xa0, 0x8a, 0x62, 0x53, 0x48, 0x40, 0x3a, 0x32, 0xb1, 0xae, 0xda, 0xb5, 0xff, //
    0xff, 0xff, 0xe8, 0xdb, 0xd9, 0xd6, 0xd4, 0xd2, 0xd0, 0xcb, 0xc3, 0xbc, 0x9e, 0x87, 0x7b, 0x71, //
    0x72, 0x7c, 0x8c, 0xa3, 0xb7, 0xc8, 0xa5, 0x4f, 0x00, 0x00, 0xab, 0x02, 0x00, 0x00, 0x00, 0x00, //
    0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x23,
];

const VERSION: u8 = 0x00;
const VCELL: u8 = 0x02;
const SOC: u8 = 0x04;
const MODE: u8 = 0x08;
const SOC_ALERT: u8 = 0x0B;
const BAT_INFO: u8 = 0x10;
const UPDATE_FLAG: u8 = 0x80;

/// Unhealthy polls after which an initialized gauge is set up again.
const UNHEALTHY_POLL_LIMIT: u8 = 3;
/// Failed recovery attempts wait from 1 s to 32 s before the next one.
const MAX_RECOVERY_BACKOFF_SHIFT: u8 = 5;
/// The gauge is read at most this often; between reads the last values are reported.
const POLL_INTERVAL_MS: u32 = 1000;

/// True when the version register says the gauge is running.
pub const fn version_is_running(version: u8) -> bool {
    version & 0xFD == 0x0D
}

/// Millivolts from the 14-bit VCELL register, by the maker's formula.
pub const fn millivolts(raw: u16) -> u16 {
    let raw14 = (raw & 0x3FFF) as u32;
    ((raw14 * 5 + 8) >> 4) as u16
}

/// Register access to the gauge: 8-bit registers and values.
pub trait GaugeBus {
    /// Reads one register; `None` on a bus error.
    fn read(&mut self, register: u8) -> Option<u8>;
    /// Writes one register; false on a bus error.
    fn write(&mut self, register: u8, value: u8) -> bool;
    /// Waits, blocking.
    fn delay_ms(&mut self, milliseconds: u32);
}

/// What the gauge reported last; `None` until it gave a valid value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    pub percentage: Option<u16>,
    pub millivolts: Option<u16>,
}

#[derive(Debug, Clone, Copy)]
pub struct Cw2017Config {
    /// The profile the gauge must hold; `None` keeps the factory calibration (X4 Classic).
    pub profile: Option<&'static [u8; 80]>,
    /// The profile may be written and the gauge restarted.
    pub allow_configuration: bool,
}

/// The CW2017 gauge and the policy that keeps its readings sane.
pub struct Cw2017<B> {
    bus: B,
    config: Cw2017Config,
    initialized: bool,
    last_init_attempt_ms: u32,
    ever_initialized: bool,
    unhealthy_polls: u8,
    recovery_failures: u8,
    restart_pending: bool,
    soc_polled: bool,
    mv_polled: bool,
    last_soc_poll_ms: u32,
    last_mv_poll_ms: u32,
    soc: Option<u16>,
    mv: Option<u16>,
}

impl<B: GaugeBus> Cw2017<B> {
    pub fn new(bus: B, config: Cw2017Config) -> Self {
        Self {
            bus,
            config,
            initialized: false,
            last_init_attempt_ms: 0,
            ever_initialized: false,
            unhealthy_polls: 0,
            recovery_failures: 0,
            restart_pending: false,
            soc_polled: false,
            mv_polled: false,
            last_soc_poll_ms: 0,
            last_mv_poll_ms: 0,
            soc: None,
            mv: None,
        }
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// Charge and voltage at `now_ms`, a millisecond clock that may wrap.
    pub fn read_status(&mut self, now_ms: u32) -> Status {
        Status { percentage: self.read_soc(now_ms), millivolts: self.read_mv(now_ms) }
    }

    fn ensure_profile(&mut self, now: u32) -> bool {
        if self.initialized {
            return true;
        }
        let shift = self.recovery_failures.min(MAX_RECOVERY_BACKOFF_SHIFT);
        if self.last_init_attempt_ms != 0 && now.wrapping_sub(self.last_init_attempt_ms) < (1000u32 << shift) {
            return false;
        }
        self.last_init_attempt_ms = now;
        if self.ever_initialized && self.recovery_failures < MAX_RECOVERY_BACKOFF_SHIFT {
            self.recovery_failures += 1;
        }
        if !self.attempt_init() {
            return false;
        }
        self.ever_initialized = true;
        self.initialized = true;
        true
    }

    fn attempt_init(&mut self) -> bool {
        // One failed read ends the attempt, as the C++ `||` chain does.
        let Some(mode) = self.bus.read(MODE) else { return false };
        let Some(version) = self.bus.read(VERSION) else { return false };
        let Some(alert) = self.bus.read(SOC_ALERT) else { return false };
        let running = version_is_running(version);
        let Some(profile) = self.config.profile else {
            // The factory calibration stays: no profile write, no restart.
            return mode == 0 && alert & UPDATE_FLAG != 0 && running;
        };
        let mut profile_matches = alert & UPDATE_FLAG != 0;
        if profile_matches {
            for (offset, &expected) in (0u8..).zip(profile.iter()) {
                let Some(stored) = self.bus.read(BAT_INFO + offset) else { return false };
                if stored != expected {
                    profile_matches = false;
                    break;
                }
            }
        }
        if !self.config.allow_configuration {
            return profile_matches && mode == 0 && running;
        }
        if !profile_matches {
            for (offset, &value) in (0u8..).zip(profile.iter()) {
                if !self.bus.write(BAT_INFO + offset, value) {
                    return false;
                }
            }
            if !self.bus.write(SOC_ALERT, UPDATE_FLAG) {
                return false;
            }
        }
        if profile_matches && mode == 0 && running && !self.restart_pending {
            return true;
        }
        for (value, wait) in [(0xF0, true), (0x30, true), (0x00, false)] {
            if !self.bus.write(MODE, value) {
                return false;
            }
            if wait {
                self.bus.delay_ms(20);
            }
        }
        self.restart_pending = false;
        if !self.ever_initialized {
            self.ever_initialized = true;
            self.recovery_failures = 1;
        }
        self.bus.delay_ms(20);
        self.wait_version()
    }

    fn wait_version(&mut self) -> bool {
        for _ in 0..50 {
            if self.bus.read(VERSION).is_some_and(version_is_running) {
                return true;
            }
            self.bus.delay_ms(20);
        }
        false
    }

    fn read_soc(&mut self, now: u32) -> Option<u16> {
        if !self.soc_polled || now.wrapping_sub(self.last_soc_poll_ms) >= POLL_INTERVAL_MS {
            self.soc_polled = true;
            self.last_soc_poll_ms = now;
            let was_initialized = self.initialized;
            if !self.ever_initialized {
                self.ensure_profile(now);
            }
            // Health is read before a recovery attempt can restart the gauge.
            let sample = if self.ever_initialized {
                self.bus.read(MODE).and_then(|mode| {
                    let version = self.bus.read(VERSION)?;
                    Some((mode, version, self.bus.read(SOC)?))
                })
            } else {
                None
            };
            if let Some((mode, version, soc)) = sample {
                let healthy = mode == 0 && version_is_running(version);
                if healthy && soc <= 100 {
                    self.unhealthy_polls = 0;
                    self.recovery_failures = 0;
                    self.restart_pending = false;
                    self.initialized = true;
                    self.soc = Some(u16::from(soc));
                } else {
                    if was_initialized && (!healthy || self.config.profile.is_some()) {
                        self.unhealthy_polls += 1;
                        if self.unhealthy_polls >= UNHEALTHY_POLL_LIMIT {
                            self.unhealthy_polls = 0;
                            self.restart_pending = healthy;
                            self.initialized = false;
                        }
                    }
                    if !self.initialized
                        && self.ensure_profile(now)
                        && let Some(recovered) = self.bus.read(SOC).filter(|soc| *soc <= 100)
                    {
                        self.recovery_failures = 0;
                        self.soc = Some(u16::from(recovered));
                    }
                }
            }
        }
        self.soc
    }

    fn read_mv(&mut self, now: u32) -> Option<u16> {
        if !self.mv_polled || now.wrapping_sub(self.last_mv_poll_ms) >= POLL_INTERVAL_MS {
            self.mv_polled = true;
            self.last_mv_poll_ms = now;
            // Only the charge poll starts a recovery after the first setup.
            let ready = if self.ever_initialized { self.initialized } else { self.ensure_profile(now) };
            if ready
                && let Some(high) = self.bus.read(VCELL)
                && let Some(low) = self.bus.read(VCELL + 1)
            {
                self.mv = Some(millivolts(u16::from(high) << 8 | u16::from(low)));
            }
        }
        self.mv
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the fake gauge answers beyond its registers.
    #[derive(Clone, Copy, PartialEq)]
    enum Behaviour {
        Plain,
        /// SOC reads 255 until `settle_ms` after the last restart, then 67.
        SlowSoc {
            settle_ms: u32,
        },
        /// VERSION is not running for 1.5 s after a restart; SOC is 67 after one, 255 before.
        SlowVersion,
    }

    struct FakeGauge {
        now: u32,
        present: bool,
        registers: [u8; 256],
        writes: [usize; 256],
        faults: Vec<(u8, usize)>,
        delayed_ms: u32,
        behaviour: Behaviour,
        resets: u32,
        reset_at: u32,
    }

    impl FakeGauge {
        fn new() -> Self {
            Self {
                now: 100,
                present: true,
                registers: [0; 256],
                writes: [0; 256],
                faults: Vec::new(),
                delayed_ms: 0,
                behaviour: Behaviour::Plain,
                resets: 0,
                reset_at: 0,
            }
        }

        /// `primeHealthyGauge`: running, profile stored, 4096 mV, the given charge.
        fn healthy(soc: u8) -> Self {
            let mut gauge = Self::new();
            gauge.registers[VERSION as usize] = 0x0D;
            gauge.registers[SOC_ALERT as usize] = 0x80;
            gauge.registers[0x10..0x60].copy_from_slice(&X4PRO_PROFILE);
            gauge.registers[VCELL as usize] = 0x33;
            gauge.registers[VCELL as usize + 1] = 0x33;
            gauge.registers[SOC as usize] = soc;
            gauge
        }

        fn set(&mut self, register: u8, value: u8) {
            self.registers[register as usize] = value;
        }

        fn fail_reads(&mut self, register: u8, count: usize) {
            self.faults.push((register, count));
        }

        fn writes(&self, register: u8) -> usize {
            self.writes[register as usize]
        }

        fn untouched(&self) -> bool {
            self.writes[..0x60].iter().all(|count| *count == 0)
        }
    }

    impl GaugeBus for FakeGauge {
        fn read(&mut self, register: u8) -> Option<u8> {
            if !self.present {
                return None;
            }
            if let Some(fault) = self.faults.iter_mut().find(|(reg, count)| *reg == register && *count > 0) {
                fault.1 -= 1;
                return None;
            }
            let since_reset = self.now.wrapping_sub(self.reset_at);
            Some(match (self.behaviour, register) {
                (Behaviour::SlowSoc { settle_ms }, SOC) => {
                    if since_reset >= settle_ms {
                        67
                    } else {
                        255
                    }
                }
                (Behaviour::SlowVersion, VERSION) => {
                    if self.resets > 0 && since_reset < 1500 {
                        0xA0
                    } else {
                        0x0D
                    }
                }
                (Behaviour::SlowVersion, SOC) => {
                    if self.resets > 0 {
                        67
                    } else {
                        255
                    }
                }
                _ => self.registers[register as usize],
            })
        }

        fn write(&mut self, register: u8, value: u8) -> bool {
            if !self.present {
                return false;
            }
            self.registers[register as usize] = value;
            self.writes[register as usize] += 1;
            if register == MODE && value == 0 {
                self.reset_at = self.now;
                self.resets += 1;
            }
            true
        }

        fn delay_ms(&mut self, milliseconds: u32) {
            self.delayed_ms += milliseconds;
        }
    }

    const PRO: Cw2017Config = Cw2017Config { profile: Some(&X4PRO_PROFILE), allow_configuration: true };
    const CLASSIC: Cw2017Config = Cw2017Config { profile: None, allow_configuration: true };

    fn at(gauge: &mut Cw2017<FakeGauge>, now: u32) -> Status {
        gauge.bus_mut().now = now;
        gauge.read_status(now)
    }

    fn percentage_at(gauge: &mut Cw2017<FakeGauge>, now: u32) -> Option<u16> {
        at(gauge, now).percentage
    }

    #[test]
    fn policy_helpers() {
        assert!(version_is_running(0x0D));
        assert!(version_is_running(0x0F));
        assert!(!version_is_running(0xA0));
        assert_eq!(millivolts(0x3333), 4096, "VCELL conversion uses the OEM formula");
    }

    #[test]
    fn samples_are_cached_and_kept_through_failures() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(at(&mut gauge, 100), Status { percentage: Some(75), millivolts: Some(4096) });
        gauge.bus_mut().set(SOC, 10);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75), "rapid reads reuse the cached sample");
        gauge.bus_mut().present = false;
        assert_eq!(at(&mut gauge, 1100), Status { percentage: Some(75), millivolts: Some(4096) }, "a NACK keeps it");
        gauge.bus_mut().present = true;
        gauge.bus_mut().set(0x10, 0x12);
        gauge.bus_mut().set(SOC, 40);
        assert_eq!(percentage_at(&mut gauge, 2100), Some(40), "polling resumes after a transient failure");
        assert_eq!(gauge.bus_mut().registers[0x10], 0x12, "a sample failure does not rewrite the profile");
        gauge.bus_mut().set(SOC, 255);
        assert_eq!(percentage_at(&mut gauge, 3100), Some(40), "an invalid SOC keeps the last good sample");
    }

    #[test]
    fn a_failed_profile_read_writes_nothing_and_recovers() {
        let mut fake = FakeGauge::healthy(75);
        fake.fail_reads(0x10, 1);
        let mut gauge = Cw2017::new(fake, PRO);
        assert_eq!(at(&mut gauge, 100), Status::default());
        assert_eq!(at(&mut gauge, 1200), Status { percentage: Some(75), millivolts: Some(4096) });
        let bus = gauge.bus_mut();
        assert_eq!((bus.writes(MODE), bus.writes(SOC_ALERT), bus.writes(0x10)), (0, 0, 0));
    }

    #[test]
    fn a_confirmed_mismatch_repairs_and_restarts() {
        let mut fake = FakeGauge::healthy(75);
        fake.set(0x10, 0x12);
        let mut gauge = Cw2017::new(fake, PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        let bus = gauge.bus_mut();
        assert_eq!(bus.registers[0x10], 0x50);
        assert_eq!((bus.writes(MODE), bus.writes(SOC_ALERT), bus.writes(0x10)), (3, 1, 1));
    }

    #[test]
    fn classic_reads_only_a_running_factory_gauge() {
        for ready in [true, false] {
            let mut fake = FakeGauge::new();
            fake.set(VERSION, if ready { 0x0D } else { 0xA0 });
            fake.set(SOC_ALERT, if ready { 0x80 } else { 0 });
            fake.set(0x10, 0x12);
            fake.set(SOC, 61);
            let mut gauge = Cw2017::new(fake, CLASSIC);
            assert_eq!(percentage_at(&mut gauge, 100), ready.then_some(61));
            assert!(gauge.bus_mut().untouched(), "Classic never writes gauge calibration");
        }
    }

    #[test]
    fn read_only_accepts_only_a_valid_profile_and_never_writes() {
        for healthy in [true, false] {
            let mut fake = FakeGauge::healthy(61);
            if !healthy {
                fake.set(0x10, 0x12);
            }
            let mut gauge = Cw2017::new(fake, Cw2017Config { allow_configuration: false, ..PRO });
            assert_eq!(percentage_at(&mut gauge, 100), healthy.then_some(61));
            for now in (1100..20_000).step_by(1000) {
                gauge.bus_mut().set(MODE, 1);
                at(&mut gauge, now);
            }
            assert!(gauge.bus_mut().untouched(), "a read-only gauge is never programmed or restarted");
        }
    }

    #[test]
    fn a_sleeping_gauge_is_restarted_after_three_polls() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        gauge.bus_mut().set(MODE, 1);
        gauge.bus_mut().set(SOC, 72);
        assert_eq!(percentage_at(&mut gauge, 1100), Some(75));
        assert_eq!(percentage_at(&mut gauge, 2100), Some(75));
        assert_eq!(percentage_at(&mut gauge, 3100), Some(72), "sustained unhealthy MODE restarts the gauge");
        let bus = gauge.bus_mut();
        assert_eq!((bus.writes(MODE), bus.writes(0x10), bus.writes(SOC_ALERT)), (3, 0, 0));
    }

    #[test]
    fn a_stalled_version_gets_one_bounded_restart() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        gauge.bus_mut().set(VERSION, 0xA0);
        gauge.bus_mut().set(SOC, 68);
        at(&mut gauge, 1100);
        at(&mut gauge, 2100);
        assert_eq!(percentage_at(&mut gauge, 3100), Some(75));
        assert_eq!(gauge.bus_mut().writes(MODE), 3);
        gauge.bus_mut().set(VERSION, 0x0D);
        assert_eq!(percentage_at(&mut gauge, 4200), Some(68), "sampling resumes during the backoff");
        assert_eq!(percentage_at(&mut gauge, 5300), Some(68));
        assert_eq!(gauge.bus_mut().writes(MODE), 3, "a running version needs no further restart");
    }

    #[test]
    fn a_stuck_soc_resets_the_gauge_once() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        gauge.bus_mut().set(SOC, 255);
        at(&mut gauge, 1100);
        at(&mut gauge, 2100);
        assert_eq!(percentage_at(&mut gauge, 3100), Some(75));
        assert_eq!((gauge.bus_mut().writes(MODE), gauge.bus_mut().writes(0x10)), (3, 0));
        gauge.bus_mut().set(SOC, 62);
        assert_eq!(percentage_at(&mut gauge, 6200), Some(62));
        assert_eq!(gauge.bus_mut().writes(MODE), 3, "a completed reset is not repeated");
    }

    #[test]
    fn isolated_read_faults_write_nothing() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        gauge.bus_mut().fail_reads(MODE, 1);
        gauge.bus_mut().set(SOC, 58);
        assert_eq!(percentage_at(&mut gauge, 1100), Some(75));
        assert_eq!(percentage_at(&mut gauge, 2100), Some(58));
        assert!(gauge.bus_mut().untouched());

        let mut fake = FakeGauge::healthy(70);
        fake.fail_reads(SOC, 1);
        let mut gauge = Cw2017::new(fake, PRO);
        assert_eq!(percentage_at(&mut gauge, 100), None, "a failed SOC read at start is unknown");
        assert!(gauge.bus_mut().untouched());
        assert_eq!(percentage_at(&mut gauge, 1100), Some(70));
    }

    fn slow(behaviour: Behaviour) -> Cw2017<FakeGauge> {
        let mut fake = FakeGauge::healthy(255);
        fake.set(MODE, 1);
        fake.behaviour = behaviour;
        Cw2017::new(fake, PRO)
    }

    #[test]
    fn a_slow_first_soc_needs_no_second_reset() {
        let mut gauge = slow(Behaviour::SlowSoc { settle_ms: 2500 });
        for now in [100, 1100, 2100] {
            assert_eq!(percentage_at(&mut gauge, now), None, "unknown while the gauge settles");
        }
        assert_eq!(percentage_at(&mut gauge, 3100), Some(67));
        assert_eq!(gauge.bus_mut().resets, 1);

        let mut gauge = slow(Behaviour::SlowSoc { settle_ms: 4000 });
        for now in (100..=12_100).step_by(1000) {
            at(&mut gauge, now);
        }
        assert_eq!(percentage_at(&mut gauge, 12_100), Some(67), "sampling continues during the backoff");
        let resets = gauge.bus_mut().resets;
        assert_eq!(percentage_at(&mut gauge, 45_100), Some(67));
        assert_eq!(gauge.bus_mut().resets, resets, "a settled SOC cancels the pending restart");

        let mut gauge = slow(Behaviour::SlowSoc { settle_ms: 400_000 });
        for now in (100..=20_100).step_by(1000) {
            at(&mut gauge, now);
        }
        assert_eq!(percentage_at(&mut gauge, 20_100), None);
        let resets = gauge.bus_mut().resets;
        assert!(resets > 1 && resets < 6, "a persistent fault is retried with backoff: {resets}");
    }

    #[test]
    fn a_late_version_completes_recovery_without_a_second_reset() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        let bus = gauge.bus_mut();
        bus.behaviour = Behaviour::SlowVersion;
        bus.reset_at = 100;
        bus.set(SOC, 255);
        at(&mut gauge, 1100);
        assert_eq!(percentage_at(&mut gauge, 2100), Some(75));
        assert_eq!(percentage_at(&mut gauge, 3100), Some(75));
        assert_eq!(gauge.bus_mut().resets, 1);
        assert_eq!(percentage_at(&mut gauge, 4100), Some(75));
        assert_eq!(percentage_at(&mut gauge, 5100), Some(67));
        assert_eq!(gauge.bus_mut().resets, 1);

        let mut gauge = slow(Behaviour::SlowVersion);
        assert_eq!(percentage_at(&mut gauge, 100), None);
        assert_eq!(percentage_at(&mut gauge, 1100), None);
        assert_eq!(percentage_at(&mut gauge, 2100), Some(67));
        assert_eq!(gauge.bus_mut().resets, 1);
    }

    #[test]
    fn failed_recoveries_back_off() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(75), PRO);
        assert_eq!(percentage_at(&mut gauge, 100), Some(75));
        gauge.bus_mut().set(VERSION, 0xA0);
        gauge.bus_mut().set(SOC, 255);
        at(&mut gauge, 1100);
        at(&mut gauge, 2100);
        gauge.bus_mut().delayed_ms = 0;
        assert_eq!(percentage_at(&mut gauge, 3100), Some(75));
        assert!(gauge.bus_mut().delayed_ms <= 1100, "a failed pass blocks at most 1.1 s");
        assert_eq!(gauge.bus_mut().writes(MODE), 3);
        assert_eq!(percentage_at(&mut gauge, 4200), Some(75));
        assert_eq!(gauge.bus_mut().writes(MODE), 3, "a throttled retry adds no reset");
        assert_eq!(percentage_at(&mut gauge, 5300), Some(75));
        assert_eq!(gauge.bus_mut().writes(MODE), 6);
        assert_eq!(percentage_at(&mut gauge, 8600), Some(75));
        assert_eq!(gauge.bus_mut().writes(MODE), 6, "a longer backoff blocks the retry");
        assert_eq!(percentage_at(&mut gauge, 9600), Some(75));
        assert_eq!(gauge.bus_mut().writes(MODE), 9);
    }

    #[test]
    fn timing_survives_the_clock_wrapping() {
        let start = u32::MAX - 1500;
        let mut gauge = Cw2017::new(FakeGauge::healthy(70), PRO);
        assert_eq!(percentage_at(&mut gauge, start), Some(70));
        gauge.bus_mut().set(MODE, 1);
        gauge.bus_mut().set(SOC, 66);
        assert_eq!(percentage_at(&mut gauge, u32::MAX - 500), Some(70));
        assert_eq!(percentage_at(&mut gauge, 500), Some(70));
        assert_eq!(percentage_at(&mut gauge, 1500), Some(66));
        assert_eq!((gauge.bus_mut().writes(MODE), gauge.bus_mut().writes(0x10)), (3, 0));
    }

    #[test]
    fn classic_recovers_without_writing() {
        let mut gauge = Cw2017::new(FakeGauge::healthy(61), CLASSIC);
        assert_eq!(percentage_at(&mut gauge, 100), Some(61));
        gauge.bus_mut().set(MODE, 1);
        gauge.bus_mut().set(SOC, 55);
        assert_eq!(percentage_at(&mut gauge, 1100), Some(61));
        assert_eq!(percentage_at(&mut gauge, 2100), Some(61));
        assert_eq!(percentage_at(&mut gauge, 3100), Some(61));
        assert!(gauge.bus_mut().untouched());
        gauge.bus_mut().set(MODE, 0);
        assert_eq!(percentage_at(&mut gauge, 4200), Some(55));
        assert_eq!(percentage_at(&mut gauge, 5300), Some(55));
        assert!(gauge.bus_mut().untouched());

        let mut absent = FakeGauge::new();
        absent.present = false;
        assert_eq!(percentage_at(&mut Cw2017::new(absent, CLASSIC), 100), None);
    }
}
