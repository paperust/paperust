use super::*;
use std::collections::HashMap;
use std::io::Read;
use std::net::TcpListener;
use std::sync::Mutex;

use ed25519_compact::{KeyPair, Seed};
use paperust_net::fetch::Plain;

/// The public half of the key of seed 7, which these tests trust.
fn keys() -> &'static [TrustedKey] {
    let public = *KeyPair::from_seed(Seed::new([7; 32])).pk;
    Box::leak(Box::new([TrustedKey { name: "test", public }]))
}

fn manifest_by(seed: u8, version: &str, image: &[u8]) -> Vec<u8> {
    let pair = KeyPair::from_seed(Seed::new([seed; 32]));
    let mut digest = FileDigest::default();
    digest.update(image);
    let entry = ReleaseImage { size: image.len() as u64, sha256: digest.finish(), file: "x4pro.bin".to_string() };
    let key = paperust_platform::firmware::signature::KeyId::of(&pair.pk);
    let version = Version::parse(version).unwrap();
    release::write(version, &[("x4pro", entry)], key, |message| *pair.sk.sign(message, None)).into_bytes()
}

fn image() -> Vec<u8> {
    (0..300_000u32).map(|n| (n * 7) as u8).collect()
}

/// A server of `files` under `/r/`, answering 404 to the rest; the paths asked for.
fn server(files: Vec<(&str, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/r/", listener.local_addr().unwrap());
    let files: HashMap<String, Vec<u8>> = files.into_iter().map(|(name, data)| (format!("/r/{name}"), data)).collect();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
                request.push(byte[0]);
            }
            let request = String::from_utf8(request).unwrap();
            let path = request.split(' ').nth(1).unwrap_or_default().to_string();
            let (status, body) = files.get(&path).map_or(("404 Not Found", &[][..]), |data| ("200 OK", data));
            log.lock().unwrap().push(path);
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
        }
    });
    (base, asked)
}

