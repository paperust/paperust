//! Remote mode: the reader runs as usual on a board wrapped by [`Remote`], a [`Host`] that
//! mirrors every frame, takes input from the network after the board's own, keeps the device
//! awake and keeps the link of the remote image up whatever the application asks of the radio.

use std::collections::VecDeque;
use std::net::Ipv4Addr;

use paperust_app::{ClockFrame, FirmwareResult, Light, NetEvent, NetRequest, ScannedNetwork, Shell, UpdateRequest};
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::Orientation;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::{Board, Button, InputEvent, Profile};
use paperust_runtime::{Host, Power, Screen};

use crate::api::RemoteApi;
use crate::config::ConfigFile;
use crate::mirror::Mirror;
use crate::script::{self, Step};
use crate::server::Server;

/// Input events waiting at most: a script of some 20 presses.
pub const MAX_QUEUED: usize = 64;
/// At or below this charge, on battery, the device sleeps for real.
pub const CRITICAL_BATTERY: u16 = 3;

/// The free memory, for `/api/status`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Heap {
    /// Free internal RAM and its largest block.
    pub free: u32,
    pub largest: u32,
    /// Free PSRAM, 0 without it.
    pub psram_free: u32,
    /// The fewest bytes of the main task's stack that were ever free, 0 where it is not known.
    pub stack_unused: u32,
}

/// What the image tells about itself.
#[derive(Debug, Clone)]
pub struct Facts {
    pub board: Board,
    /// The `project_name` of the image, `paperust-<board tag>`.
    pub image: String,
    /// The version of the image, with its `+remote` suffix.
    pub version: String,
    /// Reads the free memory now.
    pub heap: fn() -> Heap,
    /// Whether the image has remote mode: the C3 image has display mode only.
    pub remote_mode: bool,
    /// The address of the link now, on a device whose DHCP lease may change it; `None` while
    /// the link is down or when it never changes (the simulator).
    pub address: fn() -> Option<Ipv4Addr>,
}

/// The network the remote image holds for its whole life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    pub ssid: String,
    pub ip: String,
    /// The networks heard when the link came up, given to a scan of the application.
    pub heard: Vec<ScannedNetwork>,
    /// The password of the hotspot, shown on the status screen.
    pub password: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Station,
    Hotspot,
}

/// The mode of the remote image, kept in its configuration and read at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The reader runs; frames are mirrored and input comes from the network too.
    Remote,
    /// No reader: the device shows the frames a client sends.
    Display,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Remote => "remote",
            Mode::Display => "display",
        }
    }

    pub fn parse(name: &[u8]) -> Option<Self> {
        match name {
            b"remote" => Some(Mode::Remote),
            b"display" => Some(Mode::Display),
            _ => None,
        }
    }
}

/// Why input from the network was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputError {
    /// Not a script, or a step that is not input of the device (`idle`, `wait`, `restart`).
    Bad(String),
    /// A tap or a swipe on a board without a touch screen.
    NoTouch,
    /// The application sleeps: `/api/wake` first.
    Asleep,
    /// More than [`MAX_QUEUED`] events would wait.
    Full,
}

/// What a route asked for, carried out once its answer is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    Restart,
}

/// What the remote layer knows of the device, for its routes.
#[derive(Debug)]
pub struct State {
    pub facts: Facts,
    pub mirror: Mirror,
    /// Input from the network, given to the application after the board's own.
    pub(crate) queue: VecDeque<InputEvent>,
    /// The application rested since the last input from the network was taken.
    pub(crate) idle: bool,
    /// The application fell asleep and sleep is emulated: the radio stays on.
    pub(crate) asleep: bool,
    /// A rest was asked for since [`Remote::take_rested`].
    pub(crate) rested: bool,
    pub power: Power,
    pub light: Light,
    /// The last frame's orientation, for swipes.
    pub(crate) orientation: Orientation,
    pub link: Option<Link>,
    /// The device restarts, or was asked to.
    pub(crate) restarting: bool,
    pub(crate) now_ms: u64,
    /// The mode the image runs in.
    pub mode: Mode,
    /// A line for the status screen, such as why there is no network yet.
    pub notice: Option<String>,
    /// The address last read from [`Facts::address`].
    address: Option<Ipv4Addr>,
    /// `remote.txt`, when the card has one.
    pub config: Option<ConfigFile>,
    pub(crate) pending: Option<Pending>,
}

impl State {
    pub fn new(facts: Facts, profile: Profile) -> Self {
        Self {
            facts,
            mirror: Mirror::new(profile),
            queue: VecDeque::new(),
            idle: false,
            asleep: false,
            rested: false,
            power: Power::default(),
            light: Light { brightness: 0, warmth: 0, smooth: false },
            orientation: Orientation::Portrait,
            link: None,
            restarting: false,
            now_ms: 0,
            mode: Mode::Remote,
            notice: None,
            address: None,
            config: None,
            pending: None,
        }
    }

