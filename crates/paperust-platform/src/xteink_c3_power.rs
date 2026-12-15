//! Battery and external power of the ESP32-C3 boards: on X4 the battery voltage on the ADC of
//! GPIO0 behind a halving divider and USB on GPIO20; on X3 the BQ27220 fuel gauge on I2C, whose
//! charge current is also the sign of a charger. Ported from `BatteryMonitor.cpp` (the ADC and
//! BQ27220 branches, with the design-capacity load), `Battery.cpp`, `BatteryEstimatePolicy.h`,
//! `UsbPolicy.h` and the GPIO13 levels of `PowerPolicy.cpp`, with the tests of
//! `test/unit/battery`.

use crate::Board;
use crate::battery::Status;
use crate::xteink_c3::{BQ27220_CURRENT_REGISTER, BQ27220_SOC_REGISTER, BQ27220_VOLTAGE_REGISTER};

/// How long an X4 battery reading stands before the ADC is read again (`kAdcPollIntervalMs`).
pub const ADC_POLL_MS: u32 = 5000;
/// How long a BQ27220 value stands before the gauge is read again (`kBqPollIntervalMs`).
pub const BQ27220_POLL_MS: u32 = 1000;
/// The plausible BQ27220 voltage, in millivolts; readings outside are bus noise.
const BQ27220_MILLIVOLTS: std::ops::RangeInclusive<u16> = 2500..=5000;
/// Pause before the second try of a BQ27220 current that never read (`isCharging`).
const BQ27220_RETRY_MS: u32 = 2;

/// The charge of a LiPo cell from its voltage (`percentageFromMillivolts`): a cubic fitted to
/// samples, clamped to 0..=100 and rounded.
pub fn adc_percentage(millivolts: u16) -> u16 {
    let volts = f64::from(millivolts) / 1000.0;
    let y = -144.9390 * volts * volts * volts + 1655.8629 * volts * volts - 6158.8520 * volts + 7501.3202;
    // In range after the clamp, so the cast is exact.
    y.clamp(0.0, 100.0).round() as u16
}

/// The battery voltage from the ADC pin voltage: the divider halves it.
pub fn adc_battery_millivolts(pin_millivolts: u16) -> u16 {
    pin_millivolts.saturating_mul(2)
}

/// The smoothed X4 charge, kept in RTC memory across deep sleep (`RetainedEstimate`): tenths of
/// a percent, with a magic word that tells it from leftover memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetainedEstimate {
    pub magic: u32,
    pub scaled_percent: u16,
}

impl RetainedEstimate {
    pub const MAGIC: u32 = 0x4241_5454;
    /// The most a kept estimate may differ from a new reading and still be used.
    pub const MAX_DELTA: u16 = 25;

    /// An estimate that starts at `raw_percent`.
    pub const fn seed(raw_percent: u16) -> Self {
        Self { magic: Self::MAGIC, scaled_percent: raw_percent.saturating_mul(10) }
    }

    /// The percentage shown.
    pub const fn display_percent(self) -> u16 {
        ((self.scaled_percent as u32 + 5) / 10) as u16
    }

    /// The estimate is whole and close enough to `raw_percent` to go on from.
    pub const fn is_usable(self, raw_percent: u16) -> bool {
        if self.magic != Self::MAGIC || self.scaled_percent > 1000 || raw_percent > 100 {
            return false;
        }
        self.display_percent().abs_diff(raw_percent) <= Self::MAX_DELTA
    }

    /// One step of the moving average towards `raw_percent`, or a new start from it.
    pub const fn update(self, raw_percent: u16) -> Self {
        if !self.is_usable(raw_percent) {
            return Self::seed(raw_percent);
        }
        let scaled = (self.scaled_percent as u32 * 9 + raw_percent as u32 * 10) / 10;
        Self { magic: Self::MAGIC, scaled_percent: scaled as u16 }
    }
}

/// The X4 battery: the ADC read at most every [`ADC_POLL_MS`], its percentage smoothed by a
/// [`RetainedEstimate`] (`Battery::readStatus` for `BatteryBackend::Adc`).
#[derive(Debug, Clone)]
pub struct AdcBattery {
    estimate: RetainedEstimate,
    /// The last status and when it was read.
    cached: Option<(u32, Status)>,
}

impl AdcBattery {
    /// Goes on from `retained`, the estimate kept in RTC memory (reset at a cold start).
    pub fn new(retained: RetainedEstimate) -> Self {
        Self { estimate: retained, cached: None }
    }

    /// The status at `now_ms`; `sample` reads the ADC pin in millivolts, `None` on an error.
    /// A failed sample gives the last status and is tried again at the next call.
    pub fn read_status(&mut self, now_ms: u32, sample: impl FnOnce() -> Option<u16>) -> Status {
        if let Some((at, status)) = self.cached
            && now_ms.wrapping_sub(at) < ADC_POLL_MS
        {
            return status;
        }
        let Some(pin_millivolts) = sample() else {
            return self.cached.map(|(_, status)| status).unwrap_or_default();
        };
        let millivolts = adc_battery_millivolts(pin_millivolts);
        self.estimate = self.estimate.update(adc_percentage(millivolts));
        let status = Status { percentage: Some(self.estimate.display_percent()), millivolts: Some(millivolts) };
        self.cached = Some((now_ms, status));
        status
    }

    /// The estimate to keep in RTC memory.
    pub fn retained(&self) -> RetainedEstimate {
        self.estimate
    }
}

/// Register access to the BQ27220: 16-bit little-endian registers.
pub trait Bq27220Bus {
    /// Reads one register; `None` on a bus error.
    fn read_word(&mut self, register: u8) -> Option<u16>;
    /// Writes one register in one I2C write (the X3 gauge ignores a subcommand split in two);
    /// false on a bus error.
    fn write_word(&mut self, register: u8, value: u16) -> bool;
    /// Waits, blocking.
    fn delay_ms(&mut self, milliseconds: u32);
    /// Milliseconds since start, the clock of `millis()`; it may wrap.
    fn now_ms(&mut self) -> u32;
}

