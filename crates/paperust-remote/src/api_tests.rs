//! The remote API over loopback: real sockets, the server polled by the loop as on the device.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use paperust_hal::storage::{StdStorage, Storage};
use paperust_platform::{Board, Profile};
use paperust_runtime::Runtime;

use crate::config::ConfigFile;
use crate::tests::{Card, Fake, fake, pass};
use crate::{Mode, Remote, Server, rle};

pub(crate) const CODE: &str = "TESTCODE";

/// A loop over the remote layer with its server on a free port of 127.0.0.1.
struct Device {
    runtime: Runtime<Remote<Fake>>,
    port: u16,
    _card: Card,
}

impl Device {
    fn new(name: &str, board: Board, profile: Profile) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let hosts = vec!["127.0.0.1".into(), format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let server = Server::new(listener, CODE, hosts, 2).unwrap();
        let card = Card::new(name, "");
        let runtime = card.runtime_with(board, Fake::new(), profile, Some(server));
        Self { runtime, port, _card: card }
    }

    /// Sends `head` (and `body`) without waiting for the answer.
    fn send(&self, head: &str, body: &[u8]) -> TcpStream {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        stream
    }

    /// A request with the code; the answer after one poll of the server.
    fn call(&mut self, method: &str, target: &str) -> Answer {
        let stream = self.send(&request(method, target, &[("X-Paperust-Code", CODE)]), b"");
        self.poll();
        read(stream)
    }

    fn post(&mut self, target: &str, form: &str) -> Answer {
        let head = format!(
            "POST {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Paperust-Code: {CODE}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n",
            self.port,
            form.len()
        );
        let stream = self.send(&head, form.as_bytes());
        self.poll();
        read(stream)
    }

