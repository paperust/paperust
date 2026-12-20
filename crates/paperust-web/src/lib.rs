//! The file manager of the reader over HTTP: the routes of the web server (`PapyrixWebServer.cpp`)
//! over the card mounted at a directory, the upload into a temporary file renamed into place
//! (`UploadState.h`), and the page the browser shows (`assets/app.html`, gzipped at build time).
//!
//! The HTTP core, the checks of names and paths and the card helpers come from
//! [`paperust_net`]; this crate holds the reader's policy: which files are listed, uploaded,
//! hidden or protected, and where uploads go.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub use paperust_net::card::{DATA_DIR, image_cache_path};
use paperust_net::card::{forget_place, note_place};
use paperust_net::http::server::Site;
use paperust_net::http::{Body, BodyStream, Handler, Method, Request, Response, UploadSink};
use paperust_net::names::{append_path_component, is_safe_web_path, prepare_file_name, prepare_web_path};

pub mod access;
mod page;

pub use access::MAX_WRONG_CODES;
use access::{Credential, Gate};

/// Where an uploaded firmware image goes (`PAPYRIX_FIRMWARE_FILE`).
pub const FIRMWARE_PATH: &str = "/firmware.bin";
/// The stack of the server's thread. Its buffers are on the heap; the test
/// `the_server_thread_fits_its_stack` serves every kind of route through a thread of this size
/// in a debug build on a 64-bit PC, which needs more stack than the 32-bit release firmware.
pub const SERVER_STACK: usize = 16 * 1024;
/// The server serves one client at a time: a connection gets this long, plus a second for each
/// [`BYTES_PER_SECOND`] it moves either way, so a trickling client cannot hold it for long.
pub const CONNECTION_BUDGET: std::time::Duration = std::time::Duration::from_secs(30);
/// See [`CONNECTION_BUDGET`].
pub const BYTES_PER_SECOND: u64 = 4 * 1024;

/// How the server runs on its thread (`paperust_net::http::server::Link`), on the device and
/// in the simulator.
pub fn thread_options() -> paperust_net::http::server::Options {
    paperust_net::http::server::Options {
        budget: CONNECTION_BUDGET,
        bytes_per_second: BYTES_PER_SECOND,
        stack_size: SERVER_STACK,
        name: "web".into(),
        at_end: None,
    }
}

/// Where an uploaded translation goes, in the reader's data folder ([`DATA_DIR`]).
pub const LOCALE_PATH: &str = "/.config/paperust/locale.txt";

/// The reader's font families, in its data folder ([`DATA_DIR`]): a family is a folder with
/// [`FONT_FILES`] in it, as `paperust-app` reads them.
pub const FONTS_PATH: &str = "/.config/paperust/fonts";
/// The faces of a family: the regular one, which the reader needs, and an optional bold one.
pub const FONT_FILES: [&str; 2] = ["regular.epdfont", "bold.epdfont"];
/// Longest family name, in bytes, that the reader takes.
pub const MAX_FONT_NAME_BYTES: usize = 31;
/// Largest font file that the reader loads.
pub const MAX_FONT_BYTES: u64 = 4 * 1024 * 1024;
/// Families listed, as many as the reader offers.
pub const MAX_FONT_FAMILIES: usize = 64;
/// The length of the start of a font file that an upload checks: the magic `EPDF` and the
/// version, a little-endian u16.
const FONT_HEADER: usize = 6;

/// Whether byte `index` of the start of a font file is one the reader loads: the magic `EPDF`
/// and version 1 or 2.
fn font_header_byte(index: usize, byte: u8) -> bool {
    match index {
        0..4 => byte == b"EPDF"[index],
        4 => matches!(byte, 1 | 2),
        _ => byte == 0,
    }
}

/// The custom sleep image, in the reader's data folder ([`DATA_DIR`]): the picture as uploaded,
/// a JPEG, PNG or BMP file recognised by its first bytes ([`picture_format`]). The reader
/// converts it into [`SLEEP_FRAME_PATH`] at a later sleep.
pub const SLEEP_IMAGE_PATH: &str = "/.config/paperust/sleep/image";
/// The picture converted for the reader's screen: removed with every new picture, with
/// [`SLEEP_STAMP_PATH`].
pub const SLEEP_FRAME_PATH: &str = "/.config/paperust/sleep/frame.bmp";
/// The reader's record of what the frame was made from, or that the picture failed; without it
/// the reader converts the picture again.
pub const SLEEP_STAMP_PATH: &str = "/.config/paperust/sleep/frame.src";
/// Largest sleep image taken. The reader's memory does not depend on it (pictures are converted
/// row by row, at most 2048 × 3072 pixels); it bounds the upload and the conversion time. The
/// page scales larger pictures down before it sends them.
pub const MAX_SLEEP_IMAGE_BYTES: u64 = 4 * 1024 * 1024;
/// Bytes of a picture's start that tell its format (the PNG signature is the longest).
const IMAGE_HEAD_BYTES: usize = 8;

/// Names the server neither lists nor touches (`HIDDEN_FS_ITEMS`), besides names starting
/// with a dot.
const HIDDEN_FS_ITEMS: [&str; 8] = [
    "System Volume Information",
    "LOST.DIR",
    "$RECYCLE.BIN",
    "config",
    "XTCache",
    "sleep",
    "firmware.bin",
    "force_update.bin",
];

/// What the device tells about itself for `/api/status`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub version: String,
    pub ip: String,
    pub access_point: bool,
    pub rssi: i32,
    pub free_heap: u32,
    pub uptime_seconds: u64,
}

/// The device side of the server.
pub trait Host {
    fn status(&self) -> Status;

    /// The web path of the book the reader has open, if any (a board that keeps a book open
    /// with the radio on): the server neither deletes, renames nor overwrites it or a folder
    /// above it. Its working folder is in the data folder, which no general route reaches.
    fn open_book(&self) -> Option<String> {
        None
    }