/// The design capacity of the X3 cell (`designCapacityMah` of the X3 profile).
pub const X3_DESIGN_CAPACITY_MAH: u16 = 650;
/// TI's default capacity, which the load replaces.
pub const BQ27220_DEFAULT_CAPACITY_MAH: u16 = 3000;
/// Registers and Data Memory addresses of the load (TRM SLUUBD4A 6.1).
const BQ27220_CONTROL: u8 = 0x00;
const BQ27220_FULL_CHARGE_CAPACITY: u8 = 0x12;
/// CFGUPDATE in bit 10, SEC[1:0] in bits 2:1.
const BQ27220_OPERATION_STATUS: u8 = 0x3A;
const BQ27220_DESIGN_CAPACITY: u8 = 0x3C;
const BQ27220_MAC_CONTROL: u8 = 0x3E;
const BQ27220_MAC_DATA: u8 = 0x40;
/// `MACDataSum()`, with `MACDataLen()` in the high byte.
const BQ27220_MAC_DATA_SUM: u8 = 0x60;
pub const BQ27220_DM_LEARNED_FCC: u16 = 0x929D;
pub const BQ27220_DM_DESIGN_CAPACITY: u16 = 0x929F;
/// Unseal (two keys), full access (two keys), `ENTER_CFG_UPDATE`.
pub const BQ27220_UNLOCK: [u16; 5] = [0x0414, 0x3672, 0xFFFF, 0xFFFF, 0x0090];
/// `EXIT_CFG_UPDATE_REINIT`, after a block was written.
pub const BQ27220_EXIT_REINIT: u16 = 0x0091;
/// `EXIT_CFG_UPDATE`, when nothing was written.
pub const BQ27220_EXIT: u16 = 0x0092;
/// `SEAL`.
pub const BQ27220_SEAL: u16 = 0x0030;
const CFG_UPDATE: u16 = 0x0400;

fn sealed(status: u16) -> bool {
    (status >> 1) & 3 == 3
}

fn in_config_update(status: u16) -> bool {
    status & CFG_UPDATE != 0
}

/// A Learned Full Charge Capacity too high for a cell of `mah` (`bq27220TooHigh`): a learning
/// cycle moves it at most 256 mAh down (TRM 1.1.3), so one learned against TI's 3000 mAh
/// default stays far above a small cell.
pub fn bq27220_too_high(learned: u16, mah: u16) -> bool {
    u32::from(learned) > u32::from(mah) + u32::from(mah) / 4
}

/// `MACDataSum()` after the big-endian word `old` (as `MACData()` reads it) of the block becomes
/// `mah`: the checksum adjusted by the bytes that change, the length byte kept.
pub fn bq27220_checksum(sum: u16, old: u16, mah: u16) -> u16 {
    let low = (sum as u8)
        .wrapping_add((old & 0xFF) as u8)
        .wrapping_add((old >> 8) as u8)
        .wrapping_sub((mah & 0xFF) as u8)
        .wrapping_sub((mah >> 8) as u8);
    (sum & 0xFF00) | u16::from(low)
}

/// The design-capacity load of the BQ27220 (`Bq27220Load` and `bq27220LoadStep_`), stepped from
/// the main loop: unseal, full access, CONFIG UPDATE, Learned Full Charge Capacity and Design
/// Capacity written as checksummed Data Memory blocks, exit (with a reinit if something was
/// written), seal. The X3 gauge ignores keys sent back to back and drops a second key sent more
/// than 4 s after the first, so the keys go 1.5 s apart.
///
/// Nothing is kept across starts: each start decides from the gauge. Design Capacity reading
/// 3000 (TI's default), or reading the cell's capacity with a Full Charge Capacity too high,
/// starts the load; a capacity it does not know is left alone, and a value already right is
/// never written again. A failed step closes the load (exit, then seal, verified), retrying
/// with a growing gap until the gauge reads sealed and out of CONFIG UPDATE.
#[derive(Debug, Clone)]
pub struct DesignCapacityLoad {
    mah: u16,
    /// 0 check, 1-5 unlock keys, 6 learned FCC, 7 design capacity, 8 exit wait, 9 done.
    step: u8,
    cfg: bool,
    wrote: bool,
    /// The exit was accepted, CFGUPDATE clear not yet observed.
    exit_sent: bool,
    /// Key-pair windows lost to blocking loop work.
    restarts: u8,
    /// Failed exits or seals; grows the retry gap.
    exit_retries: u8,
    at: u32,
    since: u32,
}

impl DesignCapacityLoad {
    pub fn new(mah: u16) -> Self {
        Self { mah, step: 0, cfg: false, wrote: false, exit_sent: false, restarts: 0, exit_retries: 0, at: 0, since: 0 }
    }

    /// True once the load ended with the gauge sealed and out of CONFIG UPDATE, or found nothing
    /// to do.
    pub fn done(&self) -> bool {
        self.step == 9
    }

    /// One short step at `now_ms` (`serviceDesignCapacity`); true while the load still runs.
    pub fn service(&mut self, bus: &mut impl Bq27220Bus, now_ms: u32) -> bool {
        if self.mah == 0 {
            return false;
        }
        self.step_at(bus, now_ms)
    }

    fn next(&mut self, bus: &mut impl Bq27220Bus, step: u8, gap: u32) -> bool {
        self.step = step;
        // Scheduled from completion, not from loop entry.
        self.at = bus.now_ms().wrapping_add(gap);
        true
    }

    /// Stays pending and retries the close-out later, with a growing gap.
    fn back_off(&mut self, bus: &mut impl Bq27220Bus) -> bool {
        if self.exit_retries < 8 {
            self.exit_retries += 1;
        }
        self.since = bus.now_ms();
        self.next(bus, 8, 500 << self.exit_retries.min(4))
    }

    /// Leaves CONFIG UPDATE (with a reinit once a block was written), then seals.
    fn close(&mut self, bus: &mut impl Bq27220Bus) -> bool {
        if self.cfg {
            let exit = if self.wrote { BQ27220_EXIT_REINIT } else { BQ27220_EXIT };
            if bus.write_word(BQ27220_CONTROL, exit) {
                self.cfg = false;
                self.exit_sent = true;
                self.since = bus.now_ms();
                return self.next(bus, 8, 500);
            }
            // A failed exit must never count as done: the gauge would stay in CONFIG UPDATE.
            return self.back_off(bus);
        }
        if self.exit_sent {
            // Done needs a read that sees CFGUPDATE clear.
            return self.back_off(bus);
        }
        let verified = bus.write_word(BQ27220_CONTROL, BQ27220_SEAL)
            && bus
                .read_word(BQ27220_OPERATION_STATUS)
                .is_some_and(|status| sealed(status) && !in_config_update(status));
        if !verified {
            return self.back_off(bus);
        }
        self.step = 9;
        false
    }

    /// `bq27220WriteParam_`: replaces TI's default Design Capacity, or a Learned Full Charge
    /// Capacity that is too high, in one big-endian word, adjusting the block checksum.
    fn write_param(&mut self, bus: &mut impl Bq27220Bus, address: u16) -> bool {
        let mah = self.mah;
        if !bus.write_word(BQ27220_MAC_CONTROL, address) {
            return false;
        }
        bus.delay_ms(10);
        let Some(old) = bus.read_word(BQ27220_MAC_DATA) else { return false };
        let Some(sum) = bus.read_word(BQ27220_MAC_DATA_SUM) else { return false };
        let value = old.swap_bytes();
        let needed = if address == BQ27220_DM_LEARNED_FCC {
            bq27220_too_high(value, mah)
        } else {
            value == BQ27220_DEFAULT_CAPACITY_MAH
        };
        if !needed {
            return true;
        }
        self.wrote = true;
        let sum = bq27220_checksum(sum, old, mah);
        // Reading MACDataSum() moves the X3 gauge to the next block: select this one again.
        if !bus.write_word(BQ27220_MAC_CONTROL, address) {
            return false;
        }
        bus.delay_ms(10);
        bus.write_word(BQ27220_MAC_DATA, mah.swap_bytes()) && bus.write_word(BQ27220_MAC_DATA_SUM, sum)
    }

