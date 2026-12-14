//! The radio and the web server of the file transfer screen: carries out the shell's
//! [`NetRequest`]s (joining a network, scanning, the hotspot) with the ESP-IDF Wi-Fi driver
//! and reports [`NetEvent`]s back; while the shell is serving, answers HTTP on port 80 with the
//! web server of `paperust-net`; while it wants Calibre, runs the Calibre session of
//! `paperust-net` on the network joined. Port of the radio side of `NetworkState`,
//! `CalibreSyncState` and `WifiRadio` of the C++ firmware.

use std::net::{Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::sys;
use esp_idf_svc::wifi::config::ScanConfig;
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi};
use paperust_app::{CalibreFailure, CalibreStatus, HOTSPOT_SSID, MAX_SCANNED, NetEvent, NetRequest, ScannedNetwork};
use paperust_net::calibre;
use paperust_net::calibre::net::{End, Options, Update};
use paperust_net::http::Connection;
use paperust_net::server::{Host, Server, Status};

/// `updateConnection` gives up on a network after 15 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A lost link is tried again this often, as the Arduino driver reconnects by itself.
const RECONNECT_EVERY: Duration = Duration::from_secs(5);
/// One slow client must not hold the reader for long.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_PORT: u16 = 80;
/// The reader waits while a client is served: a connection gets this long, plus a second for
/// each [`BYTES_PER_SECOND`] it moves either way, so a trickling client cannot hold it for long.
const CONNECTION_BUDGET: Duration = Duration::from_secs(30);
const BYTES_PER_SECOND: u64 = 4 * 1024;

/// A client socket with an overall deadline that grows with the data moved.
struct Budgeted {
    stream: std::net::TcpStream,
    started: Instant,
    transferred: u64,
}

impl Budgeted {
    fn left(&self) -> Option<Duration> {
        let allowed = CONNECTION_BUDGET + Duration::from_secs(self.transferred / BYTES_PER_SECOND);
        allowed.checked_sub(self.started.elapsed()).filter(|left| !left.is_zero())
    }
}

impl Connection for Budgeted {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> std::io::Result<usize> {
        let Some(left) = self.left() else {
            return Err(std::io::ErrorKind::TimedOut.into());
        };
        let read = self.stream.read_within(buf, wait.min(left))?;
        self.transferred += read as u64;
        Ok(read)
    }

    fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        // In pieces, so a client reading slowly cannot stretch one large write past the budget.
        for piece in data.chunks(4096) {
            if self.left().is_none() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            Connection::write_all(&mut self.stream, piece)?;
            self.transferred += piece.len() as u64;
        }
        Ok(())
    }
}
/// A scan asked for right after another one waits this long (the retry delay of C++).
const SCAN_PAUSE: Duration = Duration::from_millis(500);
/// A scan that never reports done is given up, answered with no networks.
const SCAN_TIMEOUT: Duration = Duration::from_secs(10);
/// Networks passed to the shell, strongest first: room for repeats of the same name, which
/// the shell folds into one before it keeps [`MAX_SCANNED`].
const MAX_REPORTED: usize = 4 * MAX_SCANNED;

enum Link {
    Off,
    /// Started as a station to scan; the scan starts at `start_at`, then runs from `started`.
    Scanning {
        start_at: Instant,
        started: Option<Instant>,
    },
    /// A station after a scan, waiting for the next request; since `done`.
    Scanned {
        done: Instant,
    },
    Connecting {
        since: Instant,
        tried: Instant,
    },
    Station {
        ip: Ipv4Addr,
        lost_at: Option<Instant>,
    },
    Hotspot,
}

struct Device {
    started: Instant,
    ip: Ipv4Addr,
    access_point: bool,
}

impl Host for Device {
    fn status(&self) -> Status {
        let mut rssi = 0;
        if !self.access_point {
            // SAFETY: writes one integer; fails harmlessly when not connected.
            unsafe { sys::esp_wifi_sta_get_rssi(&mut rssi) };
        }
        Status {
            version: env!("CARGO_PKG_VERSION").into(),
            ip: self.ip.to_string(),
            access_point: self.access_point,
            rssi,
            // SAFETY: a plain query of the allocator.
            free_heap: unsafe { sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL) } as u32,
            uptime_seconds: self.started.elapsed().as_secs(),
        }
    }
}