    /// Checks an uploaded firmware image, complete at `path` (beside the reader's data), before
    /// it replaces `/firmware.bin`: `Err` gives the reason, which the browser shows, and the
    /// image is deleted. The device checks it as an update would, signature included, so that
    /// only an image it would install waits on the card for the user to confirm.
    fn check_firmware(&self, path: &Path) -> Result<(), String>;
}

/// The answer to a change of the book the reader has open.
const BOOK_OPEN: &str = "The book is open on the reader";

/// `FsHelpers::isHiddenFsItem`, with the dot rule of the routes. The card is FAT, which ignores
/// ASCII case and drops trailing dots and spaces, so `Firmware.bin.` names `firmware.bin` and is
/// hidden too.
pub fn is_hidden_name(name: &str) -> bool {
    let on_card = name.trim_end_matches(['.', ' ']);
    name.starts_with('.') || HIDDEN_FS_ITEMS.iter().any(|item| item.eq_ignore_ascii_case(on_card))
}

/// `FsHelpers::hasExtension`: the text after the last dot, ignoring ASCII case.
fn has_extension(name: &str, extension: &str) -> bool {
    name.rfind('.').is_some_and(|dot| name[dot..].eq_ignore_ascii_case(extension))
}

fn is_image_file(name: &str) -> bool {
    [".jpg", ".jpeg", ".png", ".bmp"].iter().any(|extension| has_extension(name, extension))
}

/// `FsHelpers::isSupportedBookFile`, with the archives the reader opens.
fn is_supported_book_file(name: &str) -> bool {
    [".epub", ".xtc", ".xtch", ".xtg", ".xth", ".txt", ".text", ".md", ".markdown", ".fb2", ".html", ".htm", ".xhtml"]
        .iter()
        .any(|extension| has_extension(name, extension))
        || paperust_formats::FileKind::of_name(name).is_some()
}

/// The files an upload may create: books, images, fonts and firmware.
fn is_uploadable(name: &str) -> bool {
    is_supported_book_file(name)
        || is_image_file(name)
        || [".epdfont", ".bin"].iter().any(|extension| has_extension(name, extension))
}

/// `isImageCacheName`: `.photo.jpg.bmp`, the converted copy the image viewer keeps.
/// The format of a picture by its first bytes, as the reader's converter (`paperust-image`)
/// recognises it; `None` for anything else.
fn picture_format(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0xFF, 0xD8]) {
        Some("jpeg")
    } else if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if head.starts_with(b"BM") {
        Some("bmp")
    } else {
        None
    }
}

fn is_image_cache_name(name: &str) -> bool {
    name.len() >= 6
        && name.starts_with('.')
        && has_extension(name, ".bmp")
        && name.get(1..name.len() - 4).is_some_and(is_image_file)
}

/// `UploadState`: the file being received, written beside the reader's data and renamed over
/// the destination when complete, keeping the old file until then.
#[derive(Debug, Default)]
struct Upload {
    file_name: String,
    size: u64,
    success: bool,
    error: String,
    destination: PathBuf,
    temporary: Option<PathBuf>,
    backup: PathBuf,
    file: Option<File>,
    /// A font: checked for its header ([`font_header_byte`]) and [`MAX_FONT_BYTES`] as it arrives.
    font: bool,
    /// A sleep image: checked for a picture's start and [`MAX_SLEEP_IMAGE_BYTES`] as it
    /// arrives; `head` keeps its first [`IMAGE_HEAD_BYTES`].
    image: bool,
    head: Vec<u8>,
    /// A firmware image: checked by [`Host::check_firmware`] once complete.
    firmware: bool,
    /// A family folder made for this upload, removed again if the upload fails and leaves it
    /// empty.
    made_folder: Option<PathBuf>,
}

static NEXT_UPLOAD_ID: AtomicU32 = AtomicU32::new(0);

impl Upload {
    fn reset(&mut self) {
        self.abort();
        *self = Self::default();
    }

    fn begin(&mut self, data_dir: &Path, destination: PathBuf) -> bool {
        self.abort();
        self.size = 0;
        self.success = false;
        self.error.clear();
        if destination.exists() && !destination.is_file() {
            self.error = "Cannot replace destination".into();
            return false;
        }
        self.destination = destination;
        if fs::create_dir_all(data_dir).is_err() {
            self.error = "Failed to create upload directory".into();
            return false;
        }
        // Sixteen names, as in C++.
        for _ in 0..16 {
            let id = NEXT_UPLOAD_ID.fetch_add(1, Ordering::Relaxed);
            let temporary = data_dir.join(format!(".upload-{id:08x}.tmp"));
            let backup = data_dir.join(format!(".upload-{id:08x}.bak"));
            if temporary.exists() || backup.exists() {
                continue;
            }
            if let Ok(file) = File::options().write(true).create_new(true).open(&temporary) {
                self.file = Some(file);
                self.temporary = Some(temporary);
                self.backup = backup;
                return true;
            }
            break;
        }
        self.error = "Failed to create upload file".into();
        false
    }

    fn write(&mut self, data: &[u8]) {
        if !self.error.is_empty() {
            return;
        }
        if self.file.is_none() {
            return;
        }
        if self.font {
            let seen = usize::try_from(self.size).unwrap_or(usize::MAX).min(FONT_HEADER);
            let checked = (FONT_HEADER - seen).min(data.len());
            if !data[..checked].iter().enumerate().all(|(index, byte)| font_header_byte(seen + index, *byte)) {
                self.error = "Not an .epdfont font".into();
                self.abort();
                return;
            }
            if self.size + data.len() as u64 > MAX_FONT_BYTES {
                self.error = format!("Font is larger than {} MB", MAX_FONT_BYTES / (1024 * 1024));
                self.abort();
                return;
            }
        }
        if self.image {
            if self.head.len() < IMAGE_HEAD_BYTES {
                let taken = (IMAGE_HEAD_BYTES - self.head.len()).min(data.len());
                self.head.extend_from_slice(&data[..taken]);
                if self.head.len() == IMAGE_HEAD_BYTES && !self.is_picture() {
                    return;
                }
            }
            if self.size + data.len() as u64 > MAX_SLEEP_IMAGE_BYTES {
                self.error = format!("Image is larger than {} MB", MAX_SLEEP_IMAGE_BYTES / (1024 * 1024));
                self.abort();
                return;
            }
        }
        let Some(file) = self.file.as_mut() else { return };
        if file.write_all(data).is_err() {
            self.error = "Write failed - disk full?".into();
            self.abort();
            return;
        }
        self.size += data.len() as u64;
    }

