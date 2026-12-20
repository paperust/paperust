//! The web server of the reader on the PC: serves the simulated card on 127.0.0.1 only, one
//! connection at a time on a thread of its own, as the device does (with its limits). Requests from pages of other origins or
//! addressed to other names (DNS rebinding) are refused, and so are requests without the access
//! code printed at the start, as on the device. Links on the card are followed (FAT has none).
//! With `--mdns`, the reader's mDNS responder runs on the main thread beside it, as on the
//! device, on a loopback port: it advertises `paperust.local` and `_http._tcp` and answers
//! unicast queries (loopback has no multicast group).

use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::path::Path;
use std::time::{Duration, Instant};

use paperust_net::http::server::Link;
use paperust_net::mdns;
use paperust_platform::Board;
use paperust_web::{Host, Server, Status};

/// How often the waiting main thread looks at the server.
const POLL_EVERY: Duration = Duration::from_millis(50);

struct Simulator {
    started: Instant,
    /// The board whose updater checks uploaded firmware images.
    board: Board,
    /// The book the script left open: the server leaves it alone, as on the device.
    open_book: Option<String>,
}

impl Host for Simulator {
    fn status(&self) -> Status {
        Status {
            version: env!("CARGO_PKG_VERSION").into(),
            ip: Ipv4Addr::LOCALHOST.to_string(),
            access_point: false,
            rssi: 0,
            free_heap: 0,
            uptime_seconds: self.started.elapsed().as_secs(),
        }
    }

    fn open_book(&self) -> Option<String> {
        self.open_book.clone()
    }

    /// As on the device: the image must be one the update would take, signature included; on a
    /// thread of its own, as the firmware does, since the Ed25519 verification of a debug build
    /// needs more than the server thread's 16 KiB of stack.
    fn check_firmware(&self, path: &Path) -> Result<(), String> {
        let (board, path) = (self.board, path.to_path_buf());
        std::thread::spawn(move || crate::device::check_image(board, &path, false))
            .join()
            .map_err(|_| "Firmware check failed".to_string())?
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// The mDNS host label, as on the device.
const MDNS_HOST: &str = "paperust";

/// The responder of the web server on `port`, on loopback port `mdns_port`.
fn advertiser(port: u16, mdns_port: u16) -> Result<mdns::Advertiser, String> {
    let fill = |out: &mut [u8]| paperust_hal::Rng::fill(&mut paperust_hal::SystemRng, out);
    let responder =
        mdns::Responder::new(MDNS_HOST, Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0), fill, Instant::now())
            .ok_or("no mDNS name")?;
    let mut advertiser = mdns::Advertiser::new(
        responder,
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, mdns_port),
        None,
        SocketAddrV4::new(mdns::GROUP, mdns::PORT),
    )
    .map_err(|error| format!("cannot open the mDNS port {mdns_port}: {error}"))?;
    let service = mdns::Service {
        instance: "Paperust".into(),
        kind: "_http._tcp".into(),
        subtypes: Vec::new(),
        port,
        txt: vec!["path=/".into()],
    };
    advertiser.responder_mut().add(service, Instant::now());
    println!("mdns: {MDNS_HOST}.local and _http._tcp on 127.0.0.1:{}", advertiser.port());
    Ok(advertiser)
}

/// Serves `card` of `board` on `port` until the process ends, to requests with the access `code`
/// (a random one if `None`), leaving `open_book` (a web path) alone; with `mdns_port`,
/// advertised by the mDNS responder there.
pub fn run(
    board: Board,
    card: &Path,
    port: u16,
    code: Option<&str>,
    open_book: Option<String>,
    mdns_port: Option<u16>,
) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let code = code.map_or_else(
        || paperust_app::secrets::access_code(&mut paperust_hal::SystemRng),
        |code| code.to_ascii_uppercase(),
    );
    println!("web server: http://127.0.0.1:{port}/#code={code} (access code {code})");
    let mut server = Server::new(card, Simulator { started: Instant::now(), board, open_book });
    let names = ["127.0.0.1".to_string(), "localhost".to_string(), format!("{MDNS_HOST}.local")];
    server.restrict_origins(names.iter().map(|name| format!("http://{name}:{port}")).collect());
    server.restrict_hosts(names.iter().flat_map(|name| [name.clone(), format!("{name}:{port}")]).collect());
    server.require_code(&code);
    let mut link = Link::start(listener, server, paperust_web::thread_options())
        .map_err(|error| format!("cannot start the web server: {error}"))?;
    let mut advertiser = mdns_port.map(|mdns_port| advertiser(port, mdns_port)).transpose()?;
    // No recent list to update here: the news is only taken.
    while !link.ended() {
        while link.poll().is_some() {}
        if let Some(advertiser) = &mut advertiser {
            advertiser.poll(Instant::now());
        }
        std::thread::sleep(POLL_EVERY);
    }
    Err("the web server stopped".into())
}

#[cfg(test)]
mod tests {
    /// The web server and the reader are separate crates: what one writes, the other reads.
    #[test]
    fn the_web_server_puts_fonts_where_the_reader_reads_them() {
        assert_eq!(paperust_web::DATA_DIR, paperust_app::DATA_DIR);
        assert_eq!(paperust_web::FONTS_PATH, format!("/{}/{}", paperust_app::DATA_DIR, paperust_app::FONTS_DIR));
        assert_eq!(paperust_web::FONT_FILES, [paperust_app::REGULAR_FONT_FILE, paperust_app::BOLD_FONT_FILE]);
        assert_eq!(paperust_web::MAX_FONT_BYTES, paperust_app::MAX_FONT_BYTES);
        assert_eq!(paperust_web::MAX_FONT_NAME_BYTES, paperust_app::MAX_FONT_NAME_BYTES);
        assert_eq!(paperust_web::MAX_FONT_FAMILIES, paperust_app::MAX_FONT_FAMILIES);
    }

    #[test]
    fn the_web_server_puts_the_sleep_image_where_the_reader_reads_it() {
        let folder = format!("/{}/{}", paperust_app::DATA_DIR, paperust_app::SLEEP_DIR);
        assert_eq!(paperust_web::SLEEP_IMAGE_PATH, format!("{folder}/{}", paperust_app::SLEEP_IMAGE_FILE));
        assert_eq!(paperust_web::SLEEP_FRAME_PATH, format!("{folder}/{}", paperust_app::SLEEP_FRAME_FILE));
        assert_eq!(paperust_web::SLEEP_STAMP_PATH, format!("{folder}/{}", paperust_app::SLEEP_STAMP_FILE));
    }
}