    /// Follows a new address of the link (a new DHCP lease): the link and the names the
    /// `server` accepts change to it.
    pub(crate) fn follow_address(&mut self, server: Option<&mut Server>) {
        let now = (self.facts.address)();
        if now.is_none() || now == self.address {
            return;
        }
        self.address = now;
        let (Some(link), Some(ip)) = (&mut self.link, now) else { return };
        let (old, new) = (std::mem::replace(&mut link.ip, ip.to_string()), ip.to_string());
        if old == new {
            return;
        }
        log::info!("remote: the address is now {new}");
        if let Some(server) = server {
            let hosts = server
                .hosts()
                .iter()
                .map(|host| match host.strip_prefix(old.as_str()) {
                    Some(port) if port.is_empty() || port.starts_with(':') => format!("{new}{port}"),
                    _ => host.clone(),
                })
                .collect();
            server.set_hosts(hosts);
        }
    }

    /// The panel's native size.
    pub fn panel(&self) -> (u16, u16) {
        self.facts.board.panel_size()
    }

    pub fn idle(&self) -> bool {
        self.idle
    }

    pub fn asleep(&self) -> bool {
        self.asleep
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The clock of the board at the last call of the loop, in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// Queues the input steps of `script` for the application.
    pub fn inject(&mut self, script: &str) -> Result<usize, InputError> {
        if self.asleep {
            return Err(InputError::Asleep);
        }
        let mut events = Vec::new();
        let room = MAX_QUEUED.saturating_sub(self.queue.len());
        let steps = script::parse_at_most(script, room)
            .map_err(|why| if why.starts_with("too many") { InputError::Full } else { InputError::Bad(why) })?;
        for step in steps {
            let event = match step {
                Step::Input(event) => Some(event),
                Step::Tap(x, y) if self.facts.board.has_touch() => script::tap(self.panel(), x, y),
                Step::Swipe(dx, dy) if self.facts.board.has_touch() => {
                    script::swipe(self.orientation, self.panel(), dx, dy)
                }
                Step::Tap(..) | Step::Swipe(..) => return Err(InputError::NoTouch),
                other => return Err(InputError::Bad(format!("not input of the device: {other:?}"))),
            };
            events.push(event.ok_or_else(|| InputError::Bad("a point off the screen".into()))?);
        }
        if self.queue.len() + events.len() > MAX_QUEUED {
            return Err(InputError::Full);
        }
        if !events.is_empty() {
            self.idle = false;
        }
        self.queue.extend(events.iter().copied());
        Ok(events.len())
    }

    /// Whether the battery is so low that the device must really sleep.
    pub(crate) fn critical(&self) -> bool {
        matches!(self.power.battery, Some(Some(percent)) if percent <= CRITICAL_BATTERY) && !self.power.external
    }
}

/// The board under the loop, wrapped for remote mode.
pub struct Remote<H> {
    inner: H,
    state: State,
    server: Option<Server>,
}

impl<H: Host> Remote<H> {
    pub fn new(inner: H, state: State) -> Self {
        Self { inner, state, server: None }
    }

    /// The board and the state back: the device brings its link up after the update at start.
    pub fn into_parts(self) -> (H, State) {
        (self.inner, self.state)
    }

    /// Serves the remote API on `server`.
    pub fn with_server(mut self, server: Server) -> Self {
        self.server = Some(server);
        self
    }

    /// The server back, for a new start of the image on the PC: clients keep its address.
    pub fn take_server(&mut self) -> Option<Server> {
        self.server.take()
    }

    pub fn server(&self) -> Option<&Server> {
        self.server.as_ref()
    }

    pub fn server_mut(&mut self) -> Option<&mut Server> {
        self.server.as_mut()
    }

    /// Answers the clients of the remote API, then carries out what they asked for.
    pub fn poll(&mut self) {
        self.state.now_ms = self.inner.now_ms();
        self.state.follow_address(self.server.as_mut());
        if let Some(server) = &mut self.server {
            server.poll(&mut RemoteApi { state: &mut self.state });
        }
        if let Some(Pending::Restart) = self.state.pending.take() {
            if let Some(server) = &mut self.server {
                server.drop_parked();
            }
            self.restart_now();
        }
    }

