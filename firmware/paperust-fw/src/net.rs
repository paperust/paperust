//! The radio and the web server of the file transfer screen: carries out the shell's
//! [`NetRequest`]s (joining a network, scanning, the hotspot) with the ESP-IDF Wi-Fi driver
//! and reports [`NetEvent`]s back; while the shell is serving, runs the web server of
//! `paperust-web` on port 80 on a thread of its own (`paperust_net::http::server`), so that the
//! main loop never waits for a client; while it wants Calibre, runs the Calibre session of
//! `paperust-net` on the network joined; while it wants LocalSend, runs the LocalSend receiver
//! of `paperust-net` on the network joined or the hotspot; while it wants the printer, runs
//! the IPP printer and its mDNS advertisement of `paperust-net` there. Port of the radio side
//! of `NetworkState`, `CalibreSyncState`, `LocalsendApp`, `PrinterApp` and `WifiRadio` of the
//! C++ firmware.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::sys;
use esp_idf_svc::wifi::config::ScanConfig;
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi};
use paperust_app::{
    CalibreFailure, CalibreStatus, HOTSPOT_SSID, LOCALSEND_ALIAS, LOCALSEND_FOLDER, LocalSendStatus, MAX_SCANNED,
    NetEvent, NetRequest, PRINTER_FOLDER, PrinterStatus, ScannedNetwork, Service, Shell, TimeStatus,
};
use paperust_net::calibre;
use paperust_net::calibre::net::{End, Options, Update};
use paperust_net::card::FreeSpace;
use paperust_net::http::server::{Event as WebEvent, Link as WebLink, Options as WebOptions};
use paperust_net::ipp;
use paperust_net::localsend;
use paperust_web::{Host, Server, Status};
use paperust_net::sntp;

/// A line of the free heap in the device log where the network's share of the C3's memory is
/// measured (D8 of docs/ARCHITECTURE_REVIEW.md); the X4 Pro, with PSRAM, logs none here.
fn log_heap(when: &str) {
    #[cfg(feature = "esp32c3")]
    crate::log_heap(when);
    #[cfg(not(feature = "esp32c3"))]
    let _ = when;
}

/// Carries out a request of the shell; the answer if there already is one. Without a radio a
/// request fails at once.
pub fn request(radio: Option<&mut Radio>, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
    let Some(radio) = radio else {
        return match request {
            NetRequest::Stop => None,
            NetRequest::Scan => Some(NetEvent::ScanDone(Vec::new())),
            _ => Some(NetEvent::Failed),
        };
    };
    match request {
        NetRequest::StartHotspot => {
            let stored = app.stored_hotspot_password();
            Some(radio.start_hotspot(stored, || app.hotspot_password()))
        }
        request => radio.request(request),
    }
}

/// The next news of the radio, then of the service the shell wants: Calibre, LocalSend, the
/// printer or a time sync. `set_time` keeps the time of a sync (Unix milliseconds) and returns
/// it in UTC seconds, before the shell hears of it.
pub fn news(radio: Option<&mut Radio>, app: &Shell, set_time: impl FnOnce(i64) -> i64) -> Option<NetEvent> {
    let radio = radio?;
    if let Some(event) = radio.poll() {
        return Some(event);
    }
    let service = app.service();
    let calibre = service == Some(Service::Calibre);
    let localsend = service == Some(Service::LocalSend);
    let printer = service == Some(Service::Printer);
    let time = service == Some(Service::Time);
    radio
        .calibre(calibre, || (app.books_folder(), app.calibre_password().clone()))
        .or_else(|| radio.localsend(localsend))
        .or_else(|| radio.printer(printer))
        .or_else(|| {
            let status = match radio.time(time)? {
                sntp::Update::Synced { unix_ms } => TimeStatus::Synced { utc_seconds: set_time(unix_ms) },
                sntp::Update::Failed => TimeStatus::Failed,
            };
            Some(NetEvent::Time(status))
        })
}

