//! The loop on a scripted host: events and news go in, the calls the loop makes on the host
//! are recorded in order.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use paperust_app::{Action, FirmwareResult, NetEvent, NetRequest, Shell, Step, UpdateRequest};
use paperust_builtin_fonts as builtin;
use paperust_epd::gray::Plane;
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::storage::StdStorage;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::{Button, Framebuffer, InputEvent};

use super::{Host, MAX_NET_EVENTS, Power, Runtime, Screen};

/// What the loop did on the host.
#[derive(Debug, Clone, PartialEq)]
enum Call {
    /// The brightness given to the front light.
    Light(u8),
    /// A frame: its refresh mode, and for a grayscale frame whether it has pictures and the
    /// planes the panel asked for.
    Show {
        mode: RefreshMode,
        gray: Option<(bool, Vec<Plane>)>,
    },
    /// Sleep, with the clock of a timer wake or without.
    Sleep {
        clock: bool,
    },
    Demand(bool),
    Radio(NetRequest),
    News,
    Serve,
    Ota,
    Restart,
    Rest,
}

struct Scripted {
    now_ms: u64,
    /// The last black-and-white frame shown.
    frame: Vec<u8>,
    grayscale: bool,
    /// The sleep screen fails to show.
    failing: bool,
    events: VecDeque<InputEvent>,
    news: VecDeque<NetEvent>,
    /// What a scan finds.
    networks: Vec<paperust_app::ScannedNetwork>,
    power: Power,
    /// The local time given last ([`Host::local_time`]).
    local_time: Option<i64>,
    /// The screens told ([`Host::screen`]), each once in a row.
    screens: Vec<&'static str>,
    ota: FirmwareResult,
    /// What [`Host::keeps_awake`] answers.
    awake: bool,
    calls: Vec<Call>,
    /// At each [`Host::radio_demand`]: whether the radio was wanted, and whether a book was in
    /// memory.
    demands: Vec<(bool, bool)>,
    /// A radio driver is up, as on the ESP32-C3, from a demand for the radio.
    driver: bool,
    /// Demands without the radio and without a service that the driver outlives: a receiver
    /// thread that does not end.
    stuck: usize,
}

impl Scripted {
    fn new() -> Self {
        Self {
            now_ms: 0,
            frame: Vec::new(),
            grayscale: true,
            failing: false,
            events: VecDeque::new(),
            news: VecDeque::new(),
            networks: Vec::new(),
            power: Power::default(),
            local_time: None,
            screens: Vec::new(),
            ota: FirmwareResult::Updated,
            awake: false,
            calls: Vec::new(),
            demands: Vec::new(),
            driver: false,
            stuck: 0,
        }
    }

    /// The frames shown, without the other calls.
    fn shows(&self) -> Vec<Call> {
        self.calls.iter().filter(|call| matches!(call, Call::Show { .. })).cloned().collect()
    }
}

impl Clock for Scripted {
    fn now_ms(&self) -> u64 {
        self.now_ms
    }
}

impl Screen for Scripted {
    fn grayscale(&self) -> bool {
        self.grayscale
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, _: Orientation) -> Result<(), PanelError> {
        let gray = match frame {
            FrameRef::Mono(bytes) => {
                self.frame = bytes.to_vec();
                None
            }
            FrameRef::Gray4 { planes, pictures } => {
                // In the order of a panel with grayscale waveforms and without pictures.
                let order = [Plane::Bw, Plane::GrayLsb, Plane::GrayMsb, Plane::Bw];
                for plane in order {
                    assert!(!planes.plane(plane).is_empty());
                }
                Some((pictures, order.to_vec()))
            }
        };
        self.calls.push(Call::Show { mode, gray });
        if self.failing { Err(PanelError::Busy) } else { Ok(()) }
    }

    fn light(&mut self, light: paperust_app::Light) {
        self.calls.push(Call::Light(light.brightness));
    }
}

impl Host for Scripted {
    fn sleep(&mut self, clock: Option<paperust_app::ClockFrame>) {
        self.calls.push(Call::Sleep { clock: clock.is_some() });
    }

    fn next_event(&mut self) -> Option<InputEvent> {
        self.events.pop_front()
    }

    fn rest(&mut self) {
        self.calls.push(Call::Rest);
    }

    fn power(&mut self, _: bool) -> Power {
        self.power
    }

