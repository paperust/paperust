//! The test image over the USB cable (docs/CABLE.md): the reader runs as usual on a board
//! wrapped by [`Cable`], and a computer drives it line by line over the port that also carries
//! the log. Unlike remote mode it holds no link and takes nothing from the radio, so the Wi-Fi
//! screens are the application's own, and the sleep is real: a timer wakes the device after
//! [`Cable::wake_after`], because a sleeping chip has no USB port to be woken over.
//!
//! A request is one line, `@ID VERB ARGUMENTS*CRC`, answered by any number of `@ID data ...*CRC`
//! lines and one `@ID ok ...*CRC` or `@ID error ...*CRC`; the CRC-32 (IEEE, eight hexadecimal digits)
//! covers the text between the `@` and the `*`. Lines of the log go between them. A line with a
//! wrong CRC is not answered: the client asks again with the same id, and a request that was
//! carried out is then only answered again, not carried out twice.
//!
//! Whoever holds the cable can also write the flash, so nothing here asks for a code; no other
//! image contains it.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use paperust_app::wifi::{base64_decode, base64_encode};
use paperust_app::{ClockFrame, FirmwareResult, Light, NetEvent, NetRequest, Shell, UpdateRequest};
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::Orientation;
use paperust_hal::{Clock, RefreshMode};
use paperust_platform::InputEvent;
use paperust_runtime::{Host, Power, Screen};

use crate::remote::{InputError, Mirrored, State};

/// The name of the protocol, answered to `hello`. No other image contains it: a check of `just
/// fw` looks for it.
pub const PROTOCOL: &str = "paperust-cable-protocol 1";

/// The longest line taken, longer ones are dropped: a [`PIECE`] in base64 with room to spare.
pub const MAX_LINE: usize = 2048;
/// Bytes of a file or a frame in one line.
const PIECE: usize = 768;
/// Lines of data in one answer of `get`: 24 KiB.
const MAX_PIECES: usize = 32;
/// Names listed at most.
const MAX_NAMES: usize = 1000;
/// The timer that wakes the device from its sleep, unless `wake` says otherwise.
pub const WAKE_AFTER_S: u32 = 10;

/// The mark `clear` leaves in the folder of the card for the next start.
const CLEAR: &str = ".clear";

/// Makes the folder the image takes for its card, before the application opens anything in it:
/// empty after a `clear`, which could not delete the files open in the start before.
pub fn prepare(card: &Path) -> std::io::Result<()> {
    if card.join(CLEAR).exists() {
        remove_tree(card)?;
    }
    fs::create_dir_all(card)
}

/// Deletes `folder` with all in it. Every folder is read to its end and closed before anything in
/// it goes. Not `fs::remove_dir_all`: `std` for ESP-IDF takes the folders of a card for files.
fn remove_tree(folder: &Path) -> std::io::Result<()> {
    let entries = fs::read_dir(folder)?
        .map(|entry| entry.and_then(|entry| Ok((entry.path(), entry.metadata()?.is_dir()))))
        .collect::<std::io::Result<Vec<_>>>()?;
    for (path, is_dir) in entries {
        if is_dir { remove_tree(&path)? } else { named(&path, fs::remove_file(&path))? }
    }
    named(folder, fs::remove_dir(folder))
}

/// The error of `result` with the path it is about.
fn named(path: &Path, result: std::io::Result<()>) -> std::io::Result<()> {
    result.map_err(|error| std::io::Error::new(error.kind(), format!("{}: {error}", path.display())))
}

/// CRC-32 (IEEE) of `data`, as Python's `zlib.crc32`.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 })
    })
}

/// `text` as a line of the protocol, without its end.
pub fn framed(text: &str) -> String {
    format!("@{text}*{:08x}", crc32(text.as_bytes()))
}

/// The text of a line of the protocol; `None` for anything else, a damaged line among them.
pub fn unframed(line: &str) -> Option<&str> {
    let (text, crc) = line.trim_end().strip_prefix('@')?.rsplit_once('*')?;
    (crc.len() == 8 && u32::from_str_radix(crc, 16).ok()? == crc32(text.as_bytes())).then_some(text)
}

