//! The test image over a fake cable: requests as lines, answers as lines, on the fake board
//! under the real loop.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use paperust_app::Shell;
use paperust_app::wifi::{base64_decode, base64_encode};
use paperust_builtin_fonts as builtin;
use paperust_gfx::Renderer;
use paperust_hal::storage::StdStorage;
use paperust_platform::{Board, Framebuffer, Profile};
use paperust_runtime::{Host, Power, Runtime};

use crate::cable::{Cable, Lines, MAX_LINE, PROTOCOL, crc32, framed, unframed};
use crate::tests::{Call, Card, Fake, facts};
use crate::{State, rle};

struct Rig {
    runtime: Runtime<Cable<Fake>>,
    lines: Sender<String>,
    written: Rc<RefCell<Vec<String>>>,
    card: Card,
}

impl Rig {
    fn new(name: &str, board: Board, profile: Profile, power: Power) -> Self {
        let card = Card::new(name, "auto_sleep=5 min\n");
        let (width, height) = board.panel_size();
        let mut renderer = Renderer::new(Framebuffer::new(width, height));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, family.clone());
        }
        let mut app = Shell::new(Arc::new(StdStorage), &card.0, "cable test");
        app.set_touch_screen(board.has_touch());
        let (lines, receiver) = channel();
        let written = Rc::new(RefCell::new(Vec::new()));
        let out = Rc::clone(&written);
        let mut fake = Fake::new();
        fake.power = power;
        let cable = Cable::new(fake, State::new(facts(board), profile), &card.0, receiver, move |line| {
            out.borrow_mut().push(line.to_string());
        });
        let mut runtime = Runtime::new(cable, app, renderer);
        runtime.start();
        Self { runtime, lines, written, card }
    }

    fn pass(&mut self) {
        self.runtime.host_mut().inner_mut().now_ms += 1000;
        self.runtime.pass();
    }

    /// The texts of the lines written since the last call.
    fn take(&mut self) -> Vec<String> {
        let lines = std::mem::take(&mut *self.written.borrow_mut());
        lines
            .iter()
            .map(|line| {
                let line = line.strip_prefix('\n').and_then(|line| line.strip_suffix('\n')).unwrap();
                unframed(line).unwrap_or_else(|| panic!("a damaged line: {line}")).to_string()
            })
            .collect()
    }

    fn ask(&mut self, request: &str) -> Vec<String> {
        self.lines.send(framed(request)).unwrap();
        self.pass();
        self.take()
    }
}

fn path(path: &str) -> String {
    base64_encode(path.as_bytes())
}

#[test]
fn lines_are_checked_and_bounded() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(framed("1 hello"), format!("@1 hello*{:08x}", crc32(b"1 hello")));
    assert_eq!(unframed(&framed("1 input a*b\r")), Some("1 input a*b\r"));
    for damaged in ["", "@", "@1 hello", "@1 hello*0", "1 hello*00000000", "@1 hello*00000000", "@1 hello*+0000000"] {
        assert_eq!(unframed(damaged), None, "{damaged:?}");
    }
    let mut lines = Lines::default();
    let mut got = Vec::new();
    lines.take(b"one\ntw", |line| got.push(line));
    lines.take(b"o\n", |line| got.push(line));
    lines.take(&[b'x'; MAX_LINE + 1], |line| got.push(line));
    lines.take(b"\nthree\n", |line| got.push(line));
    assert_eq!(got, ["one", "two", "three"]);
}

#[test]
fn a_client_presses_waits_and_gets_the_frame() {
    let mut rig = Rig::new("cable-frame", Board::X4Pro, Profile::Full, Power::default());
    assert_eq!(rig.ask("1 hello"), [format!("1 ok {PROTOCOL}")]);
    assert_eq!(rig.ask("2 input down"), ["2 ok 2"]);
    assert_eq!(rig.ask("3 idle 5000"), ["3 ok 2 library"]);
    let answer = rig.ask("4 frame");
    let (last, data) = answer.split_last().unwrap();
    let mut packed = Vec::new();
    for line in data {
        let words: Vec<&str> = line.split(' ').collect();
        assert_eq!((words[0], words[1], words[2].parse()), ("4", "data", Ok(packed.len())));
        packed.extend(base64_decode(words[3]).unwrap());
    }
    assert_eq!(*last, format!("4 ok 2 800 480 0 {} {:08x} Half Portrait", packed.len(), crc32(&packed)));
    assert_eq!(rle::decoded(&packed, 48_000).unwrap(), rig.runtime.renderer().framebuffer().as_bytes());
    let status = rig.ask("5 status").remove(0);
    assert!(status.starts_with("5 ok {\"screen\":\"library\",\"status\":{") && status.ends_with("}}"), "{status}");
}

#[test]
fn a_request_asked_again_is_not_carried_out_again() {
    let mut rig = Rig::new("cable-again", Board::X4Pro, Profile::Full, Power::default());
    // Both came before the loop looked: one press.
    rig.lines.send(framed("7 input down")).unwrap();
    rig.lines.send(framed("7 input down")).unwrap();
    rig.lines.send("@8 input down*00000000".into()).unwrap();
    rig.lines.send("I (12) wifi: a line of a log".into()).unwrap();
    rig.runtime.host_mut().poll();
    assert_eq!(rig.take(), ["7 ok 2", "7 ok 2"]);
    assert_eq!(rig.runtime.host().state().queued(), 2);
    // A wait that ends busy, and one asked twice.
    rig.lines.send(framed("9 idle 0")).unwrap();
    rig.runtime.host_mut().poll();
    rig.runtime.host_mut().poll();
    assert_eq!(rig.take(), ["9 error busy"]);
    assert_eq!(rig.ask("10 jump"), ["10 error unknown request: jump"]);
    assert_eq!(rig.ask("11 input jump"), ["11 error unknown script step: jump"]);
    assert_eq!(rig.ask("12 get"), ["12 error get: an argument is missing"]);
}