    /// Ends the upload; `check_firmware` checks a complete firmware image before it replaces
    /// the destination.
    fn finish(&mut self, check_firmware: impl FnOnce(&Path) -> Result<(), String>) {
        if !self.error.is_empty() {
            return;
        }
        if self.font && self.size < FONT_HEADER as u64 {
            self.error = "Not an .epdfont font".into();
            self.abort();
            return;
        }
        if self.image && !self.is_picture() {
            return;
        }
        let Some(file) = self.file.take() else { return };
        if file.sync_all().is_err() {
            self.error = "Write failed - disk full?".into();
            self.abort();
            return;
        }
        drop(file);
        let Some(temporary) = self.temporary.clone() else { return };
        if self.firmware
            && let Err(reason) = check_firmware(&temporary)
        {
            self.error = reason;
            self.abort();
            return;
        }
        let had_file = self.destination.exists();
        // Where the backup goes back, for `card::sweep` after a power loss. A note that cannot
        // be written (a nearly full card) does not fail the upload: it goes on as before notes.
        if had_file && !self.note_backup() {
            forget_place(&self.backup);
        }
        if had_file && fs::rename(&self.destination, &self.backup).is_err() {
            self.error = "Failed to preserve original file".into();
            if !self.destination.exists() && self.backup.exists() {
                self.error = if fs::rename(&self.backup, &self.destination).is_ok() || self.destination.exists() {
                    "Upload failed - original restored".into()
                } else {
                    format!("Original file retained at {}", self.backup_name())
                };
            }
            // A backup left in the data folder keeps its note.
            if !self.backup.exists() {
                forget_place(&self.backup);
            }
            self.abort();
            return;
        }
        if fs::rename(&temporary, &self.destination).is_err() {
            self.error = "Failed to replace file".into();
            if had_file && fs::rename(&self.backup, &self.destination).is_err() && self.backup.exists() {
                self.error = format!("Original file retained at {}", self.backup_name());
            } else {
                forget_place(&self.backup);
            }
            self.abort();
            return;
        }
        self.temporary = None;
        self.made_folder = None;
        if had_file {
            let _ = fs::remove_file(&self.backup);
            forget_place(&self.backup);
        }
        self.success = true;
    }

    /// Whether the start of a sleep image is that of a picture the reader converts; ends the
    /// upload with an error if not.
    fn is_picture(&mut self) -> bool {
        if picture_format(&self.head).is_some() {
            return true;
        }
        self.error = "Not a JPEG, PNG or BMP image".into();
        self.abort();
        false
    }

    /// Writes down where the backup goes back; the card's root is above the data folder.
    fn note_backup(&self) -> bool {
        let root = self.backup.parent().and_then(Path::parent).and_then(Path::parent);
        root.is_some_and(|root| note_place(root, &self.backup, &self.destination).is_ok())
    }

    /// The backup as a path on the card, as C++ names it.
    fn backup_name(&self) -> String {
        let name = self.backup.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        format!("/{DATA_DIR}/{name}")
    }