/// Puts the bytes of the port together into lines: drops lines over [`MAX_LINE`] whole.
#[derive(Debug, Default)]
pub struct Lines {
    line: Vec<u8>,
    overflow: bool,
}

impl Lines {
    /// Takes `bytes`, giving every line they end to `sink`.
    pub fn take(&mut self, bytes: &[u8], mut sink: impl FnMut(String)) {
        for &byte in bytes {
            if byte == b'\n' {
                if !self.overflow {
                    sink(String::from_utf8_lossy(&self.line).into_owned());
                }
                self.line.clear();
                self.overflow = false;
            } else if self.line.len() < MAX_LINE {
                self.line.push(byte);
            } else {
                self.overflow = true;
            }
        }
    }
}

/// A request that waits for the application to rest.
#[derive(Debug)]
struct Waiting {
    id: String,
    until_ms: u64,
}

/// A file being received.
#[derive(Debug)]
struct Upload {
    file: File,
    size: u64,
}

/// The board under the loop, driven over the cable.
pub struct Cable<H> {
    inner: H,
    state: State,
    /// The mount point of the card.
    card: PathBuf,
    lines: Receiver<String>,
    /// Writes one line, its end included, in one piece.
    out: Box<dyn FnMut(&str)>,
    waiting: Option<Waiting>,
    upload: Option<Upload>,
    /// The last request carried out and its answer.
    last: Option<(String, String)>,
    /// What the application is told instead of the board's battery and time, so that its screens
    /// do not depend on them.
    pretended: Option<Power>,
    awake: bool,
    wake_after: Option<u32>,
    asleep: bool,
    screen: &'static str,
    /// Tells the board to wake by its timer from the sleep that follows, after these seconds.
    timer: fn(u32),
    /// Nobody writes to the port any more: the end of the simulator.
    gone: bool,
}

impl<H: Host> Cable<H> {
    /// `lines` come from the port, `out` writes one; the card is mounted at `card`.
    pub fn new(
        inner: H,
        state: State,
        card: impl Into<PathBuf>,
        lines: Receiver<String>,
        out: impl FnMut(&str) + 'static,
    ) -> Self {
        Self {
            inner,
            state,
            card: card.into(),
            lines,
            out: Box::new(out),
            waiting: None,
            upload: None,
            last: None,
            pretended: None,
            awake: true,
            wake_after: Some(WAKE_AFTER_S),
            asleep: false,
            screen: "",
            timer: |_| {},
            gone: false,
        }
    }

    /// `timer` tells the board when to wake by its timer, before [`Host::sleep`] of the board.
    pub fn with_timer(mut self, timer: fn(u32)) -> Self {
        self.timer = timer;
        self
    }

