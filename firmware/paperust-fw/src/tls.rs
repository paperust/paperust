//! HTTPS for the update over Wi-Fi on the ESP32-S3: mbedTLS through esp-tls, with the
//! certificate checked against the host and the root certificates of ESP-IDF. ESP-IDF does not
//! check the dates of certificates (`CONFIG_MBEDTLS_HAVE_TIME_DATE` is off), so a clock that
//! was never set, or runs on local time, does not stop an update; what is downloaded is
//! trusted by its own signature. The ESP32-C3 has no memory for TLS and reads the mirror.

use std::io::{self, ErrorKind};
use std::mem::ManuallyDrop;
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use esp_idf_svc::sys::{self, EspError};
use esp_idf_svc::tls::{Config, EspTls, Socket};
use paperust_net::fetch::{self, Connect, Plain, Url};
use paperust_net::http_core::Transport;

/// The longest the handshake waits for the server.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(15);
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
        stream.set_read_timeout(Some(HANDSHAKE_WAIT))?;
        stream.set_write_timeout(Some(HANDSHAKE_WAIT))?;
        let stream = Arc::new(ManuallyDrop::new(stream));
        let mut tls = EspTls::adopt(Tcp(Arc::clone(&stream))).map_err(io::Error::other)?;
        let config = Config {
            common_name: Some(&url.host),
            use_crt_bundle_attach: true,
            timeout_ms: HANDSHAKE_WAIT.as_millis() as u32,
            ..Config::new()
        };
        tls.negotiate(&url.host, &config).map_err(io::Error::other)?;
        // mbedTLS tells a wait from a failure only on a socket that does not block.
        stream.set_nonblocking(true)?;
        Ok(Box::new(Tls { tls, stop: Arc::clone(stop) }))
    }
}

/// The TCP connection. esp-tls closes it with its own state, so it is never closed from here.
struct Tcp(Arc<ManuallyDrop<TcpStream>>);

impl Socket for Tcp {
    fn handle(&self) -> i32 {
        self.0.as_raw_fd()
    }

    fn release(&mut self) -> Result<(), EspError> {
        Ok(())
    }
}

struct Tls {
    tls: EspTls<Tcp>,
    stop: Arc<AtomicBool>,
}

/// Nothing to read, or no room to write.
fn is_wait(error: &EspError) -> bool {
    matches!(error.code(), sys::ESP_TLS_ERR_SSL_WANT_READ | sys::ESP_TLS_ERR_SSL_WANT_WRITE)
}

impl Tls {
    /// Repeats `step` until it moves bytes, `wait` passed or the service stops.
    fn retry(
        &mut self,
        wait: Duration,
        mut step: impl FnMut(&mut EspTls<Tcp>) -> Result<usize, EspError>,
    ) -> io::Result<usize> {
        let started = Instant::now();
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            match step(&mut self.tls) {
                Ok(count) => return Ok(count),
                Err(error) if is_wait(&error) && started.elapsed() < wait => std::thread::sleep(PAUSE),
                Err(error) if is_wait(&error) => return Err(ErrorKind::TimedOut.into()),
                Err(error) => return Err(io::Error::other(error)),
            }
        }
    }
}

impl Transport for Tls {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
        self.retry(wait, |tls| tls.read(buf))
    }

    fn write_within(&mut self, mut data: &[u8], wait: Duration) -> io::Result<()> {
        while !data.is_empty() {
            let count = self.retry(wait, |tls| tls.write(data))?;
            data = data.get(count..).unwrap_or_default();
        }
        Ok(())
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}
