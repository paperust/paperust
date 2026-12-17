//! The remote image of the simulator over loopback: what a client sees and does is what the
//! headless simulator shows for the same steps.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const CODE: &str = "SIMTEST1";

/// A card with one book, removed when dropped.
struct Card(PathBuf);

impl Card {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("paperust-sim-remote-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paragraph = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod.\n\n";
        std::fs::write(root.join("book.txt"), paragraph.repeat(200)).unwrap();
        Self(root)
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The simulator running the remote image; stopped when dropped.
struct Sim {
    child: Child,
    port: u16,
}

impl Sim {
    fn start(sd: &Path, mode: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_paperust-sim"))
            .args(["--sd", sd.to_str().unwrap(), "--remote", "0", "--remote-code", CODE, "--remote-mode", mode])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        // The rest of what it prints, read so that it never writes to a closed pipe.
        std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
        // remote: http://127.0.0.1:PORT/ (...)
        let port = line.split(':').nth(3).and_then(|rest| rest.split('/').next()).unwrap().parse().unwrap();
        Self { child, port }
    }

    fn call(&self, method: &str, target: &str, body: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let request = format!(
            "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Paperust-Code: {CODE}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let status = std::str::from_utf8(&answer[9..12]).unwrap().parse().unwrap();
        (status, answer[end + 4..].to_vec())
    }

    fn text(&self, method: &str, target: &str, body: &str) -> String {
        let (status, body) = self.call(method, target, body);
        let text = String::from_utf8(body).unwrap();
        assert!(status < 300, "{method} {target}: {status} {text}");
        text
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The last frame of the headless simulator after `script`, as PGM.
fn headless(name: &str, script: &str) -> Vec<u8> {
    let card = Card::new(name);
    // The frames go beside the card, not on it, where the library would list them.
    let frames_dir = Card::new(&format!("{name}-frames"));
    let out = frames_dir.0.join("frames");
    let mut command = Command::new(env!("CARGO_BIN_EXE_paperust-sim"));
    command.args(["--sd", card.0.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    if !script.is_empty() {
        command.args(["--script", script]);
    }
    assert!(command.output().unwrap().status.success());
    let mut frames: Vec<_> = std::fs::read_dir(&out).unwrap().map(|entry| entry.unwrap().path()).collect();
    frames.sort();
    std::fs::read(frames.last().unwrap()).unwrap()
}

/// Compares two PGM frames; on a difference both are kept in the temporary folder to look at.
fn same_frame(remote: &[u8], headless: &[u8], name: &str) {
    if remote != headless {
        let keep = |what: &str, pgm: &[u8]| {
            let path = std::env::temp_dir().join(format!("paperust-sim-remote-{name}-{what}.pgm"));
            std::fs::write(&path, pgm).unwrap();
            path
        };
        panic!("{name}: {} differs from {}", keep("remote", remote).display(), keep("headless", headless).display());
    }
}

#[test]
fn a_client_sees_and_drives_the_reader_as_the_headless_simulator_does() {
    let card = Card::new("reader");
    let sim = Sim::start(&card.0, "remote");
    let status = sim.text("GET", "/api/status", "");
    assert!(status.contains("\"mode\":\"remote\"") && status.contains("\"version\":\""), "{status}");
    assert!(status.contains("+remote\""), "{status}");
    same_frame(&sim.call("GET", "/api/frame?format=pgm", "").1, &headless("home", ""), "home");

    // The library, then the first book in it; a restart between the two brings the start back.
    for script in ["down", "down,confirm"] {
        let seq = |status: &str| -> u64 {
            let at = status.find("\"seq\":").unwrap() + 6;
            status[at..].split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap()
        };
        let before = seq(&sim.text("GET", "/api/status", ""));
        sim.text("POST", "/api/input", &format!("events={script}"));
        let idle = sim.text("GET", "/api/idle?wait=10000", "");
        assert!(idle.contains("\"idle\":true"), "{idle}");
        assert!(seq(&idle) > before, "{script}: a new frame");
        let shown = sim.call("GET", "/api/frame?format=pgm", "").1;
        same_frame(&shown, &headless(&script.replace(',', "-"), script), script);
        sim.text("POST", "/api/restart", "");
        std::thread::sleep(Duration::from_millis(300));
    }
    let (status, _) = sim.call("POST", "/api/input", "events=wait:3");
    assert_eq!(status, 400, "only input of the device");
}

#[test]
fn display_mode_shows_a_frame_sent_and_switches_back() {
    let card = Card::new("display");
    let sim = Sim::start(&card.0, "display");
    let status = sim.text("GET", "/api/status", "");
    assert!(status.contains("\"mode\":\"display\""), "{status}");
    // Stripes, raw.
    let frame: Vec<u8> = (0..48_000).map(|index| if (index / 100) % 40 < 20 { 0x00 } else { 0xFF }).collect();
    let mut body = b"--b\r\nContent-Disposition: form-data; name=\"frame\"; filename=\"f\"\r\n\r\n".to_vec();
    body.extend_from_slice(&frame);
    body.extend_from_slice(b"\r\n--b--\r\n");
    let mut stream = TcpStream::connect(("127.0.0.1", sim.port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let head = format!(
        "POST /api/display?format=raw HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Paperust-Code: {CODE}\r\nContent-Type: multipart/form-data; boundary=b\r\nContent-Length: {}\r\n\r\n",
        sim.port,
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&body).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(sim.call("GET", "/api/frame?format=raw", "").1, frame);

    sim.text("POST", "/api/mode", "mode=remote");
    std::thread::sleep(Duration::from_millis(300));
    let status = sim.text("GET", "/api/status", "");
    assert!(status.contains("\"mode\":\"remote\""), "{status}");
    let kept = std::fs::read_to_string(card.0.join(".config/paperust/remote.txt")).unwrap();
    assert!(kept.contains("mode=remote"), "{kept}");
}
