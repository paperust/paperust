//! The remote layer on a fake board under the real loop: what reaches the board, what the
//! mirror keeps, and the input from the network.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use paperust_app::{ClockFrame, FirmwareResult, Light, NetEvent, NetRequest, ScannedNetwork, Shell, UpdateRequest};
use paperust_builtin_fonts as builtin;
use paperust_epd::gray::Plane;
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::storage::StdStorage;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::{Board, Button, Framebuffer, InputEvent, Profile};
use paperust_runtime::{Host, Power, Runtime, Screen};

use crate::{Facts, Heap, InputError, Link, LinkKind, Remote, State};

/// What the remote layer did on the board.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Call {
    Show(RefreshMode),
    Light(u8),
    Sleep,
    Demand(bool),
    Radio(NetRequest),
    Serve,
    Ota,
    Restart,
    Rest,
}

/// A board that records the calls made on it.
pub(crate) struct Fake {
    pub now_ms: u64,
    pub grayscale: bool,
    pub frame: Vec<u8>,
    pub events: VecDeque<InputEvent>,
    pub power: Power,
    /// The local time given last ([`Host::local_time`]).
    pub local_time: Option<i64>,
    /// The screen told last ([`Host::screen`]).
    pub screen: Option<&'static str>,
    pub calls: Vec<Call>,
}

impl Fake {
    pub fn new() -> Self {
        Self {
            now_ms: 0,
            grayscale: true,
            frame: Vec::new(),
            events: VecDeque::new(),
            power: Power::default(),
            local_time: None,
            screen: None,
            calls: Vec::new(),
        }
    }

    fn count(&self, call: &Call) -> usize {
        self.calls.iter().filter(|made| *made == call).count()
    }
}

impl Clock for Fake {
    fn now_ms(&self) -> u64 {
        self.now_ms
    }
}

impl Screen for Fake {
    fn grayscale(&self) -> bool {
        self.grayscale
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, _: Orientation) -> Result<(), PanelError> {
        match frame {
            FrameRef::Mono(bytes) => self.frame = bytes.to_vec(),
            FrameRef::Gray4 { planes, .. } => {
                for plane in [Plane::Bw, Plane::GrayLsb, Plane::GrayMsb, Plane::Bw] {
                    self.frame = planes.plane(plane).to_vec();
                }
            }
        }
        self.calls.push(Call::Show(mode));
        Ok(())
    }

    fn light(&mut self, light: Light) {
        self.calls.push(Call::Light(light.brightness));
    }
}

impl Host for Fake {
    fn sleep(&mut self, _: Option<ClockFrame>) {
        self.calls.push(Call::Sleep);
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
        self.screen = Some(name);
    }

    fn radio_demand(&mut self, wanted: bool, _: &Shell) {
        self.calls.push(Call::Demand(wanted));
    }

    fn radio(&mut self, request: NetRequest, _: &mut Shell) -> Option<NetEvent> {
        self.calls.push(Call::Radio(request));
        None
    }

    fn radio_news(&mut self, _: &mut Shell) -> Option<NetEvent> {
        None
    }

    fn serve(&mut self, _: &mut Shell) {
        self.calls.push(Call::Serve);
    }

    fn ota(&mut self, _: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        self.calls.push(Call::Ota);
        progress(self, 50, 100);
        progress(self, 100, 100);
        FirmwareResult::Failed
    }

    fn restart(&mut self) {
        self.calls.push(Call::Restart);
    }
}

/// A card with one book and `settings`, removed when dropped.
pub(crate) struct Card(pub PathBuf);