/// Keeps the web server running while the shell serves; the books deleted through it leave the
/// shell's lists. The server answers its clients on its own thread: this only starts it, stops
/// it and takes its news.
pub fn serve(radio: Option<&mut Radio>, app: &mut Shell) {
    let Some(radio) = radio else { return };
    let code = app.web_access_code().map(str::to_string);
    let deleted = radio.serve(code.as_deref(), app.open_book_path());
    if !deleted.is_empty() {
        app.forget_deleted(deleted);
    }
}

/// Random bytes of the hardware generator, for the shell's secrets. They are truly random only
/// while the radio is on, which is when the shell asks for them.
pub fn hardware_random(out: &mut [u8]) {
    crate::esp_sys_ext::system::fill_random(out);
}

/// `updateConnection` gives up on a network after 15 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A lost link is tried again this often, as the Arduino driver reconnects by itself.
const RECONNECT_EVERY: Duration = Duration::from_secs(5);
const HTTP_PORT: u16 = 80;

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
    Hotspot {
        ip: Ipv4Addr,
    },
}

struct Device {
    started: Instant,
    ip: Ipv4Addr,
    access_point: bool,
    /// The web path of the book the shell has open (the X4 Pro keeps one open with the radio
    /// on), which the server leaves alone: set by the main loop at every pass.
    open_book: Arc<Mutex<Option<String>>>,
}

impl Host for Device {
    fn open_book(&self) -> Option<String> {
        self.open_book.lock().ok()?.clone()
    }

    fn status(&self) -> Status {
        let mut rssi = 0;
        if !self.access_point {
            // Fails harmlessly when not connected: `rssi` stays 0.
            let _ = crate::esp_sys_ext::system::wifi_sta_get_rssi(&mut rssi);
        }
        Status {
            version: crate::app_desc::version!().into(),
            ip: self.ip.to_string(),
            access_point: self.access_point,
            rssi,
            free_heap: crate::esp_sys_ext::heap::free_size(sys::MALLOC_CAP_INTERNAL) as u32,
            uptime_seconds: self.started.elapsed().as_secs(),
        }
    }
}

/// The web server running, the access code it was started with and the open book it is told.
struct Web {
    code: String,
    link: WebLink<String>,
    open_book: Arc<Mutex<Option<String>>>,
}

/// The path of a deletion among the web server's events; a connection served is logged.
fn deleted_path(event: WebEvent<String>) -> Option<String> {
    match event {
        WebEvent::News(path) => Some(path),
        WebEvent::Served { peer, time } => {
            // The address through `Ipv4Addr`'s formatting, which the image has anyway (lwIP
            // runs IPv4 only); `SocketAddr`'s would bring IPv6's along.
            let ip = match peer.ip() {
                std::net::IpAddr::V4(ip) => ip,
                std::net::IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
            };
            log::info!("web: {ip}:{} served in {} ms", peer.port(), time.as_millis());
            None
        }
    }
}

/// Logs how much of its stack the web server's thread used, as it ends.
fn log_web_stack() {
    let free = crate::esp_sys_ext::system::stack_high_water_mark();
    log::info!("web: thread ends, {free} B of its {} B stack never used", paperust_web::SERVER_STACK);
}

pub struct Radio {
    wifi: EspWifi<'static>,
    link: Link,
    server: Option<Web>,
    /// When a station's port could not be opened, to try again later.
    listen_failed: Option<Instant>,
    calibre: calibre::net::Driver,
    localsend: localsend::net::Driver,
    printer: ipp::net::Driver,
    time: sntp::Driver,
    /// The printer's page: the screen in portrait.
    page: (i32, i32),
    card: &'static str,
    boot: Instant,
    /// The link the remote image holds: see [`Radio::hold_link`].
    #[cfg(feature = "remote")]
    held: Option<Held>,
    /// The claim on the modem lent to the C3 image's radio: after `wifi`, so the modem is free
    /// again only once the driver is gone.
    #[cfg(feature = "esp32c3")]
    _modem_out: Option<crate::esp_sys_ext::peripherals::ModemOut>,
}

