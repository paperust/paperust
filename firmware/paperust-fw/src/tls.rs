//! TLS on the ESP32-S3: mbedTLS through esp-tls. [`Https`] is the client of the update over Wi-Fi
//! and the book catalogs, [`Receiver`] the server of LocalSend. The client has the
//! certificate checked against the host and the root certificates of ESP-IDF. ESP-IDF does not
//! check the dates of certificates (`CONFIG_MBEDTLS_HAVE_TIME_DATE` is off), so a clock that
//! was never set, or runs on local time, does not stop a connection; an update is trusted by its
//! own signature, a catalog by its certificate alone, an expired one too. The ESP32-C3 has no
//! memory for TLS: it reads the mirror and catalogs over HTTP.
//!
//! The socket never blocks, and every wait, those of the handshake too, sees the stop and a
//! deadline ([`Tcp::pause`]); the blocking calls of esp-tls see neither.

use std::io::{self, ErrorKind};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::task::block_on;
use esp_idf_svc::sys::{ESP_ERR_TIMEOUT, EspError};
use esp_idf_svc::tls::{Config, EspAsyncTls, PollableSocket, ServerConfig, Socket, X509};
use paperust_identity::Identity;
use paperust_net::fetch::{self, Connect, Plain, Url};
use paperust_net::http_core::Transport;
use paperust_net::localsend;

/// The longest the whole handshake with a server takes.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(20);
/// The longest the whole handshake with a LocalSend sender takes: it gives up after 5 s itself.
const ACCEPT_WAIT: Duration = Duration::from_secs(5);
/// A stopped receiver still gets this long to write its last answer, as without TLS.
const STOPPED_WRITE_WAIT: Duration = Duration::from_millis(500);
/// A connection with nothing to read or no room to write is looked at again after this.
const PAUSE: Duration = Duration::from_millis(5);

/// Opens `https` with TLS and `http` without.
pub struct Https;

impl Connect for Https {
    fn connect(&self, url: &Url, stop: &Arc<AtomicBool>) -> io::Result<Box<dyn Transport>> {
        if !url.tls {
            return Plain.connect(url, stop);
        }
        let stream = fetch::open(url, stop)?;
        stream.set_nonblocking(true)?;
        let limits = Limits::new(stop, HANDSHAKE_WAIT, Duration::ZERO);
        let socket = Tcp { stream: Some(stream), limits: limits.clone() };
        let mut tls = EspAsyncTls::adopt(socket).map_err(io::Error::other)?;
        let config = Config { common_name: Some(&url.host), use_crt_bundle_attach: true, ..Config::new() };
        block_on(tls.negotiate(&url.host, &config)).map_err(|error| limits.error(error))?;
        Ok(Box::new(Tls { tls, limits }))
    }
}

/// The TLS of the LocalSend receiver, with the device's own certificate.
pub struct Receiver(Identity);

impl Receiver {
    /// The receiver with the certificate of `key` and `name`; `None` if `key` is no key.
    pub fn new(key: &[u8; paperust_identity::KEY_LEN], name: &str) -> Option<Arc<Self>> {
        Identity::from_key(key, name).map(|identity| Arc::new(Self(identity)))
    }
}

impl localsend::net::Tls for Receiver {
    fn fingerprint(&self) -> String {
        self.0.fingerprint()
    }

    fn accept(&self, stream: TcpStream, stop: &Arc<AtomicBool>) -> io::Result<Box<dyn Transport>> {
        let started = Instant::now();
        stream.set_nonblocking(true)?;
        let limits = Limits::new(stop, ACCEPT_WAIT, STOPPED_WRITE_WAIT);
        let config = ServerConfig {
            server_cert: Some(X509::der(self.0.certificate())),
            server_key: Some(X509::der(self.0.private_key())),
            ..ServerConfig::new()
        };
        let socket = Tcp { stream: Some(stream), limits: limits.clone() };
        let mut tls = EspAsyncTls::adopt(socket).map_err(io::Error::other)?;
        block_on(tls.negotiate_server(&config)).map_err(|error| limits.error(error))?;
        log::info!(
            "localsend: TLS in {} ms, {} B of the stack never used",
            started.elapsed().as_millis(),
            crate::esp_sys_ext::system::stack_high_water_mark()
        );
        Ok(Box::new(Tls { tls, limits }))
    }
}

