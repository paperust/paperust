//! The radio and the web server of the file transfer screen: carries out the shell's
//! [`NetRequest`]s with the ESP-IDF Wi-Fi driver and reports [`NetEvent`]s back; while the
//! shell is serving, answers HTTP on port 80 with the web server of `paperust-net`. Port of
//! the radio side of `NetworkState` and `WifiRadio` of the C++ firmware.

use std::net::{Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::sys;
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, EspWifi};
use paperust_app::{HOTSPOT_SSID, NetEvent, NetRequest};
use paperust_net::server::{Host, Server, Status};

/// `updateConnection` gives up on a network after 15 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A lost link is tried again this often, as the Arduino driver reconnects by itself.
const RECONNECT_EVERY: Duration = Duration::from_secs(5);
/// One slow client must not hold the reader for long.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_PORT: u16 = 80;

enum Link {
    Off,
    Connecting { since: Instant, tried: Instant },
    Station { ip: Ipv4Addr, lost_at: Option<Instant> },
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
    card: &'static str,
    boot: Instant,
}

impl Radio {
    /// The driver is created once and stays stopped until a request. No NVS: the C++ firmware
    /// in the other slot keeps its Wi-Fi data there.
    pub fn new(modem: Modem<'static>, card: &'static str, boot: Instant) -> Result<Self, sys::EspError> {
        let sysloop = EspSystemEventLoop::take()?;
        let wifi = EspWifi::new(modem, sysloop, None)?;
        Ok(Self { wifi, link: Link::Off, server: None, card, boot })
    }

    /// Carries out a request; an event if it already has an answer.
    pub fn request(&mut self, request: NetRequest) -> Option<NetEvent> {
        // The password stays out of the log.
        log::info!("wifi: {request:?}");
        self.stop();
        match request {
            NetRequest::Stop => None,
            NetRequest::Connect { ssid, password } => self.connect(&ssid, &password).err(),
            NetRequest::StartHotspot => Some(self.hotspot()),
        }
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
        let started = self.wifi.set_configuration(&config).and_then(|()| self.wifi.start()).and_then(|()| self.wifi.connect());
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
            Link::Connecting { since, tried } => {
                if let Some(ip) = self.station_ip() {
                    log::info!("wifi: connected, {ip}");
                    self.link = Link::Station { ip, lost_at: None };
                    if !self.listen(ip, false) {
                        self.stop();
                        return Some(NetEvent::Failed);
                    }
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
                    if !self.listen(ip, false) {
                        // Shown as stopped; tried again on the next pass.
                        self.link = Link::Station { ip, lost_at: Some(Instant::now()) };
                        return None;
                    }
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
            Link::Off | Link::Hotspot => None,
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
    pub fn serve(&mut self, serving: bool) -> Vec<String> {
        let Some((listener, server)) = self.server.as_mut().filter(|_| serving) else { return Vec::new() };
        let Ok((mut stream, peer)) = listener.accept() else { return Vec::new() };
        let configured = stream
            .set_nonblocking(false)
            .and_then(|()| stream.set_read_timeout(Some(IO_TIMEOUT)))
            .and_then(|()| stream.set_write_timeout(Some(IO_TIMEOUT)));
        if configured.is_ok() {
            let _ = stream.set_nodelay(true);
            let start = Instant::now();
            paperust_net::http::serve(&mut stream, server);
            log::info!("web: {peer} served in {} ms", start.elapsed().as_millis());
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        server.take_deleted()
    }
}
