//! The remote image (feature `remote`, docs/REMOTE.md): after the update at start, the link it
//! holds for its whole life, `remote.txt`, the server of the API on port 8080 and its mDNS
//! name, then the reader wrapped by `paperust_remote::Remote` or the loop of display mode. The
//! same for both boards; the C3 image has display mode only.

use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use esp_idf_svc::sys;
use paperust_app::wifi::WifiStore;
use paperust_app::{NetEvent, Shell, secrets};
use paperust_epd::FrameRef;
use paperust_gfx::{Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_hal::storage::{StdStorage, Storage};
use paperust_net::mdns::ServiceInfo;
use paperust_platform::firmware::ImageRules;
use paperust_platform::{Board, InputEvent};
use paperust_remote::config::{self, Config, ConfigFile, Hotspot};
use paperust_remote::display::draw_status;
use paperust_remote::{Display, Facts, Heap, Link, LinkKind, Mode, PlaneStore, REMOTE_PORT, Remote, Server, State};
use paperust_runtime::{Host, Runtime};

use crate::{SD_ROOT, app_desc, net, update};

/// A round of the saved networks that joined none is tried again after this long.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// In remote mode the status screen stays this long, or until a button, before the reader.
const STATUS_WAIT: Duration = Duration::from_secs(5);
/// In remote mode, rounds without a network before the reader starts without the API.
const MAX_ROUNDS: u32 = 12;
/// After a button that interrupted the bring-up, its release is waited for this long, so that
/// the reader does not get half a press.
const RELEASE_WAIT: Duration = Duration::from_millis(1500);

/// A board the remote image runs on.
pub trait RemoteBoard: Host {
    /// The radio driver of the board, which the image creates after the update at start.
    fn radio_slot(&mut self) -> &mut Option<net::Radio>;
    /// The image showed its first screen: it is confirmed a while later.
    fn first_screen(&self);
}

/// What differs between the boards, besides what the board's memory profile sets (the mirror,
/// and the requests of the API that may wait at once).
pub struct Options {
    pub board: Board,
    /// The `project_name` of the image.
    pub image: &'static str,
    /// False on the C3: display mode only (docs/REMOTE.md, section 10, decision 3).
    pub remote_mode: bool,
    /// Where display mode keeps a grayscale frame.
    pub planes: Box<dyn PlaneStore>,
    pub card_mounted: bool,
}

/// Free memory for `/api/status`: internal RAM and PSRAM (none on the C3).
fn heap() -> Heap {
    const INTERNAL: u32 = sys::MALLOC_CAP_INTERNAL | sys::MALLOC_CAP_8BIT;
    // SAFETY: plain queries of allocator statistics.
    unsafe {
        Heap {
            free: sys::heap_caps_get_free_size(INTERNAL) as u32,
            largest: sys::heap_caps_get_largest_free_block(INTERNAL) as u32,
            psram_free: sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM) as u32,
        }
    }
}

fn data_root() -> PathBuf {
    Path::new(SD_ROOT).join(paperust_app::DATA_DIR)
}

