//! Display mode: no reader, the device shows the frames a client sends (`POST /api/display`).
//!
//! [`Display`] is a loop of its own over the board's [`Host`], without the application, so that
//! on the ESP32-C3 the memory of a book is free: one framebuffer receives a mono frame as it
//! arrives, and the three planes of a grayscale frame wait in a [`PlaneStore`] (memory on the
//! X4 Pro, a file on the card of the C3) until the panel asks for each.
//!
//! Buttons: Power shows the status screen (the address, the code, the link); holding Power
//! starts the reader (remote mode, after a restart); holding Up on the status screen makes a new
//! access code. Every button is also told to clients (`GET /api/events`).

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::time::Duration;

use paperust_app::Light;
use paperust_app::secrets::Random;
use paperust_builtin_fonts as builtin;
use paperust_epd::FrameRef;
use paperust_epd::gray::{Plane, PlaneSource};
use paperust_fonts::Style;
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_net::http::{Method, Request, Response, UploadSink};
use paperust_platform::{Button, Color, Framebuffer, InputEvent, Profile};
use paperust_runtime::{Host, Screen};

use crate::api::{self, json, method_not_allowed};
use crate::remote::{Pending, State};
use crate::rle;
use crate::server::{Api, Server};
use crate::{LinkKind, Mode, page};

/// Button events kept for `GET /api/events`.
const EVENTS_KEPT: usize = 64;
/// How long the status screen stays before the frame comes back, on [`Profile::Full`].
pub const STATUS_MS: u64 = 10_000;

/// Where the planes of a grayscale frame wait for the panel. A frame being received goes to a
/// slot of its own and replaces the one shown only once it is complete and checked
/// ([`PlaneStore::commit`]), so that a broken or refused upload leaves the frame shown intact
/// for the status screen to come back to.
pub trait PlaneStore {
    /// A new frame of planes of `plane_len` bytes begins, in the spare slot.
    fn begin(&mut self, plane_len: usize) -> io::Result<()>;
    /// The next bytes of the planes, one after the other.
    fn write(&mut self, data: &[u8]) -> io::Result<()>;
    /// The frame received since [`PlaneStore::begin`] becomes the one read.
    fn commit(&mut self) -> io::Result<()>;
    /// Plane `index` (0 black and white, 1 and 2 the least and most significant gray) of the
    /// committed frame into `out`.
    fn read(&mut self, index: usize, out: &mut [u8]) -> io::Result<()>;
}

/// The planes in memory: the frame shown and the one being received.
#[derive(Debug, Default)]
pub struct MemoryPlanes {
    shown: Vec<u8>,
    receiving: Vec<u8>,
    plane_len: usize,
    receiving_plane_len: usize,
}

impl PlaneStore for MemoryPlanes {
    fn begin(&mut self, plane_len: usize) -> io::Result<()> {
        self.receiving.clear();
        self.receiving_plane_len = plane_len;
        Ok(())
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.receiving.extend_from_slice(data);
        Ok(())
    }

    fn commit(&mut self) -> io::Result<()> {
        std::mem::swap(&mut self.shown, &mut self.receiving);
        self.plane_len = self.receiving_plane_len;
        self.receiving.clear();
        Ok(())
    }

    fn read(&mut self, index: usize, out: &mut [u8]) -> io::Result<()> {
        let start = index * self.plane_len;
        let plane = self.shown.get(start..start + out.len()).ok_or(io::ErrorKind::UnexpectedEof)?;
        out.copy_from_slice(plane);
        Ok(())
    }
}

/// The planes in two files on the card of the ESP32-C3, `PATH.0` and `PATH.1`, taking turns:
/// one holds the frame shown, the other receives the next. No rename, which FAT does not do
/// over an existing file.
#[derive(Debug)]
pub struct CardPlanes {
    paths: [PathBuf; 2],
    files: [Option<File>; 2],
    /// The slot of the frame shown.
    shown: Option<usize>,
    receiving: usize,
    plane_len: usize,
    receiving_plane_len: usize,
}

impl CardPlanes {
    pub fn new(path: PathBuf) -> Self {
        let slot = |index: usize| {
            let mut name = path.clone().into_os_string();
            name.push(format!(".{index}"));
            PathBuf::from(name)
        };
        Self {
            paths: [slot(0), slot(1)],
            files: [None, None],
            shown: None,
            receiving: 0,
            plane_len: 0,
            receiving_plane_len: 0,
        }
    }

