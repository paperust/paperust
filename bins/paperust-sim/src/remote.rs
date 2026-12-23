//! The remote image on the PC (`--remote PORT`): the simulated board wrapped as on the device,
//! on real time, with the remote API on 127.0.0.1. A test or a browser drives it as it would
//! drive a device; restarts build the image anew and keep the server, so clients keep the
//! address.

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use paperust_app::ScannedNetwork;
use paperust_hal::storage::StdStorage;
use paperust_platform::{Board, Profile};
use paperust_remote::config::{ConfigFile, Hotspot};
use paperust_remote::{Display, Facts, Heap, Link, LinkKind, MemoryPlanes, Mode, Remote, Server, State};
use paperust_runtime::Runtime;

use crate::device::{SimBoard, footer, parts};

/// How long the loop waits when it rested: the panel of the device is not faster.
const REST: Duration = Duration::from_millis(10);
/// Requests that may wait at once: a page and a few scripts. More than the board's limit
/// (`Limits::remote_parked`): the PC has the memory, and tests drive it harder.
const MAX_PARKED: usize = 8;

/// What `--remote` is given.
pub struct Options<'a> {
    pub board: Board,
    pub sd: &'a Path,
    pub port: u16,
    /// The mode of the first start instead of the one in `remote.txt`.
    pub mode: Option<Mode>,
    /// The access code instead of the one in `remote.txt`.
    pub code: Option<String>,
}

fn facts(board: Board) -> Facts {
    Facts {
        board,
        image: "paperust-sim".into(),
        version: concat!(env!("CARGO_PKG_VERSION"), "+remote").into(),
        heap: Heap::default,
        remote_mode: true,
        // The loopback address never changes.
        address: || None,
    }
}

/// The link the image holds: the network "Home" of the simulated radio, or its hotspot.
fn link(hotspot: Hotspot) -> Link {
    let heard = vec![
        ScannedNetwork { ssid: b"Paperust Cafe".to_vec(), rssi: -55, secured: false },
        ScannedNetwork { ssid: b"Home".to_vec(), rssi: -40, secured: true },
        ScannedNetwork { ssid: b"Neighbour".to_vec(), rssi: -92, secured: true },
    ];
    match hotspot {
        Hotspot::Always => Link {
            kind: LinkKind::Hotspot,
            ssid: paperust_app::HOTSPOT_SSID.into(),
            ip: "127.0.0.1".into(),
            heard,
            password: None,
        },
        Hotspot::Auto | Hotspot::Never => {
            Link { kind: LinkKind::Station, ssid: "Home".into(), ip: "127.0.0.1".into(), heard, password: None }
        }
    }
}

/// Runs the remote image until the process is stopped.
pub fn run(options: &Options) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))
        .map_err(|error| format!("cannot listen on port {}: {error}", options.port))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let data = options.sd.join(paperust_app::DATA_DIR);
    let open = || {
        ConfigFile::open(Arc::new(StdStorage), &data, &mut paperust_hal::SystemRng)
            .map_err(|error| format!("cannot open remote.txt in {}: {error}", data.display()))
    };
    let config = open()?;
    let code = options.code.clone().unwrap_or_else(|| config.config().code.clone());
    let hosts = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let mut server =
        Some(Server::new(listener, &code, hosts, MAX_PARKED).map_err(|error| format!("cannot serve: {error}"))?);
    let mut mode = options.mode.unwrap_or(config.config().mode);
    println!("remote: http://127.0.0.1:{port}/ (access code {code}, {} mode)", mode.name());

    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u64;
    loop {
        let config = open()?;
        // Display mode mirrors as the board's profile, as the C3 does; remote mode always as
        // `Full`, as on the X4 Pro, the only device that runs it.
        let profile = match mode {
            Mode::Display => options.board.profile(),
            Mode::Remote => Profile::Full,
        };
        let mut state = State::new(facts(options.board), profile);
        state.link = Some(link(config.config().hotspot));
        state.config = Some(config);
        let (mut board, app, renderer) =
            parts(options.board, options.sd, now(), options.board.profile() == Profile::Full, footer(options.board));
        board.set_now(now());
        board.set_remote_image();
        server = match mode {
            Mode::Remote => run_remote(board, app, renderer, state, server, now),
            Mode::Display => run_display(board, state, server, now),
        };
        // A restart reads the mode of the next start.
        mode = open()?.config().mode;
        println!("remote: restarted in {} mode", mode.name());
    }
}

/// The reader on the wrapped board, until it restarts; the server back.
fn run_remote(
    board: SimBoard,
    app: paperust_app::Shell,
    renderer: paperust_gfx::Renderer<'static>,
    state: State,
    server: Option<Server>,
    now: impl Fn() -> u64,
) -> Option<Server> {
    let mut remote = Remote::new(board, state);
    if let Some(server) = server {
        remote = remote.with_server(server);
    }
    let mut runtime = Runtime::new(remote, app, renderer);
    runtime.start();
    while !runtime.host().restarting() {
        runtime.host_mut().inner_mut().set_now(now());
        runtime.pass();
        if runtime.host_mut().take_rested() {
            std::thread::sleep(REST);
        }
    }
    runtime.host_mut().take_server()
}

/// Display mode on the board, until it restarts; the server back.
fn run_display(mut board: SimBoard, state: State, server: Option<Server>, now: impl Fn() -> u64) -> Option<Server> {
    board.set_now(now());
    let mut display = Display::new(board, state, Box::new(MemoryPlanes::default()));
    if let Some(server) = server {
        display = display.with_server(server);
    }
    display.start();
    while !display.restarting() {
        display.host_mut().set_now(now());
        display.pass();
        std::thread::sleep(REST);
    }
    display.take_server()
}
