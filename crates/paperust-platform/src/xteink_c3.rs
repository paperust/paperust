//! The pure parts of the ESP32-C3 boards, X3 and X4, that one image tells apart at start: the
//! buttons on two resistor ladders (`InputManager::getButtonFromADC` and its debounce) and the
//! choice of the board (`classifyBoardProbe`, `resolveBoardSelection` and the checks of
//! `runProbePass` in `BoardSelector.cpp`), cross-checked with what the panel looks like.

use crate::{Board, Button};

/// A ladder reading above this is no button (`ADC_NO_BUTTON`). Readings are raw 12-bit values
/// at 11 dB attenuation, as `analogRead` gives them.
pub const ADC_NO_BUTTON: u16 = 3900;

/// The ladder on GPIO1 (`ADC_RANGES_1`): a reading in `(bounds[i + 1], bounds[i]]` is button
/// `i`. The bounds are midpoints between the readings of real devices.
const LADDER_1: ([i32; 5], [Button; 4]) =
    ([ADC_NO_BUTTON as i32, 3100, 2090, 750, i32::MIN], [Button::Back, Button::Confirm, Button::Left, Button::Right]);
/// The ladder on GPIO2 (`ADC_RANGES_2`).
const LADDER_2: ([i32; 3], [Button; 2]) = ([ADC_NO_BUTTON as i32, 1120, i32::MIN], [Button::Up, Button::Down]);

fn on_ladder(raw: u16, bounds: &[i32], buttons: &[Button]) -> Option<Button> {
    let value = i32::from(raw);
    buttons.iter().zip(bounds.windows(2)).find(|(_, range)| range[1] < value && value <= range[0]).map(|(b, _)| *b)
}

/// The button pressed on the GPIO1 ladder: Back, Confirm, Left or Right.
pub fn ladder_1(raw: u16) -> Option<Button> {
    on_ladder(raw, &LADDER_1.0, &LADDER_1.1)
}

/// The button pressed on the GPIO2 ladder: Up or Down.
pub fn ladder_2(raw: u16) -> Option<Button> {
    on_ladder(raw, &LADDER_2.0, &LADDER_2.1)
}

/// The X4 filter of a possible press: the third reading clamped between the other two, so one
/// noisy reading does not press a button. Only for a `first` reading at or below
/// [`ADC_NO_BUTTON`]; at idle one reading is enough.
pub fn x4_filtered(first: u16, second: u16, third: u16) -> u16 {
    third.clamp(first.min(second), first.max(second))
}

/// One pass of the board probe: which X3 parts answered on its I2C bus (SDA GPIO20, SCL GPIO0).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbePass {
    /// The BQ27220 gauge at 0x55 reads a plausible charge and voltage.
    pub bq27220: bool,
    /// The DS3231 clock at 0x68 reads plausible seconds.
    pub ds3231: bool,
    /// The QMI8658 motion sensor at 0x6B or 0x6A reads its identity.
    pub qmi8658: bool,
}

impl ProbePass {
    pub fn score(self) -> u8 {
        u8::from(self.bq27220) + u8::from(self.ds3231) + u8::from(self.qmi8658)
    }
}

/// BQ27220 address on the X3 bus.
pub use paperust_drivers::bq27220::ADDRESS as BQ27220_ADDRESS;
/// BQ27220 state-of-charge, voltage and current registers, all 16-bit little-endian; the
/// current is signed, in mA, positive while charging.
pub use paperust_drivers::bq27220::{
    CURRENT as BQ27220_CURRENT_REGISTER, STATE_OF_CHARGE as BQ27220_SOC_REGISTER, VOLTAGE as BQ27220_VOLTAGE_REGISTER,
};
/// DS3231 address and its seconds register.
pub use paperust_drivers::rtc::DS3231_ADDRESS;
pub const DS3231_SECONDS_REGISTER: u8 = 0x00;
/// QMI8658 addresses, identity register and the identity it reads.
pub const QMI8658_ADDRESSES: [u8; 2] = [0x6B, 0x6A];
pub const QMI8658_WHO_AM_I_REGISTER: u8 = 0x00;
pub const QMI8658_WHO_AM_I: u8 = 0x05;

/// A gauge reading that a BQ27220 can give: at most 100 %, 2.5 to 5 V.
pub fn bq27220_plausible(state_of_charge: u16, millivolts: u16) -> bool {
    state_of_charge <= 100 && (2500..=5000).contains(&millivolts)
}