    fn abort(&mut self) {
        self.file = None;
        if let Some(temporary) = self.temporary.take() {
            let _ = fs::remove_file(temporary);
        }
        if let Some(folder) = self.made_folder.take() {
            // Only an empty folder goes.
            let _ = fs::remove_dir(folder);
        }
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.abort();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadKind {
    File,
    Font,
    SleepImage,
    Locale,
    Firmware,
}

fn upload_kind(request: &Request) -> Option<UploadKind> {
    if request.method != Method::Post {
        return None;
    }
    match request.path.as_str() {
        "/upload" => Some(UploadKind::File),
        "/api/fonts" => Some(UploadKind::Font),
        "/api/sleep" => Some(UploadKind::SleepImage),
        "/api/locale" => Some(UploadKind::Locale),
        "/api/firmware" => Some(UploadKind::Firmware),
        _ => None,
    }
}

/// The server over a card: routes requests and receives uploads.
pub struct Server<H: Host> {
    card: PathBuf,
    host: H,
    upload: Upload,
    deleted: Vec<String>,
    allowed_origins: Option<Vec<String>>,
    allowed_hosts: Option<Vec<String>>,
    access: Option<Gate>,
}

/// The cookie the page keeps the access code in.
const ACCESS_COOKIE: &str = "paperust_code";
/// The answer once too many wrong codes were heard.
const LOCKED: &str = "Too many wrong access codes: start the file transfer on the reader again";

/// The last component of a web path.
fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn json_string(out: &mut Vec<u8>, text: &str) {
    out.push(b'"');
    for c in text.chars() {
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            '\u{8}' => out.extend_from_slice(b"\\b"),
            '\u{c}' => out.extend_from_slice(b"\\f"),
            c if u32::from(c) < 0x20 => out.extend_from_slice(format!("\\u{:04x}", u32::from(c)).as_bytes()),
            c => {
                let mut buf = [0; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
}

/// The JSON array of a directory, made entry by entry.
#[derive(Debug)]
struct Listing {
    entries: fs::ReadDir,
    first: bool,
    opened: bool,
}

impl BodyStream for Listing {
    fn length(&self) -> Option<u64> {
        None
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        if !self.opened {
            self.opened = true;
            out.push(b'[');
        }
        for entry in self.entries.by_ref() {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_hidden_name(&name) {
                continue;
            }
            let metadata = entry.metadata()?;
            let directory = metadata.is_dir();
            if !self.first {
                out.push(b',');
            }
            self.first = false;
            out.extend_from_slice(b"{\"name\":");
            json_string(out, &name);
            let size = if directory { 0 } else { metadata.len() };
            let epub = !directory && has_extension(&name, ".epub");
            out.extend_from_slice(
                format!(",\"isDirectory\":{directory},\"size\":{size},\"isEpub\":{epub}}}").as_bytes(),
            );
            return Ok(true);
        }
        out.push(b']');
        Ok(false)
    }
}

/// A file sent in pieces.
/// The bytes of a download read at a time.
const DOWNLOAD_PIECE: usize = 4096;

#[derive(Debug)]
struct Download {
    file: File,
    length: u64,
}

impl BodyStream for Download {
    fn length(&self) -> Option<u64> {
        Some(self.length)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        // Straight into `out`, without a buffer on the server thread's stack.
        let start = out.len();
        out.resize(start + DOWNLOAD_PIECE, 0);
        let read = self.file.read(&mut out[start..]);
        out.truncate(start + *read.as_ref().unwrap_or(&0));
        Ok(read? > 0)
    }
}

impl<H: Host> Server<H> {
    /// A server of the card mounted at `card`.
    pub fn new(card: impl Into<PathBuf>, host: H) -> Self {
        Self {
            card: card.into(),
            host,
            upload: Upload::default(),
            deleted: Vec::new(),
            allowed_origins: None,
            allowed_hosts: None,
            access: None,
        }
    }

    /// Answers only requests that carry `code`: in the cookie the page sets when its form posts
    /// `code` to `/`, or in the `X-Paperust-Code` header. The page itself is
    /// served without it and asks for the code. After [`MAX_WRONG_CODES`] wrong codes every
    /// request is refused until a new server starts.
    pub fn require_code(&mut self, code: &str) {
        self.access = Some(Gate::new(code, ACCESS_COOKIE, LOCKED));
    }

    fn credential(&self, request: &Request) -> Credential {
        self.access.as_ref().map_or(Credential::Right, |gate| gate.credential(request))
    }

    fn refuse(&mut self, credential: Credential) -> Response {
        match &mut self.access {
            Some(gate) => gate.refuse(credential),
            None => Response::text(403, "Forbidden"),
        }
    }

    /// Refuses requests a browser sends from pages of other origins (an `Origin` header not in
    /// `origins`): on a PC, so that a web page open in the browser cannot change the card.
    /// Requests without `Origin` (scripts, curl, same-origin reads) are answered.
    pub fn restrict_origins(&mut self, origins: Vec<String>) {
        self.allowed_origins = Some(origins);
    }

    /// Refuses requests whose `Host` header is not one of `hosts`: a page that rebinds its own
    /// name to 127.0.0.1 still sends that name. Requests without `Host` are answered.
    pub fn restrict_hosts(&mut self, hosts: Vec<String>) {
        self.allowed_hosts = Some(hosts);
    }

    fn host_allowed(&self, request: &Request) -> bool {
        let listed = |list: &Option<Vec<String>>, value: Option<&[u8]>| match (list, value) {
            (Some(list), Some(value)) => list.iter().any(|allowed| allowed.as_bytes().eq_ignore_ascii_case(value)),
            _ => true,
        };
        listed(&self.allowed_origins, request.origin.as_deref()) && listed(&self.allowed_hosts, request.host.as_deref())
    }

    /// Whether `path` (a prepared web path) is the open book or a folder above it. FAT ignores
    /// ASCII case, so the comparison does too.
    fn in_use(&self, path: &str) -> bool {
        let Some(open) = self.host.open_book() else { return false };
        let (open, path) = (open.as_bytes(), path.trim_end_matches('/').as_bytes());
        open.len() >= path.len()
            && open[..path.len()].eq_ignore_ascii_case(path)
            && (open.len() == path.len() || open[path.len()] == b'/')
    }

    /// Paths deleted through the server since the last call, for the recent list
    /// (`RecentBooksStore::remove` in C++).
    pub fn take_deleted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.deleted)
    }

    /// The file of a checked web path. A second guard behind the checks of `names`: a path
    /// with anything but plain names in it (`..`, a root, a drive) maps to a path with a NUL
    /// byte, on which every `std::fs` call fails.
    fn local(&self, web_path: &str) -> PathBuf {
        let relative = Path::new(web_path.trim_start_matches('/'));
        if relative.components().all(|component| matches!(component, std::path::Component::Normal(_))) {
            self.card.join(relative)
        } else {
            self.card.join("\0")
        }
    }

    fn data_dir(&self) -> PathBuf {
        self.card.join(DATA_DIR)
    }

    fn route(&mut self, request: &Request) -> Response {
        match (request.method, request.path.as_str()) {
            (Method::Get, "/") => self.root(request),
            (Method::Get, "/api/status") => self.status(),
            (Method::Get, "/api/files") => self.file_list(request),
            (Method::Get, "/download") => self.download(request),
            (Method::Post, "/upload") => self.upload_result(|upload| format!("File uploaded: {}", upload.file_name)),
            (Method::Post, "/mkdir") => self.create_folder(request),
            (Method::Post, "/delete") => self.delete(request),
            (Method::Post, "/rename") => self.rename(request),
            (Method::Get, "/api/fonts") => self.font_list(),
            (Method::Post, "/api/fonts") => self.upload_result(|upload| format!("Font uploaded: {}", upload.file_name)),
            (Method::Post, "/api/font-delete") => self.delete_font(request),
            (Method::Get, "/api/sleep") => self.sleep_status(),
            (Method::Get, "/api/sleep-image") => self.sleep_image(),
            (Method::Post, "/api/sleep") => {
                // The reader makes the frame of the new picture at a later sleep.
                if self.upload.success {
                    self.forget_sleep_frame();
                }
                self.upload_result(|_| "Sleep image uploaded".into())
            }
            (Method::Post, "/api/sleep-delete") => self.delete_sleep_image(),
            (Method::Get, "/api/locale") => self.locale_status(),
            (Method::Post, "/api/locale") => self.upload_result(|_| "Locale file uploaded".into()),
            (Method::Post, "/api/locale-delete") => self.delete_fixed(LOCALE_PATH, "locale"),
            (Method::Get, "/api/firmware") => self.firmware_status(),
            (Method::Post, "/api/firmware") => self.upload_result(|_| "Firmware file uploaded".into()),
            (Method::Post, "/api/firmware-delete") => self.delete_fixed(FIRMWARE_PATH, "firmware"),
            _ => Response::text(404, "404 Not Found"),
        }
    }

    /// `handleRoot` and `sendGzipHtml`.
    fn root(&self, request: &Request) -> Response {
        let etag = page::etag();
        let headers =
            vec![("ETag", etag.clone()), ("Cache-Control", "no-cache".into()), ("Content-Encoding", "gzip".into())];
        let page = page::gzip();
        if request.if_none_match.as_deref().is_some_and(|value| matches_etag(value, etag.as_bytes())) {
            return Response { status: 304, content_type: "text/html", headers, body: Body::Length(page.len()) };
        }
        Response { status: 200, content_type: "text/html", headers, body: Body::Bytes(page.to_vec()) }
    }

    fn status(&self) -> Response {
        let status = self.host.status();
        let mut json = b"{\"version\":".to_vec();
        json_string(&mut json, &status.version);
        json.extend_from_slice(b",\"ip\":");
        json_string(&mut json, &status.ip);
        json.extend_from_slice(
            format!(
                ",\"mode\":\"{}\",\"rssi\":{},\"freeHeap\":{},\"uptime\":{}}}",
                if status.access_point { "AP" } else { "STA" },
                if status.access_point { 0 } else { status.rssi },
                status.free_heap,
                status.uptime_seconds
            )
            .as_bytes(),
        );
        Response::new(200, "application/json", json)
    }

    fn file_list(&self, request: &Request) -> Response {
        let path = match request.arg("path") {
            None => "/".to_string(),
            Some(value) => match std::str::from_utf8(value).ok().and_then(prepare_web_path) {
                Some(path) => path,
                None => return Response::new(400, "application/json", "[]"),
            },
        };
        let local = self.local(&path);
        match fs::read_dir(&local) {
            Ok(entries) if local.is_dir() => Response {
                status: 200,
                content_type: "application/json",
                headers: Vec::new(),
                body: Body::Stream(Box::new(Listing { entries, first: true, opened: false })),
            },
            _ => Response::new(404, "application/json", "[]"),
        }
    }

    fn download(&self, request: &Request) -> Response {
        let Some(path) = request.arg("path") else { return Response::text(400, "Missing path") };
        let path = match std::str::from_utf8(path) {
            Ok(path) if path.starts_with('/') && is_safe_web_path(path.as_bytes()) => path,
            _ => return Response::text(400, "Invalid path"),
        };
        let name = base_name(path);
        if is_hidden_name(name) {
            return Response::text(403, "Access denied");
        }
        let local = self.local(path);
        let file = match File::open(&local) {
            Ok(file) if !local.is_dir() => file,
            _ => return Response::text(404, "File not found"),
        };
        let length = file.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        Response {
            status: 200,
            content_type: "application/octet-stream",
            headers: vec![("Content-Disposition", format!("attachment; filename=\"{name}\""))],
            body: Body::Stream(Box::new(Download { file, length })),
        }
    }

    fn upload_result(&mut self, message: impl FnOnce(&Upload) -> String) -> Response {
        let response = if self.upload.success {
            Response::text(200, message(&self.upload))
        } else if self.upload.error.is_empty() {
            Response::text(400, "Unknown error")
        } else {
            Response::text(400, self.upload.error.clone())
        };
        self.upload.reset();
        response
    }

    fn create_folder(&self, request: &Request) -> Response {
        let Some(name) = request.arg("name") else { return Response::text(400, "Missing folder name") };
        let name = match prepare_file_name(name) {
            Ok(name) => name,
            Err(error) => return Response::text(400, error.message()),
        };
        let parent = match request.arg("path") {
            None => "/".to_string(),
            Some(value) => match std::str::from_utf8(value).ok().and_then(prepare_web_path) {
                Some(path) => path,
                None => return Response::text(400, "Invalid path"),
            },
        };
        if is_hidden_name(&name) {
            return Response::text(403, "Reserved name");
        }
        let Some(folder) = append_path_component(&parent, &name) else {
            return Response::text(400, "Path is too long");
        };
        let local = self.local(&folder);
        if local.exists() {
            return Response::text(400, "Folder already exists");
        }
        match fs::create_dir(&local) {
            Ok(()) => Response::text(200, "Folder created"),
            Err(_) => Response::text(500, "Failed to create folder"),
        }
    }

    fn delete(&mut self, request: &Request) -> Response {
        let Some(path) = request.arg("path") else { return Response::text(400, "Missing path") };
        let folder = request.arg("type") == Some(b"folder");
        if path.is_empty() || path == b"/" {
            return Response::text(400, "Cannot delete root");
        }
        let Some(path) = std::str::from_utf8(path).ok().and_then(prepare_web_path) else {
            return Response::text(400, "Invalid path");
        };
        if path == "/" {
            return Response::text(400, "Cannot delete root");
        }
        if is_hidden_name(base_name(&path)) {
            return Response::text(403, "Cannot delete system files");
        }
        if self.in_use(&path) {
            return Response::text(409, BOOK_OPEN);
        }
        let local = self.local(&path);
        if fs::symlink_metadata(&local).is_err() {
            return Response::text(404, "Item not found");
        }
        let removed = if folder {
            remove_image_caches_in_dir(&local);
            if fs::read_dir(&local).is_ok_and(|mut entries| entries.next().is_some()) {
                return Response::text(400, "Folder not empty");
            }
            fs::remove_dir(&local).is_ok()
        } else {
            fs::remove_file(&local).is_ok()
        };
        if !removed {
            return Response::text(500, "Failed to delete");
        }
        if !folder && is_image_file(&path) {
            let _ = fs::remove_file(self.local(&image_cache_path(&path)));
        }
        self.deleted.push(path);
        Response::text(200, "Deleted")
    }

    fn rename(&self, request: &Request) -> Response {
        let (Some(path), Some(new_name)) = (request.arg("path"), request.arg("newName")) else {
            return Response::text(400, "Missing path or newName");
        };
        let path = match std::str::from_utf8(path)
            .ok()
            .filter(|path| !path.is_empty() && *path != "/")
            .and_then(prepare_web_path)
        {
            Some(path) => path,
            None => return Response::text(400, "Invalid parameters"),
        };
        let new_name = match prepare_file_name(new_name) {
            Ok(name) => name,
            Err(error) => return Response::text(400, error.message()),
        };
        if is_hidden_name(base_name(&path)) {
            return Response::text(403, "Cannot rename system files");
        }
        if self.in_use(&path) {
            return Response::text(409, BOOK_OPEN);
        }
        if is_hidden_name(&new_name) {
            return Response::text(403, "Reserved name");
        }
        let local = self.local(&path);
        if fs::symlink_metadata(&local).is_err() {
            return Response::text(404, "Item not found");
        }
        let parent = match path.rfind('/') {
            Some(slash) if slash > 0 => &path[..slash],
            _ => "/",
        };
        let Some(new_path) = append_path_component(parent, &new_name) else {
            return Response::text(400, "Path is too long");
        };
        let new_local = self.local(&new_path);
        if fs::symlink_metadata(&new_local).is_ok() {
            return Response::text(400, "An item with that name already exists");
        }
        match fs::rename(&local, &new_local) {
            Ok(()) => {
                if is_image_file(&path) {
                    let _ = fs::remove_file(self.local(&image_cache_path(&path)));
                }
                Response::text(200, "Renamed")
            }
            Err(_) => Response::text(500, "Failed to rename"),
        }
    }

    /// `[{"name":"Serif","regular":123456,"bold":0}]`: the families the reader may offer,
    /// with the size of each face, 0 where it is missing.
    fn font_list(&self) -> Response {
        let fonts = self.local(FONTS_PATH);
        let names = self.font_families(MAX_FONT_FAMILIES);
        let mut json = b"[".to_vec();
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                json.push(b',');
            }
            json.extend_from_slice(b"{\"name\":");
            json_string(&mut json, name);
            for (face, file) in ["regular", "bold"].iter().zip(FONT_FILES) {
                let size = fs::metadata(fonts.join(name).join(file))
                    .ok()
                    .filter(fs::Metadata::is_file)
                    .map_or(0, |meta| meta.len());
                json.extend_from_slice(format!(",\"{face}\":{size}").as_bytes());
            }
            json.push(b'}');
        }
        json.push(b']');
        Response::new(200, "application/json", json)
    }

    /// The families the reader offers, as `paperust-app` lists them: folders with a name it
    /// takes ([`is_reader_family`]) and a regular face, by name ignoring case, the first
    /// `limit`.
    fn font_families(&self, limit: usize) -> Vec<String> {
        let fonts = self.local(FONTS_PATH);
        let Ok(entries) = fs::read_dir(&fonts) else { return Vec::new() };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_reader_family(name))
            .filter(|name| fonts.join(name).join(FONT_FILES[0]).is_file())
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.truncate(limit);
        names
    }