    fn local_time(&mut self, seconds: i64) {
        self.local_time = Some(seconds);
    }

    fn screen(&mut self, name: &'static str) {
        if self.screens.last() != Some(&name) {
            self.screens.push(name);
        }
    }

    fn keeps_awake(&self) -> bool {
        self.awake
    }

    fn radio_demand(&mut self, wanted: bool, app: &Shell) {
        self.calls.push(Call::Demand(wanted));
        self.demands.push((wanted, app.reading_position().is_some()));
        match (wanted, app.service()) {
            (true, _) => self.driver = true,
            (false, Some(_)) => {}
            (false, None) if self.stuck > 0 => self.stuck -= 1,
            (false, None) => self.driver = false,
        }
    }

    fn radio_released(&self) -> bool {
        !self.driver
    }

    fn radio(&mut self, request: NetRequest, _: &mut Shell) -> Option<NetEvent> {
        self.calls.push(Call::Radio(request.clone()));
        match request {
            NetRequest::StartHotspot => {
                Some(NetEvent::HotspotStarted { ssid: "Paperust".into(), ip: "10.0.0.1".into() })
            }
            NetRequest::Connect { .. } => Some(NetEvent::Connected { ip: "10.0.0.2".into() }),
            NetRequest::Scan => Some(NetEvent::ScanDone(self.networks.clone())),
            NetRequest::Stop => None,
        }
    }

    fn radio_news(&mut self, _: &mut Shell) -> Option<NetEvent> {
        self.calls.push(Call::News);
        self.news.pop_front()
    }

    fn serve(&mut self, _: &mut Shell) {
        self.calls.push(Call::Serve);
    }

    fn ota(&mut self, _: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        self.calls.push(Call::Ota);
        progress(self, 50_000, 100_000);
        // Lent by reference, as the firmware does: the same screen.
        progress(&mut &mut *self, 100_000, 100_000);
        self.ota
    }

    fn restart(&mut self) {
        self.calls.push(Call::Restart);
    }
}

/// A card with one book and `settings`, removed when dropped.
struct Card(PathBuf);

impl Card {
    fn new(name: &str, settings: &str) -> Self {
        let root = std::env::temp_dir().join(format!("paperust-runtime-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join(paperust_app::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.txt"), settings).unwrap();
        let paragraph = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod.\n\n";
        std::fs::write(root.join("book.txt"), paragraph.repeat(200)).unwrap();
        Self(root)
    }