    /// Posts the sign-in form of the page, from a page of `origin` if given.
    fn sign_in(&mut self, code: &str, origin: Option<&str>) -> Answer {
        let form = format!("code={code}");
        let origin = origin.map(|origin| format!("Origin: {origin}\r\n")).unwrap_or_default();
        let head = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{origin}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n",
            self.port,
            form.len()
        );
        let stream = self.send(&head, form.as_bytes());
        self.poll();
        read(stream)
    }

    /// Polls the server a few times: a connection may reach the listener's queue a moment
    /// after the client's `connect` returned.
    fn poll(&mut self) {
        for _ in 0..10 {
            self.runtime.host_mut().poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

pub(crate) fn request(method: &str, target: &str, headers: &[(&str, &str)]) -> String {
    let mut head = format!("{method} {target} HTTP/1.1\r\n");
    if !headers.iter().any(|(name, _)| *name == "Host") {
        head.push_str("Host: 127.0.0.1\r\n");
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head + "\r\n"
}

/// An answer: the status, the head and the body (chunks joined).
pub(crate) struct Answer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    }
}

pub(crate) fn read(mut stream: TcpStream) -> Answer {
    let mut all = Vec::new();
    stream.read_to_end(&mut all).unwrap();
    let split = all.windows(4).position(|window| window == b"\r\n\r\n").expect("a head");
    let head = String::from_utf8_lossy(&all[..split]).into_owned();
    let status = head[9..12].parse().unwrap();
    let mut body = all[split + 4..].to_vec();
    if head.contains("Transfer-Encoding: chunked") {
        let mut joined = Vec::new();
        let mut at = 0;
        loop {
            let end = at + body[at..].windows(2).position(|window| window == b"\r\n").unwrap();
            let len = usize::from_str_radix(std::str::from_utf8(&body[at..end]).unwrap(), 16).unwrap();
            if len == 0 {
                break;
            }
            joined.extend_from_slice(&body[end + 2..end + 2 + len]);
            at = end + 4 + len;
        }
        body = joined;
    }
    Answer { status, head, body }
}

#[test]
fn the_code_and_the_address_are_checked() {
    let mut device = Device::new("gate", Board::X4Pro, Profile::Full);
    // The page loads without the code; it asks for it.
    let stream = device.send(&request("GET", "/", &[]), b"");
    device.poll();
    let page = read(stream);
    assert_eq!(page.status, 200);
    assert!(page.header("Content-Type").unwrap().starts_with("text/html"));
    assert_eq!(page.header("Content-Encoding"), Some("gzip"));
    // A gzip member: a header of 10 bytes, deflate, then CRC-32 and the length.
    let html = miniz_oxide::inflate::decompress_to_vec(&page.body[10..page.body.len() - 8]).unwrap();
    let html = String::from_utf8(html).unwrap();
    assert!(html.contains("<title>Paperust remote</title>") && html.contains("/api/frame?format=rle"));
    let etag = page.header("ETag").unwrap().to_string();
    let stream = device.send(&request("GET", "/", &[("If-None-Match", &etag)]), b"");
    device.poll();
    let cached = read(stream);
    assert_eq!((cached.status, cached.body.len()), (304, 0));

    let stream = device.send(&request("GET", "/api/status", &[]), b"");
    device.poll();
    assert_eq!(read(stream).status, 401);

    // A code in the address is not a sign-in: the page is all it gets.
    let stream = device.send(&request("GET", "/?code=WRONG", &[]), b"");
    device.poll();
    assert_eq!(read(stream).status, 200);
    let signed = device.sign_in(&CODE.to_lowercase(), None);
    assert_eq!((signed.status, signed.header("Location")), (303, Some("/")));
    let cookie = signed.header("Set-Cookie").unwrap();
    assert!(cookie.starts_with("paperust_remote_code=TESTCODE;"), "{cookie}");
    // The file manager's cookie on the same address is not taken for this one.
    let stream = device.send(
        &request("GET", "/api/status", &[("Cookie", "paperust_code=TESTCODE; paperust_remote_code=TESTCODE")]),
        b"",
    );
    device.poll();
    assert_eq!(read(stream).status, 200);

    // Another name (DNS rebinding) or a page of another origin.
    let stream =
        device.send(&request("GET", "/api/status", &[("Host", "evil.example"), ("X-Paperust-Code", CODE)]), b"");
    device.poll();
    assert_eq!(read(stream).status, 403);
    let origin = [("Origin", "http://evil.example"), ("X-Paperust-Code", CODE)];
    let stream = device.send(&request("POST", "/api/restart", &origin), b"");
    device.poll();
    assert_eq!(read(stream).status, 403);
    assert!(!device.runtime.host().restarting());

    // Wrong codes lock the API until Power is pressed on the device.
    for guess in 1..=paperust_web::MAX_WRONG_CODES {
        let stream = device.send(&request("GET", "/api/status", &[("X-Paperust-Code", "WRONG")]), b"");
        device.poll();
        assert_eq!(read(stream).status, if guess == paperust_web::MAX_WRONG_CODES { 403 } else { 401 });
    }
    assert_eq!(device.call("GET", "/api/status").status, 403);
    fake(&mut device.runtime).events.extend([paperust_platform::InputEvent::Press(paperust_platform::Button::Power)]);
    pass(&mut device.runtime);
    assert_eq!(device.call("GET", "/api/status").status, 200);
}

#[test]
fn the_status_tells_the_board_the_frame_and_the_state() {
    let mut device = Device::new("status", Board::X4Pro, Profile::Full);
    pass(&mut device.runtime);
    let status = device.call("GET", "/api/status");
    assert_eq!((status.status, status.header("Content-Type")), (200, Some("application/json")));
    let text = status.text();
    for part in [
        "\"board\":\"x4pro\"",
        "\"image\":\"paperust-x4pro\"",
        "\"version\":\"0.0.0+remote\"",
        "\"mode\":\"remote\"",
        "\"heap\":{\"free\":100,\"largest\":50,\"psram_free\":0,\"stack_unused\":9}",
        "\"link\":null",
        "\"seq\":1,\"width\":480,\"height\":800,\"panel\":[800,480],\"gray\":false",
        "\"kept\":true",
        "\"idle\":true",
        "\"asleep\":false",
        "\"touch\":true",
        "\"queued\":0",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert_eq!(device.call("POST", "/api/status").status, 405);
    assert_eq!(device.call("GET", "/api/nothing").status, 404);
}

#[test]
fn the_frame_comes_in_every_format() {
    let mut device = Device::new("frame", Board::X4Pro, Profile::Full);
    let raw = device.call("GET", "/api/frame?format=raw");
    assert_eq!(raw.status, 200);
    assert_eq!(raw.body.len(), 48_000);
    assert_eq!(raw.body, device.runtime.host().inner().frame);
    assert_eq!(raw.header("X-Paperust-Seq"), Some("1"));
    assert_eq!(raw.header("X-Paperust-Width"), Some("800"));
    assert_eq!(raw.header("X-Paperust-Orientation"), Some("portrait"));
    assert_eq!(raw.header("ETag"), Some("\"1\""));

    let packed = device.call("GET", "/api/frame?format=rle");
    assert_eq!(rle::decoded(&packed.body, 48_000), Some(raw.body.clone()));
    let png = device.call("GET", "/api/frame");
    assert_eq!(png.header("Content-Type"), Some("image/png"));
    assert!(png.body.starts_with(b"\x89PNG"));
    let pgm = device.call("GET", "/api/frame?format=pgm");
    assert!(pgm.body.starts_with(b"P5\n480 800\n255\n"));
    assert_eq!(device.call("GET", "/api/frame?format=gif").status, 400);

    let stream = device
        .send(&request("GET", "/api/frame?format=raw", &[("X-Paperust-Code", CODE), ("If-None-Match", "\"1\"")]), b"");
    device.poll();
    let same = read(stream);
    assert_eq!((same.status, same.body.len()), (304, 0));
}

#[test]
fn a_request_for_the_next_frame_waits_for_it() {
    let mut device = Device::new("next-frame", Board::X4Pro, Profile::Full);
    // A frame after 0 is there already.
    assert_eq!(device.call("GET", "/api/frame?after=0&format=raw").status, 200);

    let waiting = device.send(&request("GET", "/api/frame?after=1&format=raw", &[("X-Paperust-Code", CODE)]), b"");
    device.poll();
    assert_eq!(device.runtime.host().server().unwrap().parked(), 1);
    device.runtime.host_mut().state_mut().inject("down").unwrap();
    pass(&mut device.runtime);
    // The next pass answers it, before its input.
    device.poll();
    let next = read(waiting);
    assert_eq!((next.status, next.header("X-Paperust-Seq")), (200, Some("2")));
    assert_eq!(device.runtime.host().server().unwrap().parked(), 0);

    // Nothing new within the wait: 204.
    let waiting = device.send(&request("GET", "/api/frame?after=2&wait=20", &[("X-Paperust-Code", CODE)]), b"");
    device.poll();
    std::thread::sleep(Duration::from_millis(30));
    device.poll();
    assert_eq!(read(waiting).status, 204);

    // Two wait at most here; a third is refused.
    let first = device.send(&request("GET", "/api/frame?after=9", &[("X-Paperust-Code", CODE)]), b"");
    let second = device.send(&request("GET", "/api/idle?wait=10000", &[("X-Paperust-Code", CODE)]), b"");
    device.runtime.host_mut().state_mut().inject("up").unwrap();
    device.poll();
    assert_eq!(device.call("GET", "/api/frame?after=9").status, 503);
    device.runtime.host_mut().server_mut().unwrap().drop_parked();
    drop((first, second));
}

#[test]
fn input_is_queued_and_idle_follows() {
    let mut device = Device::new("input", Board::X4Pro, Profile::Full);
    pass(&mut device.runtime);
    assert!(device.call("GET", "/api/idle").text().contains("\"idle\":true"));
    let queued = device.post("/api/input", "events=down%2Cup");
    assert_eq!((queued.status, queued.text()), (202, "{\"queued\":4,\"seq\":1}".to_string()));
    assert_eq!(device.call("GET", "/api/idle").status, 204, "not idle yet");

    let waiting = device.send(&request("GET", "/api/idle?wait=5000", &[("X-Paperust-Code", CODE)]), b"");
    device.poll();
    // The input is handled in one pass; the next one rests.
    pass(&mut device.runtime);
    pass(&mut device.runtime);
    let idle = read(waiting);
    assert_eq!(idle.status, 200);
    assert!(idle.text().contains("\"seq\":2"), "{}", idle.text());

    assert_eq!(device.post("/api/input", "events=jump").status, 400);
    assert_eq!(device.post("/api/input", "events=idle").status, 400);
    assert_eq!(device.post("/api/input", &format!("events={}", "up%2C".repeat(33))).status, 429);
    assert_eq!(device.call("GET", "/api/input").status, 405);
    assert_eq!(device.post("/api/display", "").status, 409);
    assert_eq!(device.call("GET", "/api/events").status, 409);

    let mut buttons = Device::new("buttons", Board::X3, Profile::Full);
    assert_eq!(buttons.post("/api/input", "events=tap:1:1").status, 409);
    assert_eq!(buttons.post("/api/input", "events=confirm").status, 202);
}

#[test]
fn sleep_wake_and_restart() {
    let mut device = Device::new("wake", Board::X4Pro, Profile::Full);
    assert_eq!(device.call("POST", "/api/wake").status, 409);
    device.post("/api/input", "events=power-hold");
    pass(&mut device.runtime);
    assert!(device.runtime.host().state().asleep());
    assert_eq!(device.post("/api/input", "events=up").status, 409);
    assert!(device.call("GET", "/api/status").text().contains("\"asleep\":true"));
    let woken = device.call("POST", "/api/wake");
    assert_eq!(woken.status, 202);
    assert!(device.runtime.host().restarting());

    let mut device = Device::new("restart", Board::X4Pro, Profile::Full);
    assert_eq!(device.call("POST", "/api/restart").status, 202);
    assert!(device.runtime.host().restarting());
}

#[test]
fn the_mode_is_kept_for_the_next_start() {
    let mut device = Device::new("mode", Board::X4Pro, Profile::Full);
    assert_eq!(device.post("/api/mode", "mode=display").status, 503, "no configuration");
    let data = device._card.0.join(paperust_app::DATA_DIR);
    let storage: Arc<dyn Storage> = Arc::new(StdStorage);
    let config = ConfigFile::open(storage.clone(), &data, &mut |bytes: &mut [u8]| bytes.fill(1)).unwrap();
    device.runtime.host_mut().state_mut().config = Some(config);

    assert_eq!(device.post("/api/mode", "mode=remote").status, 200, "already");
    assert!(!device.runtime.host().restarting());
    assert_eq!(device.post("/api/mode", "mode=sideways").status, 400);
    assert_eq!(device.post("/api/mode", "mode=display").status, 202);
    assert!(device.runtime.host().restarting());
    let reread = ConfigFile::open(storage, &data, &mut |_: &mut [u8]| unreachable!("kept")).unwrap();
    assert_eq!(reread.config().mode, Mode::Display);
}

#[test]
fn the_lite_mirror_keeps_frames_once_watched() {
    let mut device = Device::new("lite", Board::X4, Profile::Lite);
    let first = device.call("GET", "/api/frame?format=raw");
    assert_eq!(first.status, 410, "{}", first.text());
    assert!(device.call("GET", "/api/status").text().contains("\"kept\":false"));
    device.post("/api/input", "events=down");
    pass(&mut device.runtime);
    let next = device.call("GET", "/api/frame?format=raw");
    assert_eq!((next.status, next.body.len()), (200, 48_000));
    assert_eq!(next.body, device.runtime.host().inner().frame);
    assert_eq!(device.call("GET", "/api/frame?format=png").status, 415, "the C3 sends raw or rle");
    assert_eq!(device.call("GET", "/api/frame?format=rle").status, 200);
}

#[test]
fn pages_of_other_origins_cannot_lock_the_gate() {
    let mut device = Device::new("lock", Board::X4Pro, Profile::Full);
    let own = format!("http://127.0.0.1:{}", device.port);
    for _ in 0..2 * paperust_web::MAX_WRONG_CODES {
        // A link or a picture with the code in its address, and a form posted from elsewhere.
        let stream = device.send(&request("GET", "/?code=WRONG", &[]), b"");
        device.poll();
        assert_eq!(read(stream).status, 200);
        assert_eq!(device.sign_in("WRONG", Some("http://evil.example")).status, 403);
    }
    assert_eq!(device.call("GET", "/api/status").status, 200, "not locked");
    // The page's own form counts a wrong code and says so.
    let wrong = device.sign_in("WRONG", Some(&own));
    assert_eq!((wrong.status, wrong.header("Location")), (303, Some("/?wrong")));
    let right = device.sign_in(CODE, Some(&own));
    assert!(right.header("Set-Cookie").unwrap().starts_with("paperust_remote_code=TESTCODE;"));
}

#[test]
fn a_client_without_the_code_is_refused_before_its_body() {
    let mut device = Device::new("body", Board::X4Pro, Profile::Full);
    // Ten megabytes announced, none sent: the answer comes from the headers alone, at once.
    let head = "POST /api/input HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 10000000\r\n\r\n";
    let stream = device.send(head, b"");
    std::thread::sleep(Duration::from_millis(20));
    let started = std::time::Instant::now();
    device.poll();
    assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
    assert_eq!(read(stream).status, 401);

    // With the code, a body past the cap ends the connection without an answer.
    let head = format!(
        "POST /api/input HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Paperust-Code: {CODE}\r\nContent-Type: multipart/form-data; boundary=b\r\nContent-Length: 200000\r\n\r\n"
    );
    let mut body = b"--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"f\"\r\n\r\n".to_vec();
    body.resize(200_000, b'x');
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, device.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    let writer = {
        let mut stream = stream.try_clone().unwrap();
        std::thread::spawn(move || {
            let _ = stream.write_all(&body);
        })
    };
    device.poll();
    let mut answer = Vec::new();
    let _ = std::io::Read::read_to_end(&mut stream, &mut answer);
    assert!(answer.is_empty(), "{}", String::from_utf8_lossy(&answer));
    let _ = writer.join();
    assert_eq!(device.call("GET", "/api/status").status, 200);
}