/// Runs the remote image: the update at start from `force_update.bin` first, so that the
/// image can always be left, then the radio from `radio` (after the update, so that the two
/// never compete for memory), the link, then the mode of `remote.txt`.
pub fn run<H: RemoteBoard>(
    host: H,
    app: Shell,
    renderer: Renderer<'static>,
    rules: &ImageRules,
    options: Options,
    radio: impl FnOnce() -> Option<net::Radio>,
) -> ! {
    let Options { board, image, remote_mode, planes, card_mounted } = options;
    let profile = board.profile();
    let facts = Facts {
        board,
        image: image.into(),
        version: app_desc::version!().into(),
        heap,
        remote_mode,
        address: net::held_address,
    };
    let mut state = State::new(facts, profile);
    // The code is made once the radio is on (the hardware generator is random then); the mode
    // and the hotspot are read now.
    let text = std::fs::read_to_string(data_root().join(config::FILE)).unwrap_or_default();
    let (_, wanted, hotspot) = Config::parse(&text);
    state.mode = if wanted == Mode::Remote && !remote_mode {
        log::warn!("remote: this image has display mode only");
        Mode::Display
    } else {
        wanted
    };
    log::info!("remote: {} mode, hotspot {}", state.mode.name(), hotspot.name());

    let mut runtime = Runtime::new(Remote::new(host, state), app, renderer);
    if card_mounted {
        update::forced_at_start(&mut runtime, Path::new(SD_ROOT), rules);
    }
    let (remote, app, mut renderer) = runtime.into_parts();
    let (mut host, mut state) = remote.into_parts();
    state.power = host.power(false);
    show_status(&mut host, &mut renderer, &state, "");

    let Some(mut radio) = radio() else {
        state.notice = Some("No radio".into());
        without_api(host, app, renderer, state)
    };
    let Some(link) = bring_up(&mut radio, hotspot, card_mounted, &mut host, &mut renderer, &mut state) else {
        *host.radio_slot() = Some(radio);
        without_api(host, app, renderer, state)
    };
    state.notice = None;
    let storage: Rc<dyn Storage> = Rc::new(StdStorage);
    let config = match ConfigFile::open(storage, &data_root(), &mut net::hardware_random) {
        Ok(config) => Some(config),
        Err(error) => {
            log::error!("remote: cannot keep {}: {error}", config::FILE);
            None
        }
    };
    let code = match &config {
        Some(config) => config.config().code.clone(),
        None => secrets::access_code(&mut net::hardware_random),
    };
    let name = format!("{}-{}", image.replace('_', "-"), mac_suffix(radio.mac()));
    radio.hold_link(state.mode == Mode::Display, service(&name, board, state.mode));
    *host.radio_slot() = Some(radio);
    let server = serve(&link, &name, &code, profile.limits().remote_parked);
    log::info!(
        "remote: http://{}:{REMOTE_PORT}/ and http://{name}.local:{REMOTE_PORT}/ on {:?} {}",
        link.ip,
        link.kind,
        link.ssid
    );
    state.link = Some(link);
    state.config = config;

    match state.mode {
        Mode::Remote => {
            show_status(&mut host, &mut renderer, &state, &code);
            let shown = Instant::now();
            while shown.elapsed() < STATUS_WAIT && host.next_event().is_none() {
                host.rest();
            }
            let mut remote = Remote::new(host, state);
            if let Some(server) = server {
                remote = remote.with_server(server);
            }
            let mut runtime = Runtime::new(remote, app, renderer);
            runtime.start();
            runtime.host().inner().first_screen();
            runtime.run()
        }
        Mode::Display => {
            // Display mode draws with its own renderer.
            drop((app, renderer));
            let mut display = Display::new(host, state, planes).with_random(Box::new(net::hardware_random));
            if let Some(server) = server {
                display = display.with_server(server);
            }
            display.start();
            display.host().first_screen();
            loop {
                display.pass();
            }
        }
    }
}

/// The reader without the API, its radio as on the normal image: no radio, or no network and
/// a button pressed (or too many rounds) in remote mode. Settings can install another image.
fn without_api<H: RemoteBoard>(host: H, app: Shell, renderer: Renderer<'static>, state: State) -> ! {
    log::error!("remote: {}; the reader runs without the API", state.notice.as_deref().unwrap_or("no network"));
    let mut runtime = Runtime::new(Remote::new(host, state), app, renderer);
    runtime.start();
    runtime.host().inner().first_screen();
    runtime.run()
}

fn show_status<H: Host>(host: &mut H, renderer: &mut Renderer<'static>, state: &State, code: &str) {
    draw_status(renderer, state, code, REMOTE_PORT);
    let frame = FrameRef::Mono(renderer.framebuffer().as_bytes());
    if let Err(error) = host.show(frame, RefreshMode::Full, Orientation::Portrait) {
        log::error!("remote: status screen: {error}");
    }
}

/// Whether a button was pressed; its release, if it comes soon, is taken too.
fn button<H: Host>(host: &mut H) -> bool {
    let Some(event) = host.next_event() else { return false };
    log::info!("remote: {event:?} during the bring-up");
    let pressed = Instant::now();
    while !matches!(event, InputEvent::Release { .. }) && pressed.elapsed() < RELEASE_WAIT {
        if let Some(InputEvent::Release { .. }) = host.next_event() {
            break;
        }
        host.rest();
    }
    true
}