    /// The family an upload goes to: one the reader offers, by its exact name, or a new name
    /// that passes [`is_new_font_family`] (in NFC) while fewer than [`MAX_FONT_FAMILIES`]
    /// exist. A bold face needs the regular one first, so that every family made here is
    /// listed.
    fn upload_family(&self, request: &Request, face: &str) -> Result<String, &'static str> {
        let raw = request.arg("family").ok_or("Invalid font name")?;
        let families = self.font_families(usize::MAX);
        let offered =
            |name: &str| families[..families.len().min(MAX_FONT_FAMILIES)].iter().any(|family| family == name);
        if let Ok(raw) = std::str::from_utf8(raw)
            && offered(raw)
        {
            return Ok(raw.to_string());
        }
        let name = prepare_file_name(raw).ok().filter(|name| is_new_font_family(name)).ok_or("Invalid font name")?;
        if offered(&name) {
            return Ok(name);
        }
        if face != FONT_FILES[0] {
            return Err("Upload the regular face first");
        }
        if families.len() >= MAX_FONT_FAMILIES {
            return Err("Too many font families");
        }
        Ok(name)
    }

    /// Removes the bold face of a family (`face=bold`), or the whole family; only a family the
    /// reader offers. A family folder that holds anything but its faces is left alone.
    fn delete_font(&self, request: &Request) -> Response {
        let family = request.arg("family").and_then(|family| std::str::from_utf8(family).ok());
        let Some(family) =
            family.filter(|family| self.font_families(MAX_FONT_FAMILIES).iter().any(|name| name == family))
        else {
            return Response::text(404, "Font not found");
        };
        let folder = self.local(FONTS_PATH).join(family);
        if let Some(face) = request.arg("face") {
            if face != b"bold" {
                return Response::text(400, "Invalid face");
            }
            return match fs::remove_file(folder.join(FONT_FILES[1])) {
                Ok(()) => Response::text(200, "Font face deleted"),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Response::text(404, "Font face not found"),
                Err(_) => Response::text(500, "Failed to delete font face"),
            };
        }
        let others = fs::read_dir(&folder)
            .map(|entries| entries.flatten().any(|entry| !FONT_FILES.iter().any(|file| entry.file_name() == **file)));
        if others.unwrap_or(true) {
            return Response::text(400, "Font folder holds other files");
        }
        for file in FONT_FILES {
            let _ = fs::remove_file(folder.join(file));
        }
        match fs::remove_dir(&folder) {
            Ok(()) => Response::text(200, "Font deleted"),
            Err(_) => Response::text(500, "Failed to delete font"),
        }
    }

    /// `{"exists":true,"size":123456,"format":"jpeg"}`, or `{"exists":false}`.
    fn sleep_status(&self) -> Response {
        let json = match self.sleep_picture() {
            Some((length, format)) => format!("{{\"exists\":true,\"size\":{length},\"format\":\"{format}\"}}"),
            None => "{\"exists\":false}".to_string(),
        };
        Response::new(200, "application/json", json)
    }

    /// The sleep image for the page to show.
    fn sleep_image(&self) -> Response {
        let Some((length, format)) = self.sleep_picture() else {
            return Response::text(404, "No sleep image");
        };
        let content_type = match format {
            "png" => "image/png",
            "bmp" => "image/bmp",
            _ => "image/jpeg",
        };
        match File::open(self.local(SLEEP_IMAGE_PATH)) {
            Ok(file) => Response {
                status: 200,
                content_type,
                headers: vec![("Cache-Control", "no-cache".into())],
                body: Body::Stream(Box::new(Download { file, length })),
            },
            Err(_) => Response::text(404, "No sleep image"),
        }
    }

    /// The length and format of the sleep image on the card.
    fn sleep_picture(&self) -> Option<(u64, &'static str)> {
        let local = self.local(SLEEP_IMAGE_PATH);
        let length = fs::metadata(&local).ok().filter(fs::Metadata::is_file)?.len();
        let mut head = [0u8; IMAGE_HEAD_BYTES];
        let read = File::open(&local).ok()?.read(&mut head).ok()?;
        Some((length, picture_format(&head[..read]).unwrap_or("unknown")))
    }

    /// Removes the frame of the old picture and the reader's record of it.
    fn forget_sleep_frame(&self) {
        let _ = fs::remove_file(self.local(SLEEP_FRAME_PATH));
        let _ = fs::remove_file(self.local(SLEEP_STAMP_PATH));
    }

    /// Removes the sleep image and its frame.
    fn delete_sleep_image(&self) -> Response {
        let response = match fs::remove_file(self.local(SLEEP_IMAGE_PATH)) {
            Ok(()) => Response::text(200, "Sleep image deleted"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Response::text(404, "No sleep image"),
            Err(_) => return Response::text(500, "Failed to delete sleep image"),
        };
        self.forget_sleep_frame();
        response
    }

    fn locale_status(&self) -> Response {
        let local = self.local(LOCALE_PATH);
        let mut json = b"{\"exists\":".to_vec();
        match fs::metadata(&local) {
            Ok(metadata) => {
                json.extend_from_slice(format!("true,\"size\":{}", metadata.len()).as_bytes());
                if let Some(language) = language_name(&local) {
                    json.extend_from_slice(b",\"language\":");
                    json_string(&mut json, &language);
                }
            }
            Err(_) => json.extend_from_slice(b"false"),
        }
        json.push(b'}');
        Response::new(200, "application/json", json)
    }

    fn firmware_status(&self) -> Response {
        let json = match fs::metadata(self.local(FIRMWARE_PATH)) {
            Ok(metadata) => format!("{{\"exists\":true,\"size\":{}}}", metadata.len()),
            Err(_) => "{\"exists\":false}".to_string(),
        };
        Response::new(200, "application/json", json)
    }

    fn delete_fixed(&self, path: &str, what: &str) -> Response {
        let local = self.local(path);
        if !local.exists() {
            return Response::text(404, format!("No {what} file found"));
        }
        match fs::remove_file(&local) {
            Ok(()) => Response::text(200, format!("{}{} file deleted", what[..1].to_uppercase(), &what[1..])),
            Err(_) => Response::text(500, format!("Failed to delete {what} file")),
        }
    }

    fn start_upload(&mut self, kind: UploadKind, request: &Request, file_name: &[u8]) {
        self.upload.reset();
        let data_dir = self.data_dir();
        match kind {
            UploadKind::File => {
                let name = match prepare_file_name(file_name) {
                    Ok(name) => name,
                    Err(error) => {
                        self.upload.error = error.message().into();
                        return;
                    }
                };
                self.upload.file_name = name.clone();
                let parent = match request.arg("path") {
                    None => "/".to_string(),
                    Some(value) => match std::str::from_utf8(value).ok().and_then(prepare_web_path) {
                        Some(path) => path,
                        None => {
                            self.upload.error = "Invalid path".into();
                            return;
                        }
                    },
                };
                let Some(path) = append_path_component(&parent, &name) else {
                    self.upload.error = "Path is too long".into();
                    return;
                };
                // Reserved names (`firmware.bin`, …) are written only by their own routes.
                if !is_uploadable(&name) || is_hidden_name(&name) {
                    self.upload.error = "Unsupported file type".into();
                    return;
                }
                if self.in_use(&path) {
                    self.upload.error = BOOK_OPEN.into();
                    return;
                }
                let destination = self.local(&path);
                self.upload.begin(&data_dir, destination);
            }
            UploadKind::Font => {
                let Some(file) = font_file(request.arg("face").unwrap_or(b"regular")) else {
                    self.upload.error = "Invalid face".into();
                    return;
                };
                let family = match self.upload_family(request, file) {
                    Ok(family) => family,
                    Err(error) => {
                        self.upload.error = error.into();
                        return;
                    }
                };
                self.upload.file_name = format!("{family}/{file}");
                if !has_extension(&String::from_utf8_lossy(file_name), ".epdfont") {
                    self.upload.error = "Only .epdfont files accepted".into();
                    return;
                }
                let folder = self.local(FONTS_PATH).join(&family);
                let made = !folder.exists();
                if fs::create_dir_all(&folder).is_err() || !folder.is_dir() {
                    self.upload.error = "Failed to create font folder".into();
                    return;
                }
                let made_folder = made.then(|| folder.clone());
                if self.upload.begin(&data_dir, folder.join(file)) {
                    self.upload.font = true;
                    self.upload.made_folder = made_folder;
                } else if let Some(folder) = made_folder {
                    let _ = fs::remove_dir(folder);
                }
            }
            UploadKind::SleepImage => {
                self.upload.file_name = "sleep image".into();
                let destination = self.local(SLEEP_IMAGE_PATH);
                let folder_made = destination.parent().is_some_and(|folder| fs::create_dir_all(folder).is_ok());
                if !folder_made {
                    self.upload.error = "Failed to create sleep image folder".into();
                    return;
                }
                if self.upload.begin(&data_dir, destination) {
                    self.upload.image = true;
                }
            }
            UploadKind::Locale | UploadKind::Firmware => {
                let (extension, error, name, path) = match kind {
                    UploadKind::Locale => (".txt", "Only .txt files accepted", "locale.txt", LOCALE_PATH),
                    _ => (".bin", "Only .bin files accepted", "firmware.bin", FIRMWARE_PATH),
                };
                self.upload.file_name = name.into();
                if !has_extension(&String::from_utf8_lossy(file_name), extension) {
                    self.upload.error = error.into();
                    return;
                }
                let destination = self.local(path);
                if self.upload.begin(&data_dir, destination) {
                    self.upload.firmware = kind == UploadKind::Firmware;
                }
            }
        }
    }
}