    fn step_at(&mut self, bus: &mut impl Bq27220Bus, now: u32) -> bool {
        let mah = self.mah;
        // Not yet due: a negative distance to the scheduled time, as `(long)(now - at) < 0`.
        if self.step == 9 || (now.wrapping_sub(self.at) as i32) < 0 {
            return self.step != 9;
        }
        if self.step == 0 {
            self.step = 9;
            let Some(design) = bus.read_word(BQ27220_DESIGN_CAPACITY) else { return false };
            let Some(status) = bus.read_word(BQ27220_OPERATION_STATUS) else { return false };
            self.cfg = in_config_update(status);
            let security = (status >> 1) & 3;
            if design == mah && (self.cfg || security != 3) {
                // An earlier load was cut short.
                self.wrote = true;
                return self.close(bus);
            }
            let start = if design == mah {
                bus.read_word(BQ27220_FULL_CHARGE_CAPACITY).is_some_and(|fcc| bq27220_too_high(fcc, mah))
            } else {
                design == BQ27220_DEFAULT_CAPACITY_MAH
            };
            if !start {
                return false;
            }
            self.step = match security {
                3 => 1,
                1 => 5,
                _ => 3,
            };
            // No key was sent in this sequence yet.
            self.since = now;
        }
        if self.step <= 5 {
            // The gauge drops a second key sent more than 4 s after the first. Blocking loop
            // work can outlive that window, so the pair starts over once; a second lost window
            // gives up for this start.
            if (self.step == 2 || self.step == 4) && now.wrapping_sub(self.since) >= 4000 {
                self.restarts = self.restarts.saturating_add(1);
                if self.restarts > 1 {
                    return self.close(bus);
                }
                self.step = 1;
            }
            self.cfg |= self.step == 5;
            if !bus.write_word(BQ27220_CONTROL, BQ27220_UNLOCK[usize::from(self.step - 1)]) {
                return self.close(bus);
            }
            // The gauge times the pair from the receipt of a key.
            self.since = bus.now_ms();
            let gap = if self.step == 5 { 500 } else { 1500 };
            return self.next(bus, self.step + 1, gap);
        }
        if self.step == 6 || self.step == 8 {
            let entering = self.step == 6;
            let reached =
                bus.read_word(BQ27220_OPERATION_STATUS).is_some_and(|status| in_config_update(status) == entering);
            if !reached && now.wrapping_sub(self.since) < 5000 {
                return self.next(bus, self.step, 500);
            }
            // Learned FCC first, Design Capacity half a second later: the X3 gauge can miss a
            // block select sent right after a block write. If anything fails, the gauge still
            // reads 3000 or a Full Charge Capacity too high, and the next start retries.
            if entering && reached && self.write_param(bus, BQ27220_DM_LEARNED_FCC) {
                return self.next(bus, 7, 500);
            }
            if !entering && reached {
                self.exit_sent = false;
            }
        } else {
            self.write_param(bus, BQ27220_DM_DESIGN_CAPACITY);
        }
        self.close(bus)
    }

    /// Before sleep (`finishDesignCapacity`): from the gauge's own state, leaves CONFIG UPDATE
    /// (an entry sent just before lands within 2 s, the exit's reinit within 5 s), then seals
    /// and verifies. True once the gauge reads sealed and out of CONFIG UPDATE; a failure
    /// stays pending, so the next call retries.
    pub fn finish(&mut self, bus: &mut impl Bq27220Bus) -> bool {
        if self.mah == 0 {
            return true;
        }
        let Some(mut status) = bus.read_word(BQ27220_OPERATION_STATUS) else { return false };
        if self.step == 9 && !in_config_update(status) && sealed(status) {
            return true;
        }
        if self.cfg && !in_config_update(status) {
            for _ in 0..20 {
                bus.delay_ms(100);
                if let Some(read) = bus.read_word(BQ27220_OPERATION_STATUS) {
                    status = read;
                    if in_config_update(read) {
                        break;
                    }
                }
            }
        }
        let mut ok = true;
        if in_config_update(status) {
            let exit = if self.wrote { BQ27220_EXIT_REINIT } else { BQ27220_EXIT };
            ok = bus.write_word(BQ27220_CONTROL, exit);
            let mut cleared = false;
            for _ in 0..50 {
                bus.delay_ms(100);
                if bus.read_word(BQ27220_OPERATION_STATUS).is_some_and(|poll| !in_config_update(poll)) {
                    cleared = true;
                    break;
                }
            }
            ok = ok && cleared;
        }
        if ok {
            ok = bus.write_word(BQ27220_CONTROL, BQ27220_SEAL)
                && bus
                    .read_word(BQ27220_OPERATION_STATUS)
                    .is_some_and(|status| sealed(status) && !in_config_update(status));
        }
        if ok {
            self.step = 9;
        }
        ok
    }
}

/// What the X3 gauge gives: the battery and whether it charges, `None` until known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GaugeReading {
    pub status: Status,
    pub charging: Option<bool>,
}

/// One gauge value: the last good one and when it was polled.
#[derive(Debug, Clone, Copy, Default)]
struct Polled<T> {
    value: Option<T>,
    at: u32,
}

impl<T: Copy> Polled<T> {
    /// The value at `now_ms`: the last good one within [`BQ27220_POLL_MS`] of its poll, else a
    /// new reading, else the last good one. Nothing good yet: read every time.
    fn get(&mut self, now_ms: u32, read: impl FnOnce() -> Option<T>) -> Option<T> {
        if self.value.is_some() && now_ms.wrapping_sub(self.at) < BQ27220_POLL_MS {
            return self.value;
        }
        self.at = now_ms;
        if let Some(value) = read() {
            self.value = Some(value);
        }
        self.value
    }
}

/// The BQ27220 of X3, read as `BatteryMonitor` reads it: charge, voltage and current each
/// polled at most every [`BQ27220_POLL_MS`], a failed or implausible reading replaced by the
/// last good one. Unlike C++, which shows 100 % and 4100 mV until the first good reading, the
/// values stay `None` until then, which the shell shows as unknown.
pub struct Bq27220<B> {
    bus: B,
    percentage: Polled<u16>,
    millivolts: Polled<u16>,
    /// The current register as read: a two's-complement current in mA.
    current: Polled<u16>,
    /// `None`: read only (`allowConfiguration` false, as on a timer wake).
    load: Option<DesignCapacityLoad>,
}

