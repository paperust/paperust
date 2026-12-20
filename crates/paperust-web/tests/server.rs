//! The routes and limits of the web server over scripted connections, with the cases of
//! `UploadStateTest.cpp` that need no failing card, and attempts to leave the card.

use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use paperust_net::http::{UploadSink, serve};
use paperust_net::http_core::{Conn, Transport};
use paperust_web::{
    FONTS_PATH, Host, MAX_FONT_BYTES, MAX_FONT_FAMILIES, MAX_SLEEP_IMAGE_BYTES, SLEEP_FRAME_PATH, SLEEP_IMAGE_PATH,
    SLEEP_STAMP_PATH, Server, Status, image_cache_path, matches_etag,
};

/// A client that sends its pieces, then closes or stays silent, and records the answer.
struct Script {
    pieces: VecDeque<Vec<u8>>,
    close: bool,
    out: Vec<u8>,
}

impl Script {
    fn new(request: &[u8]) -> Self {
        Self::pieces(vec![request.to_vec()])
    }

    fn pieces(pieces: Vec<Vec<u8>>) -> Self {
        Self { pieces: pieces.into(), close: true, out: Vec::new() }
    }

    fn status(&self) -> Option<u16> {
        let line = self.out.split(|byte| *byte == b'\r').next()?;
        std::str::from_utf8(line).ok()?.split(' ').nth(1)?.parse().ok()
    }

    fn body(&self) -> Vec<u8> {
        let at = self.out.windows(4).position(|window| window == b"\r\n\r\n").map_or(self.out.len(), |at| at + 4);
        let head = String::from_utf8_lossy(&self.out[..at]);
        let body = &self.out[at..];
        if !head.contains("Transfer-Encoding: chunked") {
            return body.to_vec();
        }
        let mut data = Vec::new();
        let mut rest = body;
        loop {
            let line_end = rest.windows(2).position(|window| window == b"\r\n").unwrap();
            let size = usize::from_str_radix(std::str::from_utf8(&rest[..line_end]).unwrap(), 16).unwrap();
            if size == 0 {
                return data;
            }
            data.extend_from_slice(&rest[line_end + 2..line_end + 2 + size]);
            rest = &rest[line_end + 4 + size..];
        }
    }
}

impl Transport for Script {
    fn read_within(&mut self, buf: &mut [u8], wait: Duration) -> io::Result<usize> {
        let Some(mut piece) = self.pieces.pop_front() else {
            if self.close {
                return Ok(0);
            }
            std::thread::sleep(wait);
            return Err(ErrorKind::WouldBlock.into());
        };
        let n = piece.len().min(buf.len());
        buf[..n].copy_from_slice(&piece[..n]);
        if n < piece.len() {
            self.pieces.push_front(piece.split_off(n));
        }
        Ok(n)
    }

    fn write_within(&mut self, data: &[u8], _wait: Duration) -> io::Result<()> {
        self.out.extend_from_slice(data);
        Ok(())
    }
}

struct Device;

impl Host for Device {
    fn status(&self) -> Status {
        Status {
            version: "0.0.0".into(),
            ip: "127.0.0.1".into(),
            access_point: false,
            rssi: -50,
            free_heap: 1,
            uptime_seconds: 7,
        }
    }

    /// An image passes unless it starts with `unsigned`.
    fn check_firmware(&self, path: &Path) -> Result<(), String> {
        let data = std::fs::read(path).map_err(|error| error.to_string())?;
        if data.starts_with(b"unsigned") { Err("Firmware is not signed".into()) } else { Ok(()) }
    }
}