fn options(name: &str, sources: &[&str]) -> Options {
    let folder = std::env::temp_dir().join(format!("paperust-update-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    Options {
        sources: sources.iter().map(ToString::to_string).collect(),
        connect: Arc::new(Plain),
        keys: keys(),
        board: "x4pro",
        running: "0.1.0",
        folder,
        stack_size: 256 * 1024,
        at_end: None,
    }
}

/// Steps `driver` for `service` until its end; progress is left out.
fn run(driver: &mut Driver, service: Service, options: &Options) -> ReleaseStatus {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match driver.step(Some(service), || options.clone()) {
            Some(ReleaseStatus::Receiving { .. }) => {}
            Some(status) => {
                assert_eq!(driver.step(Some(service), || options.clone()), None, "told once");
                assert_eq!(driver.step(None, || options.clone()), None);
                return status;
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
        assert!(Instant::now() < deadline);
    }
}

fn found(version: &str) -> ReleaseStatus {
    ReleaseStatus::Found { running: "0.1.0".into(), version: version.into(), size: image().len() as u64 }
}

const FAILED_NETWORK: ReleaseStatus = ReleaseStatus::Failed(ReleaseFailure::Network);
const NOT_TRUSTED: ReleaseStatus = ReleaseStatus::Failed(ReleaseFailure::NotTrusted);

#[test]
fn a_newer_release_is_found_and_downloaded() {
    let (base, _) = server(vec![(release::FILE, manifest_by(7, "0.2.0", &image())), ("x4pro.bin", image())]);
    let options = options("newer", &[&base]);
    let mut driver = Driver::default();
    assert_eq!(run(&mut driver, Service::ReleaseCheck, &options), found("0.2.0"));
    let file = options.folder.join(IMAGE_FILE);
    assert_eq!(run(&mut driver, Service::ReleaseDownload, &options), ReleaseStatus::Ready { image: file.clone() });
    assert!(fs::read(&file).unwrap() == image());
    assert!(!options.folder.join(PART_FILE).exists());
    // Again, over the image of the last time.
    assert_eq!(run(&mut driver, Service::ReleaseCheck, &options), found("0.2.0"));
    assert_eq!(run(&mut driver, Service::ReleaseDownload, &options), ReleaseStatus::Ready { image: file });
    fs::remove_dir_all(&options.folder).unwrap();
}

#[test]
fn the_same_and_an_older_version_are_no_update() {
    for version in ["0.1.0", "0.0.9"] {
        let (base, _) = server(vec![(release::FILE, manifest_by(7, version, &image()))]);
        let options = options("older", &[&base]);
        let status = run(&mut Driver::default(), Service::ReleaseCheck, &options);
        assert_eq!(status, ReleaseStatus::Current { running: "0.1.0".into() });
    }
    // A newer release without an image for this board.
    let (base, _) = server(vec![(release::FILE, manifest_by(7, "0.2.0", &image()))]);
    let options = Options { board: "xteink_c3", ..options("board", &[&base]) };
    let status = run(&mut Driver::default(), Service::ReleaseCheck, &options);
    assert_eq!(status, ReleaseStatus::Current { running: "0.1.0".into() });
}

#[test]
fn the_next_source_answers_for_one_that_fails() {
    let (empty, _) = server(vec![]);
    let (forged, _) = server(vec![(release::FILE, manifest_by(8, "9.0.0", &image()))]);
    let (good, asked) = server(vec![(release::FILE, manifest_by(7, "0.2.0", &image())), ("x4pro.bin", image())]);
    let all = options("mirror", &["https://no.tls.here/", &empty, &forged, &good]);
    let mut driver = Driver::default();
    assert_eq!(run(&mut driver, Service::ReleaseCheck, &all), found("0.2.0"));
    assert!(matches!(run(&mut driver, Service::ReleaseDownload, &all), ReleaseStatus::Ready { .. }));
    // The image came at once from the source of the manifest.
    assert_eq!(*asked.lock().unwrap(), [format!("/r/{}", release::FILE), "/r/x4pro.bin".to_string()]);
    fs::remove_dir_all(&all.folder).unwrap();

    let only = |sources: &[&str]| run(&mut Driver::default(), Service::ReleaseCheck, &options("none", sources));
    assert_eq!(only(&[&empty]), FAILED_NETWORK);
    assert_eq!(only(&[&empty, &forged]), NOT_TRUSTED);
    assert_eq!(only(&[&forged, &empty]), NOT_TRUSTED);
    assert_eq!(only(&[]), FAILED_NETWORK);
}

#[test]
fn an_image_that_is_not_the_one_of_the_manifest_is_refused() {
    let manifest = manifest_by(7, "0.2.0", &image());
    let mut changed = image();
    changed[100_000] ^= 1;
    let mut longer = image();
    longer.push(0);
    let shorter = image()[1..].to_vec();
    for bad in [changed, longer, shorter] {
        let (base, _) = server(vec![(release::FILE, manifest.clone()), ("x4pro.bin", bad.clone())]);
        let options = options("changed", &[&base]);
        let mut driver = Driver::default();
        run(&mut driver, Service::ReleaseCheck, &options);
        assert_eq!(run(&mut driver, Service::ReleaseDownload, &options), NOT_TRUSTED);
        assert_eq!(fs::read_dir(&options.folder).unwrap().count(), 0, "nothing stays on the card");

        // A mirror with the right image makes up for it.
        let (good, _) = server(vec![("x4pro.bin", image())]);
        let both = Options { sources: vec![base, good], ..options.clone() };
        let mut driver = Driver::default();
        run(&mut driver, Service::ReleaseCheck, &both);
        assert!(matches!(run(&mut driver, Service::ReleaseDownload, &both), ReleaseStatus::Ready { .. }));
        fs::remove_dir_all(&options.folder).unwrap();
    }
}

#[test]
fn a_card_that_does_not_take_the_image_ends_the_download() {
    let (base, _) = server(vec![(release::FILE, manifest_by(7, "0.2.0", &image())), ("x4pro.bin", image())]);
    let options = options("card", &[&base]);
    let mut driver = Driver::default();
    run(&mut driver, Service::ReleaseCheck, &options);
    // A file where the folder should be.
    fs::write(&options.folder, b"").unwrap();
    let status = run(&mut driver, Service::ReleaseDownload, &options);
    assert_eq!(status, ReleaseStatus::Failed(ReleaseFailure::Card));
    fs::remove_file(&options.folder).unwrap();
}

#[test]
fn a_download_without_a_check_does_not_start_and_leaving_stops_one() {
    let options = options("stop", &["http://127.0.0.1:1/"]);
    let mut driver = Driver::default();
    assert_eq!(driver.step(Some(Service::ReleaseDownload), || options.clone()), None);
    assert!(!driver.running());
    // A server that takes the connection and says nothing.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let silent = Options { sources: vec![format!("http://{}/", listener.local_addr().unwrap())], ..options };
    // The threads of the other tests end first.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !driver.running() && Instant::now() < deadline {
        assert_eq!(driver.step(Some(Service::ReleaseCheck), || silent.clone()), None);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(driver.running());
    let started = Instant::now();
    assert_eq!(driver.step(Some(Service::Time), || silent.clone()), None);
    assert!(!driver.running() && started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_check_waits_for_the_thread_of_the_one_before() {
    static ENTERED: AtomicUsize = AtomicUsize::new(0);
    static OPEN: AtomicBool = AtomicBool::new(false);
    /// Name resolution that a stop does not end.
    struct Stuck;
    impl Connect for Stuck {
        fn connect(&self, _: &Url, _: &Arc<AtomicBool>) -> io::Result<Box<dyn paperust_net::http_core::Transport>> {
            ENTERED.fetch_add(1, Ordering::SeqCst);
            while !OPEN.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(io::ErrorKind::TimedOut.into())
        }
    }
    let options = Options { connect: Arc::new(Stuck), ..options("stuck", &["http://127.0.0.1:1/"]) };
    let mut driver = Driver::default();
    let until = |driver: &mut Driver, entered| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while ENTERED.load(Ordering::SeqCst) < entered {
            driver.step(Some(Service::ReleaseCheck), || options.clone());
            std::thread::sleep(Duration::from_millis(5));
            assert!(Instant::now() < deadline);
        }
    };
    until(&mut driver, 1);
    driver.step(None, || options.clone());
    assert!(!driver.running() && threads_running() > 0, "stopped, its thread is still there");
    for _ in 0..20 {
        assert_eq!(driver.step(Some(Service::ReleaseCheck), || options.clone()), None);
        assert!(!driver.running());
    }
    OPEN.store(true, Ordering::SeqCst);
    until(&mut driver, 2);
}