impl<B: Bq27220Bus> Bq27220<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus,
            percentage: Polled::default(),
            millivolts: Polled::default(),
            current: Polled::default(),
            load: None,
        }
    }

    /// The gauge with the design-capacity load of `mah` (`allowConfiguration`).
    pub fn with_design_capacity(bus: B, mah: u16) -> Self {
        Self { load: Some(DesignCapacityLoad::new(mah)), ..Self::new(bus) }
    }

    /// One short step of the design-capacity load; true while it still runs.
    pub fn service_design_capacity(&mut self, now_ms: u32) -> bool {
        self.load.as_mut().is_some_and(|load| load.service(&mut self.bus, now_ms))
    }

    /// Closes the design-capacity load before sleep; true if the gauge is left sealed and out
    /// of CONFIG UPDATE, or no load runs.
    pub fn finish_design_capacity(&mut self) -> bool {
        self.load.as_mut().is_none_or(|load| load.finish(&mut self.bus))
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// The gauge at `now_ms`. Charging means a positive current; a current that never read is
    /// tried twice, 2 ms apart (`isCharging`).
    pub fn read(&mut self, now_ms: u32) -> GaugeReading {
        let bus = &mut self.bus;
        let percentage =
            self.percentage.get(now_ms, || bus.read_word(BQ27220_SOC_REGISTER).filter(|percent| *percent <= 100));
        let millivolts = self
            .millivolts
            .get(now_ms, || bus.read_word(BQ27220_VOLTAGE_REGISTER).filter(|mv| BQ27220_MILLIVOLTS.contains(mv)));
        let current = self.current.get(now_ms, || {
            bus.read_word(BQ27220_CURRENT_REGISTER).or_else(|| {
                bus.delay_ms(BQ27220_RETRY_MS);
                bus.read_word(BQ27220_CURRENT_REGISTER)
            })
        });
        GaugeReading {
            status: Status { percentage, millivolts },
            // The register holds a two's-complement current.
            charging: current.map(|raw| raw as i16 > 0),
        }
    }
}

/// The signs of external power the board has (`UsbPolicy::Inputs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerSigns {
    /// X4: GPIO20 high.
    pub detect_pin_high: bool,
    /// X3: the gauge reports a charge current.
    pub gauge_charging: Option<bool>,
    /// A computer on the USB Serial/JTAG port.
    pub usb_host: bool,
}

/// External power (`UsbPolicy::evaluate` with the C3 profiles): on X3 the gauge charging (a
/// charger that stopped at a full battery does not count), on X4 the detect pin; on both a
/// computer on the USB port.
pub fn external_power(board: Board, signs: PowerSigns) -> bool {
    let board_sign = match board {
        Board::X3 => signs.gauge_charging == Some(true),
        _ => signs.detect_pin_high,
    };
    board_sign || signs.usb_host
}

