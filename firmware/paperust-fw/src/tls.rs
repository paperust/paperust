//! HTTPS for the update over Wi-Fi and the book catalogs on the ESP32-S3: mbedTLS through esp-tls, with the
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
use esp_idf_svc::tls::{Config, EspAsyncTls, PollableSocket, Socket};
use paperust_net::fetch::{self, Connect, Plain, Url};
use paperust_net::http_core::Transport;

/// The longest the whole handshake takes.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(20);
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
        let limits = Limits { stop: Arc::clone(stop), deadline: Arc::new(Mutex::new(Instant::now() + HANDSHAKE_WAIT)) };
        let socket = Tcp { stream: Some(stream), limits: limits.clone() };
        let mut tls = EspAsyncTls::adopt(socket).map_err(io::Error::other)?;
        let config = Config { common_name: Some(&url.host), use_crt_bundle_attach: true, ..Config::new() };
        block_on(tls.negotiate(&url.host, &config)).map_err(|error| limits.error(error))?;
        Ok(Box::new(Tls { tls, limits }))
    }
}

/// What ends a wait: the stop of the service, or the deadline of the call.
#[derive(Clone)]
struct Limits {
    stop: Arc<AtomicBool>,
    deadline: Arc<Mutex<Instant>>,
}

impl Limits {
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
    /// A short wait before the connection is tried again, on the thread of the download, which
    /// has nothing else to do; an error once the service stops or the time is up.
    fn pause(&self) -> Poll<Result<(), EspError>> {
        if self.limits.is_stopped() || self.limits.is_past() {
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
        self.pause()
    }

    fn poll_writable(&self, _: &mut Context) -> Poll<Result<(), EspError>> {
        self.pause()
    }
}

struct Tls {
    tls: EspAsyncTls<Tcp>,
    limits: Limits,
}

impl Transport for Tls {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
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
