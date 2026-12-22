//! Display mode over loopback: frames sent by a client reach the fake board, buttons reach the
//! client.

use std::io::Write;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use paperust_hal::RefreshMode;
use paperust_hal::storage::{StdStorage, Storage};
use paperust_platform::{Board, Button, InputEvent, Profile};

use crate::api_tests::{Answer, CODE, read, request};
use crate::config::ConfigFile;
use crate::display::{CardPlanes, Display, MemoryPlanes, PlaneStore, STATUS_MS, event_name};
use crate::tests::{Call, Card, Fake, facts};
use crate::{Link, LinkKind, Mode, Server, State, rle};

/// 800 × 480: 100 bytes a row.
const PLANE: usize = 48_000;

struct Device {
    display: Display<Fake>,
    port: u16,
    card: Card,
}

impl Device {
    fn new(name: &str, profile: Profile, planes: Box<dyn PlaneStore>) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Server::new(listener, CODE, vec!["127.0.0.1".into()], 2).unwrap();
        let mut state = State::new(facts(Board::X4Pro), profile);
        state.link = Some(Link {
            kind: LinkKind::Hotspot,
            ssid: "Paperust".into(),
            ip: "10.0.0.1".into(),
            heard: Vec::new(),
            password: Some("SECRETPASS".into()),
        });
        let card = Card::new(&format!("display-{name}"), "");
        let mut counter = 0u8;
        let random = Box::new(move |bytes: &mut [u8]| {
            for byte in bytes {
                counter = counter.wrapping_add(1);
                *byte = counter;
            }
        });
        let mut display = Display::new(Fake::new(), state, planes).with_server(server).with_random(random);
        display.start();
        Self { display, port, card }
    }

    fn fake(&mut self) -> &mut Fake {
        self.display.host_mut()
    }

    fn poll(&mut self) {
        for _ in 0..10 {
            self.display.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn send(&self, head: &str, body: &[u8]) -> TcpStream {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        stream
    }

    fn call(&mut self, method: &str, target: &str) -> Answer {
        let stream = self.send(&request(method, target, &[("X-Paperust-Code", CODE)]), b"");
        self.poll();
        read(stream)
    }

    /// `POST /api/display?query` with `frame` as the multipart file field.
    fn upload(&mut self, query: &str, frame: &[u8]) -> Answer {
        let mut body = b"--XyZ\r\nContent-Disposition: form-data; name=\"frame\"; filename=\"frame.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n".to_vec();
        body.extend_from_slice(frame);
        body.extend_from_slice(b"\r\n--XyZ--\r\n");
        let head = format!(
            "POST /api/display?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Paperust-Code: {CODE}\r\nContent-Type: multipart/form-data; boundary=XyZ\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let stream = self.send(&head, &body);
        self.poll();
        read(stream)
    }

    /// The board's events, then a pass of the loop.
    fn press(&mut self, events: &[InputEvent]) {
        self.fake().events.extend(events.iter().copied());
        self.display.pass();
    }

    fn mirrored(&self) -> Vec<u8> {
        self.display.state().mirror.frame().unwrap().raw().into_owned()
    }
}

fn pattern(seed: u8) -> Vec<u8> {
    (0..PLANE).map(|index| if index % 300 < 200 { 0xFF } else { (index as u8).wrapping_mul(seed) }).collect()
}

#[test]
fn the_status_screen_comes_first_and_tells_how_to_connect() {
    let mut device = Device::new("status", Profile::Full, Box::new(MemoryPlanes::default()));
    let status = device.mirrored();
    assert_eq!(device.fake().frame, status);
    assert!(status.iter().any(|byte| *byte != 0xFF), "text on it");
    assert_eq!(device.fake().calls.first(), Some(&Call::Light(0)));
    let text = device.call("GET", "/api/status").text();
    assert!(text.contains("\"mode\":\"display\""), "{text}");
    assert!(text.contains("\"link\":{\"kind\":\"hotspot\",\"ssid\":\"Paperust\",\"ip\":\"10.0.0.1\"}"), "{text}");
}

#[test]
fn a_mono_frame_is_shown_as_sent_raw_or_packed() {
    let mut device = Device::new("mono", Profile::Full, Box::new(MemoryPlanes::default()));
    let frame = pattern(3);
    let shown = device.upload("format=raw&refresh=fast", &frame);
    assert_eq!((shown.status, shown.text()), (200, "{\"seq\":2}".to_string()));
    assert_eq!(device.fake().frame, frame);
    assert_eq!(device.fake().calls.last(), Some(&Call::Show(RefreshMode::Fast)));
    assert_eq!(device.mirrored(), frame);

    let other = pattern(7);
    assert_eq!(device.upload("format=rle", &rle::encoded(&other)).status, 200);
    assert_eq!(device.fake().frame, other);
    assert_eq!(device.fake().calls.last(), Some(&Call::Show(RefreshMode::Full)), "full by default");
    let raw = device.call("GET", "/api/frame?format=raw");
    assert_eq!(raw.body, other);
}

#[test]
fn frames_of_the_wrong_size_or_format_are_refused() {
    let mut device = Device::new("refused", Profile::Full, Box::new(MemoryPlanes::default()));
    let before = device.display.state().mirror.seq();
    assert_eq!(device.upload("", &[0xFF; 100]).status, 413);
    assert_eq!(device.upload("", &[0xFF; PLANE + 1]).status, 413);
    assert_eq!(device.upload("format=rle", &[3, 1, 2]).status, 413, "cut inside a run");
    assert_eq!(device.upload("format=gif", &[0xFF; PLANE]).status, 415);
    assert_eq!(device.upload("refresh=slow", &[0xFF; PLANE]).status, 400);
    assert_eq!(device.upload("orientation=up", &[0xFF; PLANE]).status, 400);
    let no_frame = format!(
        "POST /api/display HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Paperust-Code: {CODE}\r\nContent-Length: 0\r\n\r\n"
    );
    let stream = device.send(&no_frame, b"");
    device.poll();
    assert_eq!(read(stream).status, 400);
    assert_eq!(device.display.state().mirror.seq(), before, "nothing shown");
    // Without the code, the upload is not even taken.
    let stream = device.send(&request("POST", "/api/display", &[]), b"");
    device.poll();
    assert_eq!(read(stream).status, 401);
    assert_eq!(device.call("POST", "/api/input").status, 409);
    assert_eq!(device.call("GET", "/api/idle").status, 409);
    assert_eq!(device.call("GET", "/api/display").status, 405);
}

fn gray_planes() -> Vec<u8> {
    let mut planes = pattern(5);
    planes.extend(vec![0u8; PLANE]);
    planes.extend((0..PLANE).map(|index| (index % 7) as u8));
    planes
}

#[test]
fn a_gray_frame_waits_in_memory_or_on_the_card_for_the_panel() {
    let path = std::env::temp_dir().join(format!("paperust-remote-{}-planes.bin", std::process::id()));
    let stores: [Box<dyn PlaneStore>; 2] = [Box::new(MemoryPlanes::default()), Box::new(CardPlanes::new(path.clone()))];
    for (index, store) in stores.into_iter().enumerate() {
        let mut device = Device::new(&format!("gray-{index}"), Profile::Full, store);
        // Three frames: the third goes to the slot of the first, which is closed for it.
        for round in 0..3u8 {
            let mut planes = gray_planes();
            planes.iter_mut().for_each(|byte| *byte ^= round);
            let shown = device.upload("format=rle&gray=1&refresh=half", &rle::encoded(&planes));
            assert_eq!(shown.status, 200, "frame {round}: {}", shown.text());
            // The fake panel asks for the planes and ends with the black-and-white one.
            assert_eq!(device.fake().frame, planes[..PLANE]);
            assert_eq!(device.mirrored(), planes);
            assert!(device.call("GET", "/api/status").text().contains("\"gray\":true"));
        }
    }
    let slots = CardPlanes::new(path).paths().clone();
    assert!(slots[0].is_file(), "the C3 keeps the planes on the card");
    for slot in slots {
        let _ = std::fs::remove_file(slot);
    }
}

#[test]
fn a_broken_gray_frame_leaves_the_one_shown() {
    let path = std::env::temp_dir().join(format!("paperust-remote-{}-broken.bin", std::process::id()));
    let stores: [Box<dyn PlaneStore>; 2] = [Box::new(MemoryPlanes::default()), Box::new(CardPlanes::new(path.clone()))];
    for (index, store) in stores.into_iter().enumerate() {
        let mut device = Device::new(&format!("broken-{index}"), Profile::Full, store);
        let planes = gray_planes();
        assert_eq!(device.upload("format=rle&gray=1", &rle::encoded(&planes)).status, 200);
        // Too short, then a bad refresh after a whole frame: neither replaces the planes.
        let mut other = planes.clone();
        other.iter_mut().for_each(|byte| *byte = !*byte);
        assert_eq!(device.upload("gray=1", &other[..PLANE]).status, 413);
        assert_eq!(device.upload("gray=1&refresh=slow", &other).status, 400);
        // A request without a frame of its own does not show what a broken one left.
        let no_frame = format!(
            "POST /api/display HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Paperust-Code: {CODE}\r\nContent-Length: 0\r\n\r\n"
        );
        let stream = device.send(&no_frame, b"");
        device.poll();
        assert_eq!(read(stream).status, 400);
        // The status screen, then the frame shown before comes back whole.
        device.press(&[InputEvent::Press(Button::Power), InputEvent::Release { button: Button::Power, long: false }]);
        device.fake().now_ms += STATUS_MS;
        device.display.pass();
        assert_eq!(device.fake().frame, planes[..PLANE], "{index}");
        assert_eq!(device.mirrored(), planes, "{index}");
    }
    for slot in CardPlanes::new(path).paths() {
        let _ = std::fs::remove_file(slot);
    }
}

#[test]
fn power_shows_the_status_screen_and_the_frame_comes_back() {
    let mut device = Device::new("power", Profile::Full, Box::new(MemoryPlanes::default()));
    let frame = pattern(9);
    device.upload("", &frame);
    let power = [InputEvent::Press(Button::Power), InputEvent::Release { button: Button::Power, long: false }];
    device.press(&power);
    assert_ne!(device.fake().frame, frame, "the status screen");
    device.fake().now_ms += STATUS_MS;
    device.display.pass();
    assert_eq!(device.fake().frame, frame, "back after a while");

    // The events reach a client, also one that waits for them.
    let events = device.call("GET", "/api/events?after=0").text();
    assert_eq!(events, "{\"next\":2,\"events\":[\"press:power\",\"release:power\"]}");
    let waiting = device.send(&request("GET", "/api/events?after=2", &[("X-Paperust-Code", CODE)]), b"");
    device.poll();
    device.press(&[InputEvent::Press(Button::Down)]);
    device.poll();
    assert_eq!(read(waiting).text(), "{\"next\":3,\"events\":[\"press:down\"]}");
}

#[test]
fn holding_up_on_the_status_screen_makes_a_new_code_and_holding_power_starts_the_reader() {
    let mut device = Device::new("buttons", Profile::Full, Box::new(MemoryPlanes::default()));
    let data = device.card.0.join(paperust_app::DATA_DIR);
    let storage: Arc<dyn Storage> = Arc::new(StdStorage);
    let mut config = ConfigFile::open(storage.clone(), &data, &mut |bytes: &mut [u8]| bytes.fill(1)).unwrap();
    config.set_mode(Mode::Display).unwrap();
    device.display.state_mut().config = Some(config);

    // On the status screen (the first one): a new code.
    device.press(&[InputEvent::LongPress(Button::Up)]);
    assert_eq!(device.call("GET", "/api/status").status, 401, "the old code is refused");
    let code =
        ConfigFile::open(storage.clone(), &data, &mut |_: &mut [u8]| unreachable!()).unwrap().config().code.clone();
    assert_ne!(code, CODE);
    assert_eq!(device.display.server().unwrap().code(), code);

    device.press(&[InputEvent::LongPress(Button::Power)]);
    assert!(device.display.restarting());
    let reread = ConfigFile::open(storage, &data, &mut |_: &mut [u8]| unreachable!()).unwrap();
    assert_eq!(reread.config().mode, Mode::Remote);
}

#[test]
fn an_image_with_display_mode_only_refuses_remote_mode() {
    let mut device = Device::new("only", Profile::Lite, Box::new(MemoryPlanes::default()));
    let data = device.card.0.join(paperust_app::DATA_DIR);
    let storage: Arc<dyn Storage> = Arc::new(StdStorage);
    let mut config = ConfigFile::open(storage.clone(), &data, &mut |bytes: &mut [u8]| bytes.fill(1)).unwrap();
    config.set_mode(Mode::Display).unwrap();
    device.display.state_mut().config = Some(config);
    device.display.state_mut().facts.remote_mode = false;

    let text = device.call("GET", "/api/status").text();
    assert!(text.contains("\"mode\":\"display\",\"modes\":[\"display\"]"), "{text}");
    assert!(text.starts_with("{\"api\":\"paperust-remote-api\","), "{text}");
    let refused = device.call("POST", "/api/mode?mode=remote");
    assert_eq!((refused.status, refused.text().as_str()), (409, "This image has display mode only"));

    // Holding Power shows the status screen instead of starting the reader.
    let shown = device.fake().calls.len();
    device.press(&[InputEvent::LongPress(Button::Power)]);
    assert!(!device.display.restarting());
    assert!(device.fake().calls.len() > shown, "the status screen again");
    let reread = ConfigFile::open(storage, &data, &mut |_: &mut [u8]| unreachable!()).unwrap();
    assert_eq!(reread.config().mode, Mode::Display);
}

/// The address of the device in [`a_new_address_is_followed`]: 0 while the link is down.
static ADDRESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[test]
fn a_new_address_is_followed() {
    use std::sync::atomic::Ordering;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let hosts = ["10.0.0.7", "10.0.0.7:8080", "paperust-x4pro-1a2b.local", "10.0.0.70"].map(String::from).to_vec();
    let server = Server::new(listener, CODE, hosts, 2).unwrap();
    let mut state = State::new(facts(Board::X4Pro), Profile::Full);
    state.facts.address = || Some(Ipv4Addr::from(ADDRESS.load(Ordering::Relaxed))).filter(|ip| !ip.is_unspecified());
    state.link = Some(Link {
        kind: LinkKind::Station,
        ssid: "Home".into(),
        ip: "10.0.0.7".into(),
        heard: Vec::new(),
        password: None,
    });
    let mut display = Display::new(Fake::new(), state, Box::new(MemoryPlanes::default())).with_server(server);
    let status = |display: &mut Display<Fake>, host: &str| {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let head = request("GET", "/api/status", &[("Host", host), ("X-Paperust-Code", CODE)]);
        stream.write_all(head.as_bytes()).unwrap();
        for _ in 0..10 {
            display.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        read(stream)
    };
    assert_eq!(status(&mut display, "10.0.0.7:8080").status, 200);
    // The link is down: nothing changes.
    display.poll();
    assert_eq!(status(&mut display, "10.0.0.7").status, 200);

    ADDRESS.store(u32::from(Ipv4Addr::new(10, 0, 0, 9)), Ordering::Relaxed);
    assert_eq!(status(&mut display, "10.0.0.7:8080").status, 403, "the old address");
    let answer = status(&mut display, "10.0.0.9:8080");
    assert_eq!(answer.status, 200);
    assert!(answer.text().contains("\"ip\":\"10.0.0.9\""), "{}", answer.text());
    assert_eq!(status(&mut display, "10.0.0.9").status, 200);
    assert_eq!(status(&mut display, "paperust-x4pro-1a2b.local").status, 200, "the mDNS name stays");
    assert_eq!(status(&mut display, "10.0.0.70").status, 200, "a name that only starts with the old one");
    assert_eq!(display.state().link.as_ref().unwrap().ip, "10.0.0.9");
}

#[test]
fn the_lite_mirror_of_the_c3_keeps_what_a_client_watches() {
    let path = std::env::temp_dir().join(format!("paperust-remote-{}-lite.bin", std::process::id()));
    let mut device = Device::new("lite", Profile::Lite, Box::new(CardPlanes::new(path.clone())));
    assert_eq!(device.call("GET", "/api/frame?format=raw").status, 410, "not watched at the start");
    let frame = pattern(11);
    device.upload("", &frame);
    assert_eq!(device.call("GET", "/api/frame?format=raw").body, frame);
    assert!(device.display.state().mirror.frame().unwrap().held() < PLANE);
    for slot in CardPlanes::new(path).paths() {
        let _ = std::fs::remove_file(slot);
    }
}

#[test]
fn events_are_named_for_clients() {
    assert_eq!(event_name(&InputEvent::LongPress(Button::Confirm)), "long:confirm");
    assert_eq!(event_name(&InputEvent::Release { button: Button::Up, long: true }), "release:up:long");
    assert_eq!(event_name(&InputEvent::Tap { x: 3, y: 4 }), "tap:3:4");
    assert_eq!(event_name(&InputEvent::Swipe { from: (1, 2), to: (3, 4) }), "swipe:1:2:3:4");
}