    pub fn inner(&self) -> &H {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut H {
        &mut self.inner
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The seconds after which a sleep ends by itself; `None`: only Power ends it.
    pub fn wake_after(&self) -> Option<u32> {
        self.wake_after
    }

    /// Whether the device restarted or fell asleep (on the PC, where both return): the loop is
    /// to be built anew, after [`Cable::wake_after`] for a sleep.
    pub fn ended(&self) -> bool {
        self.state.restarting || self.asleep
    }

    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// Whether the other end of the port is gone for good (on the PC).
    pub fn gone(&self) -> bool {
        self.gone
    }

    /// Whether the loop rested since the last call.
    pub fn take_rested(&mut self) -> bool {
        std::mem::take(&mut self.state.rested)
    }

    /// The lines of the port back, for a new start on the PC.
    pub fn into_lines(self) -> Receiver<String> {
        self.lines
    }

    fn write(&mut self, text: &str) {
        // The first line end closes a line of the log another thread was writing.
        let line = format!("\n{}\n", framed(text));
        (self.out)(&line);
    }

    /// The last line of the answer to `id`, kept for a client that asks again.
    fn answer(&mut self, id: &str, result: Result<String, String>) {
        let text = match result {
            Ok(text) if text.is_empty() => format!("{id} ok"),
            Ok(text) => format!("{id} ok {text}"),
            Err(why) => format!("{id} error {}", why.replace(['\n', '\r'], " ")),
        };
        self.write(&text);
        self.last = Some((id.to_string(), text));
    }

    /// Answers the requests that came.
    pub fn poll(&mut self) {
        self.state.now_ms = self.inner.now_ms();
        if let Some(waiting) = &self.waiting
            && (self.state.idle || self.state.now_ms >= waiting.until_ms)
        {
            let idle = self.state.idle;
            let id = self.waiting.take().map(|waiting| waiting.id).unwrap_or_default();
            let seq = self.state.mirror.seq();
            self.answer(&id, if idle { Ok(format!("{seq} {}", self.screen)) } else { Err("busy".into()) });
        }
        loop {
            let line = match self.lines.try_recv() {
                Ok(line) => line,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.gone = true;
                    return;
                }
            };
            let Some(text) = unframed(&line) else { continue };
            self.request(text);
            if self.state.restarting {
                self.inner.restart();
                return;
            }
        }
    }

    fn request(&mut self, text: &str) {
        let (id, rest) = text.split_once(' ').unwrap_or((text, ""));
        if self.waiting.as_ref().is_some_and(|waiting| waiting.id == id) {
            return;
        }
        let (verb, arguments) = rest.split_once(' ').unwrap_or((rest, ""));
        // Reading again is harmless, and its data is not kept.
        if let Some((last, answer)) = &self.last
            && last == id
            && !matches!(verb, "frame" | "get" | "list")
        {
            let answer = answer.clone();
            self.write(&answer);
            return;
        }
        if verb == "idle" {
            let wait: u64 = arguments.parse().unwrap_or(0);
            self.waiting = Some(Waiting { id: id.to_string(), until_ms: self.state.now_ms.saturating_add(wait) });
            return;
        }
        let result = self.carry_out(id, verb, arguments);
        self.answer(id, result);
    }

    fn carry_out(&mut self, id: &str, verb: &str, arguments: &str) -> Result<String, String> {
        let words: Vec<&str> = arguments.split_whitespace().collect();
        let word = |index: usize| words.get(index).copied().ok_or_else(|| format!("{verb}: an argument is missing"));
        let number = |index: usize| word(index)?.parse::<u64>().map_err(|error| format!("{verb}: {error}"));
        match verb {
            "hello" => {
                // An upload another client left: its file would stay open.
                self.upload = None;
                Ok(PROTOCOL.to_string())
            }
            "status" => {
                let screen = crate::api::quoted(self.screen);
                Ok(format!("{{\"screen\":{screen},\"status\":{}}}", crate::api::status(&self.state)))
            }
            "input" => match self.state.inject(arguments) {
                Ok(queued) => Ok(queued.to_string()),
                Err(InputError::Bad(why)) => Err(why),
                Err(InputError::NoTouch) => Err("this board has no touch screen".into()),
                Err(InputError::Asleep) => Err("asleep".into()),
                Err(InputError::Full) => Err("too much input waits".into()),
            },
            "watch" => {
                let now = self.state.now_ms;
                self.state.mirror.watch(now);
                Ok(String::new())
            }
            "frame" => self.frame(id),
            "awake" => {
                self.awake = number(0)? != 0;
                Ok(String::new())
            }
            "wake" => {
                self.wake_after = Some(u32::try_from(number(0)?).unwrap_or(u32::MAX)).filter(|seconds| *seconds > 0);
                Ok(String::new())
            }
            "pretend" => {
                self.pretended = match word(0)? {
                    "no" => None,
                    battery => Some(Power {
                        battery: Some(battery.parse().ok().filter(|percent| *percent <= 100)),
                        external: false,
                        utc_seconds: words.get(1).and_then(|seconds| seconds.parse().ok()),
                    }),
                };
                Ok(String::new())
            }
            "clear" => {
                File::create(self.card.join(CLEAR)).map_err(|error| error.to_string())?;
                self.state.restarting = true;
                Ok(String::new())
            }
            "restart" => {
                self.state.restarting = true;
                Ok(String::new())
            }
            "list" => self.list(id, &self.path(word(0)?)?),
            "get" => self.get(id, &self.path(word(0)?)?, number(1)?),
            "put" => {
                let path = self.path(word(0)?)?;
                if let Some(folder) = path.parent() {
                    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
                }
                // An upload before it ends first: FAT refuses a file open for writing.
                self.upload = None;
                let file = File::create(&path).map_err(|error| error.to_string())?;
                self.upload = Some(Upload { file, size: 0 });
                Ok(String::new())
            }
            "piece" => {
                let (at, data) = (number(0)?, base64_decode(word(1)?).ok_or("not base64")?);
                let upload = self.upload.as_mut().ok_or("no put")?;
                if at != upload.size {
                    return Err(format!("at {}, not {at}", upload.size));
                }
                upload.file.write_all(&data).map_err(|error| error.to_string())?;
                upload.size += data.len() as u64;
                Ok(upload.size.to_string())
            }
            "end" => {
                let upload = self.upload.take().ok_or("no put")?;
                upload.file.sync_all().map_err(|error| error.to_string())?;
                Ok(upload.size.to_string())
            }
            "remove" => {
                let path = self.path(word(0)?)?;
                if path == self.card {
                    return Err("not the card itself".into());
                }
                let removed = if path.is_dir() { remove_tree(&path) } else { fs::remove_file(&path) };
                removed.map(|()| String::new()).map_err(|error| error.to_string())
            }
            _ => Err(format!("unknown request: {verb}")),
        }
    }

    /// The file of a card path in base64 (`/books/a.epub`): below the card, no part of it `..`.
    fn path(&self, text: &str) -> Result<PathBuf, String> {
        let path = base64_decode(text).and_then(|path| String::from_utf8(path).ok()).ok_or("a path in base64")?;
        let inside = path.strip_prefix('/').ok_or("a path starts at the card: /")?;
        if inside.is_empty() {
            return Ok(self.card.clone());
        }
        // No empty part either: joining `/x` would leave the card. FAT drops trailing dots.
        let stays = |part: &str| part.contains(|c| c != '.' && c != ' ') && !part.contains(['\\', ':', '\0']);
        if !inside.split('/').all(stays) {
            return Err("a path stays on the card".into());
        }
        Ok(self.card.join(inside))
    }

    fn data(&mut self, id: &str, text: &str) {
        self.write(&format!("{id} data {text}"));
    }

    /// The last frame in PackBits, and what it is.
    fn frame(&mut self, id: &str) -> Result<String, String> {
        let info = self.state.mirror.info().ok_or("no frame yet")?;
        let frame = self.state.mirror.frame().filter(|frame| frame.info.seq == info.seq).ok_or("not kept: watch")?;
        let packed = frame.packed();
        for (index, piece) in packed.chunks(PIECE).enumerate() {
            self.data(id, &format!("{} {}", index * PIECE, base64_encode(piece)));
        }
        Ok(format!(
            "{} {} {} {} {} {:08x} {:?} {:?}",
            info.seq,
            info.panel.0,
            info.panel.1,
            u8::from(info.gray),
            packed.len(),
            crc32(&packed),
            info.refresh,
            info.orientation
        ))
    }

    /// Every name in `folder`: `f` or `d`, the size, the name in base64.
    fn list(&mut self, id: &str, folder: &Path) -> Result<String, String> {
        let mut count = 0;
        for entry in fs::read_dir(folder).map_err(|error| error.to_string())?.take(MAX_NAMES) {
            let entry = entry.map_err(|error| error.to_string())?;
            let meta = entry.metadata().map_err(|error| error.to_string())?;
            let mut line = String::from(if meta.is_dir() { "d" } else { "f" });
            let name = entry.file_name();
            let _ = write!(line, " {} {}", meta.len(), base64_encode(name.to_string_lossy().as_bytes()));
            self.data(id, &line);
            count += 1;
        }
        Ok(count.to_string())
    }

    /// Up to [`MAX_PIECES`] pieces of a file from `at`, and its size.
    fn get(&mut self, id: &str, path: &Path, at: u64) -> Result<String, String> {
        let mut file = File::open(path).map_err(|error| error.to_string())?;
        let size = file.metadata().map_err(|error| error.to_string())?.len();
        file.seek(SeekFrom::Start(at)).map_err(|error| error.to_string())?;
        let mut at = at;
        for _ in 0..MAX_PIECES {
            let mut piece = Vec::with_capacity(PIECE);
            (&mut file).take(PIECE as u64).read_to_end(&mut piece).map_err(|error| error.to_string())?;
            if piece.is_empty() {
                break;
            }
            self.data(id, &format!("{at} {}", base64_encode(&piece)));
            at += piece.len() as u64;
        }
        Ok(size.to_string())
    }
}

impl<H: Host> Clock for Cable<H> {
    fn now_ms(&self) -> u64 {
        self.inner.now_ms()
    }
}

impl<H: Host> Screen for Cable<H> {
    fn grayscale(&self) -> bool {
        self.inner.grayscale()
    }