    /// The loop of a shell on this card, started, with the calls of the start forgotten.
    fn runtime(&self, host: Scripted, light: bool) -> Runtime<Scripted> {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let mut app = Shell::new(Arc::new(StdStorage), &self.0, "test");
        app.set_front_light(light);
        let mut runtime = Runtime::new(host, app, renderer);
        runtime.start();
        assert!(!runtime.host().shows().is_empty(), "the first screen is shown");
        runtime.host_mut().calls.clear();
        runtime
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn press(button: Button) -> [InputEvent; 2] {
    [InputEvent::Press(button), InputEvent::Release { button, long: false }]
}

/// One pass of the loop with `events` waiting, a second after the last; the calls it made.
fn pass(runtime: &mut Runtime<Scripted>, events: &[InputEvent]) -> Vec<Call> {
    let host = runtime.host_mut();
    host.now_ms += 1000;
    host.events.extend(events.iter().cloned());
    host.calls.clear();
    runtime.pass();
    runtime.host().calls.clone()
}

/// From home to the library, then the book.
fn open_book(runtime: &mut Runtime<Scripted>) {
    pass(runtime, &press(Button::Power));
    pass(runtime, &press(Button::Power));
    assert!(runtime.app().reading_position().is_some(), "the book is open");
}

/// The calls of a pass without radio news: before and after the radio, nothing carried out.
const QUIET_RADIO: [Call; 4] = [Call::Demand(false), Call::News, Call::Serve, Call::Demand(false)];

#[test]
fn a_page_turn_shows_one_fast_frame_after_the_light() {
    let card = Card::new("page-turn", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    open_book(&mut runtime);
    let calls = pass(&mut runtime, &press(Button::Down));
    let frame = Call::Show { mode: RefreshMode::Fast, gray: None };
    assert_eq!(runtime.host().shows(), std::slice::from_ref(&frame), "{calls:?}");
    let shown = calls.iter().position(|call| *call == frame).unwrap();
    assert_eq!(calls[shown - 1], Call::Light(0), "the light goes before the frame");
    // The pass began with the radio; with input, it does not rest.
    assert_eq!(calls[..4], QUIET_RADIO);
    assert!(!calls.contains(&Call::Rest));
}

#[test]
fn the_front_light_follows_the_settings_before_every_frame_but_the_sleep_screen() {
    let card = Card::new("light", "light_brightness=40\nlight_warmth=20\n");
    let mut runtime = card.runtime(Scripted::new(), true);
    let calls = pass(&mut runtime, &press(Button::Down));
    let shown = calls.iter().position(|call| matches!(call, Call::Show { .. })).expect("the library");
    assert_eq!(calls[shown - 1], Call::Light(40));
    // Every step of the pass gives the light its level, also without a frame.
    assert_eq!(calls[4], Call::Light(40), "after the radio: {calls:?}");

    let calls = pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    let sleep = calls.iter().position(|call| *call == Call::Sleep { clock: false }).expect("asleep");
    assert!(matches!(calls[sleep - 1], Call::Show { mode: RefreshMode::Full, .. }));
    assert_eq!(calls[sleep - 2], Call::Light(0), "off with the shell asleep, before the sleep screen");

    // A board without a light is given none.
    let mut runtime = card.runtime(Scripted::new(), false);
    let calls = pass(&mut runtime, &press(Button::Down));
    assert!(calls.iter().all(|call| !matches!(call, Call::Light(level) if *level > 0)));
}

#[test]
fn a_page_with_anti_aliased_text_goes_gray_only_to_a_panel_that_can_show_it() {
    let card = Card::new("gray", "text_smoothing=On\n");
    let mut runtime = card.runtime(Scripted::new(), false);
    open_book(&mut runtime);
    pass(&mut runtime, &press(Button::Down));
    let planes = vec![Plane::Bw, Plane::GrayLsb, Plane::GrayMsb, Plane::Bw];
    assert_eq!(runtime.host().shows(), [Call::Show { mode: RefreshMode::Fast, gray: Some((false, planes)) }]);

    runtime.host_mut().grayscale = false;
    pass(&mut runtime, &press(Button::Down));
    assert_eq!(runtime.host().shows(), [Call::Show { mode: RefreshMode::Fast, gray: None }]);
}

#[test]
fn the_dark_theme_shows_every_frame_inverted_but_the_sleep_screen() {
    let card = Card::new("dark", "theme=Dark\ntext_smoothing=On\n");
    let mut runtime = card.runtime(Scripted::new(), false);
    pass(&mut runtime, &press(Button::Down));
    let drawn = runtime.renderer().framebuffer().as_bytes().to_vec();
    let inverted: Vec<u8> = drawn.iter().map(|byte| !byte).collect();
    assert_eq!(runtime.host().frame, inverted, "the panel gets the frame inverted");
    // A page with anti-aliased text goes black and white, inverted too.
    open_book(&mut runtime);
    pass(&mut runtime, &press(Button::Down));
    assert_eq!(runtime.host().shows(), [Call::Show { mode: RefreshMode::Fast, gray: None }]);
    let page = runtime.renderer().framebuffer().as_bytes().to_vec();
    assert!(page.iter().any(|byte| *byte != 0xFF), "the renderer keeps drawing black on white");
    assert_eq!(runtime.host().frame, page.iter().map(|byte| !byte).collect::<Vec<u8>>());
    // The sleep screen as drawn.
    pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    assert_eq!(runtime.host().frame, runtime.renderer().framebuffer().as_bytes());
}

#[test]
fn a_failed_frame_in_the_dark_theme_leaves_the_drawing_as_it_was() {
    let card = Card::new("dark-failing", "theme=Dark\n");
    let mut runtime = card.runtime(Scripted::new(), false);
    pass(&mut runtime, &press(Button::Down));
    runtime.host_mut().failing = true;
    pass(&mut runtime, &press(Button::Down));
    let drawn = runtime.renderer().framebuffer().as_bytes().to_vec();
    assert_eq!(runtime.host().frame, drawn.iter().map(|byte| !byte).collect::<Vec<u8>>(), "sent inverted");
    // Black on white again for the next frame: the following frame is drawn on it as usual.
    runtime.host_mut().failing = false;
    pass(&mut runtime, &press(Button::Up));
    let next = runtime.renderer().framebuffer().as_bytes().to_vec();
    assert_eq!(runtime.host().frame, next.iter().map(|byte| !byte).collect::<Vec<u8>>());
    assert!(next.iter().filter(|byte| **byte == 0xFF).count() > next.len() / 2, "mostly white as drawn");
}

#[test]
fn the_auto_sleep_turns_the_radio_off_shows_the_sleep_screen_and_sleeps() {
    const FIVE_MINUTES: u64 = 300_000;
    let card = Card::new("auto-sleep", "auto_sleep=5 min\nlight_brightness=40\n");
    let mut runtime = card.runtime(Scripted::new(), true);
    // Nothing to do: the pass rests.
    let calls = pass(&mut runtime, &[]);
    assert_eq!(calls.last(), Some(&Call::Rest), "{calls:?}");
    assert!(runtime.host().shows().is_empty());

    runtime.host_mut().now_ms = FIVE_MINUTES;
    let calls = pass(&mut runtime, &[]);
    // The light follows the radio's (empty) frame, which already finds it off as the shell
    // falls asleep; the sleep screen goes up without a call to it.
    let sleep = calls.iter().position(|call| *call == Call::Sleep { clock: false }).expect("asleep");
    assert_eq!(
        calls[sleep - 3..=sleep],
        [
            Call::Demand(false),
            Call::Light(0),
            Call::Show { mode: RefreshMode::Full, gray: None },
            Call::Sleep { clock: false }
        ],
        "{calls:?}"
    );
}

#[test]
fn a_host_that_keeps_the_device_awake_has_no_auto_sleep() {
    let card = Card::new("kept-awake", "auto_sleep=5 min\n");
    let mut host = Scripted::new();
    host.awake = true;
    let mut runtime = card.runtime(host, false);
    runtime.host_mut().now_ms = 10 * 300_000;
    let calls = pass(&mut runtime, &[]);
    assert!(!calls.iter().any(|call| matches!(call, Call::Sleep { .. })), "{calls:?}");
    assert!(runtime.host().shows().is_empty(), "no sleep screen");
    // Holding Power still sleeps.
    let hold = [
        InputEvent::Press(Button::Power),
        InputEvent::LongPress(Button::Power),
        InputEvent::Release { button: Button::Power, long: true },
    ];
    let calls = pass(&mut runtime, &hold);
    assert!(calls.contains(&Call::Sleep { clock: false }), "{calls:?}");
}

#[test]
fn the_clock_asleep_on_battery_needs_the_sleep_screen_shown() {
    let card = Card::new("sleep-clock", "clock_on_battery=Power saving\n");
    let mut host = Scripted::new();
    host.power = Power { battery: Some(Some(80)), utc_seconds: Some(1_797_206_400), external: false };
    let mut runtime = card.runtime(host, false);
    pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    assert!(runtime.host().calls.ends_with(&[Call::Sleep { clock: true }]), "{:?}", runtime.host().calls);

    // A sleep screen that did not show: only Power wakes.
    runtime.start();
    runtime.host_mut().failing = true;
    pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    assert!(runtime.host().calls.ends_with(&[Call::Sleep { clock: false }]), "{:?}", runtime.host().calls);
}

#[test]
fn the_clock_on_external_power_ticks_each_minute() {
    let card = Card::new("standby", "");
    let mut host = Scripted::new();
    host.power = Power { battery: Some(Some(100)), utc_seconds: Some(1_797_206_400), external: true };
    let mut runtime = card.runtime(host, false);
    let calls = pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    assert!(runtime.app().shows_clock(), "{calls:?}");
    assert!(!calls.iter().any(|call| matches!(call, Call::Sleep { .. })));
    // The same minute: nothing; the next one: a fast refresh.
    assert!(runtime.host().shows().len() == 1);
    pass(&mut runtime, &[]);
    assert!(runtime.host().shows().is_empty());
    runtime.host_mut().power.utc_seconds = Some(1_797_206_460);
    pass(&mut runtime, &[]);
    assert_eq!(runtime.host().shows(), [Call::Show { mode: RefreshMode::Fast, gray: None }]);
    // External power gone: the device sleeps as usual.
    runtime.host_mut().power.external = false;
    let calls = pass(&mut runtime, &[]);
    let asleep = [Call::Show { mode: RefreshMode::Full, gray: None }, Call::Sleep { clock: false }];
    assert!(calls.windows(2).any(|calls| calls == asleep), "{calls:?}");
}

/// The host hears of every screen shown, and of those opened within one pass.
#[test]
fn the_host_hears_of_every_screen() {
    let card = Card::new("screens", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    assert_eq!(runtime.host().screens, ["home"], "from the start");
    open_book(&mut runtime);
    assert_eq!(runtime.host().screens, ["home", "library", "reader"]);
    let events = [press(Button::Power), press(Button::Down), press(Button::Down), press(Button::Power)].concat();
    pass(&mut runtime, &events);
    assert_eq!(runtime.host().screens[3..], ["book menu", "settings"]);
}

/// The host gets the local time of the zone of the settings, for the stamps of its files; none
/// before the clock is set.
#[test]
fn the_host_gets_the_local_time_of_the_settings() {
    let card = Card::new("local-time", "time_zone=Europe/Berlin\n");
    let mut runtime = card.runtime(Scripted::new(), false);
    pass(&mut runtime, &[]);
    assert_eq!(runtime.host().local_time, None);
    // Noon UTC in January, then in July.
    for (utc, offset) in [(1_768_478_400, 3600), (1_784_116_800, 7200)] {
        runtime.host_mut().power.utc_seconds = Some(utc);
        pass(&mut runtime, &[]);
        assert_eq!(runtime.host().local_time, Some(utc + offset));
    }
}

#[test]
fn a_request_to_the_radio_goes_before_the_frame_of_its_event() {
    let card = Card::new("radio", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    // The applications, "File transfer", then "Create Hotspot" after "Join Network".
    pass(&mut runtime, &[InputEvent::LongPress(Button::Down)]);
    pass(&mut runtime, &press(Button::Down));
    pass(&mut runtime, &press(Button::Power));
    pass(&mut runtime, &press(Button::Down));
    let calls = pass(&mut runtime, &press(Button::Power));
    let hotspot = calls.iter().position(|call| *call == Call::Radio(NetRequest::StartHotspot)).expect("asked");
    assert_eq!(calls[hotspot - 1], Call::Demand(true));
    let first_frame = calls.iter().position(|call| matches!(call, Call::Show { .. })).unwrap();
    assert!(hotspot < first_frame, "{calls:?}");
    // After the request, the news of the radio, the server, and no request left.
    assert_eq!(calls[hotspot + 1..hotspot + 4], [Call::News, Call::Serve, Call::Demand(false)]);
    // The answer's frame, then the frame of the event.
    assert_eq!(runtime.host().shows().len(), 2, "{calls:?}");
    assert!(runtime.app().web_access_code().is_some(), "serving");

    // Holding Power turns the radio off before the sleep screen.
    let calls = pass(&mut runtime, &[InputEvent::LongPress(Button::Power)]);
    let stop = calls.iter().position(|call| *call == Call::Radio(NetRequest::Stop)).expect("stopped");
    let sleep = calls.iter().position(|call| *call == Call::Sleep { clock: false }).expect("asleep");
    assert_eq!(calls[stop - 1], Call::Demand(false), "a stop needs no radio driver");
    assert!(stop < sleep);
}

#[test]
fn a_pass_of_the_radio_takes_a_bounded_number_of_news() {
    let card = Card::new("news", "");
    let mut host = Scripted::new();
    host.news.extend((0..20).map(|_| NetEvent::Lost));
    let mut runtime = card.runtime(host, false);
    runtime.drive_radio();
    let news = runtime.host().calls.iter().filter(|call| **call == Call::News).count();
    assert_eq!(news, MAX_NET_EVENTS);
    assert_eq!(runtime.host().news.len(), 20 - MAX_NET_EVENTS);
}

/// From home to the settings, their device group and its last row, the firmware update.
fn to_firmware_update(runtime: &mut Runtime<Scripted>) {
    use Button::{Down, Power, Up};
    // The groups open on the first one, "Reading"; a group on its first setting.
    for button in [Up, Down, Down, Down, Power, Down, Down, Down, Power] {
        pass(runtime, &press(button));
    }
}

#[test]
fn an_update_from_the_settings_shows_its_progress_and_restarts() {
    let card = Card::new("update", "");
    std::fs::write(card.0.join("firmware.bin"), vec![0u8; 100_000]).unwrap();
    let mut host = Scripted::new();
    host.ota = FirmwareResult::Failed;
    let mut runtime = card.runtime(host, false);
    to_firmware_update(&mut runtime);
    let frames = |calls: &[Call]| -> Vec<Call> {
        let ota = calls.iter().position(|call| *call == Call::Ota).expect("updated");
        calls[ota..].iter().filter(|call| !matches!(call, Call::Light(_))).cloned().collect()
    };
    let (fast, half) =
        (Call::Show { mode: RefreshMode::Fast, gray: None }, Call::Show { mode: RefreshMode::Half, gray: None });
    // A failure stays on the screen.
    let calls = pass(&mut runtime, &press(Button::Power));
    assert_eq!(frames(&calls), [Call::Ota, fast.clone(), fast.clone(), half.clone()], "{calls:?}");

    // Any button goes on, Power updates again: the progress, the result, then the restart.
    runtime.host_mut().ota = FirmwareResult::Updated;
    pass(&mut runtime, &press(Button::Down));
    let calls = pass(&mut runtime, &press(Button::Power));
    assert_eq!(frames(&calls), [Call::Ota, fast.clone(), fast, half, Call::Restart], "{calls:?}");
}

#[test]
fn the_strongest_refresh_of_the_radio_news_is_shown_once() {
    use super::merged;
    let (fast, half, full) =
        (Action::Refresh(RefreshMode::Fast), Action::Refresh(RefreshMode::Half), Action::Refresh(RefreshMode::Full));
    assert_eq!(merged(half, fast), half);
    assert_eq!(merged(fast, full), full);
    assert_eq!(merged(full, Action::None), full);
    assert_eq!(merged(Action::None, fast), fast);
    let gray = Action::RefreshGray { mode: RefreshMode::Fast, pictures: false };
    assert_eq!(merged(full, gray), gray, "the last frame decides how it is shown");
}

/// The frames and the update of `calls`, without the light and the radio.
fn shown(calls: &[Call]) -> Vec<Call> {
    calls.iter().filter(|call| matches!(call, Call::Show { .. } | Call::Ota | Call::Restart)).cloned().collect()
}

#[test]
fn the_progress_of_long_work_comes_between_the_frame_of_its_event_and_an_update() {
    let card = Card::new("settle", "");
    std::fs::write(card.0.join("firmware.bin"), vec![0u8; 100_000]).unwrap();
    std::fs::write(card.0.join("book.txt"), "Lorem ipsum dolor sit amet, consectetur.\n\n".repeat(3_000)).unwrap();
    let mut runtime = card.runtime(Scripted::new(), false);
    open_book(&mut runtime);
    assert!(!runtime.app().book_is_complete());
    // The book menu, "Go to" below "Continue", "Library" and "Settings".
    for button in [Button::Power, Button::Down, Button::Down, Button::Down] {
        pass(&mut runtime, &press(button));
    }
    pass(&mut runtime, &[InputEvent::Press(Button::Power)]);
    // "Go to" lays the book out to its end as long work. An update waiting at the same time
    // (set here by hand: the settings ask for it from a screen of their own) comes after it.
    runtime.core.update = Some(UpdateRequest { image: card.0.join("firmware.bin"), unsigned_confirmed: false });
    runtime.host_mut().calls.clear();
    runtime.handle(InputEvent::Release { button: Button::Power, long: false });
    let calls = runtime.host().calls.clone();
    assert!(runtime.app().book_is_complete(), "laid out: {calls:?}");
    let shown = shown(&calls);
    let ota = shown.iter().position(|call| *call == Call::Ota).expect("updated");
    assert!(ota >= 3, "the event's frame and the progress of the work come first: {calls:?}");
    assert!(shown[..ota].iter().all(|call| matches!(call, Call::Show { .. })));
    assert_eq!(shown.last(), Some(&Call::Restart));
}

#[test]
fn the_notices_of_the_update_at_start_are_shown_with_the_light_before_them() {
    let card = Card::new("notice", "light_brightness=40\n");
    let mut runtime = card.runtime(Scripted::new(), true);
    for step in [Step::FirmwareNotice, Step::FirmwareFileKept] {
        runtime.host_mut().calls.clear();
        runtime.show(step);
        let calls = &runtime.host().calls;
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert!(matches!(calls[0], Call::Light(_)));
        assert!(matches!(calls[1], Call::Show { gray: None, .. }));
    }
}

#[test]
fn a_request_of_a_step_without_a_radio_pass_is_carried_out_first_in_the_next_pass() {
    let card = Card::new("late-request", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    // The applications, "File transfer", "Create Hotspot" selected.
    pass(&mut runtime, &[InputEvent::LongPress(Button::Down)]);
    pass(&mut runtime, &press(Button::Down));
    pass(&mut runtime, &press(Button::Power));
    pass(&mut runtime, &press(Button::Down));
    pass(&mut runtime, &[InputEvent::Press(Button::Power)]);
    // A step shown outside a pass of the radio, as the clock's tick and long work are: its
    // request waits.
    runtime.host_mut().calls.clear();
    let now_ms = runtime.host().now_ms;
    runtime.show(Step::Input { event: InputEvent::Release { button: Button::Power, long: false }, now_ms });
    assert!(!runtime.host().calls.iter().any(|call| matches!(call, Call::Radio(_) | Call::Demand(_))));
    let calls = pass(&mut runtime, &[]);
    assert_eq!(calls[..2], [Call::Demand(true), Call::Radio(NetRequest::StartHotspot)], "{calls:?}");
}

#[test]
fn an_update_asked_for_outside_an_input_event_runs_in_the_next_pass() {
    let card = Card::new("late-update", "");
    std::fs::write(card.0.join("firmware.bin"), vec![0u8; 100_000]).unwrap();
    let mut runtime = card.runtime(Scripted::new(), false);
    to_firmware_update(&mut runtime);
    pass(&mut runtime, &[InputEvent::Press(Button::Power)]);
    let now_ms = runtime.host().now_ms;
    runtime.show(Step::Input { event: InputEvent::Release { button: Button::Power, long: false }, now_ms });
    assert!(runtime.core.update.is_some(), "asked for");
    let calls = pass(&mut runtime, &[]);
    assert_eq!(shown(&calls).iter().filter(|call| **call == Call::Ota).count(), 1, "{calls:?}");
    assert!(runtime.core.update.is_none());
}

#[test]
fn an_image_that_came_over_wi_fi_is_installed_without_input_after_the_radio_stopped() {
    use Button::{Down, Power, Up};
    use paperust_app::{ReleaseStatus, ScannedNetwork};
    let card = Card::new("wifi-update", "");
    let image = card.0.join("update.bin");
    std::fs::write(&image, vec![0u8; 100_000]).unwrap();
    let mut host = Scripted::new();
    host.networks = vec![ScannedNetwork { ssid: b"Cafe".to_vec(), rssi: -40, secured: false }];
    let mut runtime = card.runtime(host, false);
    // The settings, "Device", "Update over Wi-Fi", "Join Network", the network.
    for button in [Up, Down, Down, Down, Power, Down, Down, Power, Power, Power] {
        pass(&mut runtime, &press(button));
    }
    let news = |runtime: &mut Runtime<Scripted>, event: NetEvent| {
        runtime.host_mut().news.push_back(event);
        pass(runtime, &[])
    };
    let found = ReleaseStatus::Found { running: "0.1.0".into(), version: "0.2.0".into(), size: 100_000 };
    news(&mut runtime, NetEvent::Release(found));
    pass(&mut runtime, &press(Power));
    let calls = news(&mut runtime, NetEvent::Release(ReleaseStatus::Ready { image: image.clone() }));
    let at = |wanted: Call| calls.iter().rposition(|call| *call == wanted);
    let ota = at(Call::Ota).expect("installed in the same pass");
    assert!(at(Call::Radio(NetRequest::Stop)).is_some_and(|stop| stop < ota), "{calls:?}");
    assert!(at(Call::Demand(false)).is_some_and(|gone| gone < ota), "{calls:?}");
    assert!(calls[ota..].contains(&Call::Restart), "{calls:?}");
    assert!(!image.exists());
}

/// On Lite with a saved network, from the second page of the book to "Sync time" in its
/// settings; returns the place of the book.
fn to_sync_time_on_lite(runtime: &mut Runtime<Scripted>, card: &Card) -> Option<(usize, usize)> {
    let mut store = paperust_app::wifi::WifiStore::new(Arc::new(StdStorage), &card.0.join(paperust_app::DATA_DIR));
    assert!(store.add(b"Home", b"secret"));
    runtime.app_mut().set_profile(paperust_platform::Profile::Lite);
    open_book(runtime);
    pass(runtime, &press(Button::Down));
    let page = runtime.app().reading_position();
    // The menu, its settings, open on the reading group.
    for button in [Button::Power, Button::Down, Button::Down, Button::Power] {
        pass(runtime, &press(button));
    }
    // Up over "Back" to its last row, "All settings", then the clock group and "Sync time".
    for button in
        [Button::Up, Button::Up, Button::Power, Button::Down, Button::Down, Button::Power, Button::Down, Button::Power]
    {
        pass(runtime, &press(button));
    }
    assert!(runtime.app().in_book_menu(), "the network screen is over the book");
    page
}

#[test]
fn on_lite_the_book_is_out_of_memory_before_the_radio_starts_and_back_after_it_stops() {
    let card = Card::new("exclusive", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    let page = to_sync_time_on_lite(&mut runtime, &card);
    runtime.host_mut().demands.clear();
    let calls = pass(&mut runtime, &press(Button::Power));
    assert!(calls.contains(&Call::Radio(NetRequest::Connect { ssid: b"Home".to_vec(), password: b"secret".to_vec() })));
    // The radio driver starts with the book out of memory.
    let wanted: Vec<_> = runtime.host().demands.iter().filter(|(wanted, _)| *wanted).collect();
    assert_eq!(wanted, [&(true, false)], "{calls:?}");
    assert_eq!(runtime.app().service(), Some(paperust_app::Service::Time));

    // Back: the radio goes off and its driver goes, then the book opens again, its message and
    // the settings after the radio's pass.
    runtime.host_mut().demands.clear();
    let calls = pass(&mut runtime, &press(Button::Back));
    let stop = calls.iter().position(|call| *call == Call::Radio(NetRequest::Stop)).expect("stopped");
    let dropped = stop + 1 + calls[stop + 1..].iter().position(|call| *call == Call::Demand(false)).unwrap();
    let shows: Vec<_> = calls.iter().enumerate().filter(|(_, call)| matches!(call, Call::Show { .. })).collect();
    assert_eq!(shows.len(), 2, "{calls:?}");
    assert!(shows[0].0 > dropped, "the book opens after the radio is off: {calls:?}");
    assert_eq!(*shows[0].1, Call::Show { mode: RefreshMode::Fast, gray: None });
    assert_eq!(*shows[1].1, Call::Show { mode: RefreshMode::Half, gray: None });
    assert!(runtime.host().demands.iter().all(|&(wanted, book)| !wanted && !book), "{:?}", runtime.host().demands);
    assert!(runtime.app().in_book_menu());
    assert_eq!(runtime.app().reading_position(), page);
}

#[test]
fn the_book_closed_for_the_radio_waits_for_the_driver_to_go_and_input_with_it() {
    let card = Card::new("stuck", "");
    let mut runtime = card.runtime(Scripted::new(), false);
    let page = to_sync_time_on_lite(&mut runtime, &card);
    pass(&mut runtime, &press(Button::Power));
    assert_eq!(runtime.app().service(), Some(paperust_app::Service::Time));

    // A receiver thread outlives the radio for two passes of it: the message of the book shows,
    // the book itself does not open.
    runtime.host_mut().stuck = 4;
    let calls = pass(&mut runtime, &press(Button::Back));
    assert_eq!(runtime.host().shows(), [Call::Show { mode: RefreshMode::Fast, gray: None }], "{calls:?}");
    assert!(runtime.app().resume_pending());
    assert_eq!(runtime.app().reading_position(), None);

    // Input waits while the driver lives.
    let calls = pass(&mut runtime, &press(Button::Down));
    assert!(runtime.host().shows().is_empty(), "{calls:?}");
    assert!(calls.contains(&Call::Rest), "{calls:?}");
    assert!(!runtime.host().events.is_empty(), "the press waits");
    assert!(runtime.app().resume_pending());

    // The driver gone, the book opens on its page under its settings, then the press moves
    // their selection.
    let calls = pass(&mut runtime, &[]);
    assert!(calls.contains(&Call::Show { mode: RefreshMode::Half, gray: None }), "{calls:?}");
    assert!(runtime.host().events.is_empty());
    assert!(!runtime.app().resume_pending());
    assert!(runtime.app().in_book_menu());
    assert_eq!(runtime.app().reading_position(), page);
}