/// What the remote image keeps on its held link: the mDNS advertisement of its API.
#[cfg(feature = "remote")]
struct Held {
    /// The link is followed by [`Radio::tend`] (display mode), not by the shell's news.
    follow: bool,
    /// The service advertised; its address is set when the advertiser starts.
    service: paperust_net::mdns::ServiceInfo,
    advertiser: Option<paperust_net::mdns::Advertiser>,
    /// When the advertiser could not start, to try again later.
    failed: Option<Instant>,
    /// The printer runs its own responder on the mDNS port meanwhile.
    printing: bool,
}

impl Radio {
    /// The driver stays stopped until a request (X4 Pro creates it once; the C3 image when a
    /// screen asks for the radio, and drops it once [`Radio::is_off`]). No NVS: the C++ firmware
    /// in the other slot keeps its Wi-Fi data there.
    pub fn new(
        modem: Modem<'static>,
        card: &'static str,
        page: (i32, i32),
        boot: Instant,
    ) -> Result<Self, sys::EspError> {
        // The service threads started from here on (the web server, Calibre, LocalSend, the
        // printer, SNTP) run at the main loop's priority, not at ESP-IDF's default above it, so
        // a busy one shares the processor with the interface instead of taking it.
        let configured = crate::esp_sys_ext::system::spawn_at_own_priority();
        if configured != sys::ESP_OK {
            log::warn!("net: thread priority not set ({configured})");
        }
        let sysloop = EspSystemEventLoop::take()?;
        let wifi = EspWifi::new(modem, sysloop, None)?;
        Ok(Self {
            wifi,
            link: Link::Off,
            server: None,
            listen_failed: None,
            calibre: calibre::net::Driver::default(),
            localsend: localsend::net::Driver::default(),
            printer: ipp::net::Driver::default(),
            time: sntp::Driver::default(),
            page,
            card,
            boot,
            #[cfg(feature = "remote")]
            held: None,
            #[cfg(feature = "esp32c3")]
            _modem_out: None,
        })
    }