    /// The files of the two slots.
    pub fn paths(&self) -> &[PathBuf; 2] {
        &self.paths
    }
}

impl PlaneStore for CardPlanes {
    fn begin(&mut self, plane_len: usize) -> io::Result<()> {
        self.receiving = self.shown.map_or(0, |shown| 1 - shown);
        let path = &self.paths[self.receiving];
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // The slot's file from two frames back is closed first: FAT refuses to open a file for
        // writing while it is open (`CONFIG_FATFS_FS_LOCK`).
        self.files[self.receiving] = None;
        self.files[self.receiving] =
            Some(File::options().read(true).write(true).create(true).truncate(true).open(path)?);
        self.receiving_plane_len = plane_len;
        Ok(())
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.files[self.receiving].as_mut().ok_or(io::ErrorKind::NotFound)?.write_all(data)
    }

    fn commit(&mut self) -> io::Result<()> {
        self.files[self.receiving].as_mut().ok_or(io::ErrorKind::NotFound)?.flush()?;
        self.shown = Some(self.receiving);
        self.plane_len = self.receiving_plane_len;
        Ok(())
    }

    fn read(&mut self, index: usize, out: &mut [u8]) -> io::Result<()> {
        let shown = self.shown.ok_or(io::ErrorKind::NotFound)?;
        let file = self.files[shown].as_mut().ok_or(io::ErrorKind::NotFound)?;
        file.seek(SeekFrom::Start((index * self.plane_len) as u64))?;
        file.read_exact(out)
    }
}

/// The frame being received.
#[derive(Debug, Default)]
struct Upload {
    /// Bytes the frame has: one plane, or three.
    expected: usize,
    received: usize,
    gray: bool,
    /// PackBits, decoded as it arrives.
    decoder: Option<rle::Decoder>,
    error: Option<(u16, String)>,
    complete: bool,
    started: bool,
}

/// What the loop of display mode holds besides the board and the server.
struct Core {
    state: State,
    renderer: Renderer<'static>,
    planes: Box<dyn PlaneStore>,
    upload: Upload,
    /// The button events, numbered from 0.
    events: VecDeque<InputEvent>,
    events_seen: u64,
    /// The status screen is up, since then.
    status_since: Option<u64>,
    /// The last frame shown from a client, to come back after the status screen (X4 Pro).
    last: Option<Shown>,
    /// The port of the API, for the status screen.
    port: u16,
    random: Random,
}

#[derive(Debug, Clone)]
struct Shown {
    /// The mono frame; `None` for a grayscale one, whose planes are in the store.
    mono: Option<Vec<u8>>,
    orientation: Orientation,
}

/// The loop of display mode over a board.
pub struct Display<H> {
    host: H,
    core: Core,
    server: Option<Server>,
}

impl<H: Host> Display<H> {
    /// Display mode on `host`; grayscale planes wait in `planes`.
    pub fn new(host: H, mut state: State, planes: Box<dyn PlaneStore>) -> Self {
        state.mode = Mode::Display;
        let (width, height) = state.panel();
        let mut renderer = Renderer::new(Framebuffer::new(width, height));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let core = Core {
            state,
            renderer,
            planes,
            upload: Upload::default(),
            events: VecDeque::new(),
            events_seen: 0,
            status_since: None,
            last: None,
            port: crate::REMOTE_PORT,
            random: Box::new(paperust_app::secrets::system_random),
        };
        Self { host, core, server: None }
    }

    /// Serves the remote API on `server`.
    pub fn with_server(mut self, mut server: Server) -> Self {
        self.core.port = server.port().unwrap_or(crate::REMOTE_PORT);
        // A frame of three planes in PackBits at its worst (one byte more in 128), with the
        // headers and the form around it.
        let planes = 3 * self.core.plane_len() as u64;
        server.set_read_cap(planes + planes.div_ceil(128) + crate::server::READ_CAP);
        self.server = Some(server);
        self
    }