pub struct Radio {
    wifi: EspWifi<'static>,
    link: Link,
    server: Option<(TcpListener, Server<Device>)>,
    /// When a station's port could not be opened, to try again later.
    listen_failed: Option<Instant>,
    calibre: calibre::net::Driver,
    card: &'static str,
    boot: Instant,
}

impl Radio {
    /// The driver is created once and stays stopped until a request. No NVS: the C++ firmware
    /// in the other slot keeps its Wi-Fi data there.
    pub fn new(modem: Modem<'static>, card: &'static str, boot: Instant) -> Result<Self, sys::EspError> {
        let sysloop = EspSystemEventLoop::take()?;
        let wifi = EspWifi::new(modem, sysloop, None)?;
        Ok(Self {
            wifi,
            link: Link::Off,
            server: None,
            listen_failed: None,
            calibre: calibre::net::Driver::default(),
            card,
            boot,
        })
    }

    /// Carries out a request; an event if it already has an answer.
    pub fn request(&mut self, request: NetRequest) -> Option<NetEvent> {
        // The password stays out of the log.
        log::info!("wifi: {request:?}");
        // A scan again right after one keeps the radio on and waits a moment, as C++ retries.
        if let (NetRequest::Scan, Link::Scanned { done }) = (&request, &self.link) {
            self.link = Link::Scanning { start_at: *done + SCAN_PAUSE, started: None };
            return None;
        }
        self.stop();
        match request {
            NetRequest::Stop => None,
            NetRequest::Connect { ssid, password } => self.connect(&ssid, &password).err(),
            NetRequest::Scan => self.start_station(),
            NetRequest::StartHotspot => Some(self.hotspot()),
        }
    }

    /// Starts the radio as a station without a network, for scans (`WifiRadio::init`).
    fn start_station(&mut self) -> Option<NetEvent> {
        let config = Configuration::Client(ClientConfiguration::default());
        if let Err(error) = self.wifi.set_configuration(&config).and_then(|()| self.wifi.start()) {
            log::error!("wifi: scan: {error}");
            let _ = self.wifi.stop();
            return Some(NetEvent::ScanDone(Vec::new()));
        }
        self.link = Link::Scanning { start_at: Instant::now(), started: None };
        None
    }

    /// Follows a scan: starts it when due, reports what it heard when done.
    fn poll_scan(&mut self, start_at: Instant, started: Option<Instant>) -> Option<NetEvent> {
        let Some(started) = started else {
            if Instant::now() < start_at {
                return None;
            }
            if let Err(error) = self.wifi.start_scan(&ScanConfig::default(), false) {
                log::error!("wifi: scan: {error}");
                return Some(self.scan_done(Vec::new()));
            }
            self.link = Link::Scanning { start_at, started: Some(Instant::now()) };
            return None;
        };
        if self.wifi.is_scan_done().unwrap_or(false) {
            let found = match self.wifi.get_scan_result() {
                Ok(found) => found,
                Err(error) => {
                    log::error!("wifi: scan results: {error}");
                    Vec::new()
                }
            };
            // Names that are not UTF-8 are dropped by the driver; the shell joins only
            // UTF-8 names anyway.
            let mut networks: Vec<ScannedNetwork> = found
                .into_iter()
                .map(|info| ScannedNetwork {
                    ssid: info.ssid.as_bytes().to_vec(),
                    rssi: info.signal_strength,
                    secured: !matches!(info.auth_method, None | Some(AuthMethod::None)),
                })
                .collect();
            networks.sort_by_key(|network| std::cmp::Reverse(network.rssi));
            networks.truncate(MAX_REPORTED);
            return Some(self.scan_done(networks));
        }
        if started.elapsed() >= SCAN_TIMEOUT {
            log::error!("wifi: scan timed out");
            let _ = self.wifi.stop_scan();
            return Some(self.scan_done(Vec::new()));
        }
        None
    }

    fn scan_done(&mut self, networks: Vec<ScannedNetwork>) -> NetEvent {
        log::info!("wifi: scan heard {} networks", networks.len());
        self.link = Link::Scanned { done: Instant::now() };
        NetEvent::ScanDone(networks)
    }