#[test]
fn files_go_to_the_card_and_back() {
    let mut rig = Rig::new("cable-files", Board::X4Pro, Profile::Full, Power::default());
    let (first, second) = (vec![1u8; 700], vec![2u8; 300]);
    assert_eq!(rig.ask(&format!("1 put {}", path("/tests/новая книга.txt"))), ["1 ok"]);
    assert_eq!(rig.ask(&format!("2 piece 0 {}", base64_encode(&first))), ["2 ok 700"]);
    assert_eq!(rig.ask(&format!("3 piece 0 {}", base64_encode(&first))), ["3 error at 700, not 0"]);
    assert_eq!(rig.ask(&format!("4 piece 700 {}", base64_encode(&second))), ["4 ok 1000"]);
    assert_eq!(rig.ask("5 end"), ["5 ok 1000"]);
    assert_eq!(rig.ask("6 piece 1000 AA=="), ["6 error no put"]);
    let whole = [first, second].concat();
    assert_eq!(std::fs::read(rig.card.0.join("tests/новая книга.txt")).unwrap(), whole);
    assert_eq!(
        rig.ask(&format!("7 list {}", path("/tests"))),
        [format!("7 data f 1000 {}", path("новая книга.txt")), "7 ok 1".into()]
    );
    assert_eq!(
        rig.ask(&format!("8 get {} 500", path("/tests/новая книга.txt"))),
        [format!("8 data 500 {}", base64_encode(&whole[500..])), "8 ok 1000".into()]
    );
    for outside in ["books", "/../x", "/a/../../x", "/a\\..\\x", "//x", "///etc/passwd", "/a//x", "/.", "/.. ", "/c:x"]
    {
        let answer = rig.ask(&format!("{0} remove {0}", path(outside)));
        assert!(answer[0].contains(" error a path "), "{outside}: {answer:?}");
    }
    assert_eq!(rig.ask(&format!("10 remove {}", path("/"))), ["10 error not the card itself"]);
    assert_eq!(rig.ask(&format!("11 remove {}", path("/tests"))), ["11 ok"]);
    assert!(!rig.card.0.join("tests").exists());
}

#[test]
fn the_board_sleeps_for_real_and_restarts() {
    let mut rig = Rig::new("cable-sleep", Board::X4Pro, Profile::Full, Power::default());
    // Awake while a client works, however long that takes.
    rig.runtime.host_mut().inner_mut().now_ms += 3_600_000;
    rig.pass();
    assert!(!rig.runtime.host().asleep());
    assert_eq!(rig.ask("1 wake 3"), ["1 ok"]);
    assert_eq!(rig.ask("2 input power-hold"), ["2 ok 3", "- sleep 3 0"]);
    assert!(rig.runtime.host().ended() && rig.runtime.host().inner().calls.contains(&Call::Sleep));
    assert_eq!(rig.runtime.host().wake_after(), Some(3));

    let mut rig = Rig::new("cable-restart", Board::X4Pro, Profile::Full, Power::default());
    assert_eq!(rig.ask("1 wake 0"), ["1 ok"]);
    assert_eq!(rig.runtime.host().wake_after(), None);
    assert_eq!(rig.ask("2 awake 0"), ["2 ok"]);
    assert!(!rig.runtime.host().keeps_awake());
    assert_eq!(rig.ask("3 restart"), ["3 ok"]);
    assert!(rig.runtime.host().ended() && rig.runtime.host().inner().calls.contains(&Call::Restart));
}

#[test]
fn a_cleared_card_is_empty_at_the_next_start_only() {
    let mut rig = Rig::new("cable-clear", Board::X4Pro, Profile::Full, Power::default());
    crate::cable::prepare(&rig.card.0).unwrap();
    assert!(rig.card.0.join("book.txt").exists());
    assert_eq!(rig.ask("1 clear"), ["1 ok"]);
    assert!(rig.runtime.host().ended());
    crate::cable::prepare(&rig.card.0).unwrap();
    assert_eq!(std::fs::read_dir(&rig.card.0).unwrap().count(), 0);
}

#[test]
fn the_application_is_told_the_power_pretended() {
    let board = Power { battery: Some(Some(80)), utc_seconds: Some(1_797_206_400), external: true };
    let mut rig = Rig::new("cable-pretend", Board::X4Pro, Profile::Full, board);
    assert_eq!(rig.runtime.host_mut().power(false).battery, Some(Some(80)));
    assert_eq!(rig.ask("1 pretend none"), ["1 ok"]);
    let told = rig.runtime.host_mut().power(false);
    assert_eq!((told.battery, told.utc_seconds, told.external), (Some(None), None, false));
    assert_eq!(rig.ask("2 pretend 55 1000"), ["2 ok"]);
    let told = rig.runtime.host_mut().power(false);
    assert_eq!((told.battery, told.utc_seconds), (Some(Some(55)), Some(1000)));
    assert_eq!(rig.ask("3 pretend no"), ["3 ok"]);
    assert_eq!(rig.runtime.host_mut().power(false).battery, Some(Some(80)));
}

#[test]
fn a_board_short_of_memory_keeps_frames_only_while_watched() {
    let mut rig = Rig::new("cable-lite", Board::X4, Profile::Lite, Power::default());
    assert_eq!(rig.ask("1 frame"), ["1 error not kept: watch"]);
    assert_eq!(rig.ask("2 watch"), ["2 ok"]);
    assert_eq!(rig.ask("3 input down"), ["3 ok 2"]);
    rig.pass();
    assert!(rig.ask("4 frame").last().unwrap().starts_with("4 ok 2 800 480 0 "));
}