    /// Random bytes for a new access code: the hardware generator on the device.
    pub fn with_random(mut self, random: Random) -> Self {
        self.core.random = random;
        self
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    pub fn state(&self) -> &State {
        &self.core.state
    }

    pub fn state_mut(&mut self) -> &mut State {
        &mut self.core.state
    }

    pub fn server(&self) -> Option<&Server> {
        self.server.as_ref()
    }

    /// The server back, for a new start of the image on the PC: clients keep its address.
    pub fn take_server(&mut self) -> Option<Server> {
        self.server.take()
    }

    /// Whether the device restarted (on the PC, where [`Host::restart`] returns).
    pub fn restarting(&self) -> bool {
        self.core.state.restarting
    }

    /// The first screen: the status screen.
    pub fn start(&mut self) {
        self.core.state.now_ms = self.host.now_ms();
        self.host.light(Light { brightness: 0, warmth: 0, smooth: false });
        self.core.state.power = self.host.power(false);
        let code = self.server.as_ref().map(|server| server.code().to_string()).unwrap_or_default();
        self.core.show_status(&mut self.host, &code);
    }

    /// The loop of the firmware: [`Display::pass`] for ever.
    pub fn run(mut self) -> ! {
        self.start();
        loop {
            self.pass();
        }
    }

    /// One pass: the board's work, the battery, the buttons, the clients, then a rest.
    pub fn pass(&mut self) {
        self.host.pass();
        self.core.state.now_ms = self.host.now_ms();
        self.core.state.power = self.host.power(false);
        if self.core.state.critical() {
            log::warn!("display: the battery is low, sleeping");
            self.host.sleep(None);
            return;
        }
        while let Some(event) = self.host.next_event() {
            self.button(event);
        }
        // The frame comes back after the status screen.
        if let Some(since) = self.core.status_since
            && self.core.state.mirror.profile() == Profile::Full
            && self.core.state.now_ms >= since + STATUS_MS
            && self.core.last.is_some()
        {
            self.core.show_last(&mut self.host);
        }
        self.poll();
        self.host.rest();
    }

    /// Answers the clients of the API, then carries out what they asked for.
    pub fn poll(&mut self) {
        self.core.state.follow_address(self.server.as_mut());
        if let Some(server) = &mut self.server {
            server.poll(&mut DisplayApi { core: &mut self.core, screen: &mut self.host });
        }
        if let Some(Pending::Restart) = self.core.state.pending.take() {
            self.restart_now();
        }
    }

    fn restart_now(&mut self) {
        log::info!("display: restart");
        if let Some(server) = &mut self.server {
            server.drop_parked();
        }
        self.core.state.restarting = true;
        self.host.restart();
    }

    fn button(&mut self, event: InputEvent) {
        log::info!("display: {event:?}");
        self.core.events.push_back(event);
        self.core.events_seen += 1;
        if self.core.events.len() > EVENTS_KEPT {
            self.core.events.pop_front();
        }
        let code =
            |server: &Option<Server>| server.as_ref().map(|server| server.code().to_string()).unwrap_or_default();
        match event {
            InputEvent::Press(Button::Power) => {
                if let Some(server) = &mut self.server {
                    server.reset_gate();
                }
            }
            InputEvent::Release { button: Button::Power, long: false } => {
                let code = code(&self.server);
                self.core.show_status(&mut self.host, &code);
            }
            InputEvent::LongPress(Button::Power) if !self.core.state.facts.remote_mode => {
                log::info!("display: this image has display mode only");
                let code = code(&self.server);
                self.core.show_status(&mut self.host, &code);
            }
            InputEvent::LongPress(Button::Power) => {
                // The reader, from the next start on.
                let switched = self.core.state.config.as_mut().map(|config| config.set_mode(Mode::Remote));
                match switched {
                    Some(Err(error)) => log::error!("display: cannot write the configuration: {error}"),
                    _ => self.restart_now(),
                }
            }
            InputEvent::LongPress(Button::Up) if self.core.status_since.is_some() => {
                let Core { state, random, .. } = &mut self.core;
                let made = state.config.as_mut().map(|config| config.new_code(random.as_mut()));
                match made {
                    Some(Ok(code)) => {
                        if let Some(server) = &mut self.server {
                            server.set_code(&code);
                        }
                        log::info!("display: a new access code");
                        self.core.show_status(&mut self.host, &code);
                    }
                    Some(Err(error)) => log::error!("display: cannot keep a new code: {error}"),
                    None => {}
                }
            }
            _ => {}
        }
    }
}

impl Core {
    fn show(&mut self, screen: &mut dyn Screen, frame: FrameRef<'_>, refresh: RefreshMode, orientation: Orientation) {
        let (panel, now) = (self.state.panel(), self.state.now_ms);
        if let Err(error) = self.state.mirror.show(screen, panel, frame, refresh, orientation, now) {
            log::error!("display: refresh failed: {error}");
        }
    }