impl Card {
    pub fn new(name: &str, settings: &str) -> Self {
        let root = std::env::temp_dir().join(format!("paperust-remote-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join(paperust_app::DATA_DIR);
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.txt"), settings).unwrap();
        let paragraph = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod.\n\n";
        std::fs::write(root.join("book.txt"), paragraph.repeat(200)).unwrap();
        Self(root)
    }

    /// The loop of a shell on this card over the remote layer on `board`, started.
    pub fn runtime(&self, board: Board, fake: Fake) -> Runtime<Remote<Fake>> {
        self.runtime_with(board, fake, Profile::Full, None)
    }

    /// The same with a mirror of `profile` and the remote API on `server`.
    pub fn runtime_with(
        &self,
        board: Board,
        fake: Fake,
        profile: Profile,
        server: Option<crate::Server>,
    ) -> Runtime<Remote<Fake>> {
        let (width, height) = board.panel_size();
        let mut renderer = Renderer::new(Framebuffer::new(width, height));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let mut app = Shell::new(Arc::new(StdStorage), &self.0, "remote test");
        app.set_touch_screen(board.has_touch());
        app.set_button_row(board.has_button_row());
        let mut remote = Remote::new(fake, State::new(facts(board), profile));
        if let Some(server) = server {
            remote = remote.with_server(server);
        }
        let mut runtime = Runtime::new(remote, app, renderer);
        runtime.start();
        runtime
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn facts(board: Board) -> Facts {
    Facts {
        board,
        image: format!("paperust-{}", board.firmware_tag()),
        version: "0.0.0+remote".into(),
        heap: || Heap { free: 100, largest: 50, psram_free: 0, stack_unused: 9 },
        remote_mode: true,
        address: || None,
    }
}

pub(crate) fn fake(runtime: &mut Runtime<Remote<Fake>>) -> &mut Fake {
    runtime.host_mut().inner_mut()
}

/// One pass a second after the last.
pub(crate) fn pass(runtime: &mut Runtime<Remote<Fake>>) {
    fake(runtime).now_ms += 1000;
    runtime.pass();
}

#[test]
fn every_frame_reaches_the_panel_and_the_mirror() {
    let card = Card::new("frames", "");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    let state = runtime.host().state();
    let kept = state.mirror.frame().expect("the first screen is kept");
    assert_eq!(kept.info.seq, 1);
    assert_eq!(&*kept.raw(), runtime.host().inner().frame.as_slice());
    assert!(runtime.host().keeps_awake());

    runtime.host_mut().state_mut().inject("down").unwrap();
    pass(&mut runtime);
    let kept = runtime.host().state().mirror.frame().unwrap();
    assert_eq!(kept.info.seq, 2, "the library");
    assert_eq!(&*kept.raw(), runtime.host().inner().frame.as_slice());
    assert_eq!(&*kept.raw(), runtime.renderer().framebuffer().as_bytes());
}

#[test]
fn the_boards_input_goes_first_and_idle_follows_the_last_injected_event() {
    let card = Card::new("input", "");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    assert!(!runtime.host().state().idle(), "not idle before the first rest");
    pass(&mut runtime);
    assert!(runtime.host().state().idle());

    runtime.host_mut().state_mut().inject("up").unwrap();
    assert!(!runtime.host().state().idle());
    assert_eq!(runtime.host().state().queued(), 2);
    fake(&mut runtime).events.extend([InputEvent::Press(Button::Down)]);
    // The board's press and the injected ones, in that order, all in one pass.
    assert_eq!(runtime.host_mut().next_event(), Some(InputEvent::Press(Button::Down)));
    assert_eq!(runtime.host_mut().next_event(), Some(InputEvent::Press(Button::Up)));
    assert_eq!(runtime.host_mut().next_event(), Some(InputEvent::Release { button: Button::Up, long: false }));
    assert_eq!(runtime.host_mut().next_event(), None);
    pass(&mut runtime);
    assert!(runtime.host().state().idle());
    assert!(runtime.host_mut().take_rested());
    assert!(!runtime.host_mut().take_rested());
}

#[test]
fn input_that_the_device_cannot_take_is_refused() {
    let card = Card::new("refused", "");
    let mut runtime = card.runtime(Board::X4, Fake::new());
    let state = runtime.host_mut().state_mut();
    assert_eq!(state.inject("tap:10:10"), Err(InputError::NoTouch));
    assert_eq!(state.inject("swipe-left"), Err(InputError::NoTouch));
    assert!(matches!(state.inject("jump"), Err(InputError::Bad(_))));
    assert!(matches!(state.inject("idle"), Err(InputError::Bad(_))));
    assert_eq!(state.inject(&"up,".repeat(32)), Ok(64));
    assert_eq!(state.inject("up"), Err(InputError::Full));
    assert_eq!(state.queued(), 64);

    let card = Card::new("touch", "");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    let state = runtime.host_mut().state_mut();
    assert_eq!(state.inject("tap:10:700, swipe-left"), Ok(2));
    assert!(matches!(state.inject("tap:480:0"), Err(InputError::Bad(_))), "off the screen");
}

#[test]
fn sleep_is_emulated_and_a_long_power_press_restarts() {
    let card = Card::new("sleep", "auto_sleep=5 min\n");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    // No auto-sleep, however long nothing happens.
    fake(&mut runtime).now_ms += 3_600_000;
    pass(&mut runtime);
    assert!(!runtime.host().state().asleep());

    // A light left on (as the board's own sleep would make sure of) goes off.
    runtime.host_mut().light(Light { brightness: 40, warmth: 10, smooth: false });
    runtime.host_mut().state_mut().inject("power-hold").unwrap();
    pass(&mut runtime);
    let state = runtime.host().state();
    assert!(state.asleep());
    assert_eq!(state.light.brightness, 0);
    assert_eq!(
        fake(&mut runtime).calls.iter().rev().find(|call| matches!(call, Call::Light(_))),
        Some(&Call::Light(0))
    );
    assert_eq!(fake(&mut runtime).count(&Call::Sleep), 0, "the board does not sleep");
    assert_eq!(runtime.host_mut().state_mut().inject("up"), Err(InputError::Asleep));

    // A short press does not wake; a long one restarts.
    fake(&mut runtime).events.extend([InputEvent::Press(Button::Power)]);
    pass(&mut runtime);
    assert!(!runtime.host().restarting());
    fake(&mut runtime).events.extend([InputEvent::LongPress(Button::Power)]);
    pass(&mut runtime);
    assert!(runtime.host().restarting());
    assert_eq!(fake(&mut runtime).count(&Call::Restart), 1);
}

#[test]
fn the_board_gets_the_local_time_and_the_screen_through_the_remote() {
    let card = Card::new("local-time", "time_zone=Asia/Kolkata\n");
    let mut fake_board = Fake::new();
    fake_board.power = Power { battery: Some(Some(80)), utc_seconds: Some(1_797_206_400), external: false };
    let mut runtime = card.runtime(Board::X4Pro, fake_board);
    pass(&mut runtime);
    assert_eq!(fake(&mut runtime).local_time, Some(1_797_206_400 + 19_800));
    assert_eq!(fake(&mut runtime).screen, Some("home"));
}

#[test]
fn at_a_critical_battery_the_board_sleeps_for_real() {
    let card = Card::new("critical", "");
    let mut fake_board = Fake::new();
    fake_board.power = Power { battery: Some(Some(3)), utc_seconds: None, external: false };
    let mut runtime = card.runtime(Board::X4Pro, fake_board);
    pass(&mut runtime);
    runtime.host_mut().state_mut().inject("power-hold").unwrap();
    pass(&mut runtime);
    assert_eq!(fake(&mut runtime).count(&Call::Sleep), 1);
}

fn link(kind: LinkKind) -> Link {
    Link {
        kind,
        ssid: "Home".into(),
        ip: "10.0.0.7".into(),
        heard: vec![ScannedNetwork { ssid: b"Home".to_vec(), rssi: -40, secured: true }],
        password: None,
    }
}

#[test]
fn the_link_is_held_whatever_the_application_asks_of_the_radio() {
    let card = Card::new("link", "");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    let mut app = Shell::new(Arc::new(StdStorage), &card.0, "link");
    let remote = runtime.host_mut();
    remote.state_mut().link = Some(link(LinkKind::Station));
    let connect = |ssid: &[u8]| NetRequest::Connect { ssid: ssid.to_vec(), password: b"x".to_vec() };
    assert_eq!(remote.radio(connect(b"Home"), &mut app), Some(NetEvent::Connected { ip: "10.0.0.7".into() }));
    assert_eq!(remote.radio(connect(b"Cafe"), &mut app), Some(NetEvent::Failed));
    assert_eq!(remote.radio(NetRequest::StartHotspot, &mut app), Some(NetEvent::HotspotFailed));
    assert!(matches!(remote.radio(NetRequest::Scan, &mut app), Some(NetEvent::ScanDone(heard)) if heard.len() == 1));
    assert_eq!(remote.radio(NetRequest::Stop, &mut app), None);
    // Only the stop reached the board, which keeps the link and stops the services.
    assert_eq!(remote.inner().calls.iter().filter(|call| matches!(call, Call::Radio(_))).count(), 1);
    assert!(remote.inner().calls.contains(&Call::Radio(NetRequest::Stop)));
    // The radio driver is always wanted.
    remote.inner_mut().calls.clear();
    remote.radio_demand(false, &app);
    assert_eq!(remote.inner().calls, [Call::Demand(true)]);

    remote.state_mut().link = Some(link(LinkKind::Hotspot));
    assert_eq!(
        remote.radio(NetRequest::StartHotspot, &mut app),
        Some(NetEvent::HotspotStarted { ssid: "Home".into(), ip: "10.0.0.7".into() })
    );
    assert_eq!(remote.radio(connect(b"Home"), &mut app), Some(NetEvent::Failed));

    // Without a link held, everything goes to the board.
    remote.state_mut().link = None;
    remote.inner_mut().calls.clear();
    remote.radio(NetRequest::Scan, &mut app);
    assert_eq!(remote.inner().calls, [Call::Radio(NetRequest::Scan)]);
}

#[test]
fn the_progress_of_an_update_is_mirrored_too() {
    let card = Card::new("ota", "");
    let mut runtime = card.runtime(Board::X4Pro, Fake::new());
    let before = runtime.host().state().mirror.seq();
    let remote = runtime.host_mut();
    let mut shown = 0;
    let request = UpdateRequest { image: "/firmware.bin".into(), unsigned_confirmed: false };
    let result = remote.ota(&request, &mut |screen, _, _| {
        let frame = [0u8; 48_000];
        screen.light(Light { brightness: 7, warmth: 0, smooth: false });
        screen.show(FrameRef::Mono(&frame), RefreshMode::Fast, Orientation::Portrait).unwrap();
        shown += 1;
    });
    assert_eq!((result, shown), (FirmwareResult::Failed, 2));
    assert_eq!(remote.state().mirror.seq(), before + 2);
    assert_eq!(remote.state().light.brightness, 7);
    assert_eq!(remote.inner().count(&Call::Show(RefreshMode::Fast)), 2);
}
