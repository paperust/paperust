//! The test image (feature `cable`, docs/CABLE.md): the board wrapped by
//! `paperust_remote::Cable`, whose requests come over the USB port that carries the log. In every
//! other image [`wrap`] and [`board`] hand the board through.

#[cfg(all(feature = "cable", feature = "remote"))]
compile_error!("the test image and the remote image are two images");

/// Mount point of the SD card.
pub const SD_MOUNT: &str = "/sd";
/// The folder the reader takes for its card; `std::fs` works below it. The test image keeps to a
/// folder of its own: the books, the settings and the networks of the card's owner stay as they
/// are, and out of reach of a test.
pub const SD_ROOT: &str = if cfg!(feature = "cable") { "/sd/paperust-test" } else { SD_MOUNT };

/// Makes [`SD_ROOT`] on a mounted card.
pub fn make_root() {
    #[cfg(feature = "cable")]
    if let Err(error) = paperust_remote::cable::prepare(std::path::Path::new(SD_ROOT)) {
        log::error!("cable: no folder {SD_ROOT}: {error}");
    }
}

#[cfg(not(feature = "cable"))]
pub fn wrap<H>(host: H, _: paperust_platform::Board, _: &str) -> H {
    host
}

/// The board of the loop.
#[cfg(not(feature = "cable"))]
pub fn board<H>(host: &mut H) -> &mut H {
    host
}

/// When the timer ends the sleep that starts now; `None`: only Power does.
#[cfg(not(feature = "cable"))]
pub fn wake_after() -> Option<std::time::Duration> {
    None
}

#[cfg(feature = "cable")]
pub use port::{board, wake_after, wrap};

#[cfg(feature = "cable")]
mod port {
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use paperust_platform::Board;
    use paperust_remote::cable::{Lines, PROTOCOL};
    use paperust_remote::{Cable, Facts, State};
    use paperust_runtime::Host;

    use crate::esp_sys_ext::{heap, system};
    use crate::{app_desc, cable};

    /// The driver's buffers: a request waits here while its thread is busy; the client sends the
    /// next one after the answer.
    const RX_BUFFER: usize = 2560;
    const TX_BUFFER: usize = 1024;
    /// The stack of the thread that puts lines together.
    const STACK: usize = 4096;

    /// `host` driven over the USB port.
    pub fn wrap<H: Host>(host: H, board: Board, image: &str) -> Cable<H> {
        let (lines_out, lines) = mpsc::channel();
        let installed = system::usb_serial_jtag_install(RX_BUFFER, TX_BUFFER);
        if installed == esp_idf_svc::sys::ESP_OK {
            std::thread::Builder::new()
                .name("cable".into())
                .stack_size(STACK)
                .spawn(move || {
                    let mut lines = Lines::default();
                    let mut bytes = [0; 64];
                    let mut open = true;
                    while open {
                        let len = system::usb_serial_jtag_read(&mut bytes, Duration::from_millis(100));
                        lines.take(&bytes[..len], |line| open &= lines_out.send(line).is_ok());
                    }
                })
                .expect("the cable thread starts");
        } else {
            log::error!("cable: no USB driver ({installed}); nothing can be asked");
        }
        let facts = Facts {
            board,
            image: image.into(),
            version: app_desc::version!().into(),
            heap: heap::for_status,
            remote_mode: true,
            address: || None,
        };
        log::info!("cable: {PROTOCOL}, the card is {}", cable::SD_ROOT);
        Cable::new(host, State::new(facts, board.profile()), cable::SD_ROOT, lines, |line| {
            // One write, which the console's lock keeps whole between lines of the log.
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        })
        .with_timer(|seconds| WAKE_AFTER.store(seconds, Ordering::Relaxed))
    }

    /// Seconds after which the timer ends the next sleep; 0: only Power does.
    static WAKE_AFTER: AtomicU32 = AtomicU32::new(0);

    pub fn wake_after() -> Option<Duration> {
        let seconds = WAKE_AFTER.load(Ordering::Relaxed);
        (seconds > 0).then(|| Duration::from_secs(seconds.into()))
    }

    /// The board under the cable.
    pub fn board<H: Host>(host: &mut Cable<H>) -> &mut H {
        host.inner_mut()
    }
}