    /// Draws and shows the status screen.
    fn show_status(&mut self, screen: &mut dyn Screen, code: &str) {
        draw_status(&mut self.renderer, &self.state, code, self.port);
        let bytes = self.renderer.framebuffer().as_bytes().to_vec();
        self.show(screen, FrameRef::Mono(&bytes), RefreshMode::Full, Orientation::Portrait);
        self.status_since = Some(self.state.now_ms);
    }

    /// Shows the last frame from a client again, after the status screen.
    fn show_last(&mut self, screen: &mut dyn Screen) {
        self.status_since = None;
        let Some(last) = self.last.clone() else { return };
        match last.mono {
            Some(bytes) => {
                self.renderer.framebuffer_mut().as_bytes_mut().copy_from_slice(&bytes);
                self.show(screen, FrameRef::Mono(&bytes), RefreshMode::Full, last.orientation);
            }
            None => self.show_gray(screen, RefreshMode::Full, last.orientation),
        }
    }

    /// Shows the grayscale frame whose planes are in the store.
    fn show_gray(&mut self, screen: &mut dyn Screen, refresh: RefreshMode, orientation: Orientation) {
        let (panel, now) = (self.state.panel(), self.state.now_ms);
        let mut source = StoredPlanes { store: self.planes.as_mut(), renderer: &mut self.renderer };
        let frame = FrameRef::Gray4 { planes: &mut source, pictures: false };
        if let Err(error) = self.state.mirror.show(screen, panel, frame, refresh, orientation, now) {
            log::error!("display: refresh failed: {error}");
        }
    }

    fn plane_len(&self) -> usize {
        self.renderer.framebuffer().as_bytes().len()
    }

    /// Takes the next bytes of the frame, decoded.
    fn receive(&mut self, data: &[u8]) {
        let Core { upload, renderer, planes, .. } = self;
        if upload.error.is_some() || !upload.started {
            return;
        }
        let mut place = |bytes: &[u8]| -> bool {
            if upload.received + bytes.len() > upload.expected {
                upload.error = Some((413, format!("The frame is larger than {} bytes", upload.expected)));
                return false;
            }
            let placed = if upload.gray {
                planes.write(bytes)
            } else {
                let at = upload.received;
                renderer.framebuffer_mut().as_bytes_mut()[at..at + bytes.len()].copy_from_slice(bytes);
                Ok(())
            };
            if let Err(error) = placed {
                upload.error = Some((500, format!("Cannot keep the planes: {error}")));
                return false;
            }
            upload.received += bytes.len();
            true
        };
        match &mut upload.decoder {
            Some(decoder) => {
                decoder.feed(data, &mut place);
            }
            None => {
                place(data);
            }
        }
    }
}

/// The planes of the store, read into the framebuffer as the panel asks for each.
struct StoredPlanes<'a> {
    store: &'a mut dyn PlaneStore,
    renderer: &'a mut Renderer<'static>,
}

impl PlaneSource for StoredPlanes<'_> {
    fn plane(&mut self, plane: Plane) -> &[u8] {
        let index = match plane {
            Plane::Bw | Plane::BwWithoutImages => 0,
            Plane::GrayLsb => 1,
            Plane::GrayMsb => 2,
        };
        let out = self.renderer.framebuffer_mut().as_bytes_mut();
        if let Err(error) = self.store.read(index, out) {
            log::error!("display: cannot read plane {index}: {error}");
            out.fill(0xFF);
        }
        self.renderer.framebuffer().as_bytes()
    }
}