/// A DS3231 seconds register in BCD: tens up to 5, units up to 9.
pub fn ds3231_seconds_plausible(seconds: u8) -> bool {
    (seconds >> 4) & 0x07 <= 5 && seconds & 0x0F <= 9
}

/// The board two passes of the probe show: X3 if both found at least two of its parts, X4 if
/// neither found any; anything between is unclear (`None`), and the image starts as X4 for this
/// boot, as C++ falls back.
pub fn classify(pass1: ProbePass, pass2: ProbePass) -> Option<Board> {
    match (pass1.score(), pass2.score()) {
        (first, second) if first >= 2 && second >= 2 => Some(Board::X3),
        (0, 0) => Some(Board::X4),
        _ => None,
    }
}

/// How long a sampled button state must stay the same before it counts (`DEBOUNCE_DELAY`).
pub const DEBOUNCE_MS: u64 = 20;

/// The debounce of `InputManager::sampleButtons`: a change of the raw state restarts the wait,
/// and the state counts once it held longer than [`DEBOUNCE_MS`]. States are indexed as
/// [`Button::ALL`].
#[derive(Debug, Clone, Default)]
pub struct Debouncer {
    raw: [bool; Button::ALL.len()],
    changed_at: u64,
    stable: [bool; Button::ALL.len()],
}

impl Debouncer {
    /// Starts from `raw` as both the sampled and the stable state, so a button held at start
    /// is down at once.
    pub fn new(raw: [bool; Button::ALL.len()], now_ms: u64) -> Self {
        Self { raw, changed_at: now_ms, stable: raw }
    }

    /// Takes a raw sample; returns the debounced state.
    pub fn update(&mut self, raw: [bool; Button::ALL.len()], now_ms: u64) -> [bool; Button::ALL.len()] {
        if raw != self.raw {
            self.raw = raw;
            self.changed_at = now_ms;
        }
        if now_ms.saturating_sub(self.changed_at) > DEBOUNCE_MS {
            self.stable = raw;
        }
        self.stable
    }
}

/// Values of the board override and cache in NVS (`kStoredAuto`, `kStoredX4`, `kStoredX3`).
pub const STORED_AUTO: u8 = 0;
pub const STORED_X4: u8 = 1;
pub const STORED_X3: u8 = 2;
/// Paperust's NVS namespace for the board choice.
pub const NVS_NAMESPACE: &str = "paperust_hw";

/// A byte kept in NVS: its key in [`NVS_NAMESPACE`] and the key of the same value in
/// [`PAPYRIX_NVS_NAMESPACE`], read once (D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredKey {
    pub key: &'static str,
    pub papyrix_key: &'static str,
}

/// The board override, set by hand.
pub const BOARD_OVERRIDE: StoredKey = StoredKey { key: "board_choice", papyrix_key: "dev_ovr" };
/// The board a clear probe found.
pub const BOARD_CACHE: StoredKey = StoredKey { key: "board_found", papyrix_key: "dev_det" };
/// The X3 controller override.
pub const CONTROLLER_OVERRIDE: StoredKey = StoredKey { key: "epd_choice", papyrix_key: "epd_ovr" };
/// The X3 controller a clear probe found.
pub const CONTROLLER_CACHE: StoredKey = StoredKey { key: "epd_found", papyrix_key: "epd_det" };
/// The version of the meaning of [`CONTROLLER_CACHE`].
pub const CONTROLLER_VERSION: StoredKey = StoredKey { key: "epd_version", papyrix_key: "epd_ver" };

/// D2 one-time read: the namespace in which PapyriX kept the board choice. Paperust only reads
/// it, and only for keys missing from [`NVS_NAMESPACE`], so a device that already had its board
/// or controller chosen keeps that choice after the update; it is never written or erased.
pub const PAPYRIX_NVS_NAMESPACE: &str = "papyrix_hw";

/// A stored byte and whether it came from PapyriX and must be stored under Paperust's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredByte {
    /// The value, or [`STORED_AUTO`] when neither namespace has one.
    pub value: u8,
    /// Store `value` under [`StoredKey::key`]: it was read from PapyriX's namespace (D2).
    pub carry_over: bool,
}