    /// The C3 image's radio, on the modem `esp_sys_ext` lends while no radio driver has it,
    /// which it keeps until it drops (`ESP_ERR_INVALID_STATE` while another one has it).
    #[cfg(feature = "esp32c3")]
    pub fn on_lent_modem(card: &'static str, page: (i32, i32), boot: Instant) -> Result<Self, sys::EspError> {
        let Some((modem, out)) = crate::esp_sys_ext::peripherals::take_modem() else {
            return Err(sys::EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>());
        };
        let radio = Self::new(modem, card, page, boot)?;
        Ok(Self { _modem_out: Some(out), ..radio })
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
            // `request` starts it with its password.
            NetRequest::StartHotspot => Some(NetEvent::HotspotFailed),
        }
    }

    /// Starts the hotspot with the `stored` password, or one `make` makes and keeps; `make`
    /// is called with the radio on, so that the hardware generator is truly random.
    pub fn start_hotspot(
        &mut self,
        stored: Option<String>,
        make: impl FnOnce() -> Option<String>,
    ) -> NetEvent {
        log::info!("wifi: StartHotspot");
        self.stop();
        let password = match stored {
            Some(password) => Some(password),
            None => {
                let on = Configuration::Client(ClientConfiguration::default());
                let password = self.wifi.set_configuration(&on).and_then(|()| self.wifi.start()).ok().and_then(|()| make());
                let _ = self.wifi.stop();
                password
            }
        };
        match password {
            Some(password) => self.hotspot(&password),
            None => {
                log::error!("wifi: hotspot: no password");
                NetEvent::HotspotFailed
            }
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

    fn hotspot(&mut self, password: &str) -> NetEvent {
        let (Ok(ssid), Ok(password)) = (HOTSPOT_SSID.try_into(), password.try_into()) else {
            return NetEvent::HotspotFailed;
        };
        let config = Configuration::AccessPoint(AccessPointConfiguration {
            ssid,
            password,
            auth_method: AuthMethod::WPA2Personal,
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
                log_heap("with the hotspot");
                self.link = Link::Hotspot { ip: info.ip };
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
        // What the web server deleted meanwhile is not told: the shell left its screen.
        self.stop_server();
        self.listen_failed = None;
        // What the sessions already did to the card is still told by `calibre` and `localsend`.
        self.calibre.stop();
        self.localsend.stop();
        self.printer.stop();
        self.time.stop();
        // The remote image keeps its link: only the services stop.
        #[cfg(feature = "remote")]
        if self.held.is_some() {
            return;
        }
        if !matches!(self.link, Link::Off) {
            let _ = self.wifi.stop();
        }
        self.link = Link::Off;
    }

    /// True when the radio is off and nothing runs on it, so the driver can go. Only the C3
    /// image drops its driver; X4 Pro keeps it.
    #[cfg(feature = "esp32c3")]
    pub fn is_off(&self) -> bool {
        self.is_stopped() && paperust_net::workers_running() == 0
    }

    /// True when the link is down and the web server gone; a receiver thread may still end.
    #[cfg(feature = "esp32c3")]
    pub fn is_stopped(&self) -> bool {
        matches!(self.link, Link::Off) && self.server.is_none()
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
                    log_heap("connected");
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
                self.stop_server();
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
            Link::Off | Link::Hotspot { .. } | Link::Scanned { .. } => None,
        }
    }

    /// Whether the server now listens.
    fn listen(&mut self, ip: Ipv4Addr, access_point: bool, code: &str, open_book: Option<String>) -> bool {
        let open_book = Arc::new(Mutex::new(open_book));
        let device = Device { started: self.boot, ip, access_point, open_book: Arc::clone(&open_book) };
        let mut server = Server::new(self.card, device);
        // Only pages of the device itself, addressed by its own IP (no DNS rebinding).
        server.restrict_origins(vec![format!("http://{ip}"), format!("http://{ip}:{HTTP_PORT}")]);
        server.restrict_hosts(vec![ip.to_string(), format!("{ip}:{HTTP_PORT}")]);
        // Anyone on the same network reaches the port: only who reads the screen gets in.
        server.require_code(code);
        let options = WebOptions { at_end: Some(log_web_stack), ..paperust_web::thread_options() };
        let link = TcpListener::bind((Ipv4Addr::UNSPECIFIED, HTTP_PORT))
            .and_then(|listener| WebLink::start(listener, server, options));
        match link {
            Ok(link) => {
                log::info!("web: serving http://{ip}/");
                self.server = Some(Web { code: code.to_string(), link, open_book });
                log_heap("serving");
                true
            }
            Err(error) => {
                log::error!("web: cannot listen: {error}");
                false
            }
        }
    }

    /// Stops the web server, waiting for its thread (at most
    /// [`paperust_net::http::server::JOIN_WAIT`]): the card paths it deleted that were not
    /// taken yet.
    fn stop_server(&mut self) -> Vec<String> {
        let events = self.server.take().map(|web| web.link.finish()).unwrap_or_default();
        events.into_iter().filter_map(deleted_path).collect()
    }

    /// Runs the web server while serving with the access `code`, on its own thread; the card
    /// paths it deleted since the last call. A new code (a new visit of the screen) starts a new
    /// server. Port 80 is open only while serving, so Calibre and LocalSend never have it open; a
    /// port that would not open is tried again every [`RECONNECT_EVERY`] (the screen shows the
    /// address meanwhile). The server is told the web path of the book the shell has open,
    /// `open_book`, which it leaves alone.
    pub fn serve(&mut self, code: Option<&str>, open_book: Option<String>) -> Vec<String> {
        let mut deleted = Vec::new();
        let up = match self.link {
            Link::Station { ip, lost_at: None } => Some((ip, false)),
            Link::Hotspot { ip } => Some((ip, true)),
            _ => None,
        };
        let running = self.server.as_ref().map(|web| (web.code.as_str(), web.link.ended()));
        let stale = match (running, code) {
            (Some((running, ended)), Some(code)) => running != code || ended || up.is_none(),
            (Some(_), None) => true,
            (None, _) => false,
        };
        if stale {
            deleted.extend(self.stop_server());
        }
        let Some(code) = code else { return deleted };
        if self.server.is_none()
            && let Some((ip, access_point)) = up
            && self.listen_failed.is_none_or(|at| at.elapsed() >= RECONNECT_EVERY)
        {
            self.listen_failed = (!self.listen(ip, access_point, code, open_book.clone())).then(Instant::now);
        }
        if let Some(web) = &mut self.server {
            if let Ok(mut told) = web.open_book.lock()
                && *told != open_book
            {
                *told = open_book;
            }
            while let Some(event) = web.link.poll() {
                deleted.extend(deleted_path(event));
            }
        }
        deleted
    }

    /// Runs the Calibre session while `wanted` (the shell wants Calibre) and the station is
    /// up; the next news of it. `session` gives the books folder on the card and the password
    /// that answers Calibre's, asked only when a session starts.
    pub fn calibre(
        &mut self,
        wanted: bool,
        session: impl FnOnce() -> (String, paperust_app::CalibrePassword),
    ) -> Option<NetEvent> {
        let up = matches!(self.link, Link::Station { lost_at: None, .. });
        let card = self.card;
        let update = self.calibre.step(up && wanted, || {
            let (books_folder, password) = session();
            Options::new(card, books_folder).with_password(password.as_bytes())
        })?;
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
                    End::Failed(calibre::Error::Auth) => CalibreStatus::Failed(CalibreFailure::Password),
                    End::Failed(_) => CalibreStatus::Failed(CalibreFailure::Network),
                }
            }
        };
        Some(NetEvent::Calibre(status))
    }

    /// Runs a time sync while `wanted` (the shell wants the time) and the station is up; its
    /// result, once, which the caller sets the clock to.
    pub fn time(&mut self, wanted: bool) -> Option<sntp::Update> {
        let up = matches!(self.link, Link::Station { lost_at: None, .. });
        let update = self.time.step(wanted && up, sntp::Options::default)?;
        log::info!("sntp: {update:?}");
        Some(update)
    }

    /// Runs the LocalSend receiver while `wanted` (the shell wants LocalSend) and the station
    /// or the hotspot is up; the next news of it. Files go to [`LOCALSEND_FOLDER`].
    pub fn localsend(&mut self, wanted: bool) -> Option<NetEvent> {
        let ip = match self.link {
            Link::Station { ip, lost_at: None } | Link::Hotspot { ip } => Some(ip),
            _ => None,
        };
        let (card, wifi) = (self.card, &self.wifi);
        let update = self.localsend.step(wanted && ip.is_some(), || {
            // Senders know the device across sessions by its MAC address, as C++ does.
            let mac = wifi.sta_netif().get_mac().ok();
            let mut options = localsend::net::Options::new(card, ip.unwrap_or(Ipv4Addr::UNSPECIFIED));
            options.alias = LOCALSEND_ALIAS.to_string();
            options.folder = LOCALSEND_FOLDER.to_string();
            if let Some(mac) = mac {
                options.fingerprint = mac.iter().map(|byte| format!("{byte:02x}")).collect();
            }
            options.free_space = Some(FreeSpace::new(move || free_space(card)));
            log::info!("localsend: on {}:{}", options.listen.ip(), localsend::net::PORT);
            options
        })?;
        let status = match update {
            localsend::net::Update::Ready => LocalSendStatus::Ready,
            localsend::net::Update::Receiving { name, received, total } => {
                LocalSendStatus::Receiving { name, received, total }
            }
            localsend::net::Update::Received { path, name } => {
                log::info!("localsend: received {path}");
                LocalSendStatus::Received { path, name }
            }
            localsend::net::Update::Dropped => {
                log::warn!("localsend: a file did not arrive whole");
                LocalSendStatus::Dropped
            }
            localsend::net::Update::Failed => {
                log::error!("localsend: cannot start");
                LocalSendStatus::Failed
            }
        };
        Some(NetEvent::LocalSend(status))
    }

    /// Runs the IPP printer while `wanted` (the shell wants the printer) and the station or the
    /// hotspot is up; the next news of it. Pages go to [`PRINTER_FOLDER`].
    pub fn printer(&mut self, wanted: bool) -> Option<NetEvent> {
        let ip = match self.link {
            Link::Station { ip, lost_at: None } | Link::Hotspot { ip } => Some(ip),
            _ => None,
        };
        // The printer's responder takes the mDNS port: the remote image's pauses.
        #[cfg(feature = "remote")]
        if let Some(held) = &mut self.held {
            held.printing = wanted && ip.is_some();
            if held.printing {
                held.advertiser = None;
            }
        }
        let (card, wifi, (page_width, page_height)) = (self.card, &self.wifi, self.page);
        let hotspot = matches!(self.link, Link::Hotspot { .. });
        let update = self.printer.step(wanted && ip.is_some(), || {
            let mut options = ipp::net::Options::new(card, ip.unwrap_or(Ipv4Addr::UNSPECIFIED));
            options.folder = PRINTER_FOLDER.to_string();
            // One uuid per device, from its MAC address, as C++ forms it.
            if let Ok(mac) = wifi.sta_netif().get_mac() {
                options.uuid = ipp::net::uuid_from(mac);
            }
            // mDNS answers only its own subnet.
            let netif = if hotspot { wifi.ap_netif() } else { wifi.sta_netif() };
            if let Ok(info) = netif.get_ip_info() {
                let bits = u32::from(info.subnet.mask.0.min(32));
                options.netmask = Ipv4Addr::from(u32::MAX.checked_shl(32 - bits).unwrap_or(0));
            }
            options.page_width = page_width;
            options.page_height = page_height;
            options.free_space = Some(FreeSpace::new(move || free_space(card)));
            log::info!("printer: ipp://{}:{}/ipp/print", options.ip, ipp::net::PORT);
            options
        })?;
        let status = match update {
            ipp::net::Update::Ready => PrinterStatus::Ready,
            ipp::net::Update::Printing => PrinterStatus::Printing,
            ipp::net::Update::Printed { paths } => {
                let first = paths.first().map_or("", String::as_str);
                log::info!("printer: printed {} page(s) from {first}", paths.len());
                PrinterStatus::Printed { paths }
            }
            ipp::net::Update::PrintFailed => {
                log::warn!("printer: a job did not print");
                PrinterStatus::PrintFailed
            }
            ipp::net::Update::Failed => {
                log::error!("printer: cannot start");
                PrinterStatus::Failed
            }
        };
        Some(NetEvent::Printer(status))
    }
}