/// True for a name the reader takes as a font family (`fonts::valid_name` of `paperust-app`):
/// a plain, visible folder name of at most [`MAX_FONT_NAME_BYTES`]. Families on the card are
/// listed and deleted by this rule, so that every family the reader offers can be managed.
fn is_reader_family(name: &str) -> bool {
    name.len() <= MAX_FONT_NAME_BYTES
        && !name.is_empty()
        && name.trim() == name
        && !name.starts_with('.')
        && !name.chars().any(|c| c == '/' || c == '\\' || c.is_control())
}

/// True for the name of a new family from the browser: one the reader takes that also passes
/// the checks of a name from the browser, is not a hidden name, and has no trailing dot or space,
/// which FAT would drop.
fn is_new_font_family(name: &str) -> bool {
    is_reader_family(name)
        && name.trim_end_matches(['.', ' ']) == name
        && !is_hidden_name(name)
        && prepare_file_name(name.as_bytes()).is_ok_and(|prepared| prepared == name)
}

/// The file of a face: `regular` or `bold`.
fn font_file(face: &[u8]) -> Option<&'static str> {
    match face {
        b"regular" => Some(FONT_FILES[0]),
        b"bold" => Some(FONT_FILES[1]),
        _ => None,
    }
}

/// `removeImageCachesInDir`: the converted copies of images in a folder, so that a folder
/// holding only them can be deleted.
fn remove_image_caches_in_dir(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if is_image_cache_name(name) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The `_language_name` of a translation file, as `IniParser` reads it: lines of at most 255
/// bytes, `key = value`, comments with `#` or `;`; the value is cut to 63 bytes. Only the
/// first 256 KiB are looked at.
fn language_name(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file.take(256 * 1024));
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = reader.read_until(b'\n', &mut line).ok()?;
        if read == 0 {
            return None;
        }
        line.retain(|byte| *byte != b'\r' && *byte != b'\n');
        line.truncate(255);
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.starts_with('[') || text.starts_with('#') || text.starts_with(';') {
            continue;
        }
        let Some((key, value)) = text.split_once('=') else { continue };
        if key.trim() == "_language_name" {
            let value = value.trim();
            let mut end = value.len().min(63);
            while !value.is_char_boundary(end) {
                end -= 1;
            }
            return (!value.is_empty()).then(|| value[..end].to_string());
        }
    }
}