/// The level GPIO13 holds through deep sleep (`prepareSleepPins`): the X4 battery latch stays
/// on with external power and for a timer wake (the board would lose power otherwise); the X3
/// card power stays on only for a timer wake, which needs it high to start the chip.
pub fn gpio13_high_in_sleep(board: Board, external_power: bool, timer_wake: bool) -> bool {
    match board {
        Board::X3 => timer_wake,
        _ => external_power || timer_wake,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adc_curve_as_in_cpp() {
        for (millivolts, percent) in [(3500, 15), (3700, 41), (3800, 55), (3900, 70), (4000, 84), (4100, 96)] {
            assert_eq!(adc_percentage(millivolts), percent, "{millivolts} mV");
        }
        let mut previous = adc_percentage(3500);
        for millivolts in 3501..=4150 {
            let percent = adc_percentage(millivolts);
            assert!(percent >= previous, "monotonic at {millivolts} mV");
            previous = percent;
        }
        for millivolts in [4150, 4200, 4500] {
            assert_eq!(adc_percentage(millivolts), 100);
        }
        assert_eq!(adc_percentage(5000), 0, "the cubic clamps low");
        assert!((0..=u16::MAX).all(|millivolts| adc_percentage(millivolts) <= 100));
        assert_eq!(adc_battery_millivolts(2000), 4000);
        assert_eq!(adc_battery_millivolts(u16::MAX), u16::MAX);
    }

    #[test]
    fn estimate_as_in_cpp() {
        let initial = RetainedEstimate::seed(86);
        assert!(initial.is_usable(86));
        assert_eq!(initial.display_percent(), 86);
        let retained94 = RetainedEstimate::seed(94);
        assert!(retained94.is_usable(86), "a plausible kept estimate survives a restart");
        let filtered = retained94.update(86);
        assert_eq!(filtered.display_percent(), 93, "the average moves gradually");
        assert_eq!(filtered.update(85).display_percent(), 92);
        assert!(!RetainedEstimate { magic: 0, ..retained94 }.is_usable(86), "bad magic");
        assert!(!RetainedEstimate { scaled_percent: 1001, ..retained94 }.is_usable(86), "out of range");
        assert!(!RetainedEstimate::seed(100).is_usable(40), "too far from the reading");
        assert_eq!(RetainedEstimate::seed(100).update(40).display_percent(), 40);
        assert!(!RetainedEstimate::default().is_usable(0), "zeroed memory is no estimate");
        let garbage = RetainedEstimate { magic: RetainedEstimate::MAGIC, scaled_percent: u16::MAX };
        assert_eq!(garbage.update(50).display_percent(), 50);
        assert_eq!(garbage.display_percent(), 6554, "no overflow");
    }

    /// `BatteryAdcResumeTest`: minute wakes track the charge, polling stays bounded, a cold
    /// start starts over.
    #[test]
    fn adc_battery_as_in_cpp() {
        let mut battery = AdcBattery::new(RetainedEstimate::default());
        assert_eq!(battery.read_status(0, || Some(4150 / 2)).percentage, Some(100));
        let mut retained = battery.retained();
        let mut percentage = 100;
        for _minute in 0..60 {
            let mut woke = AdcBattery::new(retained);
            let mut reads = 0;
            let status = woke.read_status(0, || {
                reads += 1;
                Some(2000)
            });
            assert_eq!(reads, 1);
            assert_eq!(status.millivolts, Some(4000));
            let shown = status.percentage.unwrap();
            assert!(shown <= percentage && shown >= 84);
            percentage = shown;
            retained = woke.retained();
        }
        assert_eq!(percentage, 84);

        let mut awake = AdcBattery::new(retained);
        assert_eq!(awake.read_status(0, || Some(2000)).percentage, Some(84));
        assert_eq!(awake.read_status(4999, || Some(1750)).percentage, Some(84), "cached");
        assert_eq!(awake.read_status(5000, || Some(1750)).percentage, Some(15), "far off: starts over");
        assert_eq!(awake.read_status(10_000, || None).percentage, Some(15), "a failed sample keeps the last");
        assert_eq!(AdcBattery::new(RetainedEstimate::default()).read_status(0, || None), Status::default());

        let mut cold = AdcBattery::new(RetainedEstimate::default());
        assert_eq!(cold.read_status(0, || Some(4150 / 2)).percentage, Some(100));
        // The clock of milliseconds wraps.
        let mut wrapping = AdcBattery::new(RetainedEstimate::default());
        wrapping.read_status(u32::MAX - 10, || Some(2000));
        assert_eq!(wrapping.read_status(100, || Some(1750)).millivolts, Some(4000), "within the poll");
    }

    #[derive(Default)]
    struct FakeGauge {
        soc: Option<u16>,
        millivolts: Option<u16>,
        current: Option<u16>,
        reads: usize,
        waited: u32,
    }

    impl Bq27220Bus for FakeGauge {
        fn read_word(&mut self, register: u8) -> Option<u16> {
            self.reads += 1;
            match register {
                BQ27220_SOC_REGISTER => self.soc,
                BQ27220_VOLTAGE_REGISTER => self.millivolts,
                BQ27220_CURRENT_REGISTER => self.current,
                _ => None,
            }
        }

        fn write_word(&mut self, _register: u8, _value: u16) -> bool {
            false
        }

        fn delay_ms(&mut self, milliseconds: u32) {
            self.waited += milliseconds;
        }

        fn now_ms(&mut self) -> u32 {
            self.waited
        }
    }

    #[test]
    fn bq27220_as_in_cpp() {
        let mut gauge = Bq27220::new(FakeGauge::default());
        assert_eq!(gauge.read(0), GaugeReading::default(), "nothing before the first good reading");
        assert_eq!(gauge.bus_mut().reads, 4, "the current is tried twice");
        assert_eq!(gauge.bus_mut().waited, 2);
        assert_eq!(gauge.read(1).status, Status::default(), "no reading: read again at once");

        *gauge.bus_mut() =
            FakeGauge { soc: Some(80), millivolts: Some(3900), current: Some(150), ..FakeGauge::default() };
        let reading = gauge.read(10);
        assert_eq!(reading.status, Status { percentage: Some(80), millivolts: Some(3900) });
        assert_eq!(reading.charging, Some(true));
        gauge.bus_mut().soc = Some(79);
        assert_eq!(gauge.read(1009).status.percentage, Some(80), "polled at most once a second");
        assert_eq!(gauge.read(1010).status.percentage, Some(79));

        // Implausible or failed readings keep the last good value.
        gauge.bus_mut().soc = Some(101);
        gauge.bus_mut().millivolts = Some(5001);
        gauge.bus_mut().current = None;
        let reading = gauge.read(2100);
        assert_eq!(reading.status, Status { percentage: Some(79), millivolts: Some(3900) });
        assert_eq!(reading.charging, Some(true));
        gauge.bus_mut().millivolts = Some(2499);
        assert_eq!(gauge.read(3200).status.millivolts, Some(3900));

        // A negative current: discharging; zero: a charger that stopped.
        gauge.bus_mut().current = Some((-120i16) as u16);
        assert_eq!(gauge.read(4300).charging, Some(false));
        gauge.bus_mut().current = Some(0);
        assert_eq!(gauge.read(5400).charging, Some(false));
    }

    #[test]
    fn external_power_as_in_cpp() {
        let host = PowerSigns { usb_host: true, ..PowerSigns::default() };
        let pin = PowerSigns { detect_pin_high: true, ..PowerSigns::default() };
        let charging = PowerSigns { gauge_charging: Some(true), ..PowerSigns::default() };
        assert!(external_power(Board::X3, host) && external_power(Board::X4, host));
        assert!(external_power(Board::X4, pin) && !external_power(Board::X3, pin), "X3 has no detect pin");
        assert!(external_power(Board::X3, charging) && !external_power(Board::X4, charging), "X4 has no gauge");
        assert!(!external_power(Board::X3, PowerSigns { gauge_charging: Some(false), ..PowerSigns::default() }));
        assert!(!external_power(Board::X4, PowerSigns::default()));
    }

    #[test]
    fn gpio13_as_in_cpp() {
        assert!(!gpio13_high_in_sleep(Board::X4, false, false), "on battery the latch switches X4 off");
        assert!(gpio13_high_in_sleep(Board::X4, true, false), "external power keeps the latch");
        assert!(gpio13_high_in_sleep(Board::X4, false, true));
        assert!(!gpio13_high_in_sleep(Board::X3, true, false), "the X3 card loses power");
        assert!(gpio13_high_in_sleep(Board::X3, false, true), "the timer wake needs it high");
    }

    /// Model of the X3 BQ27220 from `BatteryMonitorCapacityTest.cpp` (itself from the FreeInk
    /// SDK): keys sent back to back are ignored, a second key sent more than 4 s after the first
    /// is dropped, `MACData()` moves to the next block when `MACDataSum()` is read, a block
    /// select right after a block write can be missed, and Full Charge Capacity copies Learned
    /// Full Charge Capacity at each reinit. Its clock advances with transactions and waits.
    #[derive(Clone)]
    struct ModelGauge {
        now: u32,
        /// SEC[1:0]: 3 sealed, 2 unsealed, 1 full access.
        sec: u8,
        cfg: bool,
        /// Index of the transaction the bus refuses.
        refuse: Option<usize>,
        refuse_seal: bool,
        cfg_clear_delay: u32,
        reinits: u32,
        fcc: u16,
        log: Vec<String>,
        dm: [u8; 0x100],
        mac: u16,
        staged: u16,
        last_key: u16,
        last_key_at: u32,
        committed_at: u32,
        cfg_clear_at: u32,
        exit_pending: bool,
        entry_pending: bool,
        refuse_exit_once: bool,
        refuse_exits_left: u32,
        refuse_status_reads_left: u32,
        cfg_set_delay: u32,
        cfg_set_at: u32,
        first_key_latency: u32,
        write_latency: u32,
        read_latency: u32,
    }

    const TARGET: u16 = X3_DESIGN_CAPACITY_MAH;
    const DM_BASE: u16 = 0x9280;

    impl ModelGauge {
        fn new() -> Self {
            let mut dm = [0u8; 0x100];
            for (index, byte) in dm.iter_mut().enumerate() {
                *byte = (index * 37 + 11) as u8;
            }
            let mut gauge = Self {
                now: 1000,
                sec: 3,
                cfg: false,
                refuse: None,
                refuse_seal: false,
                cfg_clear_delay: 0,
                reinits: 0,
                fcc: 3000,
                log: Vec::new(),
                dm,
                mac: 0,
                staged: 0,
                last_key: 0,
                last_key_at: 0,
                committed_at: 0,
                cfg_clear_at: u32::MAX,
                exit_pending: false,
                entry_pending: false,
                refuse_exit_once: false,
                refuse_exits_left: 0,
                refuse_status_reads_left: 0,
                cfg_set_delay: 0,
                cfg_set_at: 0,
                first_key_latency: 0,
                write_latency: 0,
                read_latency: 0,
            };
            gauge.set(BQ27220_DM_LEARNED_FCC, 3000);
            gauge.set(BQ27220_DM_DESIGN_CAPACITY, 3000);
            gauge
        }

        fn set(&mut self, address: u16, value: u16) {
            let at = usize::from(address - DM_BASE);
            self.dm[at] = (value >> 8) as u8;
            self.dm[at + 1] = value as u8;
        }

        fn get(&self, address: u16) -> u16 {
            let at = usize::from(address - DM_BASE);
            u16::from(self.dm[at]) << 8 | u16::from(self.dm[at + 1])
        }

        /// `MACDataSum()` over the address and the block, first two bytes replaced.
        fn sum(&self, first: u8, second: u8) -> u8 {
            let base = usize::from(self.mac - DM_BASE);
            let mut total =
                u32::from(self.mac & 0xFF) + u32::from(self.mac >> 8) + u32::from(first) + u32::from(second);
            for index in 2..32 {
                total += u32::from(self.dm[base + index]);
            }
            255u32.wrapping_sub(total) as u8
        }

        fn key_follows(&self, first: u16, second: u16, word: u16) -> bool {
            let gap = self.now.wrapping_sub(self.last_key_at);
            word == second && self.last_key == first && (1500..4000).contains(&gap)
        }

        fn record(&mut self, entry: String) -> bool {
            let ok = Some(self.log.len()) != self.refuse;
            self.log.push(if ok { entry } else { entry + "!" });
            ok
        }

        fn writes(&self) -> usize {
            self.log.iter().filter(|entry| entry.starts_with('W')).count()
        }

        fn count_write(&self, entry: &str) -> usize {
            self.log.iter().filter(|logged| *logged == entry).count()
        }

        fn saw_write(&self, entry: &str) -> bool {
            self.count_write(entry) > 0
        }
    }

    impl Bq27220Bus for ModelGauge {
        fn write_word(&mut self, register: u8, word: u16) -> bool {
            self.now += if register == 0x00 && word == 0x0414 { self.first_key_latency } else { self.write_latency };
            if !self.record(format!("W{register:02X}={word:04X}")) {
                return false;
            }
            if register == 0x00 {
                if self.refuse_seal && word == 0x0030 {
                    return false;
                }
                if self.refuse_exit_once && word == 0x0091 {
                    self.refuse_exit_once = false;
                    return false;
                }
                if self.refuse_exits_left > 0 && word == 0x0091 {
                    self.refuse_exits_left -= 1;
                    return false;
                }
                if self.sec == 3 && self.key_follows(0x0414, 0x3672, word) {
                    self.sec = 2;
                }
                if self.sec == 2 && self.key_follows(0xFFFF, 0xFFFF, word) {
                    self.sec = 1;
                }
                if word == 0x0090 && self.sec == 1 {
                    self.entry_pending = true;
                    self.cfg_set_at = self.now + self.cfg_set_delay;
                    if self.cfg_set_delay == 0 {
                        self.cfg = true;
                        self.entry_pending = false;
                    }
                    self.exit_pending = false;
                }
                if word == 0x0091 {
                    self.reinits += 1;
                    self.fcc = self.get(BQ27220_DM_LEARNED_FCC);
                }
                if word == 0x0091 || word == 0x0092 {
                    self.exit_pending = true;
                    self.cfg_clear_at = self.now + self.cfg_clear_delay;
                    if self.cfg_clear_delay == 0 {
                        self.cfg = false;
                        self.exit_pending = false;
                    }
                }
                if word == 0x0030 {
                    self.sec = 3;
                }
                self.last_key = word;
                self.last_key_at = self.now;
            }
            if register == 0x3E && self.now.wrapping_sub(self.committed_at) >= 100 {
                self.mac = word;
            }
            if register == 0x40 {
                self.staged = word;
            }
            if register == 0x60
                && self.cfg
                && self.sec == 1
                && word == 0x2400 | u16::from(self.sum(self.staged as u8, (self.staged >> 8) as u8))
            {
                let at = usize::from(self.mac - DM_BASE);
                self.dm[at] = self.staged as u8;
                self.dm[at + 1] = (self.staged >> 8) as u8;
                self.committed_at = self.now;
            }
            true
        }

        fn read_word(&mut self, register: u8) -> Option<u16> {
            self.now += self.read_latency;
            if !self.record(format!("R{register:02X}")) {
                return None;
            }
            if register == 0x3A && self.refuse_status_reads_left > 0 {
                self.refuse_status_reads_left -= 1;
                return None;
            }
            if self.entry_pending && self.now >= self.cfg_set_at {
                self.cfg = true;
                self.entry_pending = false;
            }
            if self.cfg && self.exit_pending && self.now >= self.cfg_clear_at {
                self.cfg = false;
                self.exit_pending = false;
            }
            let at = usize::from(self.mac.wrapping_sub(DM_BASE));
            Some(match register {
                0x3A => (if self.cfg { 0x0400 } else { 0 }) | u16::from(self.sec) << 1,
                0x3C => self.get(BQ27220_DM_DESIGN_CAPACITY),
                0x12 => self.fcc,
                0x40 => u16::from(self.dm[at]) | u16::from(self.dm[at + 1]) << 8,
                0x60 => {
                    let word = 0x2400 | u16::from(self.sum(self.dm[at], self.dm[at + 1]));
                    self.mac += 32;
                    word
                }
                _ => 0,
            })
        }

        fn delay_ms(&mut self, milliseconds: u32) {
            self.now += milliseconds;
        }

        fn now_ms(&mut self) -> u32 {
            self.now
        }
    }

    /// The main loop: one step every `gap` ms of the model's clock, while the load runs, with
    /// `stall` adding time before a step.
    fn drive(
        gauge: &mut Bq27220<ModelGauge>,
        gap: u32,
        steps: usize,
        mut stall: impl FnMut(&ModelGauge) -> u32,
    ) -> bool {
        let mut tick = gauge.bus_mut().now;
        for _ in 0..steps {
            tick += gap;
            tick = tick.max(gauge.bus_mut().now);
            tick += stall(gauge.bus_mut());
            gauge.bus_mut().now = tick;
            if !gauge.service_design_capacity(tick) {
                return false;
            }
        }
        true
    }

    /// Runs the load on `model` to its end; the gauge model afterwards.
    fn run(model: ModelGauge, gap: u32) -> ModelGauge {
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        assert!(!drive(&mut gauge, gap, 4000, |_| 0), "load terminates");
        gauge.bus
    }

    /// The writes of the C++ load on the same model, from `just oracle bq27220`
    /// (`tools/oracle/bq27220`): scenarios "fresh" (and "fcc_too_high_dc_3000"),
    /// "fcc_too_high_dc_650" and "aged_fcc".
    const ORACLE_FRESH: &str = "W00=0414 W00=3672 W00=FFFF W00=FFFF W00=0090 W3E=929D W3E=929D W40=8A02 W60=241F \
                                W3E=929F W3E=929F W40=8A02 W60=2403 W00=0091 W00=0030";
    const ORACLE_FCC_TOO_HIGH_DC_650: &str = "W00=0414 W00=3672 W00=FFFF W00=FFFF W00=0090 W3E=929D W3E=929D W40=8A02 W60=2456 W3E=929F W00=0091 \
         W00=0030";
    const ORACLE_AGED_FCC: &str = "W00=0414 W00=3672 W00=FFFF W00=FFFF W00=0090 W3E=929D W3E=929F W3E=929F W40=8A02 \
                                   W60=2403 W00=0091 W00=0030";

    /// The writes in the oracle's format.
    fn writes(model: &ModelGauge) -> String {
        model.log.iter().filter(|entry| entry.starts_with('W')).map(String::as_str).collect::<Vec<_>>().join(" ")
    }

    fn loaded_and_sealed(model: &ModelGauge, what: &str) {
        assert_eq!(model.get(BQ27220_DM_DESIGN_CAPACITY), TARGET, "{what}: design capacity");
        assert_eq!(model.get(BQ27220_DM_LEARNED_FCC), TARGET, "{what}: learned FCC");
        assert!(!model.cfg, "{what}: out of CONFIG UPDATE");
        assert_eq!(model.sec, 3, "{what}: sealed");
    }

    #[test]
    fn bq27220_checksum_as_in_cpp() {
        let mut model = ModelGauge::new();
        model.mac = BQ27220_DM_DESIGN_CAPACITY;
        let old = model.read_word(0x40).unwrap();
        model.mac = BQ27220_DM_DESIGN_CAPACITY;
        let sum = model.read_word(0x60).unwrap();
        model.mac = BQ27220_DM_DESIGN_CAPACITY;
        let expected = 0x2400 | u16::from(model.sum((TARGET >> 8) as u8, TARGET as u8));
        assert_eq!(bq27220_checksum(sum, old, TARGET), expected);
        assert_eq!(old.swap_bytes(), 3000);
        assert_eq!(bq27220_checksum(0x24FF, 0x0000, 0x0001), 0x24FE, "wraps in the low byte");
        assert!(bq27220_too_high(2744, 650) && !bq27220_too_high(812, 650) && bq27220_too_high(813, 650));
        assert!(!bq27220_too_high(u16::MAX, u16::MAX));
    }

    #[test]
    fn design_capacity_loads_once_and_seals() {
        let model = run(ModelGauge::new(), 10);
        loaded_and_sealed(&model, "fresh gauge");
        assert_eq!(model.reinits, 1, "one reinit");
        let mut rest = model.clone();
        rest.set(BQ27220_DM_LEARNED_FCC, 3000);
        rest.set(BQ27220_DM_DESIGN_CAPACITY, 3000);
        assert_eq!(rest.dm, ModelGauge::new().dm, "rest of the block unchanged");
        // The keys and the blocks as C++ sends them (`just oracle bq27220`, scenario "fresh").
        assert_eq!(writes(&model), ORACLE_FRESH);

        // The next start reads the right values and writes nothing.
        let mut again = model.clone();
        again.log.clear();
        let again = run(again, 10);
        assert_eq!(again.writes(), 0, "a loaded gauge is never written again");
    }

    #[test]
    fn unknown_or_disabled_capacity_is_left_alone() {
        let mut other = ModelGauge::new();
        other.set(BQ27220_DM_DESIGN_CAPACITY, 1200);
        let other = run(other, 10);
        assert_eq!(other.writes(), 0);
        assert_eq!(other.get(BQ27220_DM_DESIGN_CAPACITY), 1200);

        let mut idle = Bq27220::with_design_capacity(ModelGauge::new(), 0);
        assert!(!idle.service_design_capacity(100), "mah 0 disables the load");
        assert!(idle.finish_design_capacity());
        let mut read_only = Bq27220::new(ModelGauge::new());
        assert!(!read_only.service_design_capacity(100), "a timer wake does not load");
        assert!(read_only.finish_design_capacity());
        assert!(idle.bus.log.is_empty() && read_only.bus.log.is_empty(), "no bus traffic");
    }

    #[test]
    fn too_high_learned_capacity_is_replaced() {
        for design in [3000, TARGET] {
            let mut model = ModelGauge::new();
            model.set(BQ27220_DM_DESIGN_CAPACITY, design);
            model.set(BQ27220_DM_LEARNED_FCC, 2744);
            model.fcc = 2744;
            let model = run(model, 10);
            loaded_and_sealed(&model, "too-high FCC");
            assert_eq!(model.reinits, 1);
            let oracle = if design == TARGET { ORACLE_FCC_TOO_HIGH_DC_650 } else { ORACLE_FRESH };
            assert_eq!(writes(&model), oracle, "design capacity {design}");
        }
        let mut aged = ModelGauge::new();
        aged.set(BQ27220_DM_LEARNED_FCC, 560);
        let aged = run(aged, 10);
        assert_eq!(aged.get(BQ27220_DM_LEARNED_FCC), 560, "learned-on-cell FCC kept");
        assert_eq!(aged.get(BQ27220_DM_DESIGN_CAPACITY), TARGET);
        assert_eq!(writes(&aged), ORACLE_AGED_FCC);
    }

    #[test]
    fn key_windows_and_timing() {
        // Sparse polling breaks the key pair: nothing written, sealed, out of CONFIG UPDATE.
        let sparse = run(ModelGauge::new(), 5000);
        assert_eq!(sparse.get(BQ27220_DM_DESIGN_CAPACITY), 3000);
        assert_eq!(sparse.reinits, 0);
        assert!(!sparse.cfg && sparse.sec == 3);

        // One blocking stall longer than the key window: the pair starts over and completes.
        let mut gauge = Bq27220::with_design_capacity(ModelGauge::new(), TARGET);
        let mut blocked = false;
        drive(&mut gauge, 10, 4000, |model| {
            if !blocked && model.saw_write("W00=0414") {
                blocked = true;
                return 5000;
            }
            0
        });
        loaded_and_sealed(&gauge.bus, "blocked key window");
        assert_eq!(gauge.bus.reinits, 1);

        // Uneven transaction times: the pair is timed from the receipt of a key.
        let mut uneven = ModelGauge::new();
        uneven.first_key_latency = 200;
        uneven.write_latency = 10;
        uneven.read_latency = 5;
        loaded_and_sealed(&run(uneven, 10), "uneven transactions");

        // Stalls before keys that start no pair cost nothing.
        let mut gauge = Bq27220::with_design_capacity(ModelGauge::new(), TARGET);
        let (mut before_full_access, mut before_entry) = (false, false);
        drive(&mut gauge, 10, 4000, |model| {
            if !before_full_access && model.count_write("W00=3672") >= 1 {
                before_full_access = true;
                return 5000;
            }
            if !before_entry && model.count_write("W00=FFFF") >= 2 {
                before_entry = true;
                return 5000;
            }
            0
        });
        loaded_and_sealed(&gauge.bus, "stalls at free keys");
    }

    #[test]
    fn resumes_an_unsealed_gauge() {
        let mut half = ModelGauge::new();
        half.sec = 2;
        half.now = 60_000;
        let mut gauge = Bq27220::with_design_capacity(half, TARGET);
        let mut stalled = false;
        drive(&mut gauge, 10, 4000, |model| {
            if !stalled && model.saw_write("W00=FFFF") {
                stalled = true;
                return 5000;
            }
            0
        });
        assert_eq!(gauge.bus.get(BQ27220_DM_DESIGN_CAPACITY), TARGET);
        assert_eq!(gauge.bus.sec, 3);

        let mut open = ModelGauge::new();
        open.sec = 1;
        open.now = 60_000;
        let open = run(open, 10);
        assert_eq!(open.get(BQ27220_DM_DESIGN_CAPACITY), TARGET);
        assert_eq!(open.sec, 3);
    }

    #[test]
    fn finish_closes_a_load_cut_by_sleep() {
        // ENTER_CFG_UPDATE lands late; sleep right after it still ends sealed.
        let mut model = ModelGauge::new();
        model.cfg_set_delay = 800;
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        let mut steps = 0;
        while !gauge.bus.saw_write("W00=0090") && steps < 4000 {
            drive(&mut gauge, 10, 1, |_| 0);
            steps += 1;
        }
        assert!(gauge.bus.saw_write("W00=0090"), "entry was sent");
        assert!(gauge.finish_design_capacity());
        assert!(!gauge.bus.cfg && !gauge.bus.entry_pending && gauge.bus.sec == 3);

        // Sleep during a slow exit: finish polls CFGUPDATE, then seals.
        let mut model = ModelGauge::new();
        model.cfg_clear_delay = 1200;
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        let mut steps = 0;
        while !gauge.bus.saw_write("W00=0091") && steps < 4000 {
            drive(&mut gauge, 10, 1, |_| 0);
            steps += 1;
        }
        assert!(gauge.bus.cfg, "still in CONFIG UPDATE when sleep comes");
        assert!(gauge.finish_design_capacity());
        assert!(!gauge.bus.cfg && gauge.bus.sec == 3);

        // A refused seal reports failure; the next call seals.
        let mut model = ModelGauge::new();
        model.refuse_seal = true;
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        drive(&mut gauge, 10, 4000, |_| 0);
        assert!(!gauge.finish_design_capacity());
        assert_eq!(gauge.bus.sec, 1, "honestly unsealed");
        gauge.bus.refuse_seal = false;
        assert!(gauge.finish_design_capacity());
        assert_eq!(gauge.bus.sec, 3);
    }

    #[test]
    fn failures_stay_pending_until_sealed() {
        // One refused exit is retried.
        let mut model = ModelGauge::new();
        model.refuse_exit_once = true;
        loaded_and_sealed(&run(model, 10), "refused exit");

        // Exits refused beyond any budget: pending, never done in CONFIG UPDATE; then recovers.
        let mut model = ModelGauge::new();
        model.refuse_exits_left = 12;
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        assert!(drive(&mut gauge, 10, 6000, |_| 0), "exhausted exit retries stay pending");
        assert!(gauge.bus.cfg);
        assert_eq!(gauge.bus.get(BQ27220_DM_DESIGN_CAPACITY), TARGET);
        gauge.bus.refuse_exits_left = 0;
        assert!(!drive(&mut gauge, 10, 6000, |_| 0), "finishes after the bus recovers");
        loaded_and_sealed(&gauge.bus, "after refused exits");

        // A clear slower than the 5 s wait is still observed before done.
        let mut model = ModelGauge::new();
        model.cfg_clear_delay = 20_000;
        let model = run(model, 10);
        loaded_and_sealed(&model, "slow clear");
        assert_eq!(model.reinits, 1);

        // Status reads failing after the exit keep the load pending.
        let mut gauge = Bq27220::with_design_capacity(ModelGauge::new(), TARGET);
        let mut outage = false;
        let mut pending = true;
        for _ in 0..1200 {
            if !outage && gauge.bus.saw_write("W00=0091") {
                outage = true;
                gauge.bus.refuse_status_reads_left = 300;
            }
            pending = drive(&mut gauge, 10, 1, |_| 0);
            if !pending {
                break;
            }
        }
        assert!(pending, "a read outage keeps the load pending");
        gauge.bus.refuse_status_reads_left = 0;
        assert!(!drive(&mut gauge, 10, 8000, |_| 0));
        assert_eq!(gauge.bus.get(BQ27220_DM_DESIGN_CAPACITY), TARGET);
        assert!(!gauge.bus.cfg && gauge.bus.sec == 3);

        // A refused seal in the service path stays pending, honestly unsealed, then seals.
        let mut model = ModelGauge::new();
        model.refuse_seal = true;
        let mut gauge = Bq27220::with_design_capacity(model, TARGET);
        assert!(drive(&mut gauge, 10, 1200, |_| 0));
        assert_eq!(gauge.bus.sec, 1);
        gauge.bus.refuse_seal = false;
        assert!(!drive(&mut gauge, 10, 8000, |_| 0));
        assert!(!gauge.bus.cfg && gauge.bus.sec == 3);
    }

    /// Every refused transaction ends out of CONFIG UPDATE unless the exit itself was lost, and
    /// the next start finishes the job.
    #[test]
    fn every_refused_transaction_recovers_next_start() {
        for design in [3000, TARGET] {
            let mut start = ModelGauge::new();
            start.set(BQ27220_DM_DESIGN_CAPACITY, design);
            if design == TARGET {
                start.set(BQ27220_DM_LEARNED_FCC, 2744);
                start.fcc = 2744;
            }
            let clean = run(start.clone(), 10);
            for (index, refused) in clean.log.iter().enumerate() {
                let mut model = start.clone();
                model.refuse = Some(index);
                let mut model = run(model, 10);
                if refused != "W00=0091" && refused != "W00=0092" {
                    assert!(!model.cfg, "refused {refused} at {index}: out of CONFIG UPDATE");
                }
                model.refuse = None;
                model.log.clear();
                loaded_and_sealed(&run(model, 10), &format!("retry after refused {refused} at {index}"));
            }
        }
    }
}