fn card(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paperust-net-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Serves `script` on one connection; the script with what the server wrote.
fn served<H: Host>(script: Script, server: &mut Server<H>) -> Script {
    let mut conn = Conn::new(script);
    serve(&mut conn, server);
    conn.into_inner()
}

fn request(server: &mut Server<Device>, text: &[u8]) -> Script {
    served(Script::new(text), server)
}

fn get(server: &mut Server<Device>, target: &str) -> Script {
    request(server, format!("GET {target} HTTP/1.1\r\nHost: reader\r\n\r\n").as_bytes())
}

fn post(server: &mut Server<Device>, target: &str) -> Script {
    request(server, format!("POST {target} HTTP/1.1\r\nHost: reader\r\nContent-Length: 0\r\n\r\n").as_bytes())
}

/// The page's sign-in: the form field `code` posted to `/`, from the page itself when `origin`.
fn sign_in(server: &mut Server<Device>, code: &str, origin: Option<&str>) -> Script {
    let body = format!("code={code}");
    let origin = origin.map(|origin| format!("Origin: {origin}\r\n")).unwrap_or_default();
    let text = format!(
        "POST / HTTP/1.1\r\nHost: reader\r\n{origin}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    request(server, text.as_bytes())
}

fn multipart(target: &str, fields: &[(&str, &str)], file: Option<(&str, &[u8])>) -> Vec<u8> {
    let boundary = "PaperustBoundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    if let Some((name, data)) = file {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let mut text = format!(
        "POST {target} HTTP/1.1\r\nHost: reader\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    text.extend_from_slice(&body);
    text
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn status_page_and_listing() {
    let root = card("listing");
    std::fs::create_dir_all(root.join("Books")).unwrap();
    std::fs::create_dir_all(root.join(".config/paperust")).unwrap();
    std::fs::write(root.join("Books/a \"b\".epub"), b"12345").unwrap();
    std::fs::write(root.join("Books/.hidden"), b"").unwrap();
    std::fs::write(root.join("firmware.bin"), b"").unwrap();
    let mut server = Server::new(&root, Device);

    let status = get(&mut server, "/api/status");
    assert_eq!(status.status(), Some(200));
    assert_eq!(
        String::from_utf8(status.body()).unwrap(),
        r#"{"version":"0.0.0","ip":"127.0.0.1","mode":"STA","rssi":-50,"freeHeap":1,"uptime":7}"#
    );

    let page = get(&mut server, "/");
    assert_eq!(page.status(), Some(200));
    assert!(page.body().starts_with(&[0x1f, 0x8b]), "the page is gzipped");
    let head = String::from_utf8_lossy(&page.out);
    let etag = head.lines().find_map(|line| line.strip_prefix("ETag: ")).unwrap().to_string();
    let cached = request(&mut server, format!("GET / HTTP/1.1\r\nIf-None-Match: W/{etag}\r\n\r\n").as_bytes());
    assert_eq!(cached.status(), Some(304));
    assert!(cached.body().is_empty());

    let root_list = String::from_utf8(get(&mut server, "/api/files").body()).unwrap();
    assert_eq!(root_list, r#"[{"name":"Books","isDirectory":true,"size":0,"isEpub":false}]"#);
    let books = String::from_utf8(get(&mut server, "/api/files?path=Books/").body()).unwrap();
    assert_eq!(books, r#"[{"name":"a \"b\".epub","isDirectory":false,"size":5,"isEpub":true}]"#);
    assert_eq!(get(&mut server, "/api/files?path=/missing").status(), Some(404));
    assert_eq!(get(&mut server, "/nowhere").status(), Some(404));
    assert_eq!(post(&mut server, "/").status(), Some(404), "routes match the method");

    let download = get(&mut server, "/download?path=%2FBooks%2Fa%20%22b%22.epub");
    assert_eq!(download.status(), Some(200));
    assert_eq!(download.body(), b"12345");
}

#[test]
fn folders_rename_and_delete() {
    let root = card("manage");
    let mut server = Server::new(&root, Device);
    assert_eq!(post(&mut server, "/mkdir?name=Books").status(), Some(200));
    assert!(root.join("Books").is_dir());
    assert_eq!(String::from_utf8(post(&mut server, "/mkdir?name=Books").body()).unwrap(), "Folder already exists");
    // Form fields come first, as the page sends them.
    let form = multipart("/mkdir", &[("name", "Sa\u{301}ch"), ("path", "/Books")], None);
    assert_eq!(request(&mut server, &form).status(), Some(200));
    assert!(root.join("Books/Sách").is_dir(), "names are stored in NFC");
    assert_eq!(
        String::from_utf8(post(&mut server, "/mkdir?name=%E4%B8%AD").body()).unwrap(),
        "CJK filenames are not supported"
    );

    std::fs::write(root.join("Books/photo.jpg"), b"jpeg").unwrap();
    std::fs::write(root.join("Books/.photo.jpg.bmp"), b"cache").unwrap();
    assert_eq!(post(&mut server, "/rename?path=/Books/photo.jpg&newName=pic.jpg").status(), Some(200));
    assert!(root.join("Books/pic.jpg").is_file());
    assert!(!root.join("Books/.photo.jpg.bmp").exists(), "the image cache goes with the old name");
    assert_eq!(post(&mut server, "/rename?path=/Books/pic.jpg&newName=Sách").status(), Some(400));
    assert_eq!(post(&mut server, "/rename?path=/Books/none&newName=x").status(), Some(404));

    std::fs::write(root.join("Books/.pic.jpg.bmp"), b"cache").unwrap();
    assert_eq!(post(&mut server, "/delete?path=/Books&type=folder").body(), b"Folder not empty");
    assert_eq!(post(&mut server, "/delete?path=/Books/pic.jpg").status(), Some(200));
    assert!(!root.join("Books/.pic.jpg.bmp").exists());
    assert_eq!(post(&mut server, "/delete?path=/Books/Sách&type=folder").status(), Some(200));
    std::fs::write(root.join("Books/.left.png.bmp"), b"cache").unwrap();
    assert_eq!(
        post(&mut server, "/delete?path=/Books&type=folder").status(),
        Some(200),
        "caches alone do not keep a folder"
    );
    assert_eq!(server.take_deleted(), ["/Books/pic.jpg", "/Books/Sách", "/Books"]);
    assert_eq!(post(&mut server, "/delete?path=/").body(), b"Cannot delete root");
}

#[test]
fn uploads_replace_files_safely() {
    let root = card("upload");
    std::fs::create_dir_all(root.join("Books")).unwrap();
    std::fs::write(root.join("Books/book.epub"), b"original").unwrap();
    let mut server = Server::new(&root, Device);

    // Data that holds pieces of the boundary must arrive whole.
    let mut data = b"\r\n--PaperustBoundar\r\n-".repeat(300);
    data.extend_from_slice(b"end\r");
    let form = multipart("/upload?path=%2FBooks", &[], Some(("book.epub", &data)));
    // Delivered in small pieces, as a slow network does.
    let script = served(Script::pieces(form.chunks(7).map(<[u8]>::to_vec).collect()), &mut server);
    assert_eq!(script.status(), Some(200), "{}", String::from_utf8_lossy(&script.out));
    assert_eq!(String::from_utf8(script.body()).unwrap(), "File uploaded: book.epub");
    assert_eq!(std::fs::read(root.join("Books/book.epub")).unwrap(), data);
    let leftovers: Vec<_> = std::fs::read_dir(root.join(".config/paperust")).unwrap().flatten().collect();
    assert!(leftovers.is_empty(), "no temporary files stay");

    let rejected = request(&mut server, &multipart("/upload", &[], Some(("tool.exe", b"x"))));
    assert_eq!(rejected.body(), b"Unsupported file type");
    let fresh = post(&mut server, "/upload");
    assert_eq!(fresh.body(), b"Unknown error", "an earlier upload does not answer a later request");

    // A form that breaks off in the file: no answer, the original stays, nothing is left.
    let mut broken = multipart("/upload?path=/Books", &[], Some(("book.epub", b"replacement")));
    broken.truncate(broken.len() - 30);
    let script = request(&mut server, &broken);
    assert!(script.out.is_empty());
    assert_eq!(read(&root.join("Books/book.epub")).len(), data.len());
    assert_eq!(std::fs::read_dir(root.join(".config/paperust")).unwrap().count(), 0);

    let locale =
        request(&mut server, &multipart("/api/locale", &[], Some(("ru.txt", b"[x]\n_language_name = Russian\n"))));
    assert_eq!(locale.body(), b"Locale file uploaded");
    assert_eq!(
        String::from_utf8(get(&mut server, "/api/locale").body()).unwrap(),
        r#"{"exists":true,"size":29,"language":"Russian"}"#
    );
    assert_eq!(post(&mut server, "/api/locale-delete").body(), b"Locale file deleted");
    assert_eq!(post(&mut server, "/api/locale-delete").status(), Some(404));
    let firmware = request(&mut server, &multipart("/api/firmware", &[], Some(("fw.img", b"x"))));
    assert_eq!(firmware.body(), b"Only .bin files accepted");
    assert_eq!(get(&mut server, "/api/firmware").body(), br#"{"exists":false}"#);
}

/// The device checks a complete firmware upload (`Host::check_firmware`) before it replaces
/// `/firmware.bin`: a refused image is deleted, the old one stays, the browser gets the reason.
#[test]
fn a_firmware_upload_the_device_refuses_never_reaches_the_card() {
    let root = card("firmware-check");
    let mut server = Server::new(&root, Device);
    let firmware = root.join("firmware.bin");
    let refused = request(&mut server, &multipart("/api/firmware", &[], Some(("fw.bin", b"unsigned image"))));
    assert_eq!((refused.status(), refused.body()), (Some(400), b"Firmware is not signed".to_vec()));
    assert!(!firmware.exists());
    let accepted = request(&mut server, &multipart("/api/firmware", &[], Some(("fw.bin", b"signed image"))));
    assert_eq!(accepted.body(), b"Firmware file uploaded");
    assert_eq!(std::fs::read(&firmware).unwrap(), b"signed image");
    let refused = request(&mut server, &multipart("/api/firmware", &[], Some(("fw.bin", b"unsigned again"))));
    assert_eq!(refused.status(), Some(400));
    assert_eq!(std::fs::read(&firmware).unwrap(), b"signed image", "the image before stays");
    // Nothing of the refused uploads is left beside the reader's data.
    let leftovers: Vec<_> =
        walk(&root).into_iter().filter(|path| path.to_string_lossy().contains(".upload-")).collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let _ = std::fs::remove_dir_all(&root);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path));
        }
        found.push(path);
    }
    found
}

#[test]
fn the_sleep_image_goes_where_the_reader_reads_it() {
    let root = card("sleep");
    let image = root.join(SLEEP_IMAGE_PATH.trim_start_matches('/'));
    let frame = root.join(SLEEP_FRAME_PATH.trim_start_matches('/'));
    let stamp = root.join(SLEEP_STAMP_PATH.trim_start_matches('/'));
    assert_eq!(SLEEP_IMAGE_PATH, format!("/{}/sleep/image", paperust_web::DATA_DIR));
    let mut server = Server::new(&root, Device);
    assert_eq!(get(&mut server, "/api/sleep").body(), br#"{"exists":false}"#);
    assert_eq!(get(&mut server, "/api/sleep-image").status(), Some(404));
    assert_eq!(post(&mut server, "/api/sleep-delete").status(), Some(404));

    // Any name: the format is told by the first bytes, delivered in pieces.
    let png = b"\x89PNG\r\n\x1a\n and the rest of a picture".to_vec();
    let form = multipart("/api/sleep", &[], Some(("photo.unknown", &png)));
    let script = served(Script::pieces(form.chunks(3).map(<[u8]>::to_vec).collect()), &mut server);
    assert_eq!(script.body(), b"Sleep image uploaded");
    assert_eq!(std::fs::read(&image).unwrap(), png);
    assert_eq!(
        String::from_utf8(get(&mut server, "/api/sleep").body()).unwrap(),
        format!(r#"{{"exists":true,"size":{},"format":"png"}}"#, png.len())
    );
    let shown = get(&mut server, "/api/sleep-image");
    assert_eq!(shown.body(), png);
    assert!(head(&shown).contains("Content-Type: image/png"), "{}", head(&shown));
    // The general routes keep away from it.
    let path = format!("/download?path={}", SLEEP_IMAGE_PATH.replace('/', "%2F"));
    assert!(refused(get(&mut server, &path).status()));

    // A new picture replaces it and removes the frame the reader made of the old one, with its
    // record.
    std::fs::write(&frame, b"frame").unwrap();
    std::fs::write(&stamp, b"stamp").unwrap();
    let jpeg = b"\xFF\xD8\xFF\xE0 a JPEG".to_vec();
    let upload = request(&mut server, &multipart("/api/sleep", &[], Some(("a.jpg", &jpeg))));
    assert_eq!(upload.body(), b"Sleep image uploaded");
    assert_eq!(std::fs::read(&image).unwrap(), jpeg);
    assert!(!frame.exists() && !stamp.exists());
    assert!(head(&get(&mut server, "/api/sleep-image")).contains("Content-Type: image/jpeg"));

    // Refused: not a picture by its start (whatever its name), empty, too large. The picture
    // before stays, and nothing is left in the data folder.
    for (name, data, error) in [
        ("fake.png", b"GIF89a\x01\x00\x01\x00".to_vec(), "Not a JPEG, PNG or BMP image"),
        ("short.bmp", b"B".to_vec(), "Not a JPEG, PNG or BMP image"),
        ("empty.jpg", Vec::new(), "Not a JPEG, PNG or BMP image"),
        ("huge.bmp", b"BM".repeat(MAX_SLEEP_IMAGE_BYTES as usize / 2 + 1), "Image is larger than 4 MB"),
    ] {
        std::fs::write(&frame, b"frame").unwrap();
        std::fs::write(&stamp, b"stamp").unwrap();
        let refused = request(&mut server, &multipart("/api/sleep", &[], Some((name, &data))));
        assert_eq!((refused.status(), String::from_utf8(refused.body()).unwrap()), (Some(400), error.to_string()));
        assert_eq!(std::fs::read(&image).unwrap(), jpeg, "{name}");
        assert!(frame.exists() && stamp.exists(), "{name}: the frame of the picture kept stays");
    }
    let bmp = b"BM".repeat(MAX_SLEEP_IMAGE_BYTES as usize / 2);
    assert_eq!(request(&mut server, &multipart("/api/sleep", &[], Some(("max.bmp", &bmp)))).status(), Some(200));
    assert_eq!(data_names(&root), ["sleep"], "no temporary files stay");

    std::fs::write(&frame, b"frame").unwrap();
    std::fs::write(&stamp, b"stamp").unwrap();
    assert_eq!(post(&mut server, "/api/sleep-delete").body(), b"Sleep image deleted");
    assert!(!image.exists() && !frame.exists() && !stamp.exists());
    assert_eq!(get(&mut server, "/api/sleep").body(), br#"{"exists":false}"#);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn theme_files_are_not_taken() {
    let root = card("themes");
    let mut server = Server::new(&root, Device);
    let theme = request(&mut server, &multipart("/upload?path=%2F", &[], Some(("dark.theme", b"[colors]"))));
    assert_eq!(theme.body(), b"Unsupported file type");
    assert!(!root.join("dark.theme").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

/// What the web server checks of a font: its header, then anything.
fn font(body: &[u8]) -> Vec<u8> {
    let mut font = b"EPDF\x01\x00".to_vec();
    font.extend_from_slice(body);
    font
}

/// The names in the data folder, sorted.
fn data_names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(".config/paperust"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn fonts_go_where_the_reader_reads_them() {
    let root = card("fonts");
    let fonts = root.join(FONTS_PATH.trim_start_matches('/'));
    assert_eq!(FONTS_PATH, format!("/{}/fonts", paperust_web::DATA_DIR));
    let mut server = Server::new(&root, Device);
    assert_eq!(get(&mut server, "/api/fonts").body(), b"[]", "no fonts folder yet");

    let regular = font(b"regular face");
    let upload = request(&mut server, &multipart("/api/fonts?family=Serif", &[], Some(("Any.EPDFONT", &regular))));
    assert_eq!(String::from_utf8(upload.body()).unwrap(), "Font uploaded: Serif/regular.epdfont");
    assert_eq!(std::fs::read(fonts.join("Serif/regular.epdfont")).unwrap(), regular);
    let bold = font(b"bold");
    // A bold face needs its family's regular one first, so that every family made is listed.
    let form = multipart("/api/fonts?family=Se%CC%81rif&face=bold", &[], Some(("b.epdfont", &bold)));
    assert_eq!(request(&mut server, &form).body(), b"Upload the regular face first");
    assert!(!fonts.join("S\u{e9}rif").exists());
    // The family is stored in NFC, as macOS browsers send it decomposed.
    let form = multipart("/api/fonts?family=Se%CC%81rif", &[], Some(("r.epdfont", &regular)));
    assert_eq!(request(&mut server, &form).status(), Some(200));
    let form = multipart("/api/fonts?family=Se%CC%81rif&face=bold", &[], Some(("b.epdfont", &bold)));
    let upload = request(&mut server, &form);
    assert_eq!(String::from_utf8(upload.body()).unwrap(), "Font uploaded: S\u{e9}rif/bold.epdfont");
    assert_eq!(std::fs::read(fonts.join("S\u{e9}rif/bold.epdfont")).unwrap(), bold);
    // Folders the reader does not offer are not listed: hidden, too long, with spaces around,
    // or without a regular face.
    for skipped in [".hidden", " Spaced", "x".repeat(32).as_str(), "Bold only"] {
        std::fs::create_dir_all(fonts.join(skipped)).unwrap();
        if skipped != "Bold only" {
            std::fs::write(fonts.join(skipped).join("regular.epdfont"), &regular).unwrap();
        }
    }
    std::fs::write(fonts.join("Bold only/bold.epdfont"), &bold).unwrap();
    std::fs::write(fonts.join("loose.epdfont"), &regular).unwrap();
    assert_eq!(
        String::from_utf8(get(&mut server, "/api/fonts").body()).unwrap(),
        format!(
            r#"[{{"name":"Serif","regular":{0},"bold":0}},{{"name":"Sérif","regular":{0},"bold":{1}}}]"#,
            regular.len(),
            bold.len()
        )
    );
    std::fs::remove_dir_all(fonts.join("Bold only")).unwrap();
    for skipped in [".hidden", " Spaced", "x".repeat(32).as_str()] {
        std::fs::remove_dir_all(fonts.join(skipped)).unwrap();
    }
    std::fs::remove_file(fonts.join("loose.epdfont")).unwrap();

    // A replacement keeps the original until it is complete.
    let mut broken = multipart("/api/fonts?family=Serif", &[], Some(("a.epdfont", &font(b"new face"))));
    broken.truncate(broken.len() - 30);
    assert!(request(&mut server, &broken).out.is_empty());
    assert_eq!(std::fs::read(fonts.join("Serif/regular.epdfont")).unwrap(), regular);
    let newer = font(b"newer face");
    let upload =
        request(&mut server, &multipart("/api/fonts?family=Serif&face=regular", &[], Some(("a.epdfont", &newer))));
    assert_eq!(upload.status(), Some(200));
    assert_eq!(std::fs::read(fonts.join("Serif/regular.epdfont")).unwrap(), newer);
    assert_eq!(data_names(&root), ["fonts"], "no temporary file, backup or note stays");

    // Refused: no family folder is made and nothing is left.
    let too_large = font(&vec![0; usize::try_from(MAX_FONT_BYTES).unwrap() - 5]);
    for (target, name, data, error) in [
        ("/api/fonts?family=New", "a.epdfont", b"not a font".to_vec(), "Not an .epdfont font"),
        ("/api/fonts?family=New", "a.epdfont", b"EPDF\x03\x00".to_vec(), "Not an .epdfont font"),
        ("/api/fonts?family=New", "a.epdfont", b"EPDF\x02\x01".to_vec(), "Not an .epdfont font"),
        ("/api/fonts?family=New", "a.epdfont", b"EPD".to_vec(), "Not an .epdfont font"),
        ("/api/fonts?family=New", "a.epdfont", Vec::new(), "Not an .epdfont font"),
        ("/api/fonts?family=New", "a.epdfont", too_large, "Font is larger than 4 MB"),
        ("/api/fonts?family=New", "a.bin", regular.clone(), "Only .epdfont files accepted"),
        ("/api/fonts?family=New&face=italic", "a.epdfont", regular.clone(), "Invalid face"),
        ("/api/fonts?family=New&face=bold", "a.epdfont", regular.clone(), "Upload the regular face first"),
        ("/api/fonts", "a.epdfont", regular.clone(), "Invalid font name"),
    ] {
        let script = request(&mut server, &multipart(target, &[], Some((name, &data))));
        assert_eq!(String::from_utf8(script.body()).unwrap(), error, "{target} {name}");
        assert!(!fonts.join("New").exists(), "{error}");
    }
    let mut size_limit = font(&vec![0; usize::try_from(MAX_FONT_BYTES).unwrap() - 6]);
    let upload = request(&mut server, &multipart("/api/fonts?family=Large", &[], Some(("a.epdfont", &size_limit))));
    assert_eq!(upload.status(), Some(200), "a font of the largest size is taken");
    size_limit.clear();
    for hostile in [
        "..",
        "../x",
        "a%2Fb",
        "a%5Cb",
        ".hidden",
        "config",
        "Config.",
        "%20Serif",
        "Serif%20",
        "Serif.",
        "Serif.%20",
        "a%00b",
        "%E4%B8%AD",
        "a:b",
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ] {
        let target = format!("/api/fonts?family={hostile}");
        let script = request(&mut server, &multipart(&target, &[], Some(("a.epdfont", &regular))));
        assert_eq!(String::from_utf8(script.body()).unwrap(), "Invalid font name", "{hostile}");
        assert_eq!(post(&mut server, &format!("/api/font-delete?family={hostile}")).status(), Some(404), "{hostile}");
    }
    assert!(!root.join("x").exists() && !root.join(".config/x").exists() && !root.join(".config/paperust/x").exists());
    assert_eq!(data_names(&root), ["fonts"]);

    // The general routes still keep out of the data folder.
    let listed = get(&mut server, "/api/files?path=%2F.config%2Fpaperust%2Ffonts");
    assert!(refused(listed.status()), "{:?}", listed.status());
    let script = request(
        &mut server,
        &multipart("/upload?path=%2F.config%2Fpaperust%2Ffonts%2FSerif", &[], Some(("regular.epdfont", &regular))),
    );
    assert!(refused(script.status()), "{:?}", script.status());
    assert!(refused(post(&mut server, "/delete?path=/.config/paperust/fonts/Serif/regular.epdfont").status()));
    assert_eq!(std::fs::read(fonts.join("Serif/regular.epdfont")).unwrap(), newer);
    // A font of version 2 is taken as well.
    let mut version_2 = b"EPDF\x02\x00".to_vec();
    version_2.extend_from_slice(b"face of version 2");
    let upload =
        request(&mut server, &multipart("/api/fonts?family=Serif&face=regular", &[], Some(("a.epdfont", &version_2))));
    assert_eq!(upload.status(), Some(200));
    assert_eq!(std::fs::read(fonts.join("Serif/regular.epdfont")).unwrap(), version_2);

    // Deleting: a face, a family, but not a folder with files of its own.
    std::fs::write(fonts.join("Serif/bold.epdfont"), &bold).unwrap();
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif&face=bold").body(), b"Font face deleted");
    assert!(fonts.join("Serif/regular.epdfont").is_file() && !fonts.join("Serif/bold.epdfont").exists());
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif&face=bold").status(), Some(404));
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif&face=italic").status(), Some(400));
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif&face=regular").status(), Some(400));
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif").body(), b"Font deleted");
    assert!(!fonts.join("Serif").exists());
    assert_eq!(post(&mut server, "/api/font-delete?family=Serif").status(), Some(404));
    std::fs::write(fonts.join("Large/notes.txt"), b"mine").unwrap();
    assert_eq!(post(&mut server, "/api/font-delete?family=Large").body(), b"Font folder holds other files");
    assert!(fonts.join("Large/regular.epdfont").is_file());
    assert_eq!(post(&mut server, "/api/font-delete?family=S%C3%A9rif").body(), b"Font deleted");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn every_family_the_reader_offers_is_managed() {
    let root = card("font-families");
    let fonts = root.join(FONTS_PATH.trim_start_matches('/'));
    let regular = font(b"regular");
    // Copied to the card by hand: names the browser may not give, but the reader offers.
    let decomposed = "Se\u{301}rif";
    for name in ["config", decomposed, "Book.", "a:b"] {
        std::fs::create_dir_all(fonts.join(name)).unwrap();
        std::fs::write(fonts.join(name).join("regular.epdfont"), &regular).unwrap();
    }
    let mut server = Server::new(&root, Device);
    let listed = String::from_utf8(get(&mut server, "/api/fonts").body()).unwrap();
    for name in ["config", decomposed, "Book.", "a:b"] {
        assert!(listed.contains(&format!("\"{name}\"")), "{name} in {listed}");
    }
    // A face of such a family goes to it under its own name.
    let form = multipart("/api/fonts?family=Se%CC%81rif&face=bold", &[], Some(("b.epdfont", &regular)));
    assert_eq!(request(&mut server, &form).status(), Some(200));
    assert!(fonts.join(decomposed).join("bold.epdfont").is_file());
    for name in ["config", "Se%CC%81rif", "Book.", "a%3Ab"] {
        assert_eq!(post(&mut server, &format!("/api/font-delete?family={name}")).body(), b"Font deleted", "{name}");
    }
    assert_eq!(std::fs::read_dir(&fonts).unwrap().count(), 0);

    // At most as many families as the reader offers; a new one beyond them is refused, the
    // families there still take new faces.
    for index in 0..MAX_FONT_FAMILIES {
        let family = fonts.join(format!("Family {index:02}"));
        std::fs::create_dir_all(&family).unwrap();
        std::fs::write(family.join("regular.epdfont"), &regular).unwrap();
    }
    let listed = String::from_utf8(get(&mut server, "/api/fonts").body()).unwrap();
    assert_eq!(listed.matches("\"name\"").count(), MAX_FONT_FAMILIES);
    let form = multipart("/api/fonts?family=Another", &[], Some(("a.epdfont", &regular)));
    assert_eq!(request(&mut server, &form).body(), b"Too many font families");
    assert!(!fonts.join("Another").exists());
    let form = multipart("/api/fonts?family=Family%2000&face=bold", &[], Some(("a.epdfont", &regular)));
    assert_eq!(request(&mut server, &form).status(), Some(200));
    // Beyond the cap, counted as the reader counts: by name ignoring case, the first ones.
    std::fs::create_dir_all(fonts.join("zzz")).unwrap();
    std::fs::write(fonts.join("zzz/regular.epdfont"), &regular).unwrap();
    let listed = String::from_utf8(get(&mut server, "/api/fonts").body()).unwrap();
    assert!(!listed.contains("zzz") && listed.matches("\"name\"").count() == MAX_FONT_FAMILIES);
    assert_eq!(post(&mut server, "/api/font-delete?family=zzz").status(), Some(404), "not offered by the reader");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn upload_state_keeps_the_original_until_done() {
    let root = card("state");
    std::fs::write(root.join("book.epub"), b"original").unwrap();
    let mut server = Server::new(&root, Device);
    let start = paperust_net::http::Request::new(paperust_net::http::Method::Post, "/upload");
    server.start(&start, b"book.epub");
    server.write(b"repl");
    assert_eq!(read(&root.join("book.epub")), "original", "transfer leaves the original unchanged");
    server.abort();
    assert_eq!(read(&root.join("book.epub")), "original", "abort preserves the original");
    assert_eq!(
        std::fs::read_dir(root.join(".config/paperust")).unwrap().count(),
        0,
        "abort removes its temporary file"
    );
    server.start(&start, b"book.epub");
    server.write(b"replacement");
    server.end();
    server.abort();
    assert_eq!(read(&root.join("book.epub")), "replacement", "late abort preserves a completed upload");
}

/// An answer that does nothing: refused, missing, too long, or failed.
fn refused(status: Option<u16>) -> bool {
    matches!(status, Some(400 | 403 | 404 | 414 | 500))
}

fn short(text: &str) -> &str {
    &text[..text.len().min(48)]
}

#[test]
fn requests_cannot_leave_the_card() {
    let outside = card("outside");
    std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
    let root = outside.join("card");
    std::fs::create_dir_all(root.join(".config/paperust")).unwrap();
    std::fs::write(root.join(".config/paperust/wifi.txt"), b"password").unwrap();
    std::fs::write(root.join("book.txt"), b"book").unwrap();
    let mut server = Server::new(&root, Device);
    let long = "a".repeat(10_000);
    let attempts = [
        "..%2fsecret.txt",
        "/..%2fsecret.txt",
        "/%2e%2e/secret.txt",
        "%2E%2E%2Fsecret.txt",
        "/book.txt%2f..%2f..%2fsecret.txt",
        "/..%5csecret.txt",
        "%5c..%5csecret.txt",
        "/book.txt%00.epub",
        "/.config/paperust/wifi.txt",
        "%2F.config%2Fpaperust%2Fwifi.txt",
        "/%2econfig/paperust/wifi.txt",
        "/firmware.bin",
    ];
    for attempt in attempts.iter().map(|attempt| attempt.to_string()).chain([format!("/{long}")]) {
        let download = get(&mut server, &format!("/download?path={attempt}"));
        assert!(refused(download.status()), "download {}: {:?}", short(&attempt), download.status());
        assert!(!download.body().windows(6).any(|window| window == b"secret" || window == b"passwo"));
        let list = get(&mut server, &format!("/api/files?path={attempt}"));
        assert!(refused(list.status()), "list {}", short(&attempt));
        for target in [
            format!("/delete?path={attempt}"),
            format!("/rename?path={attempt}&newName=x.txt"),
            format!("/mkdir?path={attempt}&name=x"),
            format!("/mkdir?name={attempt}"),
            format!("/rename?path=/book.txt&newName={attempt}"),
        ] {
            let answer = post(&mut server, &target);
            assert!(refused(answer.status()), "{}: {:?}", short(&target), answer.status());
        }
        let upload = request(&mut server, &multipart(&format!("/upload?path={attempt}"), &[], Some(("x.txt", b"x"))));
        assert!(refused(upload.status()), "upload into {}", short(&attempt));
    }
    // A file name in a form is taken as it is, not URL-decoded.
    for name in [
        "../secret.txt",
        "..\\secret.txt",
        "/secret.txt",
        ".config/x.txt",
        "x\u{0}.txt",
        ".hidden.txt",
        &format!("{long}.txt"),
    ] {
        let named = request(&mut server, &multipart("/upload", &[], Some((name, b"x"))));
        assert_ne!(named.status(), Some(200), "upload named {}", short(name));
    }
    // Reserved names are written only by their own routes (`/api/firmware`, …).
    std::fs::write(root.join("update.bin"), "image").unwrap();
    for (attempt, what) in [
        (request(&mut server, &multipart("/upload", &[], Some(("firmware.bin", b"x")))), "upload"),
        (request(&mut server, &multipart("/upload", &[], Some(("force_update.bin", b"x")))), "upload"),
        (request(&mut server, &multipart("/upload", &[], Some(("FORCE_UPDATE.BIN", b"x")))), "upload"),
        (request(&mut server, &multipart("/upload", &[], Some(("Firmware.bin.", b"x")))), "upload"),
        (post(&mut server, "/rename?path=/update.bin&newName=Force_Update.bin"), "rename"),
        (post(&mut server, "/mkdir?name=Sleep"), "mkdir"),
        (post(&mut server, "/rename?path=/update.bin&newName=force_update.bin"), "rename"),
        (post(&mut server, "/mkdir?name=sleep"), "mkdir"),
    ] {
        assert_ne!(attempt.status(), Some(200), "{what} of a reserved name");
    }
    std::fs::remove_file(root.join("update.bin")).unwrap();
    assert_eq!(read(&outside.join("secret.txt")), "secret");
    assert_eq!(read(&root.join(".config/paperust/wifi.txt")), "password");
    assert_eq!(read(&root.join("book.txt")), "book");
    let names: Vec<_> = std::fs::read_dir(&outside).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(names.len(), 2, "nothing new beside the card: {names:?}");
    let names: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(names.len(), 2, "nothing new on the card: {names:?}");
}

#[test]
fn protocol_limits_follow_the_http_core() {
    let root = card("limits");
    let mut server = Server::new(&root, Device);
    let prefix = b"GET /api/status HTTP/1.1\r\nHost: reader\r\n".to_vec();
    let mut header = prefix.clone();
    header.extend_from_slice(&[b"X-Test: ".to_vec(), vec![b'x'; 8192], b"\r\n\r\n".to_vec()].concat());
    assert_eq!(request(&mut server, &header).status(), Some(431));
    let uri = [b"GET /".to_vec(), vec![b'x'; 5000], b" HTTP/1.1\r\n\r\n".to_vec()].concat();
    assert_eq!(request(&mut server, &uri).status(), Some(414));
    assert_eq!(request(&mut server, &prefix).status(), Some(400), "incomplete headers and EOF");
    let mut bare_cr = prefix.clone();
    bare_cr.extend_from_slice(b"X-Test: value\rx\r\n\r\n");
    assert_eq!(request(&mut server, &bare_cr).status(), Some(400), "CR without LF");
    assert_eq!(request(&mut server, b"GET\r\n\r\n").status(), Some(400), "a request line without a target");

    let storm = format!("/api/files?path=/&{}", "&".repeat(3500));
    assert_eq!(get(&mut server, &storm).status(), Some(200));
    let many = format!("/api/files?{}path=/missing", "x=1&".repeat(256));
    assert_eq!(get(&mut server, &many).status(), Some(200), "the 257th argument is ignored");

    let boundary = "PapyrixBoundary";
    let part = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\n");
    let end = format!("\r\n--{boundary}--\r\n");
    let bodies = [
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\nvalue{end}", "x".repeat(5000)),
        format!("{part}{}x{end}", format!("{}\r\n", "x".repeat(1000)).repeat(17)),
        format!("{part}incomplete"),
        format!("--{boundary}\r\n{}", "\r\n".repeat(80)),
    ];
    for body in bodies {
        let text = format!(
            "POST /upload?path=/ HTTP/1.1\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        assert!(request(&mut server, text.as_bytes()).out.is_empty(), "a broken form gets no answer");
    }
    let long_boundary =
        format!("POST /upload HTTP/1.1\r\nContent-Type: multipart/form-data; boundary={}\r\n\r\n", "b".repeat(71));
    assert_eq!(request(&mut server, long_boundary.as_bytes()).status(), Some(400));
}

#[test]
fn helpers_follow_cpp() {
    assert_eq!(image_cache_path("/dir/photo.jpg"), "/dir/.photo.jpg.bmp");
    let long = format!("/d/{}.jpg", "я".repeat(130));
    let cache = image_cache_path(&long);
    let name = cache.rsplit('/').next().unwrap();
    assert!(name.len() <= 250 && name.ends_with(".jpg.bmp") && name.contains('~'), "{name}");
    assert!(matches_etag(b" *", b"\"a\""));
    assert!(matches_etag(b"\"x\", W/\"a\"", b"\"a\""));
    assert!(!matches_etag(b"\"x\" \"a\"", b"\"a\""));
    assert!(!matches_etag(b"a", b"\"a\""));
    assert!(!matches_etag(b"", b"\"a\""));
}

#[test]
fn review_cases() {
    let root = card("review");
    std::fs::create_dir_all(root.join("sleep")).unwrap();
    std::fs::write(root.join(".a.jpg.bmp"), b"cache").unwrap();
    let mut server = Server::new(&root, Device);
    for path in ["%2F%2F", "//", "/sleep//", "/sleep/", "/a//b"] {
        let answer = post(&mut server, &format!("/delete?path={path}&type=folder"));
        assert!(refused(answer.status()), "{path}: {:?}", answer.status());
    }
    assert!(root.join("sleep").is_dir() && root.join(".a.jpg.bmp").is_file());
    assert!(refused(post(&mut server, "/rename?path=//&newName=x").status()));

    // A URL-encoded body adds arguments, as in Arduino.
    let body = "name=Notes";
    let text = format!(
        "POST /mkdir HTTP/1.1\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    assert_eq!(request(&mut server, text.as_bytes()).status(), Some(200));
    assert!(root.join("Notes").is_dir());

    server.restrict_origins(vec!["http://127.0.0.1:80".into()]);
    let foreign = request(&mut server, b"POST /mkdir?name=Evil HTTP/1.1\r\nOrigin: http://evil.example\r\n\r\n");
    assert_eq!(foreign.status(), Some(403));
    assert!(!root.join("Evil").exists());
    let own = request(&mut server, b"POST /mkdir?name=Own HTTP/1.1\r\nOrigin: http://127.0.0.1:80\r\n\r\n");
    assert_eq!(own.status(), Some(200));
}

#[test]
fn rebound_names_are_refused() {
    let root = card("rebind");
    let mut server = Server::new(&root, Device);
    server.restrict_hosts(vec!["127.0.0.1:80".into()]);
    let rebound = request(&mut server, b"POST /mkdir?name=Evil HTTP/1.1\r\nHost: evil.example:80\r\n\r\n");
    assert_eq!(rebound.status(), Some(403));
    assert!(!root.join("Evil").exists());
    assert_eq!(request(&mut server, b"GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:80\r\n\r\n").status(), Some(200));
}

fn head(script: &Script) -> String {
    let at = script.out.windows(4).position(|window| window == b"\r\n\r\n").unwrap_or(script.out.len());
    String::from_utf8_lossy(&script.out[..at]).into_owned()
}

#[test]
fn the_access_code_guards_everything_but_the_page() {
    let root = card("access");
    let mut server = Server::new(&root, Device);
    server.require_code("ABCD2345");
    // The page asks for the code itself.
    assert_eq!(get(&mut server, "/").status(), Some(200));
    assert_eq!(get(&mut server, "/api/status").status(), Some(401));
    let mkdir =
        |code_header: &str| format!("POST /mkdir?name=Made HTTP/1.1\r\nHost: reader\r\n{code_header}\r\n").into_bytes();
    assert_eq!(request(&mut server, &mkdir("")).status(), Some(401));
    assert!(!root.join("Made").exists());
    // An upload without the code is read and dropped, never written.
    let form = multipart("/upload", &[], Some(("book.epub", b"data")));
    assert_eq!(request(&mut server, &form).status(), Some(401));
    assert!(!root.join("book.epub").exists());

    // A script sends the header; the page keeps a cookie; typed codes may be in lower case.
    assert_eq!(request(&mut server, &mkdir("X-Paperust-Code: ABCD2345\r\n")).status(), Some(200));
    assert!(root.join("Made").is_dir());
    let mut status = |cookie: &str| {
        let text =
            format!("GET /api/status HTTP/1.1\r\nHost: reader\r\nCookie: theme=dark; paperust_code={cookie}\r\n\r\n");
        request(&mut server, text.as_bytes()).status()
    };
    assert_eq!(status("ABCD2345"), Some(200));
    assert_eq!(status("abcd2345"), Some(200));

    // The form posted to `/` sets the cookie and goes back to the page; a wrong code goes back
    // without it.
    let signed = sign_in(&mut server, "abcd2345", None);
    assert_eq!(signed.status(), Some(303));
    assert!(head(&signed).contains("Set-Cookie: paperust_code=ABCD2345; Path=/; HttpOnly; SameSite=Strict"));
    let wrong = sign_in(&mut server, "WRONG", None);
    assert_eq!(wrong.status(), Some(303));
    assert!(head(&wrong).contains("Location: /?wrong"));
    assert!(head(&wrong).contains("Set-Cookie: paperust_code=; Path=/; Max-Age=0"), "a wrong code drops the cookie");
    assert_eq!(post(&mut server, "/").status(), Some(400), "a form without the code");
    // A code in the address only serves the page: a picture on another site cannot guess.
    let in_address = get(&mut server, "/?code=ABCD2345");
    assert_eq!(in_address.status(), Some(200));
    assert!(!head(&in_address).contains("Set-Cookie"));
}

#[test]
fn only_the_page_itself_signs_in() {
    let root = card("access-origin");
    let mut server = Server::new(&root, Device);
    server.require_code("ABCD2345");
    server.restrict_origins(vec!["http://10.0.0.7".into()]);
    // A form of another site is refused before its code counts.
    for _ in 0..paperust_web::MAX_WRONG_CODES + 1 {
        assert_eq!(sign_in(&mut server, "GUESS", Some("http://evil.example")).status(), Some(403));
    }
    let signed = sign_in(&mut server, "ABCD2345", Some("http://10.0.0.7"));
    assert_eq!(signed.status(), Some(303));
    assert!(head(&signed).contains("Set-Cookie: paperust_code=ABCD2345"), "not locked by the refused forms");
}

#[test]
fn too_many_wrong_codes_lock_the_server() {
    let root = card("access-lock");
    let mut server = Server::new(&root, Device);
    server.require_code("ABCD2345");
    // Requests without a code are not guesses.
    for _ in 0..20 {
        assert_eq!(get(&mut server, "/api/status").status(), Some(401));
    }
    for guess in 1..paperust_web::MAX_WRONG_CODES {
        let text = format!("GET /api/status HTTP/1.1\r\nX-Paperust-Code: GUESS{guess}\r\n\r\n");
        assert_eq!(request(&mut server, text.as_bytes()).status(), Some(401));
    }
    let last = sign_in(&mut server, "LAST", None);
    assert_eq!(last.status(), Some(303));
    assert!(head(&last).contains("Location: /\r\n"), "back to the page, which shows the refusal");
    // Now even the right code is refused, until a new server starts.
    let right = b"GET /api/status HTTP/1.1\r\nX-Paperust-Code: ABCD2345\r\n\r\n";
    assert_eq!(request(&mut server, right).status(), Some(403));
    assert_eq!(get(&mut server, "/").status(), Some(200), "the page still loads and shows the refusal");
}

/// A request over TCP to `port`: the whole answer.
fn over_tcp(port: u16, request: &[u8]) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    stream.write_all(request).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

#[test]
fn the_server_thread_fits_its_stack() {
    use paperust_net::http::server::Link;
    let root = card("thread");
    std::fs::create_dir_all(root.join("Books")).unwrap();
    std::fs::write(root.join("Books/old.epub"), b"old").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut link = Link::start(listener, Server::new(&root, Device), paperust_web::thread_options()).unwrap();
    let port = link.port();
    let get = |target: &str| over_tcp(port, format!("GET {target} HTTP/1.1\r\nHost: reader\r\n\r\n").as_bytes());
    let post = |target: &str| {
        over_tcp(port, format!("POST {target} HTTP/1.1\r\nHost: reader\r\nContent-Length: 0\r\n\r\n").as_bytes())
    };

    assert!(get("/").starts_with("HTTP/1.1 200"));
    assert!(get("/api/status").contains("\"version\":\"0.0.0\""));
    assert!(get("/api/files?path=/Books").contains("old.epub"));
    let book: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let answer = over_tcp(port, &multipart("/upload?path=%2FBooks", &[], Some(("new.epub", &book))));
    assert!(answer.ends_with("File uploaded: new.epub"), "{answer}");
    assert_eq!(std::fs::read(root.join("Books/new.epub")).unwrap(), book);
    let download = get("/download?path=/Books/new.epub");
    assert!(download.starts_with("HTTP/1.1 200") && download.len() > book.len(), "{}", short(&download));
    let png = b"\x89PNG\r\n\x1a\n and the rest of a picture".to_vec();
    assert!(over_tcp(port, &multipart("/api/sleep", &[], Some(("p.png", &png)))).ends_with("Sleep image uploaded"));
    assert!(post("/mkdir?path=/Books&name=Shelf").starts_with("HTTP/1.1 200"));
    assert!(post("/rename?path=/Books/old.epub&newName=older.epub").starts_with("HTTP/1.1 200"));
    assert!(post("/delete?path=/Books/older.epub&type=file").starts_with("HTTP/1.1 200"));
    assert!(get("/api/fonts").starts_with("HTTP/1.1 200"));
    assert!(get("/missing").starts_with("HTTP/1.1 404"));

    // The deletion reaches the main loop as news, and a stop ends the thread.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut news = Vec::new();
    while news.is_empty() && std::time::Instant::now() < deadline {
        news.extend(link.poll().into_iter().filter_map(|event| match event {
            paperust_net::http::server::Event::News(path) => Some(path),
            paperust_net::http::server::Event::Served { .. } => None,
        }));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(news, ["/Books/older.epub"]);
    assert!(!link.ended());
    link.finish();
    std::fs::remove_dir_all(&root).unwrap();
}

/// A reader with a book open.
struct Reading;

impl Host for Reading {
    fn status(&self) -> Status {
        Device.status()
    }

    fn check_firmware(&self, path: &Path) -> Result<(), String> {
        Device.check_firmware(path)
    }

    fn open_book(&self) -> Option<String> {
        Some("/Books/Shelf/open.epub".into())
    }
}

#[test]
fn the_open_book_is_neither_deleted_renamed_nor_overwritten() {
    let root = card("open-book");
    std::fs::create_dir_all(root.join("Books/Shelf")).unwrap();
    std::fs::write(root.join("Books/Shelf/open.epub"), b"open").unwrap();
    std::fs::write(root.join("Books/Shelf/other.epub"), b"other").unwrap();
    let mut server = Server::new(&root, Reading);
    let mut ask = |text: Vec<u8>| served(Script::new(&text), &mut server);
    let post =
        |target: &str| format!("POST {target} HTTP/1.1\r\nHost: reader\r\nContent-Length: 0\r\n\r\n").into_bytes();
    for target in [
        "/delete?path=/Books/Shelf/open.epub&type=file",
        "/delete?path=/books/shelf/OPEN.EPUB&type=file",
        "/delete?path=/Books/Shelf&type=folder",
        "/rename?path=/Books/Shelf/open.epub&newName=x.epub",
        "/rename?path=/Books&newName=Other",
    ] {
        let answer = ask(post(target));
        assert_eq!(answer.status(), Some(409), "{target}");
        assert_eq!(answer.body(), b"The book is open on the reader");
    }
    let upload = ask(multipart("/upload?path=%2FBooks%2FShelf", &[], Some(("open.epub", b"new"))));
    assert_eq!(upload.body(), b"The book is open on the reader");
    assert_eq!(std::fs::read(root.join("Books/Shelf/open.epub")).unwrap(), b"open");

    // The other books are the server's as before; a name that only starts like the book too.
    assert_eq!(ask(post("/delete?path=/Books/Shelf/other.epub&type=file")).status(), Some(200));
    assert_eq!(ask(post("/rename?path=/Books/Shelf/open.epu&newName=x.epub")).status(), Some(404));
    let upload = ask(multipart("/upload?path=%2FBooks%2FShelf", &[], Some(("open.epub2.txt", b"x"))));
    assert_eq!(upload.status(), Some(200), "{}", String::from_utf8_lossy(&upload.out));
}