    fn show(&mut self, frame: FrameRef<'_>, mode: RefreshMode, orientation: Orientation) -> Result<(), PanelError> {
        let (panel, now) = (self.state.panel(), self.inner.now_ms());
        self.state.orientation = orientation;
        self.state.mirror.show(&mut self.inner, panel, frame, mode, orientation, now)
    }

    fn light(&mut self, light: Light) {
        self.state.light = light;
        self.inner.light(light);
    }
}

impl<H: Host> Host for Cable<H> {
    /// The board really sleeps, after a line that tells the client for how long. With the timer
    /// set, the clock asleep is not kept: its own timer would put the device back to sleep every
    /// minute, out of reach of the client.
    fn sleep(&mut self, clock: Option<ClockFrame>) {
        self.asleep = true;
        let seconds = self.wake_after.unwrap_or(0);
        self.write(&format!("- sleep {seconds} {}", u8::from(clock.is_some())));
        if seconds > 0 {
            (self.timer)(seconds);
        }
        self.inner.sleep(clock.filter(|_| seconds == 0));
    }

    /// The board's own input first, then the input of the client.
    fn next_event(&mut self) -> Option<InputEvent> {
        let event = self.inner.next_event();
        if event.is_some() {
            self.state.idle = false;
            return event;
        }
        self.state.queue.pop_front()
    }

