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
use paperust_platform::Board;
use paperust_platform::firmware::ImageRules;
use paperust_remote::config::{self, Config, ConfigFile, Hotspot};
use paperust_remote::display::draw_status;
use paperust_remote::{
    Display, Facts, Heap, Link, LinkKind, Mode, PlaneStore, Profile, REMOTE_PORT, Remote, Server, State,
};
use paperust_runtime::{Host, Runtime};

use crate::{SD_ROOT, app_desc, net, update};

/// A round of the saved networks that joined none is tried again after this long.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// In remote mode the status screen stays this long, or until a button, before the reader.
const STATUS_WAIT: Duration = Duration::from_secs(5);

/// A board the remote image runs on.
pub trait RemoteBoard: Host {
    fn held_radio(&mut self) -> Option<&mut net::Radio>;
    /// The image showed its first screen: it is confirmed a while later.
    fn first_screen(&self);
}

/// What differs between the boards.
pub struct Options {
    pub board: Board,
    /// The `project_name` of the image.
    pub image: &'static str,
    pub profile: Profile,
    /// False on the C3: display mode only (docs/REMOTE.md, section 10, decision 3).
    pub remote_mode: bool,
    /// Requests of the API that may wait at once.
    pub max_parked: usize,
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
/// image can always be left, then the link, then the mode of `remote.txt`.
pub fn run<H: RemoteBoard>(
    host: H,
    app: Shell,
    renderer: Renderer<'static>,
    rules: &ImageRules,
    options: Options,
) -> ! {
    let Options { board, image, profile, remote_mode, max_parked, planes, card_mounted } = options;
    let facts = Facts { board, image: image.into(), version: app_desc::version!().into(), heap, remote_mode };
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

    let Some(radio) = host.held_radio() else {
        log::error!("remote: no radio; the normal image runs without the API");
        let mut runtime = Runtime::new(Remote::new(host, state), app, renderer);
        runtime.start();
        runtime.host().inner().first_screen();
        runtime.run()
    };
    let link = bring_up(radio, hotspot);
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
    let server = serve(&link, &name, &code, max_parked);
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

fn show_status<H: Host>(host: &mut H, renderer: &mut Renderer<'static>, state: &State, code: &str) {
    draw_status(renderer, state, code, REMOTE_PORT);
    let frame = FrameRef::Mono(renderer.framebuffer().as_bytes());
    if let Err(error) = host.show(frame, RefreshMode::Full, Orientation::Portrait) {
        log::error!("remote: status screen: {error}");
    }
}

/// The link of the image (docs/REMOTE.md, 3.1): the first saved network heard that joins, in
/// the order the user set; else the hotspot, unless `hotspot` is `never`; tried again until
/// one comes up.
fn bring_up(radio: &mut net::Radio, hotspot: Hotspot) -> Link {
    let data = data_root();
    let storage: Rc<dyn Storage> = Rc::new(StdStorage);
    let mut store = WifiStore::new(storage.clone(), &data);
    store.load();
    loop {
        let heard = radio.scan_now();
        if hotspot != Hotspot::Always {
            let saved = store.credentials().iter().filter(|saved| heard.iter().any(|one| one.ssid == saved.ssid));
            for network in saved {
                let ssid = String::from_utf8_lossy(&network.ssid).into_owned();
                log::info!("remote: joining {ssid}");
                if let Some(ip) = radio.connect_now(&network.ssid, &network.password) {
                    return Link { kind: LinkKind::Station, ssid, ip: ip.to_string(), heard, password: None };
                }
            }
        }
        if hotspot != Hotspot::Never {
            let stored = secrets::load_hotspot_password(&*storage, &data);
            let made = || secrets::hotspot_password(&*storage, &data, &mut net::hardware_random).ok();
            match radio.start_hotspot(stored, made) {
                NetEvent::HotspotStarted { ssid, ip } => {
                    let password = secrets::load_hotspot_password(&*storage, &data);
                    return Link { kind: LinkKind::Hotspot, ssid, ip, heard, password };
                }
                event => log::error!("remote: hotspot: {event:?}"),
            }
        }
        log::warn!("remote: no network joined; trying again");
        std::thread::sleep(RETRY_AFTER);
    }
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