    fn connect(&mut self, ssid: &[u8], password: &[u8]) -> Result<(), NetEvent> {
        let text = |bytes: &[u8]| std::str::from_utf8(bytes).map(str::to_string).map_err(|_| NetEvent::Failed);
        let (ssid, password) = (text(ssid)?, text(password)?);
        // With a password, nothing weaker than WPA2, as the Arduino driver's minimum security.
        let auth_method = if password.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal };
        let config = Configuration::Client(ClientConfiguration {
            ssid: ssid.as_str().try_into().map_err(|_| NetEvent::Failed)?,
            password: password.as_str().try_into().map_err(|_| NetEvent::Failed)?,
            auth_method,
            ..Default::default()
        });
        let started =
            self.wifi.set_configuration(&config).and_then(|()| self.wifi.start()).and_then(|()| self.wifi.connect());
        if let Err(error) = started {
            log::error!("wifi: connect: {error}");
            let _ = self.wifi.stop();
            return Err(NetEvent::Failed);
        }
        self.link = Link::Connecting { since: Instant::now(), tried: Instant::now() };
        Ok(())
    }

    fn hotspot(&mut self) -> NetEvent {
        let Ok(ssid) = HOTSPOT_SSID.try_into() else { return NetEvent::HotspotFailed };
        let config = Configuration::AccessPoint(AccessPointConfiguration {
            ssid,
            auth_method: AuthMethod::None,
            channel: 1,
            max_connections: 4,
            ..Default::default()
        });
        let ip = self
            .wifi
            .set_configuration(&config)
            .and_then(|()| self.wifi.start())
            .and_then(|()| self.wifi.ap_netif().get_ip_info());
        match ip {
            Ok(info) => {
                self.link = Link::Hotspot;
                if !self.listen(info.ip, true) {
                    self.stop();
                    return NetEvent::HotspotFailed;
                }
                NetEvent::HotspotStarted { ssid: HOTSPOT_SSID.to_string(), ip: info.ip.to_string() }
            }
            Err(error) => {
                log::error!("wifi: hotspot: {error}");
                let _ = self.wifi.stop();
                NetEvent::HotspotFailed
            }
        }
    }

    fn stop(&mut self) {
        self.server = None;
        self.listen_failed = None;
        // What the session already did to the card is still told by `calibre`.
        self.calibre.stop();
        if !matches!(self.link, Link::Off) {
            let _ = self.wifi.stop();
        }
        self.link = Link::Off;
    }

    fn station_ip(&self) -> Option<Ipv4Addr> {
        if !self.wifi.is_connected().unwrap_or(false) {
            return None;
        }
        let ip = self.wifi.sta_netif().get_ip_info().ok()?.ip;
        (!ip.is_unspecified()).then_some(ip)
    }

    /// Follows the connection: an event when it comes up, fails or is lost.
    pub fn poll(&mut self) -> Option<NetEvent> {
        match self.link {
            Link::Scanning { start_at, started } => self.poll_scan(start_at, started),
            Link::Connecting { since, tried } => {
                if let Some(ip) = self.station_ip() {
                    log::info!("wifi: connected, {ip}");
                    self.link = Link::Station { ip, lost_at: None };
                    return Some(NetEvent::Connected { ip: ip.to_string() });
                }
                if since.elapsed() >= CONNECT_TIMEOUT {
                    log::info!("wifi: connection timed out");
                    self.stop();
                    return Some(NetEvent::Failed);
                }
                // The driver does not retry by itself (a missed scan, a handshake timeout).
                if tried.elapsed() >= RECONNECT_EVERY && !self.wifi.is_connected().unwrap_or(false) {
                    let _ = self.wifi.connect();
                    self.link = Link::Connecting { since, tried: Instant::now() };
                }
                None
            }
            Link::Station { ip, lost_at: None } => {
                if self.station_ip().is_some() {
                    return None;
                }
                log::info!("wifi: link lost");
                self.server = None;
                self.link = Link::Station { ip, lost_at: Some(Instant::now()) };
                Some(NetEvent::Lost)
            }
            Link::Station { lost_at: Some(lost_at), .. } => {
                if let Some(ip) = self.station_ip() {
                    log::info!("wifi: link back, {ip}");
                    self.link = Link::Station { ip, lost_at: None };
                    return Some(NetEvent::Connected { ip: ip.to_string() });
                }
                // Associated but waiting for DHCP: let it finish.
                if lost_at.elapsed() >= RECONNECT_EVERY {
                    if !self.wifi.is_connected().unwrap_or(false) {
                        let _ = self.wifi.connect();
                    }
                    self.link = Link::Station { ip: Ipv4Addr::UNSPECIFIED, lost_at: Some(Instant::now()) };
                }
                None
            }
            Link::Off | Link::Hotspot | Link::Scanned { .. } => None,
        }
    }

    /// Whether the server now listens.
    fn listen(&mut self, ip: Ipv4Addr, access_point: bool) -> bool {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, HTTP_PORT)).and_then(|listener| {
            listener.set_nonblocking(true)?;
            Ok(listener)
        });
        let listener = match listener {
            Ok(listener) => listener,
            Err(error) => {
                log::error!("web: cannot listen: {error}");
                return false;
            }
        };
        let mut server = Server::new(self.card, Device { started: self.boot, ip, access_point });
        // Only pages of the device itself, addressed by its own IP (no DNS rebinding).
        server.restrict_origins(vec![format!("http://{ip}"), format!("http://{ip}:{HTTP_PORT}")]);
        server.restrict_hosts(vec![ip.to_string(), format!("{ip}:{HTTP_PORT}")]);
        log::info!("web: serving http://{ip}/");
        self.server = Some((listener, server));
        true
    }

    /// Answers one waiting client, if any, while `serving`; the card paths it deleted.
    /// A station opens port 80 only while serving, so Calibre never has it open; a port that
    /// would not open is tried again every [`RECONNECT_EVERY`] (the screen shows the address
    /// meanwhile). The hotspot, which is only for the web server, opens it when it starts.
    pub fn serve(&mut self, serving: bool) -> Vec<String> {
        if !serving {
            if matches!(self.link, Link::Station { .. }) {
                self.server = None;
            }
            return Vec::new();
        }
        if self.server.is_none()
            && let Link::Station { ip, lost_at: None } = self.link
            && self.listen_failed.is_none_or(|at| at.elapsed() >= RECONNECT_EVERY)
        {
            self.listen_failed = (!self.listen(ip, false)).then(Instant::now);
        }
        let Some((listener, server)) = self.server.as_mut() else { return Vec::new() };
        let Ok((mut stream, peer)) = listener.accept() else { return Vec::new() };
        let configured = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_read_timeout(Some(IO_TIMEOUT)))
            .and_then(|()| stream.set_write_timeout(Some(IO_TIMEOUT)));
        if configured.is_ok() {
            let _ = stream.set_nodelay(true);
            let start = Instant::now();
            let mut client = Budgeted { stream, started: start, transferred: 0 };
            paperust_net::http::serve(&mut client, server);
            stream = client.stream;
            log::info!("web: {peer} served in {} ms", start.elapsed().as_millis());
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        server.take_deleted()
    }

    /// Runs the Calibre session while `books_folder` is given (the shell wants Calibre) and the
    /// station is up; the next news of it. Books go to `books_folder` on the card.
    pub fn calibre(&mut self, books_folder: Option<String>) -> Option<NetEvent> {
        let up = matches!(self.link, Link::Station { lost_at: None, .. });
        let wanted = up && books_folder.is_some();
        let card = self.card;
        let update = self.calibre.step(wanted, || Options::new(card, books_folder.unwrap_or_default()))?;
        let status = match update {
            Update::Connected { library } => {
                log::info!("calibre: connected, library {library:?}");
                CalibreStatus::Connected { library }
            }
            Update::Receiving { title, received, total } => CalibreStatus::Receiving { title, received, total },
            Update::Received { path } => {
                log::info!("calibre: received {path}");
                CalibreStatus::Received
            }
            Update::Deleted { path } => {
                log::info!("calibre: deleted {path}");
                CalibreStatus::Deleted { path }
            }
            Update::Ended(end) => {
                log::info!("calibre: ended, {end:?}");
                match end {
                    End::NotFound => CalibreStatus::NotFound,
                    End::Disconnected => CalibreStatus::Disconnected,
                    End::Failed(calibre::Error::WriteFile | calibre::Error::SdCard) => {
                        CalibreStatus::Failed(CalibreFailure::Card)
                    }
                    End::Failed(_) => CalibreStatus::Failed(CalibreFailure::Network),
                }
            }
        };
        Some(NetEvent::Calibre(status))
    }
}
