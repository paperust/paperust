//! The web server of the simulator over loopback: a firmware upload is checked as the device
//! checks it, signature included, before it becomes `/firmware.bin`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use paperust_platform::firmware::signature::{KeyId, sign_image};
use paperust_platform::firmware::{CHIP_ID_ESP32_S3, board_tag};

const CODE: &str = "SIMWEB1";
const DEV_KEY_PEM: &str = include_str!("../../../crates/paperust-platform/keys/paperust-development-signing-key.pem");

/// An empty card, removed when dropped.
struct Card(PathBuf);

impl Drop for Card {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The simulator serving the card; stopped when dropped.
struct Sim {
    child: Child,
    port: u16,
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Sim {
    fn start(card: &Card) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_paperust-sim"))
            .args(["--board", "x4pro", "--sd", card.0.to_str().unwrap(), "--web", "0", "--web-code", CODE])
            .args(["--out", card.0.join(".frames").to_str().unwrap()])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut port = None;
        let mut line = String::new();
        while port.is_none() {
            line.clear();
            assert!(stdout.read_line(&mut line).unwrap() > 0, "the simulator ended");
            // web server: http://127.0.0.1:PORT/#code=...
            port = line
                .strip_prefix("web server: http://127.0.0.1:")
                .and_then(|rest| rest.split('/').next()?.parse().ok());
        }
        std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
        Self { child, port: port.unwrap() }
    }

    /// Uploads `image` as a firmware image: the status and the answer.
    fn upload(&self, image: &[u8]) -> (u16, String) {
        let boundary = "paperust-test-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fw.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(image);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let head = format!(
            "POST /api/firmware HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Paperust-Code: {CODE}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\n\r\n",
            self.port,
            body.len()
        );
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let status = std::str::from_utf8(&answer[9..12]).unwrap().parse().unwrap();
        (status, String::from_utf8_lossy(&answer[end + 4..]).into_owned())
    }
}

/// An X4 Pro image of one segment that starts with the descriptor of a Paperust image.
fn paperust_image() -> Vec<u8> {
    let size = 70_000usize;
    let mut img = vec![0u8; 24];
    img[0] = 0xE9;
    img[1] = 1;
    img[12..14].copy_from_slice(&CHIP_ID_ESP32_S3.to_le_bytes());
    img.extend_from_slice(&[0, 0, 0, 0]);
    img.extend_from_slice(&(size as u32).to_le_bytes());
    let start = img.len();
    img.extend((0..size).map(|i| (i % 251) as u8));
    img[start..start + 256].fill(0);
    img[start..start + 4].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
    img[start + 16..start + 21].copy_from_slice(b"1.2.3");
    img[start + 48..start + 62].copy_from_slice(b"paperust-x4pro");
    let tag = board_tag(paperust_platform::Board::X4Pro);
    img[start + 300..start + 300 + tag.len()].copy_from_slice(&tag);
    let checksum = img[start..].iter().fold(0xEFu8, |acc, byte| acc ^ byte);
    img.resize(((img.len() + 16) & !15) - 1, 0);
    img.push(checksum);
    img
}

#[test]
fn a_firmware_upload_is_kept_only_when_signed() {
    let card = Card(std::env::temp_dir().join(format!("paperust-sim-web-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&card.0);
    std::fs::create_dir_all(&card.0).unwrap();
    let sim = Sim::start(&card);
    let firmware = card.0.join("firmware.bin");
    let unsigned = paperust_image();
    assert_eq!(sim.upload(&unsigned), (400, "Firmware is not signed".to_string()));
    assert!(!firmware.exists());
    let mut signed = unsigned.clone();
    let pair = ed25519_compact::KeyPair::from_pem(DEV_KEY_PEM).unwrap();
    sign_image(&mut signed, KeyId::of(&pair.pk), |message| *pair.sk.sign(message, None)).unwrap();
    assert_eq!(sim.upload(&signed), (200, "Firmware file uploaded".to_string()));
    assert_eq!(std::fs::read(&firmware).unwrap(), signed);
    let mut changed = signed.clone();
    changed[1000] ^= 1;
    let (status, answer) = sim.upload(&changed);
    assert_eq!(status, 400, "{answer}");
    assert_eq!(std::fs::read(&firmware).unwrap(), signed, "the signed image stays");
}