/// What ends a wait: the stop of the service, or the deadline of the call. A write gets the
/// `grace` after the stop.
#[derive(Clone)]
struct Limits {
    stop: Arc<AtomicBool>,
    deadline: Arc<Mutex<Instant>>,
    grace: Duration,
}

impl Limits {
    fn new(stop: &Arc<AtomicBool>, wait: Duration, grace: Duration) -> Self {
        Self { stop: Arc::clone(stop), deadline: Arc::new(Mutex::new(Instant::now() + wait)), grace }
    }

    /// Brings the deadline to the end of the grace, if it is later.
    fn cut(&self) {
        let until = Instant::now() + self.grace;
        let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
        *deadline = (*deadline).min(until);
    }

    fn set(&self, wait: Duration) {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now() + wait;
    }

    fn is_past(&self) -> bool {
        Instant::now() >= *self.deadline.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// `error` of a call, or what ended its wait.
    fn error(&self, error: EspError) -> io::Error {
        if self.is_stopped() {
            ErrorKind::ConnectionAborted.into()
        } else if error.code() == ESP_ERR_TIMEOUT {
            ErrorKind::TimedOut.into()
        } else {
            io::Error::other(error)
        }
    }
}

/// The TCP connection, closed by esp-tls with its own state once that took it over.
struct Tcp {
    stream: Option<TcpStream>,
    limits: Limits,
}

impl Tcp {
    /// A short wait before the connection is tried again, on the thread of the service, which
    /// has nothing else to do; an error once the time is up. The callers look at the stop.
    fn pause(&self) -> Poll<Result<(), EspError>> {
        if self.limits.is_past() {
            return Poll::Ready(Err(EspError::from_infallible::<ESP_ERR_TIMEOUT>()));
        }
        std::thread::sleep(PAUSE);
        Poll::Ready(Ok(()))
    }
}

impl Socket for Tcp {
    fn handle(&self) -> i32 {
        self.stream.as_ref().map_or(-1, AsRawFd::as_raw_fd)
    }

    fn release(&mut self) -> Result<(), EspError> {
        if let Some(stream) = self.stream.take() {
            let _ = stream.into_raw_fd();
        }
        Ok(())
    }
}

impl PollableSocket for Tcp {
    fn poll_readable(&self, _: &mut Context) -> Poll<Result<(), EspError>> {
        if self.limits.is_stopped() {
            return Poll::Ready(Err(EspError::from_infallible::<ESP_ERR_TIMEOUT>()));
        }
        self.pause()
    }

    fn poll_writable(&self, _: &mut Context) -> Poll<Result<(), EspError>> {
        if self.limits.is_stopped() {
            self.limits.cut();
        }
        self.pause()
    }
}

struct Tls {
    tls: EspAsyncTls<Tcp>,
    limits: Limits,
}

impl Transport for Tls {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
        // A read that never waits does not look at the stop by itself.
        if self.limits.is_stopped() {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        self.limits.set(wait);
        block_on(self.tls.read(buf)).map_err(|error| self.limits.error(error))
    }

    fn write_within(&mut self, mut data: &[u8], wait: Duration) -> io::Result<()> {
        self.limits.set(wait);
        while !data.is_empty() {
            let count = block_on(self.tls.write(data)).map_err(|error| self.limits.error(error))?;
            data = data.get(count..).unwrap_or_default();
        }
        Ok(())
    }

    fn is_stopped(&self) -> bool {
        self.limits.is_stopped()
    }
}