/// Reads `key`: Paperust's value when there is one, else PapyriX's (D2 one-time read: once it
/// is stored under Paperust's key, PapyriX's is not read again), else "auto". `own` looks up a
/// key in [`NVS_NAMESPACE`], `papyrix` in [`PAPYRIX_NVS_NAMESPACE`]; `papyrix` is called only
/// when `own` has nothing.
pub fn read_stored(
    key: StoredKey,
    own: impl FnOnce(&str) -> Option<u8>,
    papyrix: impl FnOnce(&str) -> Option<u8>,
) -> StoredByte {
    if let Some(value) = own(key.key) {
        return StoredByte { value, carry_over: false };
    }
    match papyrix(key.papyrix_key) {
        Some(value) => StoredByte { value, carry_over: true },
        None => StoredByte { value: STORED_AUTO, carry_over: false },
    }
}

fn stored_board(value: u8) -> Option<Board> {
    match value {
        STORED_X4 => Some(Board::X4),
        STORED_X3 => Some(Board::X3),
        _ => None,
    }
}

/// Where the board came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Override,
    Cache,
    /// The I2C probe gave a clear answer.
    Probe,
    /// The I2C probe was unclear; the panel decided, for this start only.
    Panel,
}

/// The choice of the board, as `BoardSelection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub board: Board,
    pub source: Source,
    /// Store `stored_value` in the cache: only a clear probe is stored.
    pub write_cache: bool,
    pub stored_value: u8,
}

/// The stored choice, if one decides (`resolveBoardSelection` before the probe): an override
/// wins, then the cache; invalid values are skipped and reported in the `bool`s (override,
/// cache).
pub fn resolve_stored(override_value: u8, cache_value: u8) -> (Option<Selection>, bool, bool) {
    let invalid_override = override_value != STORED_AUTO && stored_board(override_value).is_none();
    let invalid_cache = cache_value != STORED_AUTO && stored_board(cache_value).is_none();
    let selection = stored_board(override_value)
        .map(|board| (board, Source::Override))
        .or_else(|| stored_board(cache_value).map(|board| (board, Source::Cache)))
        .map(|(board, source)| Selection { board, source, write_cache: false, stored_value: STORED_AUTO });
    (selection, invalid_override, invalid_cache)
}

/// What the panel looked like to the probe of its controller after a reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelLooks {
    /// A UC8279 answered, or BUSY idles high, as UC8253 and UC8279 hold it: an X3 panel.
    Uc,
    /// Nothing answered and BUSY idles low, as SSD1677 holds it: the X4 panel.
    Ssd1677,
    /// The answers were unstable.
    Unclear,
}

/// `uc8279`: the probe confirmed a UC8279; `stable`: the answers were stable (UC8253 or
/// SSD1677, or UC8279); `busy_idle_high`: the BUSY line read high with the controller idle.
pub fn panel_looks(uc8279: bool, stable: bool, busy_idle_high: bool) -> PanelLooks {
    match (uc8279, stable, busy_idle_high) {
        (true, _, _) => PanelLooks::Uc,
        (false, true, true) => PanelLooks::Uc,
        (false, true, false) => PanelLooks::Ssd1677,
        (false, false, _) => PanelLooks::Unclear,
    }
}