    pub fn inner(&self) -> &H {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut H {
        &mut self.inner
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut State {
        &mut self.state
    }

    /// Whether the device restarted (on the PC, where [`Host::restart`] returns): the loop is to
    /// be built anew, as at a start.
    pub fn restarting(&self) -> bool {
        self.state.restarting
    }

    /// Whether the loop rested since the last call: a loop without a rest of its own (the
    /// simulator) waits a moment then.
    pub fn take_rested(&mut self) -> bool {
        std::mem::take(&mut self.state.rested)
    }

    /// Restarts the device: a new start of the image, as a wake from deep sleep is.
    pub fn restart_now(&mut self) {
        log::info!("remote: restart");
        self.state.restarting = true;
        self.inner.restart();
    }
}

impl<H: Host> Clock for Remote<H> {
    fn now_ms(&self) -> u64 {
        self.inner.now_ms()
    }
}

impl<H: Host> Screen for Remote<H> {
    fn grayscale(&self) -> bool {
        self.inner.grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError> {
        let (panel, now) = (self.state.panel(), self.inner.now_ms());
        self.state.orientation = orientation;
        self.state.mirror.show(&mut self.inner, panel, frame, mode, orientation, now)
    }

    fn light(&mut self, light: Light) {
        self.state.light = light;
        self.inner.light(light);
    }
}

/// A screen in front of the board's while it writes an update: its frames are mirrored too.
pub(crate) struct Mirrored<'a> {
    pub screen: &'a mut dyn Screen,
    pub state: &'a mut State,
}

impl Screen for Mirrored<'_> {
    fn grayscale(&self) -> bool {
        self.screen.grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError> {
        let (panel, now) = (self.state.panel(), self.state.now_ms);
        self.state.mirror.show(&mut *self.screen, panel, frame, mode, orientation, now)
    }

    fn light(&mut self, light: Light) {
        self.state.light = light;
        self.screen.light(light);
    }
}

impl<H: Host> Host for Remote<H> {
    /// Sleep is emulated, so the device stays on the network: the sleep screen stays up, and a
    /// long press of Power or `/api/wake` restarts the device, as a wake from deep sleep does.
    /// At a critical battery the board sleeps for real.
    fn sleep(&mut self, clock: Option<ClockFrame>) {
        if self.state.critical() {
            log::warn!("remote: the battery is low, sleeping for real");
            self.inner.sleep(clock);
            return;
        }
        log::info!("remote: asleep, the radio stays on");
        self.state.asleep = true;
        self.state.queue.clear();
        // The board's own sleep makes sure the light is off; so does the emulated one.
        let off = Light { brightness: 0, ..self.state.light };
        self.state.light = off;
        self.inner.light(off);
    }

    /// The board's own input first, then input from the network.
    fn next_event(&mut self) -> Option<InputEvent> {
        self.state.now_ms = self.inner.now_ms();
        if let Some(event) = self.inner.next_event() {
            // Someone at the device opens the gate of the API again after wrong codes.
            if event == InputEvent::Press(Button::Power)
                && let Some(server) = &mut self.server
            {
                server.reset_gate();
            }
            if self.state.asleep {
                if event == InputEvent::LongPress(Button::Power) {
                    self.restart_now();
                }
                return None;
            }
            self.state.idle = false;
            return Some(event);
        }
        if self.state.asleep {
            return None;
        }
        self.state.queue.pop_front()
    }

    fn input_waiting(&mut self) -> bool {
        self.inner.input_waiting() || (!self.state.asleep && !self.state.queue.is_empty())
    }

    /// Nothing waits: once the input from the network is all taken, the application is idle.
    fn rest(&mut self) {
        if self.state.queue.is_empty() {
            self.state.idle = true;
        }
        self.state.rested = true;
        self.poll();
        self.inner.rest();
    }

    fn power(&mut self, clock_shown: bool) -> Power {
        let power = self.inner.power(clock_shown);
        self.state.power = power;
        power
    }

    fn local_time(&mut self, seconds: i64) {
        self.inner.local_time(seconds);
    }

    fn screen(&mut self, name: &'static str) {
        self.inner.screen(name);
    }

    /// The link stays up while the board's radio does what the application asks: the services
    /// on it start and stop as usual.
    fn radio_demand(&mut self, _: bool, app: &Shell) {
        self.inner.radio_demand(true, app);
    }

    /// Requests that would leave the link held are answered here: joining that network or its
    /// hotspot succeeds at once, any other fails, and a scan gives the networks heard at start.
    /// `Stop` goes to the board, which keeps the link and stops the services.
    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
        let Some(link) = &self.state.link else {
            return self.inner.radio(request, app);
        };
        match request {
            NetRequest::Connect { ssid, .. } => {
                Some(if link.kind == LinkKind::Station && ssid == link.ssid.as_bytes() {
                    NetEvent::Connected { ip: link.ip.clone() }
                } else {
                    NetEvent::Failed
                })
            }
            NetRequest::StartHotspot => Some(if link.kind == LinkKind::Hotspot {
                NetEvent::HotspotStarted { ssid: link.ssid.clone(), ip: link.ip.clone() }
            } else {
                NetEvent::HotspotFailed
            }),
            NetRequest::Scan => Some(NetEvent::ScanDone(link.heard.clone())),
            NetRequest::Stop => self.inner.radio(NetRequest::Stop, app),
        }
    }

    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent> {
        self.inner.radio_news(app)
    }

    fn serve(&mut self, app: &mut Shell) {
        self.inner.serve(app);
        self.poll();
    }

    fn ota(&mut self, request: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        let Self { inner, state, .. } = self;
        inner.ota(request, &mut |screen, done, total| progress(&mut Mirrored { screen, state }, done, total))
    }

    fn restart(&mut self) {
        self.restart_now();
    }

    fn pass(&mut self) {
        self.inner.pass();
        self.poll();
    }

    fn keeps_awake(&self) -> bool {
        true
    }
}