/// The link of the image (docs/REMOTE.md, 3.1): the first saved network heard that joins, in
/// the order the user set (with `hotspot=never` then the others too, for hidden networks); else
/// the hotspot, unless `hotspot` is `never`; tried again every [`RETRY_AFTER`]. Meanwhile a
/// button gives up in remote mode (`None`: the reader starts without the API, as after
/// [`MAX_ROUNDS`] rounds), and shows the status screen with the reason in display mode.
fn bring_up<H: Host>(
    radio: &mut net::Radio,
    hotspot: Hotspot,
    card: bool,
    host: &mut H,
    renderer: &mut Renderer<'static>,
    state: &mut State,
) -> Option<Link> {
    let data = data_root();
    let storage: Rc<dyn Storage> = Rc::new(StdStorage);
    let mut store = WifiStore::new(storage.clone(), &data);
    store.load();
    let mut pressed = false;
    for round in 1.. {
        let mut interrupted = || {
            pressed |= button(host);
            pressed
        };
        let heard = radio.scan_now(&mut interrupted);
        let mut reason = match (card, store.credentials().is_empty()) {
            (false, _) => "no card, so no saved networks",
            (true, true) => "no saved networks",
            (true, false) => "no saved network joined",
        };
        if hotspot != Hotspot::Always {
            let (near, far): (Vec<_>, Vec<_>) =
                store.credentials().iter().partition(|saved| heard.iter().any(|one| one.ssid == saved.ssid));
            // Without the hotspot to fall back on, hidden networks are worth the wait.
            let tried = if hotspot == Hotspot::Never { [near, far].concat() } else { near };
            for network in tried {
                if interrupted() {
                    break;
                }
                let ssid = String::from_utf8_lossy(&network.ssid).into_owned();
                log::info!("remote: joining {ssid}");
                if let Some(ip) = radio.connect_now(&network.ssid, &network.password, &mut interrupted) {
                    return Some(Link { kind: LinkKind::Station, ssid, ip: ip.to_string(), heard, password: None });
                }
            }
        }
        if hotspot != Hotspot::Never && !interrupted() {
            let stored = secrets::load_hotspot_password(&*storage, &data);
            let mut made = None;
            let make = || {
                // Without a card the password lives for this start only (two access codes, 16
                // characters of 32); the screen shows it.
                let password =
                    secrets::hotspot_password(&*storage, &data, &mut net::hardware_random).unwrap_or_else(|_| {
                        let mut random = net::hardware_random;
                        format!("{}{}", secrets::access_code(&mut random), secrets::access_code(&mut random))
                    });
                made = Some(password.clone());
                Some(password)
            };
            match radio.start_hotspot(stored.clone(), make) {
                NetEvent::HotspotStarted { ssid, ip } => {
                    return Some(Link { kind: LinkKind::Hotspot, ssid, ip, heard, password: stored.or(made) });
                }
                event => {
                    log::error!("remote: hotspot: {event:?}");
                    reason = "the hotspot did not start";
                }
            }
        }
        let never = if hotspot == Hotspot::Never { ", hotspot=never" } else { "" };
        state.notice = Some(format!("No network yet: {reason}{never} (try {round})"));
        log::warn!("remote: {}", state.notice.as_deref().unwrap_or_default());
        let waited = Instant::now();
        while !pressed && waited.elapsed() < RETRY_AFTER {
            pressed = button(host);
            std::thread::sleep(Duration::from_millis(50));
        }
        if state.mode == Mode::Remote && (pressed || round >= MAX_ROUNDS) {
            return None;
        }
        if pressed {
            pressed = false;
            show_status(host, renderer, state, "");
        }
    }
    None
}

/// The last two bytes of the MAC address in hex, so that two devices get two names.
fn mac_suffix(mac: Option<[u8; 6]>) -> String {
    mac.map_or_else(|| "0000".into(), |mac| format!("{:02x}{:02x}", mac[4], mac[5]))
}

/// The mDNS advertisement of the API: `_http._tcp` on port 8080 as `<name>.local`.
fn service(name: &str, board: Board, mode: Mode) -> ServiceInfo {
    ServiceInfo {
        instance: name.into(),
        service: "_http._tcp".into(),
        subtypes: Vec::new(),
        host: name.into(),
        // Set when the advertisement starts.
        ip: Ipv4Addr::UNSPECIFIED,
        netmask: Ipv4Addr::UNSPECIFIED,
        port: REMOTE_PORT,
        txt: vec![format!("board={}", board.firmware_tag()), format!("mode={}", mode.name()), "path=/".into()],
    }
}

/// The server of the API on port 8080, for requests addressed to the IP or the mDNS name.
fn serve(link: &Link, name: &str, code: &str, max_parked: usize) -> Option<Server> {
    let hosts = [link.ip.clone(), format!("{name}.local")]
        .into_iter()
        .flat_map(|host| [format!("{host}:{REMOTE_PORT}"), host])
        .collect();
    let server = TcpListener::bind((Ipv4Addr::UNSPECIFIED, REMOTE_PORT))
        .and_then(|listener| Server::new(listener, code, hosts, max_parked));
    match server {
        Ok(server) => Some(server),
        Err(error) => {
            log::error!("remote: cannot listen on port {REMOTE_PORT}: {error}");
            None
        }
    }
}