/// The board to drive, or `None` when it is not safe to drive the panel at all. A stored
/// choice wins, then a clear I2C probe (stored afterwards); an unclear probe asks the panel,
/// without storing the answer (C++ starts as X4 then). SSD1677 waveforms are never sent to a
/// panel that looks like a UC controller: an X4 choice with such a panel gives `None`.
pub fn choose_board(stored: Option<Selection>, probed: Option<Board>, panel: PanelLooks) -> Option<Selection> {
    let selection = stored.or_else(|| {
        probed.map(|board| Selection {
            board,
            source: Source::Probe,
            write_cache: true,
            stored_value: if board == Board::X3 { STORED_X3 } else { STORED_X4 },
        })
    });
    let selection = match (selection, panel) {
        (Some(selection), _) => selection,
        (None, PanelLooks::Uc) => {
            Selection { board: Board::X3, source: Source::Panel, write_cache: false, stored_value: STORED_AUTO }
        }
        (None, PanelLooks::Ssd1677) => {
            Selection { board: Board::X4, source: Source::Panel, write_cache: false, stored_value: STORED_AUTO }
        }
        (None, PanelLooks::Unclear) => return None,
    };
    (selection.board == Board::X3 || panel != PanelLooks::Uc).then_some(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladders_read_the_buttons_of_real_devices() {
        // Averages of the recorded readings in `InputManager.cpp`.
        assert_eq!(ladder_1(3512), Some(Button::Back));
        assert_eq!(ladder_1(2694), Some(Button::Confirm));
        assert_eq!(ladder_1(1493), Some(Button::Left));
        assert_eq!(ladder_1(5), Some(Button::Right));
        assert_eq!(ladder_2(2242), Some(Button::Up));
        assert_eq!(ladder_2(5), Some(Button::Down));
        for idle in [ADC_NO_BUTTON + 1, 4095] {
            assert_eq!(ladder_1(idle), None);
            assert_eq!(ladder_2(idle), None);
        }
    }

    #[test]
    fn ladder_bounds_belong_to_the_button_below() {
        assert_eq!(ladder_1(ADC_NO_BUTTON), Some(Button::Back));
        assert_eq!(ladder_1(3100), Some(Button::Confirm));
        assert_eq!(ladder_1(3101), Some(Button::Back));
        assert_eq!(ladder_1(750), Some(Button::Right));
        assert_eq!(ladder_1(0), Some(Button::Right));
        assert_eq!(ladder_2(1120), Some(Button::Down));
        assert_eq!(ladder_2(1121), Some(Button::Up));
    }

    #[test]
    fn the_x4_filter_drops_one_noisy_reading() {
        assert_eq!(x4_filtered(5, 6, 4000), 6);
        assert_eq!(x4_filtered(4000, 5, 6), 6);
        assert_eq!(x4_filtered(2242, 2250, 2245), 2245);
    }

    #[test]
    fn probe_checks_as_in_cpp() {
        assert!(bq27220_plausible(100, 2500));
        assert!(bq27220_plausible(0, 5000));
        assert!(!bq27220_plausible(101, 3800));
        assert!(!bq27220_plausible(50, 2499));
        assert!(!bq27220_plausible(50, 5001));
        assert!(ds3231_seconds_plausible(0x59));
        assert!(ds3231_seconds_plausible(0x80), "the oscillator flag is not part of the seconds");
        assert!(!ds3231_seconds_plausible(0x60));
        assert!(!ds3231_seconds_plausible(0x0A));
    }

    #[test]
    fn the_board_follows_both_passes() {
        let none = ProbePass::default();
        let one = ProbePass { bq27220: true, ..none };
        let two = ProbePass { bq27220: true, ds3231: true, qmi8658: false };
        let all = ProbePass { bq27220: true, ds3231: true, qmi8658: true };
        assert_eq!(classify(two, all), Some(Board::X3));
        assert_eq!(classify(all, two), Some(Board::X3));
        assert_eq!(classify(none, none), Some(Board::X4));
        assert_eq!(classify(two, one), None);
        assert_eq!(classify(none, one), None);
        assert_eq!(classify(all, none), None);
    }

    #[test]
    fn a_state_counts_after_holding_for_the_debounce_time() {
        let idle = [false; Button::ALL.len()];
        let mut back = idle;
        back[3] = true;
        let mut debouncer = Debouncer::new(idle, 0);
        assert_eq!(debouncer.update(back, 10), idle, "just changed");
        assert_eq!(debouncer.update(back, 30), idle, "20 ms is not longer than the debounce");
        assert_eq!(debouncer.update(back, 31), back);
        // A bounce restarts the wait.
        assert_eq!(debouncer.update(idle, 40), back);
        assert_eq!(debouncer.update(back, 45), back);
        assert_eq!(debouncer.update(idle, 50), back);
        assert_eq!(debouncer.update(idle, 70), back);
        assert_eq!(debouncer.update(idle, 71), idle);
    }

    #[test]
    fn a_button_held_at_start_is_down_at_once() {
        let mut power = [false; Button::ALL.len()];
        power[2] = true;
        let mut debouncer = Debouncer::new(power, 100);
        assert_eq!(debouncer.update(power, 100), power);
    }

    #[test]
    fn stored_choices_as_in_cpp() {
        let (selection, invalid_override, invalid_cache) = resolve_stored(STORED_X3, STORED_X4);
        assert_eq!(selection.map(|s| (s.board, s.source)), Some((Board::X3, Source::Override)), "override wins");
        assert!(!invalid_override && !invalid_cache);
        let (selection, _, _) = resolve_stored(STORED_AUTO, STORED_X4);
        assert_eq!(selection.map(|s| (s.board, s.source)), Some((Board::X4, Source::Cache)));
        let (selection, invalid_override, _) = resolve_stored(9, STORED_X3);
        assert!(invalid_override, "an invalid override is reported");
        assert_eq!(selection.map(|s| s.board), Some(Board::X3), "and the cache follows");
        let (selection, _, invalid_cache) = resolve_stored(STORED_AUTO, 9);
        assert!(invalid_cache);
        assert_eq!(selection, None);
        assert!(!selection.is_some_and(|s| s.write_cache), "nothing stored is written again");
    }

    #[test]
    fn a_clear_probe_is_stored() {
        for (board, value) in [(Board::X3, STORED_X3), (Board::X4, STORED_X4)] {
            let looks = if board == Board::X3 { PanelLooks::Uc } else { PanelLooks::Ssd1677 };
            let selection = choose_board(None, Some(board), looks).unwrap();
            assert_eq!((selection.board, selection.source), (board, Source::Probe));
            assert!(selection.write_cache);
            assert_eq!(selection.stored_value, value);
        }
        let cached = resolve_stored(STORED_AUTO, STORED_X3).0;
        assert_eq!(
            choose_board(cached, Some(Board::X4), PanelLooks::Uc).map(|s| s.board),
            Some(Board::X3),
            "the cache wins"
        );
    }

    #[test]
    fn an_unclear_probe_asks_the_panel_and_stores_nothing() {
        let x3 = choose_board(None, None, PanelLooks::Uc).unwrap();
        assert_eq!((x3.board, x3.source, x3.write_cache), (Board::X3, Source::Panel, false));
        let x4 = choose_board(None, None, PanelLooks::Ssd1677).unwrap();
        assert_eq!((x4.board, x4.source, x4.write_cache), (Board::X4, Source::Panel, false));
        assert_eq!(choose_board(None, None, PanelLooks::Unclear), None, "no guess");
    }

    #[test]
    fn ssd1677_is_never_driven_on_a_uc_panel() {
        assert_eq!(choose_board(None, Some(Board::X4), PanelLooks::Uc), None);
        let cached_x4 = resolve_stored(STORED_AUTO, STORED_X4).0;
        assert_eq!(choose_board(cached_x4, None, PanelLooks::Uc), None);
        assert!(choose_board(cached_x4, None, PanelLooks::Unclear).is_some(), "an unclear panel does not overrule");
        assert!(choose_board(None, Some(Board::X3), PanelLooks::Ssd1677).is_some(), "X3 has no SSD1677 to protect");
    }

    #[test]
    fn the_panel_looks() {
        assert_eq!(panel_looks(true, true, false), PanelLooks::Uc);
        assert_eq!(panel_looks(false, true, true), PanelLooks::Uc);
        assert_eq!(panel_looks(false, true, false), PanelLooks::Ssd1677);
        assert_eq!(panel_looks(false, false, true), PanelLooks::Unclear);
    }

    #[test]
    fn keys_fit_nvs() {
        // NVS namespaces and keys hold at most 15 bytes.
        assert!(NVS_NAMESPACE.len() <= 15 && PAPYRIX_NVS_NAMESPACE.len() <= 15);
        for key in [BOARD_OVERRIDE, BOARD_CACHE, CONTROLLER_OVERRIDE, CONTROLLER_CACHE, CONTROLLER_VERSION] {
            assert!(key.key.len() <= 15 && key.papyrix_key.len() <= 15, "{key:?}");
        }
    }

    #[test]
    fn paperust_s_own_value_wins_and_papyrix_is_not_read() {
        let read = read_stored(
            BOARD_CACHE,
            |key| (key == "board_found").then_some(STORED_X4),
            |_| panic!("PapyriX's namespace is read only for missing keys"),
        );
        assert_eq!(read, StoredByte { value: STORED_X4, carry_over: false });
    }

    #[test]
    fn a_missing_value_is_read_once_from_papyrix_and_carried_over() {
        let read = read_stored(BOARD_OVERRIDE, |_| None, |key| (key == "dev_ovr").then_some(STORED_X3));
        assert_eq!(read, StoredByte { value: STORED_X3, carry_over: true });
        let auto = read_stored(CONTROLLER_CACHE, |_| None, |key| (key == "epd_det").then_some(STORED_AUTO));
        assert_eq!(auto, StoredByte { value: STORED_AUTO, carry_over: true }, "an explicit auto is kept too");
    }

    #[test]
    fn nothing_stored_anywhere_is_auto() {
        let read = read_stored(CONTROLLER_VERSION, |_| None, |_| None);
        assert_eq!(read, StoredByte { value: STORED_AUTO, carry_over: false });
    }
}