    fn input_waiting(&mut self) -> bool {
        self.inner.input_waiting() || !self.state.queue.is_empty()
    }

    fn rest(&mut self) {
        if self.state.queue.is_empty() {
            self.state.idle = true;
        }
        self.state.rested = true;
        self.poll();
        self.inner.rest();
    }

    fn power(&mut self, clock_shown: bool) -> Power {
        let power = self.inner.power(clock_shown);
        self.state.power = power;
        self.pretended.unwrap_or(power)
    }

    fn local_time(&mut self, seconds: i64) {
        self.inner.local_time(seconds);
    }

    fn screen(&mut self, name: &'static str) {
        self.screen = name;
        self.inner.screen(name);
    }

    fn radio_demand(&mut self, wanted: bool, app: &Shell) {
        self.inner.radio_demand(wanted, app);
    }

    fn radio_released(&self) -> bool {
        self.inner.radio_released()
    }

    fn radio(&mut self, request: NetRequest, app: &mut Shell) -> Option<NetEvent> {
        self.inner.radio(request, app)
    }

    fn radio_news(&mut self, app: &mut Shell) -> Option<NetEvent> {
        self.inner.radio_news(app)
    }

    fn serve(&mut self, app: &mut Shell) {
        self.inner.serve(app);
    }

    fn ota(&mut self, request: &UpdateRequest, progress: &mut dyn FnMut(&mut dyn Screen, u64, u64)) -> FirmwareResult {
        let Self { inner, state, .. } = self;
        inner.ota(request, &mut |screen, done, total| progress(&mut Mirrored { screen, state }, done, total))
    }

    fn restart(&mut self) {
        self.state.restarting = true;
        self.inner.restart();
    }

    fn pass(&mut self) {
        self.inner.pass();
        self.poll();
    }

    fn keeps_awake(&self) -> bool {
        self.awake || self.inner.keeps_awake()
    }
}