/// The status screen: what a client needs to connect, and the buttons. Without a `code` yet
/// (the link still comes up), the line of the code is left out.
pub fn draw_status(renderer: &mut Renderer<'static>, state: &State, code: &str, port: u16) {
    let mut renderer = renderer.canvas(Orientation::Portrait);
    renderer.clear_screen(Color::White);
    let margin = 24;
    let line = renderer.line_height(builtin::UI);
    let small = renderer.line_height(builtin::SMALL);
    let mut y = margin;
    let title = match state.mode {
        Mode::Display => "Paperust remote display",
        Mode::Remote => "Paperust remote",
    };
    renderer.draw_text(builtin::UI, margin, y, title, true, Style::Bold);
    y += line + 6;
    renderer.fill_rect(margin, y, renderer.screen_width() - 2 * margin, 1, Color::Black);
    y += line;
    let mut lines: Vec<(String, bool)> = Vec::new();
    match &state.link {
        Some(link) => {
            lines.push((format!("Open http://{}:{port}/", link.ip), true));
            lines.push((
                match link.kind {
                    LinkKind::Station => format!("Network: {}", link.ssid),
                    LinkKind::Hotspot => format!("Hotspot: {}", link.ssid),
                },
                false,
            ));
            if let Some(password) = &link.password {
                lines.push((format!("Hotspot password: {password}"), false));
            }
        }
        None => lines.push(("No network yet".into(), true)),
    }
    if !code.is_empty() {
        lines.push((format!("Access code: {code}"), true));
    }
    if let Some(Some(percent)) = state.power.battery {
        lines.push((format!("Battery: {percent} %"), false));
    }
    if let Some(notice) = &state.notice {
        lines.push((notice.clone(), true));
    }
    lines.push((format!("{} {}", state.facts.image, state.facts.version), false));
    for (text, bold) in lines {
        let style = if bold { Style::Bold } else { Style::Regular };
        renderer.draw_text(builtin::UI, margin, y, text, true, style);
        y += line + 8;
    }
    y += line;
    let hints: &[&str] = match state.mode {
        Mode::Remote if state.link.is_some() => &["The reader starts in a moment"],
        Mode::Remote => &["A button: the reader, without the remote API"],
        Mode::Display if state.link.is_none() => &["A button: why there is no network yet"],
        Mode::Display if state.facts.remote_mode => {
            &["Power: this screen", "Hold Power: the reader", "Hold Up here: a new access code"]
        }
        Mode::Display => &["Power: this screen", "Hold Up here: a new access code", "Display mode only on this device"],
    };
    for &hint in hints {
        renderer.draw_text(builtin::SMALL, margin, y, hint, true, Style::Regular);
        y += small + 4;
    }
}

/// The routes of display mode.
struct DisplayApi<'a> {
    core: &'a mut Core,
    screen: &'a mut dyn Screen,
}

impl UploadSink for DisplayApi<'_> {
    fn start(&mut self, request: &Request, _: &[u8]) {
        let plane_len = self.core.plane_len();
        let gray = request.arg("gray") == Some(b"1");
        let mut upload =
            Upload { expected: plane_len * if gray { 3 } else { 1 }, gray, started: true, ..Upload::default() };
        match request.arg("format").unwrap_or(b"raw") {
            b"raw" => {}
            b"rle" => upload.decoder = Some(rle::Decoder::default()),
            _ => upload.error = Some((415, "format is raw or rle".into())),
        }
        if gray
            && upload.error.is_none()
            && let Err(error) = self.core.planes.begin(plane_len)
        {
            upload.error = Some((500, format!("Cannot keep the planes: {error}")));
        }
        self.core.upload = upload;
    }

    fn write(&mut self, data: &[u8]) {
        self.core.receive(data);
    }

    fn end(&mut self) {
        self.core.upload.complete = true;
    }

    fn abort(&mut self) {
        self.core.upload.error.get_or_insert((400, "The upload broke off".into()));
    }
}

