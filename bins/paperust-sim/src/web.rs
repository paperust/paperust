//! The web server of the reader on the PC: serves the simulated card on 127.0.0.1 only, one
//! connection at a time, as the device does. Requests from pages of other origins or
//! addressed to other names (DNS rebinding) are refused. Links on the card are followed (FAT has none).

use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Instant;

use paperust_net::http::serve;
use paperust_net::server::{Host, Server, Status};

struct Simulator {
    started: Instant,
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
}

/// Serves `card` on `port` until the process ends.
pub fn run(card: &Path, port: u16) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("cannot listen on port {port}: {error}"))?;
    println!("web server: http://{}/", listener.local_addr().map_err(|error| error.to_string())?);
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let mut server = Server::new(card, Simulator { started: Instant::now() });
    server.restrict_origins(vec![format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")]);
    server.restrict_hosts(vec![
        "127.0.0.1".into(),
        format!("127.0.0.1:{port}"),
        "localhost".into(),
        format!("localhost:{port}"),
    ]);
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_nodelay(true);
        serve(&mut stream, &mut server);
        // No recent list to update here.
        server.take_deleted();
        let _ = stream.shutdown(std::net::Shutdown::Both);
    }
    Ok(())
}
