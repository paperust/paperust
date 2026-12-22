//! The firmware update over Wi-Fi, up to the image on the card: reads the signed manifest of
//! the latest release (`paperust_platform::firmware::release`) from the first source that
//! gives a good one, tells whether it is newer than the running version, and downloads the
//! image of this board into the data folder. The image is taken only with the size and the
//! SHA-256 of the manifest; installing it is the update from the card, with all its checks.
//!
//! The platform steps a [`Driver`] from its main loop; the network runs on a thread. A source
//! may be read over plain HTTP: the manifest's signature covers the version and the image, so
//! whoever answers can only hold an update back.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use paperust_app::{ReleaseFailure, ReleaseStatus, Service};
use paperust_net::fetch::{self, Connect, FetchError, Url};
use paperust_platform::firmware::APP_SLOT_SIZE;
use paperust_platform::firmware::release::{self, FileDigest, Release, ReleaseImage, Version};
use paperust_platform::firmware::signature::TrustedKey;

/// The folder of the latest release on GitHub: `https` alone.
pub const GITHUB: &str = "https://github.com/paperust/paperust/releases/latest/download/";
/// Its mirror, for a board without TLS and for when GitHub does not answer.
pub const MIRROR: &str = "http://dl.paperust.com/firmware/";

/// The downloaded image in the data folder, and its name until all of it is there and checked.
pub const IMAGE_FILE: &str = "update.bin";
pub const PART_FILE: &str = "update.bin.part";

/// Dropping a job waits this long for its thread; name resolution can hold it longer.
const JOIN_WAIT: Duration = Duration::from_secs(2);
/// News of the progress at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// What a board needs for an update.
#[derive(Clone)]
pub struct Options {
    /// The folders tried in order, each ending in `/`.
    pub sources: Vec<String>,
    pub connect: Arc<dyn Connect + Send + Sync>,
    pub keys: &'static [TrustedKey],
    /// The name after `paperust-` in the descriptor of this board's images.
    pub board: &'static str,
    /// The running version.
    pub running: &'static str,
    /// The data folder of the card.
    pub folder: PathBuf,
    pub stack_size: usize,
    /// Called on the thread as it ends, such as to log its stack.
    pub at_end: Option<fn()>,
}

/// A release found by a check, for the download after it.
#[derive(Debug, Clone)]
struct Found {
    /// The source its manifest came from, tried first.
    source: usize,
    image: ReleaseImage,
}

enum News {
    Status(ReleaseStatus),
    Found(Found, ReleaseStatus),
}

static THREADS: AtomicUsize = AtomicUsize::new(0);

/// How many threads of the update still run, stopped or not: the platform waits for 0 before it
/// unmounts the card, as for `paperust_net::workers_running`.
pub fn threads_running() -> usize {
    THREADS.load(Ordering::Acquire)
}

/// Counts a thread until it ends.
struct Counted;