impl Api for DisplayApi<'_> {
    /// What an upload that broke off left is dropped: a request without a frame of its own must
    /// not show it.
    fn begin(&mut self, _: &Request) {
        self.core.upload = Upload::default();
    }

    fn takes_upload(&self, request: &Request) -> bool {
        request.method == Method::Post && request.path == "/api/display"
    }

    fn wait(&mut self, request: &Request) -> Option<Duration> {
        match (request.method, request.path.as_str()) {
            (Method::Get, "/api/frame") => api::frame_wait(&self.core.state, request),
            (Method::Get, "/api/events") => {
                let after = request.arg("after").and_then(|after| std::str::from_utf8(after).ok()?.parse().ok())?;
                (self.core.events_seen <= after).then(|| api::wait_of(request, Duration::from_secs(10)))
            }
            _ => None,
        }
    }

    fn handle(&mut self, request: &Request) -> Response {
        if let Some(response) = api::common(&mut self.core.state, request) {
            return response;
        }
        match (request.method, request.path.as_str()) {
            (Method::Post, "/api/display") => self.display(request),
            (Method::Get, "/api/events") => self.events(request),
            (Method::Post, "/api/input" | "/api/wake") | (Method::Get, "/api/idle") => {
                Response::text(409, "Remote mode only: POST /api/mode with mode=remote")
            }
            (_, "/api/display" | "/api/events" | "/api/input" | "/api/wake" | "/api/idle") => method_not_allowed(),
            _ => Response::text(404, "Not found"),
        }
    }

    fn page(&self, request: &Request) -> Response {
        page::response(request)
    }
}

impl DisplayApi<'_> {
    /// `POST /api/display`: shows the frame just received.
    fn display(&mut self, request: &Request) -> Response {
        let upload = std::mem::take(&mut self.core.upload);
        if !upload.started {
            return Response::text(400, "No frame: send it as the multipart file field `frame`");
        }
        if let Some((status, why)) = upload.error {
            return Response::text(status, why);
        }
        let complete = upload.complete && upload.decoder.as_ref().is_none_or(rle::Decoder::complete);
        if !complete || upload.received != upload.expected {
            return Response::text(413, format!("The frame has {} bytes, not {}", upload.received, upload.expected));
        }
        let refresh = match request.arg("refresh") {
            None => RefreshMode::Full,
            Some(name) => match api::parse_refresh(name) {
                Some(refresh) => refresh,
                None => return Response::text(400, "refresh is full, half or fast"),
            },
        };
        let orientation = match request.arg("orientation") {
            None | Some(b"portrait") => Orientation::Portrait,
            Some(b"landscape") => Orientation::LandscapeCounterClockwise,
            Some(_) => return Response::text(400, "orientation is portrait or landscape"),
        };
        let core = &mut *self.core;
        core.status_since = None;
        if upload.gray {
            if let Err(error) = core.planes.commit() {
                return Response::text(500, format!("Cannot keep the planes: {error}"));
            }
            core.show_gray(self.screen, refresh, orientation);
            core.last = Some(Shown { mono: None, orientation });
        } else {
            let bytes = core.renderer.framebuffer().as_bytes().to_vec();
            core.show(self.screen, FrameRef::Mono(&bytes), refresh, orientation);
            let keep = core.state.mirror.profile() == Profile::Full;
            core.last = Some(Shown { mono: keep.then_some(bytes), orientation });
        }
        json(200, &format!("{{\"seq\":{}}}", core.state.mirror.seq()))
    }

    /// `GET /api/events?after=N`: the button events since the `N`th.
    fn events(&self, request: &Request) -> Response {
        let core = &*self.core;
        let after =
            request.arg("after").and_then(|after| std::str::from_utf8(after).ok()?.parse().ok()).unwrap_or(0u64);
        let first = core.events_seen - core.events.len() as u64;
        let names: Vec<String> = core
            .events
            .iter()
            .enumerate()
            .filter(|(index, _)| first + *index as u64 >= after)
            .map(|(_, event)| api::quoted(&event_name(event)))
            .collect();
        json(200, &format!("{{\"next\":{},\"events\":[{}]}}", core.events_seen, names.join(",")))
    }
}

/// An input event as clients read it: `press:up`, `long:power`, `release:down`, `tap:X:Y`.
pub fn event_name(event: &InputEvent) -> String {
    let name = |button: &Button| format!("{button:?}").to_lowercase();
    match event {
        InputEvent::Press(button) => format!("press:{}", name(button)),
        InputEvent::LongPress(button) => format!("long:{}", name(button)),
        InputEvent::Repeat(button) => format!("repeat:{}", name(button)),
        InputEvent::Release { button, long } => {
            format!("release:{}{}", name(button), if *long { ":long" } else { "" })
        }
        InputEvent::Tap { x, y } => format!("tap:{x}:{y}"),
        InputEvent::Swipe { from, to } => format!("swipe:{}:{}:{}:{}", from.0, from.1, to.0, to.1),
    }
}