/// The address of the held link, 0 while it is down: kept by [`Radio::tend`].
#[cfg(feature = "remote")]
static HELD_ADDRESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The address of the held link now (a DHCP lease may change it), `None` while it is down.
#[cfg(feature = "remote")]
pub fn held_address() -> Option<Ipv4Addr> {
    let ip = Ipv4Addr::from(HELD_ADDRESS.load(std::sync::atomic::Ordering::Relaxed));
    (!ip.is_unspecified()).then_some(ip)
}

/// The remote image (docs/REMOTE.md, 3.1): the link it holds for its whole life.
#[cfg(feature = "remote")]
impl Radio {
    /// Blocks until a scan is done, or `interrupted` says so: the networks heard, strongest
    /// first.
    pub fn scan_now(&mut self, interrupted: &mut dyn FnMut() -> bool) -> Vec<ScannedNetwork> {
        if let Some(NetEvent::ScanDone(networks)) = self.request(NetRequest::Scan) {
            return networks;
        }
        loop {
            match self.poll() {
                Some(NetEvent::ScanDone(networks)) => return networks,
                Some(_) => {}
                None if interrupted() => {
                    self.stop();
                    return Vec::new();
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// Blocks until the network `ssid` is joined, or not within [`CONNECT_TIMEOUT`], or
    /// `interrupted` says so: its address. A hidden network is found too: the driver asks for
    /// it by name.
    pub fn connect_now(
        &mut self,
        ssid: &[u8],
        password: &[u8],
        interrupted: &mut dyn FnMut() -> bool,
    ) -> Option<Ipv4Addr> {
        let request = NetRequest::Connect { ssid: ssid.to_vec(), password: password.to_vec() };
        if self.request(request).is_some() {
            return None;
        }
        loop {
            match self.poll() {
                Some(NetEvent::Connected { .. }) => return self.station_ip(),
                Some(NetEvent::Failed) => return None,
                Some(_) => {}
                None if interrupted() => {
                    self.stop();
                    return None;
                }
                None => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    /// Keeps the link from now on: [`NetRequest::Stop`] stops the services only, and a lost
    /// station is joined again every [`RECONNECT_EVERY`]. `follow` when no shell polls the
    /// radio (display mode): [`Radio::tend`] follows the link then. `service` is advertised
    /// over mDNS while the link is up.
    pub fn hold_link(&mut self, follow: bool, service: paperust_net::mdns::ServiceInfo) {
        self.held = Some(Held { follow, service, advertiser: None, failed: None, printing: false });
    }

    /// The MAC address of the station, for the mDNS name.
    pub fn mac(&self) -> Option<[u8; 6]> {
        self.wifi.sta_netif().get_mac().ok()
    }

    /// One step of the held link, from the board's pass: follows the link in display mode,
    /// and runs the mDNS advertisement while the link is up and the printer does not run.
    pub fn tend(&mut self) {
        if self.held.as_ref().is_some_and(|held| held.follow)
            && let Some(event) = self.poll()
        {
            log::info!("remote: {event:?}");
        }
        let up = match self.link {
            Link::Station { ip, lost_at: None } => Some((ip, false)),
            Link::Hotspot { ip } => Some((ip, true)),
            _ => None,
        };
        let netif = match up {
            Some((_, true)) => self.wifi.ap_netif(),
            _ => self.wifi.sta_netif(),
        };
        let netmask = netif.get_ip_info().ok().map(|info| {
            let bits = u32::from(info.subnet.mask.0.min(32));
            Ipv4Addr::from(u32::MAX.checked_shl(32 - bits).unwrap_or(0))
        });
        let Some(held) = &mut self.held else { return };
        HELD_ADDRESS.store(up.map_or(0, |(ip, _)| u32::from(ip)), std::sync::atomic::Ordering::Relaxed);
        let Some((ip, _)) = up.filter(|_| !held.printing) else {
            held.advertiser = None;
            return;
        };
        if held.advertiser.as_ref().is_some_and(|_| held.service.ip != ip) {
            // A new address from DHCP: advertise it.
            held.advertiser = None;
        }
        if held.advertiser.is_none() && held.failed.is_none_or(|at| at.elapsed() >= RECONNECT_EVERY) {
            use paperust_net::mdns::{self, Advertiser, Responder};
            held.service.ip = ip;
            held.service.netmask = netmask.unwrap_or(Ipv4Addr::new(255, 255, 255, 0));
            let advertiser = Advertiser::new(
                Responder::new(held.service.clone()),
                std::net::SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, mdns::PORT),
                Some(ip),
                std::net::SocketAddrV4::new(mdns::GROUP, mdns::PORT),
            );
            match advertiser {
                Ok(advertiser) => {
                    advertiser.announce(false);
                    log::info!("remote: mDNS {}.local on {ip}", held.service.host);
                    held.advertiser = Some(advertiser);
                    held.failed = None;
                }
                Err(error) => {
                    log::warn!("remote: no mDNS yet: {error}");
                    held.failed = Some(Instant::now());
                }
            }
        }
        if let Some(advertiser) = &held.advertiser {
            advertiser.poll();
        }
    }
}

/// Bytes free on the FAT volume mounted at `mount_point` (`esp_vfs_fat_info`, which counts
/// the free clusters; the first count after mounting reads the whole FAT and may take a
/// while). `None` if the volume cannot tell.
fn free_space(mount_point: &str) -> Option<u64> {
    let path = std::ffi::CString::new(mount_point).ok()?;
    let (error, _, free) = crate::esp_sys_ext::system::vfs_fat_info(&path);
    (error == sys::ESP_OK).then_some(free)
}