impl Counted {
    fn enter() -> Self {
        THREADS.fetch_add(1, Ordering::AcqRel);
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        THREADS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A check or a download on its thread.
struct Job {
    service: Service,
    news: Receiver<News>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    fn start(service: Service, options: Options, found: Option<Found>) -> io::Result<Job> {
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, news) = sync_channel(4);
        let flag = Arc::clone(&stop);
        let counted = Counted::enter();
        let thread =
            std::thread::Builder::new().name("update".into()).stack_size(options.stack_size).spawn(move || {
                let _counted = counted;
                let last = match found {
                    None => check(&options, &flag),
                    Some(found) => download(&options, &found, &flag, &sender),
                };
                if !flag.load(Ordering::Relaxed) {
                    let _ = sender.send(last);
                }
                if let Some(at_end) = options.at_end {
                    at_end();
                }
            })?;
        Ok(Job { service, news, stop, thread: Some(thread) })
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(thread) = self.thread.take() else { return };
        let deadline = Instant::now() + JOIN_WAIT;
        while !thread.is_finished() && Instant::now() < deadline {
            // A thread waiting to tell its news ends too.
            while self.news.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

/// Runs the service the screen wants, once each time it wants it.
#[derive(Default)]
pub struct Driver {
    job: Option<Job>,
    /// The service whose end was told, until the screen wants another.
    ended: Option<Service>,
    found: Option<Found>,
}

impl Driver {
    /// Starts, follows or stops the work for `service`; its next news. Services other than the
    /// two of the update count as none.
    pub fn step(&mut self, service: Option<Service>, options: impl FnOnce() -> Options) -> Option<ReleaseStatus> {
        let service = service.filter(|service| matches!(service, Service::ReleaseCheck | Service::ReleaseDownload));
        if self.ended != service {
            self.ended = None;
        }
        if self.job.as_ref().is_some_and(|job| Some(job.service) != service) {
            self.job = None;
        }
        let service = service.filter(|_| self.ended.is_none())?;
        let Some(job) = &self.job else {
            if threads_running() > 0 {
                // A stopped thread that outlived `JOIN_WAIT` may still hold the part file.
                return None;
            }
            let found = if service == Service::ReleaseDownload { Some(self.found.clone()?) } else { None };
            match Job::start(service, options(), found) {
                Ok(job) => self.job = Some(job),
                Err(error) => {
                    log::warn!("update: no thread ({error})");
                    self.ended = Some(service);
                    return Some(ReleaseStatus::Failed(ReleaseFailure::Network));
                }
            }
            return None;
        };
        let status = match job.news.try_recv() {
            Ok(News::Status(status)) => status,
            Ok(News::Found(found, status)) => {
                self.found = Some(found);
                status
            }
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => ReleaseStatus::Failed(ReleaseFailure::Network),
        };
        if !matches!(status, ReleaseStatus::Receiving { .. }) {
            self.job = None;
            self.ended = Some(service);
        }
        Some(status)
    }

    /// Whether a check or a download is under way; a stopped thread may still end
    /// ([`threads_running`]).
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
}

/// The program as servers see it: no version and nothing of the device.
const AGENT: &str = "paperust";

fn failed(failure: ReleaseFailure) -> News {
    News::Status(ReleaseStatus::Failed(failure))
}

/// Of two failures, the one to tell: a source that answered with something wrong says more
/// than one that did not answer.
fn worse(old: ReleaseFailure, new: ReleaseFailure) -> ReleaseFailure {
    if old == ReleaseFailure::Network { new } else { old }
}

fn check(options: &Options, stop: &Arc<AtomicBool>) -> News {
    // Left by a power cut during a download or its update.
    for name in [PART_FILE, IMAGE_FILE] {
        let _ = fs::remove_file(options.folder.join(name));
    }
    let mut failure = ReleaseFailure::Network;
    for (source, base) in options.sources.iter().enumerate() {
        match manifest(options, base, stop) {
            Ok(release) => return judge(options, source, release),
            Err(error) => failure = worse(failure, error),
        }
    }
    failed(failure)
}

fn manifest(options: &Options, base: &str, stop: &Arc<AtomicBool>) -> Result<Release, ReleaseFailure> {
    let url = Url::parse(&format!("{base}{}", release::FILE)).ok_or(ReleaseFailure::Network)?;
    let mut text = Vec::new();
    fetch::get(&*options.connect, &url, AGENT, release::MAX_SIZE as u64, stop, &mut |data| {
        text.extend_from_slice(data);
        Ok(())
    })
    .map_err(|error| {
        log::warn!("update: manifest from {}: {error}", url.host);
        ReleaseFailure::Network
    })?;
    release::read(&text, options.board, options.keys).map_err(|error| {
        log::warn!("update: manifest from {}: {error}", url.host);
        ReleaseFailure::NotTrusted
    })
}

fn judge(options: &Options, source: usize, release: Release) -> News {
    let running = options.running.to_string();
    log::info!("update: release {}, running {running}", release.version);
    let newer = Version::parse(options.running).is_some_and(|running| release.version > running);
    match release.image {
        Some(image) if newer && image.size <= APP_SLOT_SIZE => {
            let status = ReleaseStatus::Found { running, version: release.version.to_string(), size: image.size };
            News::Found(Found { source, image }, status)
        }
        _ => News::Status(ReleaseStatus::Current { running }),
    }
}

fn download(options: &Options, found: &Found, stop: &Arc<AtomicBool>, news: &SyncSender<News>) -> News {
    let part = options.folder.join(PART_FILE);
    let mut failure = ReleaseFailure::Network;
    let others = (0..options.sources.len()).filter(|&source| source != found.source);
    for source in std::iter::once(found.source).chain(others) {
        let Some(base) = options.sources.get(source) else { continue };
        let result = image(options, base, &found.image, &part, stop, news);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match result {
            Ok(()) => {
                let image = options.folder.join(IMAGE_FILE);
                let _ = fs::remove_file(&image);
                if let Err(error) = fs::rename(&part, &image) {
                    log::warn!("update: {error}");
                    failure = ReleaseFailure::Card;
                    break;
                }
                return News::Status(ReleaseStatus::Ready { image });
            }
            Err(ReleaseFailure::Card) => {
                failure = ReleaseFailure::Card;
                break;
            }
            Err(error) => failure = worse(failure, error),
        }
    }
    let _ = fs::remove_file(&part);
    failed(failure)
}

/// The image `wanted` from `base` into the file `part`, on the card for good.
fn image(
    options: &Options,
    base: &str,
    wanted: &ReleaseImage,
    part: &Path,
    stop: &Arc<AtomicBool>,
    news: &SyncSender<News>,
) -> Result<(), ReleaseFailure> {
    let url = Url::parse(&format!("{base}{}", wanted.file)).ok_or(ReleaseFailure::Network)?;
    let card = |error: io::Error| {
        log::warn!("update: {}: {error}", part.display());
        ReleaseFailure::Card
    };
    fs::create_dir_all(&options.folder).map_err(card)?;
    let mut file = File::create(part).map_err(card)?;
    let mut digest = FileDigest::default();
    let (mut received, mut told) = (0, Instant::now());
    let result = fetch::get(&*options.connect, &url, AGENT, wanted.size, stop, &mut |data| {
        file.write_all(data)?;
        digest.update(data);
        received += data.len() as u64;
        if told.elapsed() >= PROGRESS_EVERY {
            told = Instant::now();
            // Dropped while the main loop is busy: the next one replaces it.
            let _ = news.try_send(News::Status(ReleaseStatus::Receiving { received, total: wanted.size }));
        }
        Ok(())
    });
    match result {
        Ok(size) if size == wanted.size && digest.finish() == wanted.sha256 => file.sync_all().map_err(card),
        Ok(_) | Err(FetchError::TooLarge) => {
            log::warn!("update: the image from {} is not the one of the manifest", url.host);
            Err(ReleaseFailure::NotTrusted)
        }
        Err(FetchError::Sink(error)) => Err(card(error)),
        Err(error) => {
            log::warn!("update: image from {}: {error}", url.host);
            Err(ReleaseFailure::Network)
        }
    }
}

#[cfg(test)]
mod tests;