/// `matchesEtag`: `If-None-Match` holds `*` or a list of (weak) tags with ours among them.
pub fn matches_etag(value: &[u8], etag: &[u8]) -> bool {
    let is_space = |byte: &u8| *byte == b' ' || *byte == b'\t';
    let Some(first) = value.iter().position(|byte| !is_space(byte)) else { return false };
    let mut value = &value[first..];
    if value[0] == b'*' {
        return value[1..].iter().all(is_space);
    }
    let mut matched = false;
    while let Some(start) = value.iter().position(|byte| !is_space(byte) && *byte != b',') {
        value = &value[start..];
        if value.starts_with(b"W/") {
            value = &value[2..];
        }
        if value.first() != Some(&b'"') {
            return false;
        }
        let Some(end) = value[1..].iter().position(|byte| *byte == b'"').map(|end| end + 1) else { return false };
        matched = matched || &value[..=end] == etag;
        value = &value[end + 1..];
        let Some(next) = value.iter().position(|byte| !is_space(byte)) else { break };
        if value[next] != b',' {
            return false;
        }
        value = &value[next + 1..];
    }
    matched
}

impl<H: Host> UploadSink for Server<H> {
    fn start(&mut self, request: &Request, file_name: &[u8]) {
        if let Some(kind) = upload_kind(request) {
            self.start_upload(kind, request, file_name);
        }
    }

