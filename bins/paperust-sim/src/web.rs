//! The web server of the reader on the PC: serves the simulated card on 127.0.0.1 only, one
//! connection at a time on a thread of its own, as the device does (with its limits). Requests from pages of other origins or
//! addressed to other names (DNS rebinding) are refused, and so are requests without the access
//! code printed at the start, as on the device. Links on the card are followed (FAT has none).

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::{Duration, Instant};

use paperust_net::http::server::Link;
use paperust_web::{Host, Server, Status};

/// How often the waiting main thread looks at the server.
const POLL_EVERY: Duration = Duration::from_millis(50);

struct Simulator {
    started: Instant,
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
}

/// Serves `card` on `port` until the process ends, to requests with the access `code` (a random
/// one if `None`), leaving `open_book` (a web path) alone.
pub fn run(card: &Path, port: u16, code: Option<&str>, open_book: Option<String>) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let code = code.map_or_else(
        || paperust_app::secrets::access_code(&mut paperust_app::secrets::system_random),
        |code| code.to_ascii_uppercase(),
    );
    println!("web server: http://127.0.0.1:{port}/#code={code} (access code {code})");
    let mut server = Server::new(card, Simulator { started: Instant::now(), open_book });
    server.restrict_origins(vec![format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")]);
    server.restrict_hosts(vec![
        "127.0.0.1".into(),
        format!("127.0.0.1:{port}"),
        "localhost".into(),
        format!("localhost:{port}"),
    ]);
    server.require_code(&code);
    let mut link = Link::start(listener, server, paperust_web::thread_options())
        .map_err(|error| format!("cannot start the web server: {error}"))?;
    // No recent list to update here: the news is only taken.
    while !link.ended() {
        while link.poll().is_some() {}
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