    fn write(&mut self, data: &[u8]) {
        self.upload.write(data);
    }

    fn end(&mut self) {
        let host = &self.host;
        self.upload.finish(|path| host.check_firmware(path));
    }

    fn abort(&mut self) {
        if self.upload.success {
            return;
        }
        self.upload.abort();
        if self.upload.error.is_empty() {
            self.upload.error = "Upload aborted".into();
        }
    }
}

impl<H: Host> Handler for Server<H> {
    fn takes_upload(&self, request: &Request) -> bool {
        self.host_allowed(request) && self.credential(request) == Credential::Right && upload_kind(request).is_some()
    }

    fn handle(&mut self, request: &Request) -> Response {
        if !self.host_allowed(request) {
            return Response::text(403, "Forbidden");
        }
        // The page asks for the code itself, and signs in with a form posted to `/`: a POST, so
        // that a page of another origin (which a browser names in `Origin`, refused above)
        // cannot make the reader count wrong codes until it locks, and so that the code stays
        // out of the browser's history. A code in the address is ignored. Everything else needs
        // the code.
        if request.path == "/" {
            match (request.method, &mut self.access) {
                (Method::Get, _) => return self.route(request),
                (Method::Post, Some(gate)) => {
                    return match request.arg("code") {
                        Some(code) => gate.sign_in(code),
                        None => Response::text(400, "Send the form field code"),
                    };
                }
                _ => {}
            }
        }
        match self.credential(request) {
            Credential::Right => self.route(request),
            refused => self.refuse(refused),
        }
    }
}

/// The server on its own thread ([`paperust_net::http::server`]): after each connection the
/// main loop hears of the paths deleted through it, for the recent list.
impl<H: Host + Send + 'static> Site for Server<H> {
    type News = String;

    fn news(&mut self) -> Vec<String> {
        self.take_deleted()
    }
}
