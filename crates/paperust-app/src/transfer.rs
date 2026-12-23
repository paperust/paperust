//! The file transfer screen: `NetworkState` of C++ as the app launcher enters it. The mode
//! list ("Recent" with saved networks, "Join Network", "Create Hotspot"), the networks found
//! by a scan with the password typed on the on-screen keyboard and the question whether to
//! keep it, the connection under way, and the web server screen with its address. Entered for
//! Calibre (`SyncMode::CalibreWireless`), the same screens join a network (no hotspot: Calibre
//! is on the network joined) and lead to the Calibre screen (`CalibreSyncState`). Entered for
//! LocalSend (`SyncMode::LocalsendSetup`), they join a network or start the hotspot, as for the
//! web server, and lead to the LocalSend screen (`LocalsendApp`). Entered for the printer
//! (`SyncMode::PrinterSetup`), the same, to the printer screen (`PrinterApp`).
//!
//! The screen does not touch the radio: it asks the platform for a [`NetRequest`] and hears
//! back a [`NetEvent`]. The platform times a connection out (15 s in C++) with
//! [`NetEvent::Failed`] and runs the service of [`crate::Shell::service`] while it is given:
//! the web server, a Calibre session that reports with [`NetEvent::Calibre`], or a LocalSend
//! receiver that reports with [`NetEvent::LocalSend`], or an IPP printer that reports with
//! [`NetEvent::Printer`]. Entered for a book catalog, they join a network and lead to its pages
//! ([`crate::catalog::Browser`]), asked for with [`crate::Shell::catalog_request`].

use std::collections::HashSet;
use std::fmt::Write;
use std::sync::Arc;

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
use paperust_gfx::{Canvas, Orientation, View};
use paperust_hal::RefreshMode;
use paperust_hal::storage::Storage;
use paperust_platform::{Button, Color, InputEvent};
use paperust_ui::list::MARGIN;
use paperust_ui::{Dialog, KeyboardView, ListState, QR_PADDING, QR_SIZE, Row, RowSource, Theme};

use crate::catalog::{Browser, CatalogRequest, Memory};
use crate::catalogs::Catalog;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::networks::{KeyboardInput, draw_keyboard, keyboard, keyboard_button, keyboard_tap};
use crate::screens::{self, Drawn, Event, Kind, Transition, draw_message};
use crate::strings::{Language, Text, shown_text};
use crate::wifi::{MAX_SSID_BYTES, WifiStore};

/// Name of the hotspot the reader creates (`AP_SSID` in C++).
pub const HOTSPOT_SSID: &str = "Paperust";

/// The name LocalSend senders show for the reader (`DEVICE_ALIAS`).
pub const LOCALSEND_ALIAS: &str = "Paperust";

/// Where LocalSend files go, from the card's root (`RECEIVE_DIR`).
pub const LOCALSEND_FOLDER: &str = "/received";

/// Where printed pages go, from the card's root (`QUEUE_DIR`).
pub const PRINTER_FOLDER: &str = "/printouts";

/// The port of the IPP printer (`IPP_PORT`).
pub const PRINTER_PORT: u16 = 631;

/// Printouts the printer screen pages through, the newest (`MAX_QUEUE_ENTRIES`).
const MAX_PRINTOUTS: usize = 64;
/// Entries of the printouts folder read for them.
const MAX_PRINTOUT_ENTRIES: usize = 4096;

/// Networks listed after a scan (`WifiListView::MAX_NETWORKS`).
pub const MAX_SCANNED: usize = 16;

/// Empty scans asked again before "No networks found" (`MAX_SCAN_RETRIES`).
const MAX_SCAN_RETRIES: u8 = 2;

/// What the shell asks of the radio. A newer request replaces one the platform has not taken
/// yet: it is the state the radio should be in.
#[derive(Clone, PartialEq, Eq)]
pub enum NetRequest {
    /// Join a network, leaving any other mode of the radio.
    Connect { ssid: Vec<u8>, password: Vec<u8> },
    /// Look for networks as a station, leaving any other mode of the radio, and answer with
    /// [`NetEvent::ScanDone`] (an empty list if the scan failed). The radio stays on after the
    /// answer until the next request. A scan asked for right after another one ended starts
    /// half a second later, to let the radio settle, as the retry of C++ waits 500 ms.
    Scan,
    /// Start the hotspot [`HOTSPOT_SSID`], leaving any other mode of the radio.
    StartHotspot,
    /// Turn the radio off.
    Stop,
}

impl std::fmt::Debug for NetRequest {
    // The password stays out of logs and panic messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetRequest::Connect { ssid, .. } => {
                f.debug_struct("Connect").field("ssid", &String::from_utf8_lossy(ssid)).finish_non_exhaustive()
            }
            NetRequest::Scan => f.write_str("Scan"),
            NetRequest::StartHotspot => f.write_str("StartHotspot"),
            NetRequest::Stop => f.write_str("Stop"),
        }
    }
}

/// A network heard by a scan (`hal::WifiNetwork`).
#[derive(Clone, PartialEq, Eq)]
pub struct ScannedNetwork {
    /// The name as broadcast: any bytes, shown as the canvas decodes them (`shown_text`).
    pub ssid: Vec<u8>,
    /// Signal strength in dBm.
    pub rssi: i8,
    /// Not open: joining it takes a password.
    pub secured: bool,
}

impl std::fmt::Debug for ScannedNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScannedNetwork")
            .field("ssid", &String::from_utf8_lossy(&self.ssid))
            .field("rssi", &self.rssi)
            .field("secured", &self.secured)
            .finish()
    }
}

/// What runs over the network once it is joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// The web server of the card.
    Web,
    /// A Calibre session: discovery, then books from Calibre into the books folder.
    Calibre,
    /// A LocalSend receiver: announces, then files from senders into [`LOCALSEND_FOLDER`].
    LocalSend,
    /// An IPP printer: advertised over mDNS, its pages stored in [`PRINTER_FOLDER`].
    Printer,
    /// The time from NTP servers, for the clock; the network joined is a station, never the
    /// hotspot.
    Time,
    /// The manifest of the latest release, on a network joined.
    ReleaseCheck,
    /// The image of the release that [`Service::ReleaseCheck`] found, into the data folder.
    ReleaseDownload,
    /// A request to a book catalog: [`crate::Shell::catalog_request`].
    Catalog,
}

/// Why a Calibre session failed, as the screen tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibreFailure {
    /// The connection: refused, broken, or a message that made no sense.
    Network,
    /// A book could not be written to the card.
    Card,
    /// Calibre refused the password of the settings.
    Password,
}

/// News of the Calibre session, from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalibreStatus {
    /// Connected to Calibre; `library` is the name of its library, empty until Calibre says.
    Connected { library: String },
    /// Bytes of the book `title` received so far.
    Receiving { title: String, received: u64, total: u64 },
    /// A book was stored in the books folder.
    Received,
    /// Calibre deleted the book at `path`, a path from the card's root (`/books/a.epub`).
    Deleted { path: String },
    /// No Calibre answered the discovery; the session is over.
    NotFound,
    /// Calibre closed the connection; the session is over.
    Disconnected,
    /// The session is over.
    Failed(CalibreFailure),
}

/// News of the LocalSend receiver, from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalSendStatus {
    /// Listening and announced.
    Ready,
    /// Bytes of the file `name` received so far.
    Receiving { name: String, received: u64, total: u64 },
    /// The file `name` was stored at `path`, a path from the card's root.
    Received { path: String, name: String },
    /// The file being received did not arrive whole; the receiver goes on.
    Dropped,
    /// The receiver could not start; it is over.
    Failed,
}

/// News of the printer, from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrinterStatus {
    /// Listening and advertised.
    Ready,
    /// A page is coming.
    Printing,
    /// A job was stored: the paths of its pages in order, from the card's root
    /// (`/printouts/print-000001.bmp`).
    Printed { paths: Vec<String> },
    /// A job did not print; the printer goes on.
    PrintFailed,
    /// The printer could not start; it is over.
    Failed,
}

/// The result of a time sync, from the platform, which has already set its clock to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeStatus {
    /// The clock is set to this UTC time, in Unix seconds.
    Synced { utc_seconds: i64 },
    /// No server answered in time.
    Failed,
}

/// Why an update over Wi-Fi went no further.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseFailure {
    /// No server gave the whole manifest or image.
    Network,
    /// The manifest is not signed by a trusted key, or the image is not the one it lists.
    NotTrusted,
    /// The image could not be written to the card.
    Card,
}

/// News of an update over Wi-Fi, from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseStatus {
    /// The running version is the latest, or the release has no image for this board.
    Current { running: String },
    /// A newer release, whose image takes `size` bytes. The check is over.
    Found { running: String, version: String, size: u64 },
    /// Bytes of the image received so far.
    Receiving { received: u64, total: u64 },
    /// The image arrived and is the one of the manifest: the path of the file. The download is
    /// over.
    Ready { image: std::path::PathBuf },
    /// The check or the download is over.
    Failed(ReleaseFailure),
}

/// What the radio did, from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetEvent {
    /// Joined the network of the last [`NetRequest::Connect`]; also when a lost link returns.
    Connected {
        ip: String,
    },
    /// The connection failed or timed out.
    Failed,
    HotspotStarted {
        ssid: String,
        ip: String,
    },
    HotspotFailed,
    /// The link went down while serving.
    Lost,
    /// The networks heard by the last [`NetRequest::Scan`], in any order and with repeats;
    /// empty if the scan failed.
    ScanDone(Vec<ScannedNetwork>),
    /// News of the session the platform runs while [`crate::Shell::service`] is
    /// [`Service::Calibre`].
    Calibre(CalibreStatus),
    /// News of the receiver the platform runs while [`crate::Shell::service`] is
    /// [`Service::LocalSend`].
    LocalSend(LocalSendStatus),
    /// News of the printer the platform runs while [`crate::Shell::service`] is
    /// [`Service::Printer`].
    Printer(PrinterStatus),
    /// The result of the sync the platform runs while [`crate::Shell::service`] is
    /// [`Service::Time`].
    Time(TimeStatus),
    /// News of the check or the download the platform runs while [`crate::Shell::service`] is
    /// [`Service::ReleaseCheck`] or [`Service::ReleaseDownload`].
    Release(ReleaseStatus),
    /// News of the request `id` of [`crate::Shell::catalog_request`].
    Catalog {
        id: u32,
        update: paperust_net::opds::net::Update,
    },
}

/// A row of the mode list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Back,
    /// Try the saved networks in their order (`tryAutoConnect`).
    Saved,
    /// Scan and choose a network (`startWifiScan`).
    Join,
    Hotspot,
}

/// The percentage of signal shown for a strength in dBm: -100 dBm is 0 %, -30 dBm is 100 %
/// (`constrain(map(rssi, -100, -30, 0, 100), 0, 100)`).
fn signal_percent(rssi: i8) -> u8 {
    // Truncates towards zero as Arduino's `map`; the clamp keeps it in 0..=100.
    ((i32::from(rssi) + 100) * 100 / 70).clamp(0, 100) as u8
}

/// The list C++ makes of a scan (`getScanResults`): names cut at a NUL byte and at 32 bytes
/// as the C string of the driver, blank names dropped, each name once with its strongest
/// signal, strongest first, at most [`MAX_SCANNED`].
fn scan_list(found: Vec<ScannedNetwork>) -> Vec<ScannedNetwork> {
    let mut found: Vec<ScannedNetwork> = found
        .into_iter()
        .map(|mut network| {
            let end = network.ssid.iter().position(|byte| *byte == 0).unwrap_or(network.ssid.len());
            network.ssid.truncate(end.min(MAX_SSID_BYTES));
            network
        })
        // `isspace` of C: space, \t, \n, \v, \f, \r.
        .filter(|network| !network.ssid.iter().all(|byte| matches!(byte, b' ' | b'\t'..=b'\r')))
        .collect();
    // Stable: of equally strong repeats, the first heard stays, as in C++.
    found.sort_by_key(|network| std::cmp::Reverse(network.rssi));
    let mut seen = HashSet::new();
    found.retain(|network| seen.insert(network.ssid.clone()));
    found.truncate(MAX_SCANNED);
    found
}

/// A network as listed: name, signal in percent, secured; for tests.
#[cfg(test)]
pub(crate) type ListedNetwork = (String, u8, bool);

/// How the scan of "Join Network" goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanStatus {
    /// "Scanning..."
    Scanning,
    /// An empty scan is asked again: "Initializing WiFi...".
    Retrying,
    Done,
}

/// "Save Password?" after joining a network with a typed password.
fn save_question(language: Language) -> Dialog<'static> {
    let t = |text: Text| text.get(language);
    Dialog {
        title: t(Text::SavePasswordQuestion),
        message: t(Text::SavePasswordMsg),
        yes: t(Text::Yes),
        no: t(Text::No),
    }
}

/// The rows of the mode list, one per mode offered.
struct ModeRows<'a> {
    modes: &'a [Mode],
    language: Language,
}

impl RowSource for ModeRows<'_> {
    fn len(&self) -> usize {
        self.modes.len()
    }

    fn row(&self, index: usize, row: &mut Row) {
        let text = match self.modes.get(index) {
            Some(Mode::Back) => Text::Back,
            Some(Mode::Saved) => Text::RecentNetwork,
            Some(Mode::Join) => Text::JoinNetwork,
            Some(Mode::Hotspot) => Text::CreateHotspot,
            None => return,
        };
        row.label.push_str(text.get(self.language));
    }
}

/// The rows of the networks found: "Back", each network with its signal, "Scan".
struct ScannedRows<'a> {
    back: &'a str,
    found: &'a [ScannedNetwork],
    scan: &'a str,
}

impl RowSource for ScannedRows<'_> {
    fn len(&self) -> usize {
        self.found.len() + 2
    }

    fn row(&self, index: usize, row: &mut Row) {
        match index.checked_sub(1).map(|index| self.found.get(index)) {
            None => row.label.push_str(self.back),
            Some(Some(network)) => {
                row.label.push_str(&shown_text(&network.ssid));
                // The lock of `wifiEntry` is a "*" after the signal.
                let lock = if network.secured { " *" } else { "" };
                let _ = write!(row.note, "{}%{lock}", signal_percent(network.rssi));
            }
            Some(None) => row.label.push_str(self.scan),
        }
    }
}

/// The networks found and the scan that finds them (`wifiListView_`).
#[derive(Debug)]
struct Scan {
    networks: Vec<ScannedNetwork>,
    status: ScanStatus,
    /// Empty scans asked again so far (`scanRetryCount_`).
    retries: u8,
}

/// A password typed on the keyboard, kept to save it; never shown by `Debug`.
#[derive(Clone, Default)]
struct Secret(Vec<u8>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// The hotspot's password; never shown by `Debug`.
#[derive(Clone)]
struct HotspotPassword(String);

impl std::fmt::Debug for HotspotPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HotspotPassword(..)")
    }
}

/// The keyboard of a password; its `Debug` hides what is typed.
struct PasswordEntry(Box<KeyboardView>);

impl std::fmt::Debug for PasswordEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasswordEntry(..)")
    }
}

/// Where the network being joined came from.
#[derive(Debug)]
enum Joining {
    /// The saved network `index`, tried in order.
    Saved(usize),
    /// Chosen in the scan list; `typed` is the password typed for it, if one was.
    Scanned { typed: Option<Secret> },
}

#[derive(Debug)]
struct Serving {
    /// The network joined, or the hotspot's name.
    network: String,
    /// The hotspot's password, shown with its name.
    password: Option<HotspotPassword>,
    ip: String,
    hotspot: bool,
    /// False after the link was lost ("Server stopped").
    running: bool,
}

/// Where the Calibre session is (`CalibreView::Status`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sync {
    /// "Waiting for Calibre...": discovery.
    Waiting,
    Connected,
    Receiving {
        title: String,
        received: u64,
        total: u64,
    },
    NotFound,
    Disconnected,
    Failed(CalibreFailure),
}

impl Sync {
    /// The session runs: the platform keeps it going.
    fn active(&self) -> bool {
        matches!(self, Sync::Waiting | Sync::Connected | Sync::Receiving { .. })
    }
}

/// The Calibre screen.
#[derive(Debug)]
struct CalibreScreen {
    /// The network joined and the address on it.
    network: String,
    ip: String,
    /// False after the link was lost.
    link: bool,
    status: Sync,
    library: String,
    /// Books received in this session (`booksReceived_`).
    books: u32,
}

/// The LocalSend screen.
#[derive(Debug)]
struct LocalSendScreen {
    /// The network joined, or the hotspot's name, and the address on it.
    network: String,
    ip: String,
    hotspot: bool,
    /// The hotspot's password, shown with its name.
    password: Option<HotspotPassword>,
    /// False after the link was lost.
    link: bool,
    /// The receiver could not start ("LocalSend start failed").
    failed: bool,
    /// The file under way: its name, bytes received and size.
    receiving: Option<(String, u64, u64)>,
    /// Files received on this screen (`filesReceived_`) and the last one's name.
    files: u32,
    last: String,
    /// The last file did not arrive whole.
    dropped: bool,
}

impl LocalSendScreen {
    fn new(network: String, ip: String, hotspot: bool) -> Self {
        Self {
            network,
            ip,
            hotspot,
            password: None,
            link: true,
            failed: false,
            receiving: None,
            files: 0,
            last: String::new(),
            dropped: false,
        }
    }
}

/// Where a time sync stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clock {
    /// "Syncing time..." (`showSyncMessage`).
    Syncing,
    /// The clock was set to this UTC time.
    Set(i64),
    Failed,
}

/// The time sync screen.
#[derive(Debug)]
struct TimeScreen {
    network: String,
    ip: String,
    /// False after the link was lost.
    link: bool,
    clock: Clock,
}

/// Where an update over Wi-Fi stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Update {
    Checking,
    Current {
        running: String,
    },
    Found {
        running: String,
        version: String,
        size: u64,
    },
    /// `shown`: the progress last drawn, in thousandths.
    Downloading {
        received: u64,
        total: u64,
        shown: u64,
    },
    Failed(ReleaseFailure),
}

/// The screen of the update over Wi-Fi.
#[derive(Debug)]
struct ReleaseScreen {
    network: String,
    ip: String,
    /// False after the link was lost.
    link: bool,
    update: Update,
}

/// The bar of a download is drawn again after this many thousandths more.
const DOWNLOAD_STEP: u64 = 50;

/// How the time set is shown: the clock settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockFormat {
    pub zone: crate::time_zone::Zone,
    pub use_24h: bool,
    /// As [`paperust_ui::ClockView::date_format`].
    pub date_format: u8,
}

impl Default for ClockFormat {
    fn default() -> Self {
        Self { zone: crate::time_zone::Zone::utc(), use_24h: true, date_format: 0 }
    }
}

/// The local time and date of `utc` as the clock settings show it; `None` out of range.
fn clock_text(utc: i64, format: ClockFormat, language: Language) -> Option<(String, String)> {
    let local = utc.checked_add(i64::from(format.zone.offset_at(utc)))?;
    let time = paperust_platform::rtc::DateTime::from_unix_seconds(local)?;
    let clock = if format.use_24h {
        format!("{:02}:{:02}", time.hour, time.minute)
    } else {
        let hour = if time.hour % 12 == 0 { 12 } else { time.hour % 12 };
        let period = if time.hour < 12 { "AM" } else { "PM" };
        format!("{hour}:{:02} {period}", time.minute)
    };
    let weekdays =
        [Text::Sunday, Text::Monday, Text::Tuesday, Text::Wednesday, Text::Thursday, Text::Friday, Text::Saturday]
            .map(|day| day.get(language));
    Some((clock, paperust_ui::format_date(&time, format.date_format, &weekdays)))
}

/// `print-NNNNNN.bmp` and its number (`parsePrintSequence`).
fn print_sequence(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("print-")?.strip_suffix(".bmp")?;
    if digits.is_empty() || digits.len() > 10 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().and_then(|value| u32::try_from(value).ok())
}

/// Adds a printout to the newest [`MAX_PRINTOUTS`], in order (`retainNewestName`); its index,
/// or `None` if it is older than all of them.
fn retain_printout(queue: &mut Vec<(u32, String)>, name: &str) -> Option<usize> {
    let sequence = print_sequence(name)?;
    if !queue.iter().any(|(_, kept)| kept == name) {
        if queue.len() >= MAX_PRINTOUTS {
            let oldest = queue.first().map(|(oldest, _)| *oldest)?;
            if oldest >= sequence {
                return None;
            }
            queue.remove(0);
        }
        queue.push((sequence, name.to_string()));
        queue.sort();
    }
    queue.iter().position(|(_, kept)| kept == name)
}

/// The printer screen.
#[derive(Debug)]
struct PrinterScreen {
    network: String,
    ip: String,
    hotspot: bool,
    /// The hotspot's password, shown with its name.
    password: Option<HotspotPassword>,
    link: bool,
    /// The printer could not start ("Printer start failed").
    failed: bool,
    /// A page is coming.
    printing: bool,
    /// The last job did not print.
    print_failed: bool,
    /// Pages printed on this screen (`jobsPrinted`).
    pages: u32,
    /// The printouts folder on the card, and the newest printouts in it by number.
    folder: std::path::PathBuf,
    queue: Vec<(u32, String)>,
    /// The printout shown, an index of `queue`; `None` on the printer's details.
    showing: Option<usize>,
}

impl PrinterScreen {
    /// The screen on `network`, with the printouts of `card` (`loadQueue`).
    fn new(card: &std::path::Path, network: String, ip: String, hotspot: bool) -> Self {
        let folder = card.join(PRINTER_FOLDER.trim_start_matches('/'));
        let mut queue = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for entry in entries.take(MAX_PRINTOUT_ENTRIES).flatten() {
                if entry.metadata().is_ok_and(|meta| meta.is_file())
                    && let Some(name) = entry.file_name().to_str()
                {
                    retain_printout(&mut queue, name);
                }
            }
        }
        Self {
            network,
            ip,
            hotspot,
            password: None,
            link: true,
            failed: false,
            printing: false,
            print_failed: false,
            pages: 0,
            folder,
            queue,
            showing: None,
        }
    }
}

#[derive(Debug)]
enum Phase {
    Modes(ListState),
    /// The scan under way, or its networks: "Back", the networks, "Scan" (`WifiList`).
    Networks(ListState),
    /// The password of the network `ssid` being typed (`PasswordEntry`).
    Password {
        ssid: Vec<u8>,
        entry: PasswordEntry,
    },
    Connecting {
        ssid: Vec<u8>,
        from: Joining,
    },
    /// Joining a network of the scan list failed (`setFailed(CONNECTION_FAILED)`).
    JoinFailed {
        ssid: Vec<u8>,
    },
    /// Joined with a typed password: keep it? `yes` is marked (`SavePrompt`). The link is
    /// followed meanwhile so that the server screen starts in the right state.
    SavePrompt {
        ssid: Vec<u8>,
        password: Secret,
        yes: bool,
        ip: String,
        running: bool,
    },
    StartingHotspot,
    HotspotFailed,
    Serving(Serving),
    Calibre(CalibreScreen),
    LocalSend(LocalSendScreen),
    Printer(PrinterScreen),
    Release(ReleaseScreen),
    Time(TimeScreen),
    Catalog(Box<Browser>),
}

/// The screen and the saved networks it tries.
#[derive(Debug)]
pub struct Transfer {
    /// What the network is joined for.
    service: Service,
    /// The card's mount point, for the printouts.
    card: std::path::PathBuf,
    store: WifiStore,
    phase: Phase,
    scan: Scan,
    /// For the shell to pass on to the platform.
    request: Option<NetRequest>,
    /// How the time sync screen shows the time it set.
    clock_format: ClockFormat,
    /// The card and the reader's data folder on it, where the hotspot password is kept.
    storage: Arc<dyn Storage>,
    data_root: std::path::PathBuf,
    /// The code the web server asks for, shown on its screen.
    access_code: String,
    /// The catalog a network is joined for, and how much of it fits the memory.
    catalog: Option<(Catalog, Memory)>,
    /// The board receives over HTTPS, so a sender may keep its encryption on.
    tls: bool,
}

impl Transfer {
    /// The mode list on its first choice, as `enter` from the launcher, to join a network
    /// for `service`; the card is mounted at `card`, the reader's data is in `data_root`.
    pub fn new(
        storage: Arc<dyn Storage>,
        card: &std::path::Path,
        data_root: &std::path::Path,
        service: Service,
    ) -> Self {
        let mut store = WifiStore::new(Arc::clone(&storage), data_root);
        store.load();
        Self {
            service,
            card: card.to_path_buf(),
            store,
            phase: Phase::Modes(ListState::at(1)),
            scan: Scan { networks: Vec::new(), status: ScanStatus::Done, retries: 0 },
            storage,
            data_root: data_root.to_path_buf(),
            access_code: String::new(),
            request: None,
            clock_format: ClockFormat::default(),
            catalog: None,
            tls: false,
        }
    }

    /// The mode list, to join a network and show `catalog`.
    pub(crate) fn for_catalog(ctx: &Ctx, catalog: Catalog) -> Self {
        let memory = Memory { entries: ctx.limits.catalog_entries, kept: ctx.limits.catalog_kept };
        let transfer = Self::new(Arc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, Service::Catalog);
        Self { catalog: Some((catalog, memory)), ..transfer }
    }

    /// The time sync screen shows the time it set as `format` says.
    pub fn with_clock_format(mut self, format: ClockFormat) -> Self {
        self.clock_format = format;
        self
    }

    /// Sets the code the web server asks for, shown on its screen.
    pub fn set_access_code(&mut self, code: String) {
        self.access_code = code;
    }

    /// The code the web server asks for.
    pub fn access_code(&self) -> &str {
        &self.access_code
    }

    /// The hotspot's password as the platform kept it ([`crate::Shell::hotspot_password`]).
    fn hotspot_password(&self) -> Option<HotspotPassword> {
        crate::secrets::load_hotspot_password(&*self.storage, &self.data_root).map(HotspotPassword)
    }

    /// The request made by the last call, if any.
    pub fn take_request(&mut self) -> Option<NetRequest> {
        self.request.take()
    }

    /// The service the platform should run: the web server while its screen is up and so is
    /// the link; a Calibre session while the Calibre screen has a link and the session is not
    /// over; a LocalSend receiver while its screen has a link and the receiver did not fail;
    /// a time sync while its screen has a link and waits for the time.
    pub fn service(&self) -> Option<Service> {
        match &self.phase {
            Phase::Serving(Serving { running: true, .. }) => Some(Service::Web),
            Phase::Calibre(screen) if screen.link && screen.status.active() => Some(Service::Calibre),
            Phase::LocalSend(screen) if screen.link && !screen.failed => Some(Service::LocalSend),
            Phase::Printer(screen) if screen.link && !screen.failed => Some(Service::Printer),
            Phase::Time(screen) if screen.link && screen.clock == Clock::Syncing => Some(Service::Time),
            Phase::Release(screen) if screen.link => match screen.update {
                Update::Checking => Some(Service::ReleaseCheck),
                Update::Downloading { .. } => Some(Service::ReleaseDownload),
                _ => None,
            },
            Phase::Catalog(browser) if browser.request().is_some() => Some(Service::Catalog),
            _ => None,
        }
    }

    /// A network is joined or the hotspot is up, with its service screen on it. It keeps the
    /// device awake, as `wifi.isConnected() || wifi.isAPMode()` resets the idle timer of C++;
    /// scanning, typing a password, joining and a lost link do not, nor does a catalog but while
    /// it waits for a page or a book.
    pub fn link_up(&self) -> bool {
        match &self.phase {
            Phase::Serving(serving) => serving.running,
            Phase::SavePrompt { running, .. } => *running,
            Phase::Calibre(screen) => screen.link,
            Phase::LocalSend(screen) => screen.link,
            Phase::Printer(screen) => screen.link,
            Phase::Time(screen) => screen.link,
            Phase::Release(screen) => screen.link,
            Phase::Catalog(browser) => browser.request().is_some(),
            _ => false,
        }
    }

    fn modes(&self) -> Vec<Mode> {
        let mut modes = vec![Mode::Back];
        if !self.store.credentials().is_empty() {
            modes.push(Mode::Saved);
        }
        modes.push(Mode::Join);
        // Calibre is found on the network joined, and the time beyond it; a hotspot has
        // neither ("hotspot is useless for NTP"). LocalSend senders join the hotspot as the
        // web browser does.
        if matches!(self.service, Service::Web | Service::LocalSend | Service::Printer) {
            modes.push(Mode::Hotspot);
        }
        modes
    }

    /// Joined `ssid` at `ip`: the server screen, or the screen of Calibre or LocalSend. A typed
    /// password of a new network is saved without asking for those two, as C++ does.
    fn joined(&mut self, ssid: Vec<u8>, ip: String, typed: Option<Secret>) -> Transition {
        let network = String::from_utf8_lossy(&ssid).into_owned();
        match (self.service, typed) {
            (Service::Web, Some(password)) if self.store.find(&ssid).is_none() => {
                self.phase = Phase::SavePrompt { ssid, password, yes: true, ip, running: true };
            }
            (Service::Web, _) => {
                self.store.promote(&ssid);
                self.phase = Phase::Serving(Serving { network, password: None, ip, hotspot: false, running: true });
            }
            (Service::LocalSend, typed) => {
                self.keep(&ssid, typed);
                self.phase = Phase::LocalSend(LocalSendScreen::new(network, ip, false));
            }
            (Service::Printer, typed) => {
                self.keep(&ssid, typed);
                self.phase = Phase::Printer(PrinterScreen::new(&self.card, network, ip, false));
            }
            (Service::Time, typed) => {
                self.keep(&ssid, typed);
                self.phase = Phase::Time(TimeScreen { network, ip, link: true, clock: Clock::Syncing });
            }
            (Service::ReleaseCheck | Service::ReleaseDownload, typed) => {
                self.keep(&ssid, typed);
                self.phase = Phase::Release(ReleaseScreen { network, ip, link: true, update: Update::Checking });
            }
            (Service::Catalog, typed) => {
                self.keep(&ssid, typed);
                let Some((catalog, memory)) = self.catalog.clone() else { return self.back_to_modes(Mode::Join) };
                self.phase = Phase::Catalog(Box::new(Browser::new(catalog, memory)));
            }
            (Service::Calibre, typed) => {
                self.keep(&ssid, typed);
                self.phase = Phase::Calibre(CalibreScreen {
                    network,
                    ip,
                    link: true,
                    status: Sync::Waiting,
                    library: String::new(),
                    books: 0,
                });
            }
        }
        Transition::Redraw(RefreshMode::Half)
    }

    /// Keeps the password typed for the new network `ssid`, without asking, and tries the
    /// network first next time.
    fn keep(&mut self, ssid: &[u8], typed: Option<Secret>) {
        let new = typed.filter(|_| self.store.find(ssid).is_none());
        if new.is_none_or(|password| self.store.add(ssid, &password.0)) {
            self.store.promote(ssid);
        }
    }

    /// Power on the time sync screen: a sync that failed is tried again, otherwise Power
    /// leaves as Back does.
    fn time_power(&mut self) -> Transition {
        let Phase::Time(screen) = &mut self.phase else { return Transition::Stay };
        if !screen.link || screen.clock != Clock::Failed {
            return self.back();
        }
        screen.clock = Clock::Syncing;
        Transition::Redraw(RefreshMode::Half)
    }

    /// Power on the screen of the update over Wi-Fi: downloads the release found, checks again
    /// after a failure, and otherwise leaves as Back does.
    fn release_power(&mut self) -> Transition {
        let Phase::Release(screen) = &mut self.phase else { return Transition::Stay };
        screen.update = match screen.update {
            Update::Found { size, .. } if screen.link => Update::Downloading { received: 0, total: size, shown: 0 },
            Update::Failed(_) if screen.link => Update::Checking,
            _ => return self.back(),
        };
        Transition::Redraw(RefreshMode::Half)
    }

    /// Power on the LocalSend screen: a receiver that failed starts again, one that runs stops
    /// as Back does.
    fn localsend_power(&mut self) -> Transition {
        let Phase::LocalSend(screen) = &mut self.phase else { return Transition::Stay };
        if !screen.link || !screen.failed {
            return self.back();
        }
        screen.failed = false;
        Transition::Redraw(RefreshMode::Half)
    }

    /// Power on the printer screen: a printout shown gives way to the printer's details, a
    /// printer that failed starts again, and one that runs stops as Back does.
    fn printer_power(&mut self) -> Transition {
        let Phase::Printer(screen) = &mut self.phase else { return Transition::Stay };
        if screen.showing.take().is_some() {
            return Transition::Redraw(RefreshMode::Half);
        }
        if !screen.link || !screen.failed {
            return self.back();
        }
        screen.failed = false;
        Transition::Redraw(RefreshMode::Half)
    }

    /// A step through the printouts (`onButton`): from the details to the one last shown or
    /// the newest, then older or newer.
    fn printer_step(&mut self, newer: bool) -> Transition {
        let Phase::Printer(screen) = &mut self.phase else { return Transition::Stay };
        let last = screen.queue.len().checked_sub(1);
        let next = match screen.showing {
            None => last,
            Some(index) if newer => (index < last.unwrap_or(0)).then_some(index + 1),
            Some(index) => index.checked_sub(1),
        };
        match next {
            Some(index) if Some(index) != screen.showing => {
                screen.showing = Some(index);
                Transition::Redraw(RefreshMode::Half)
            }
            _ => Transition::Stay,
        }
    }

    /// Power on the Calibre screen: a session that is over starts again (`restartConnection`),
    /// one that runs stops as Back does.
    fn calibre_power(&mut self) -> Transition {
        let Phase::Calibre(screen) = &mut self.phase else { return Transition::Stay };
        if !screen.link || screen.status.active() {
            return self.back();
        }
        screen.status = Sync::Waiting;
        screen.library.clear();
        screen.books = 0;
        Transition::Redraw(RefreshMode::Half)
    }

    /// Back to the mode list on `mode`, with the radio off.
    fn back_to_modes(&mut self, mode: Mode) -> Transition {
        let row = self.modes().iter().position(|candidate| *candidate == mode).unwrap_or(0);
        self.phase = Phase::Modes(ListState::at(row));
        self.request = Some(NetRequest::Stop);
        Transition::Redraw(RefreshMode::Half)
    }

    /// Asks to join the saved network `index` (`connectToNetwork`).
    fn connect(&mut self, index: usize) -> Transition {
        let Some(credential) = self.store.credentials().get(index) else { return Transition::Stay };
        self.request =
            Some(NetRequest::Connect { ssid: credential.ssid.clone(), password: credential.password.clone() });
        self.phase = Phase::Connecting { ssid: credential.ssid.clone(), from: Joining::Saved(index) };
        Transition::Redraw(RefreshMode::Half)
    }

    /// Asks to join a network of the scan list.
    fn join(&mut self, ssid: Vec<u8>, password: Vec<u8>, typed: bool) -> Transition {
        let typed = typed.then(|| Secret(password.clone()));
        self.request = Some(NetRequest::Connect { ssid: ssid.clone(), password });
        self.phase = Phase::Connecting { ssid, from: Joining::Scanned { typed } };
        Transition::Redraw(RefreshMode::Half)
    }

    /// A fresh scan (`startWifiScan`).
    fn start_scan(&mut self) -> Transition {
        self.scan = Scan { networks: Vec::new(), status: ScanStatus::Scanning, retries: 0 };
        self.phase = Phase::Networks(ListState::at(1));
        self.request = Some(NetRequest::Scan);
        Transition::Redraw(RefreshMode::Half)
    }

    /// The row of a network in the scan list, or the first network.
    fn network_row(&self, ssid: &[u8]) -> usize {
        self.scan.networks.iter().position(|network| network.ssid == ssid).map_or(1, |index| index + 1)
    }

    /// Back to the scan list on the network `ssid`, as it was.
    fn back_to_networks(&mut self, ssid: &[u8]) -> Transition {
        self.phase = Phase::Networks(ListState::at(self.network_row(ssid)));
        Transition::Redraw(RefreshMode::Half)
    }

    fn choose(&mut self, row: usize, language: Language) -> Transition {
        match &self.phase {
            Phase::Modes(_) => match self.modes().get(row) {
                Some(Mode::Back) => Transition::Pop,
                Some(Mode::Saved) => self.connect(0),
                Some(Mode::Join) => self.start_scan(),
                Some(Mode::Hotspot) => {
                    self.request = Some(NetRequest::StartHotspot);
                    self.phase = Phase::StartingHotspot;
                    Transition::Redraw(RefreshMode::Half)
                }
                None => Transition::Stay,
            },
            Phase::Networks(_) => {
                let count = self.scan.networks.len();
                if row == 0 {
                    return self.back_to_modes(Mode::Join);
                }
                if row == count + 1 {
                    return self.start_scan();
                }
                let Some(network) = self.scan.networks.get(row - 1) else { return Transition::Stay };
                let ssid = network.ssid.clone();
                // A saved network joins with its password (`handleWifiList`).
                if let Some(credential) = self.store.find(&ssid) {
                    let password = credential.password.clone();
                    self.join(ssid, password, false)
                } else if network.secured {
                    let entry = PasswordEntry(keyboard(Text::EnterPassword, language, b"", true));
                    self.phase = Phase::Password { ssid, entry };
                    Transition::Redraw(RefreshMode::Half)
                } else {
                    self.join(ssid, Vec::new(), false)
                }
            }
            _ => Transition::Stay,
        }
    }

    /// The key under the cursor of the password keyboard: a character, Backspace or Confirm.
    fn press_key(&mut self) -> Transition {
        let Phase::Password { ssid, entry } = &mut self.phase else { return Transition::Stay };
        if !entry.0.confirm_key() {
            return Transition::Redraw(RefreshMode::Fast);
        }
        let (ssid, password) = (std::mem::take(ssid), entry.0.input().to_vec());
        self.join(ssid, password, true)
    }

    /// The answer to "Save Password?" (`handleSavePrompt`); then the server screen.
    fn answer_save(&mut self, save: bool) -> Transition {
        let Phase::SavePrompt { ssid, password, ip, running, .. } = &mut self.phase else { return Transition::Stay };
        let (ssid, password, ip, running) =
            (std::mem::take(ssid), std::mem::take(password), std::mem::take(ip), *running);
        // When the store is full or cannot be written, the server starts anyway, as in C++.
        if save && self.store.add(&ssid, &password.0) {
            self.store.promote(&ssid);
        }
        let network = String::from_utf8_lossy(&ssid).into_owned();
        self.phase = Phase::Serving(Serving { network, password: None, ip, hotspot: false, running });
        Transition::Redraw(RefreshMode::Half)
    }

    /// A button event other than Back and holding Power.
    pub fn handle(&mut self, event: InputEvent, language: Language) -> Transition {
        let short_power = event == InputEvent::Release { button: Button::Power, long: false }
            || event == InputEvent::Release { button: Button::Confirm, long: false };
        let count = match &self.phase {
            Phase::Networks(_) => self.scan.networks.len() + 2,
            _ => self.modes().len(),
        };
        let listed = !matches!(self.phase, Phase::Networks(_)) || self.scan.status == ScanStatus::Done;
        match &mut self.phase {
            Phase::Modes(list) | Phase::Networks(list) if listed => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, count) {
                        Transition::Redraw(RefreshMode::Fast)
                    } else {
                        Transition::Stay
                    }
                }
                _ if short_power => {
                    let row = list.selected;
                    self.choose(row, language)
                }
                _ => Transition::Stay,
            },
            Phase::Password { entry, .. } => match keyboard_button(&mut entry.0, event) {
                KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                KeyboardInput::Press => self.press_key(),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Transition::Stay,
            },
            Phase::SavePrompt { yes, .. } => match event {
                InputEvent::Press(Button::Up | Button::Left) => {
                    *yes = true;
                    Transition::Redraw(RefreshMode::Fast)
                }
                InputEvent::Press(Button::Down | Button::Right) => {
                    *yes = false;
                    Transition::Redraw(RefreshMode::Fast)
                }
                _ if short_power => {
                    let save = *yes;
                    self.answer_save(save)
                }
                _ => Transition::Stay,
            },
            Phase::Calibre(_) if short_power => self.calibre_power(),
            Phase::LocalSend(_) if short_power => self.localsend_power(),
            Phase::Time(_) if short_power => self.time_power(),
            Phase::Release(_) if short_power => self.release_power(),
            Phase::Printer(_) => match event {
                InputEvent::Press(Button::Up | Button::Left) => self.printer_step(false),
                InputEvent::Press(Button::Down | Button::Right) => self.printer_step(true),
                _ if short_power => self.printer_power(),
                _ => Transition::Stay,
            },
            // Without a Back key on some boards, Power does what Back does here.
            _ if short_power => self.back(),
            _ => Transition::Stay,
        }
    }

    /// The Back key: cancel, or leave (`handleModeSelect`, `handleWifiList`,
    /// `handlePasswordEntry`, `handleConnecting`, `handleSavePrompt`, `handleServerRunning`).
    pub fn back(&mut self) -> Transition {
        match &mut self.phase {
            // Back from a printout shows the printer's details.
            Phase::Printer(screen) if screen.showing.is_some() => {
                screen.showing = None;
                Transition::Redraw(RefreshMode::Half)
            }
            Phase::Catalog(browser) => browser.back(),
            Phase::Modes(_)
            | Phase::Serving(_)
            | Phase::Calibre(_)
            | Phase::LocalSend(_)
            | Phase::Printer(_)
            | Phase::Time(_)
            | Phase::Release(_) => Transition::Pop,
            Phase::Networks(_) => self.back_to_modes(Mode::Join),
            Phase::Password { ssid, .. } | Phase::JoinFailed { ssid } => {
                let ssid = std::mem::take(ssid);
                self.back_to_networks(&ssid)
            }
            Phase::Connecting { from: Joining::Saved(_), .. } => self.back_to_modes(Mode::Saved),
            Phase::Connecting { ssid, from: Joining::Scanned { .. } } => {
                let ssid = std::mem::take(ssid);
                self.request = Some(NetRequest::Stop);
                self.back_to_networks(&ssid)
            }
            // Back keeps nothing and starts the server, as in C++.
            Phase::SavePrompt { .. } => self.answer_save(false),
            Phase::StartingHotspot | Phase::HotspotFailed => self.back_to_modes(Mode::Hotspot),
        }
    }

    /// A tap at a point of the screen: a row of a list, a key, a button of the question.
    pub fn tap(&mut self, view: &View, theme: &Theme, x: i32, y: i32, language: Language) -> Transition {
        let listed = !matches!(self.phase, Phase::Networks(_)) || self.scan.status == ScanStatus::Done;
        match &mut self.phase {
            Phase::Modes(list) | Phase::Networks(list) if listed => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose(row, language)
                }
                None => Transition::Stay,
            },
            Phase::Password { entry, .. } => match keyboard_tap(&mut entry.0, view, theme, x, y) {
                KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                KeyboardInput::Press => self.press_key(),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Transition::Stay,
            },
            Phase::SavePrompt { .. } => match save_question(language).answer_at(view, theme, x, y) {
                Some(save) => self.answer_save(save),
                None => Transition::Stay,
            },
            // A tap anywhere does what Power does.
            Phase::Calibre(_) => self.calibre_power(),
            Phase::LocalSend(_) => self.localsend_power(),
            Phase::Printer(_) => self.printer_power(),
            Phase::Time(_) => self.time_power(),
            Phase::Release(_) => self.release_power(),
            _ => Transition::Stay,
        }
    }

    /// News from the radio (`updateConnection`, `startHotspot`, the link check and the scan
    /// check of `update`). Events that do not fit the screen, such as a late answer to a
    /// cancelled request, are ignored.
    pub fn net(&mut self, event: NetEvent) -> Transition {
        match (&mut self.phase, event) {
            (Phase::Networks(_), NetEvent::ScanDone(found)) if self.scan.status != ScanStatus::Done => {
                let networks = scan_list(found);
                // The radio may answer empty just after it starts: ask again, twice.
                if networks.is_empty() && self.scan.retries < MAX_SCAN_RETRIES {
                    self.scan.retries += 1;
                    self.scan.status = ScanStatus::Retrying;
                    self.request = Some(NetRequest::Scan);
                    return Transition::Redraw(RefreshMode::Half);
                }
                self.scan = Scan { networks, status: ScanStatus::Done, retries: 0 };
                self.phase = Phase::Networks(ListState::at(1));
                Transition::Redraw(RefreshMode::Half)
            }
            // The network that answered is tried first next time.
            (Phase::Connecting { ssid, from: Joining::Saved(_) }, NetEvent::Connected { ip }) => {
                let ssid = std::mem::take(ssid);
                self.joined(ssid, ip, None)
            }
            // A new network joined with a typed password: keep it?
            (Phase::Connecting { ssid, from: Joining::Scanned { typed } }, NetEvent::Connected { ip }) => {
                let (ssid, typed) = (std::mem::take(ssid), typed.take());
                self.joined(ssid, ip, typed)
            }
            (
                Phase::Connecting { from: Joining::Saved(index), .. },
                NetEvent::Failed | NetEvent::HotspotFailed | NetEvent::Lost,
            ) => {
                let next = *index + 1;
                if next < self.store.credentials().len() {
                    self.connect(next)
                } else {
                    // Every saved network failed: the modes again, as C++.
                    self.back_to_modes(Mode::Saved)
                }
            }
            (
                Phase::Connecting { ssid, from: Joining::Scanned { .. } },
                NetEvent::Failed | NetEvent::HotspotFailed | NetEvent::Lost,
            ) => {
                let ssid = std::mem::take(ssid);
                self.phase = Phase::JoinFailed { ssid };
                self.request = Some(NetRequest::Stop);
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::SavePrompt { running, .. }, NetEvent::Lost) => {
                *running = false;
                Transition::Stay
            }
            (Phase::SavePrompt { running, ip, .. }, NetEvent::Connected { ip: new_ip }) => {
                *running = true;
                *ip = new_ip;
                Transition::Stay
            }
            (Phase::StartingHotspot, NetEvent::HotspotStarted { ssid, ip }) => {
                self.phase = match self.service {
                    Service::LocalSend => {
                        let mut screen = LocalSendScreen::new(ssid, ip, true);
                        screen.password = self.hotspot_password();
                        Phase::LocalSend(screen)
                    }
                    Service::Printer => {
                        let mut screen = PrinterScreen::new(&self.card, ssid, ip, true);
                        screen.password = self.hotspot_password();
                        Phase::Printer(screen)
                    }
                    _ => Phase::Serving(Serving {
                        network: ssid,
                        password: self.hotspot_password(),
                        ip,
                        hotspot: true,
                        running: true,
                    }),
                };
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::StartingHotspot, NetEvent::HotspotFailed | NetEvent::Failed | NetEvent::Lost) => {
                self.phase = Phase::HotspotFailed;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Serving(serving), NetEvent::Lost) if serving.running => {
                serving.running = false;
                Transition::Redraw(RefreshMode::Half)
            }
            // The link is back: C++ starts the server again.
            (Phase::Serving(serving), NetEvent::Connected { ip }) if !serving.running && !serving.hotspot => {
                serving.ip = ip;
                serving.running = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Serving(serving), NetEvent::HotspotStarted { ip, .. }) if !serving.running && serving.hotspot => {
                serving.ip = ip;
                serving.running = true;
                Transition::Redraw(RefreshMode::Half)
            }
            // The session ends with the link; the platform reports nothing more of it.
            (Phase::Calibre(screen), NetEvent::Lost) if screen.link => {
                screen.link = false;
                Transition::Redraw(RefreshMode::Half)
            }
            // The link is back: Calibre is looked for again.
            (Phase::Calibre(screen), NetEvent::Connected { ip }) if !screen.link => {
                screen.ip = ip;
                screen.link = true;
                screen.status = Sync::Waiting;
                screen.library.clear();
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Calibre(screen), NetEvent::Calibre(status)) if screen.link && screen.status.active() => {
                calibre_status(screen, status)
            }
            (Phase::LocalSend(screen), NetEvent::Lost) if screen.link => {
                screen.link = false;
                screen.receiving = None;
                Transition::Redraw(RefreshMode::Half)
            }
            // The link is back: the receiver starts again.
            (Phase::LocalSend(screen), NetEvent::Connected { ip }) if !screen.link && !screen.hotspot => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::LocalSend(screen), NetEvent::HotspotStarted { ip, .. }) if !screen.link && screen.hotspot => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::LocalSend(screen), NetEvent::LocalSend(status)) => localsend_status(screen, status),
            (Phase::Printer(screen), NetEvent::Lost) if screen.link => {
                screen.link = false;
                screen.printing = false;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Printer(screen), NetEvent::Connected { ip }) if !screen.link && !screen.hotspot => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Printer(screen), NetEvent::HotspotStarted { ip, .. }) if !screen.link && screen.hotspot => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Printer(screen), NetEvent::Printer(status)) => printer_status(screen, status),
            // A sync under way is dropped with the link and runs again when it is back.
            (Phase::Time(screen), NetEvent::Lost) if screen.link => {
                screen.link = false;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Time(screen), NetEvent::Connected { ip }) if !screen.link => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            // A check or a download cut by the link starts anew when it is back.
            (Phase::Release(screen), NetEvent::Lost) if screen.link => {
                screen.link = false;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Release(screen), NetEvent::Connected { ip }) if !screen.link => {
                screen.ip = ip;
                screen.link = true;
                Transition::Redraw(RefreshMode::Half)
            }
            (Phase::Release(screen), NetEvent::Release(status)) => release_status(screen, status),
            (Phase::Catalog(browser), NetEvent::Lost) => browser.link(false),
            (Phase::Catalog(browser), NetEvent::Connected { .. }) => browser.link(true),
            (Phase::Catalog(browser), NetEvent::Catalog { id, update }) => browser.update(id, update),
            // The clock is set even if the screen let go of the sync meanwhile.
            (Phase::Time(screen), NetEvent::Time(status)) if screen.clock == Clock::Syncing => {
                screen.clock = match status {
                    TimeStatus::Synced { utc_seconds } => Clock::Set(utc_seconds),
                    TimeStatus::Failed => Clock::Failed,
                };
                Transition::Redraw(RefreshMode::Half)
            }
            _ => Transition::Stay,
        }
    }

    /// The networks listed after a scan, with the selected row; `None` elsewhere, for tests.
    #[cfg(test)]
    pub(crate) fn listed(&self) -> Option<(Vec<ListedNetwork>, usize)> {
        let Phase::Networks(list) = &self.phase else { return None };
        (self.scan.status == ScanStatus::Done).then(|| {
            let networks = self
                .scan
                .networks
                .iter()
                .map(|network| {
                    (String::from_utf8_lossy(&network.ssid).into_owned(), signal_percent(network.rssi), network.secured)
                })
                .collect();
            (networks, list.selected)
        })
    }

    /// The password keyboard, if it is up, for tests.
    #[cfg(test)]
    pub(crate) fn password_keyboard(&mut self) -> Option<&mut KeyboardView> {
        match &mut self.phase {
            Phase::Password { entry, .. } => Some(&mut entry.0),
            _ => None,
        }
    }

    /// Whether the mode list offers the hotspot, for tests.
    #[cfg(test)]
    pub(crate) fn offers_hotspot(&self) -> bool {
        self.modes().contains(&Mode::Hotspot)
    }

    /// The pages the printer screen counted and the printout it shows, for tests.
    #[cfg(test)]
    pub(crate) fn printer_view(&self) -> Option<(u32, Option<String>)> {
        match &self.phase {
            Phase::Printer(screen) => Some((
                screen.pages,
                screen.showing.and_then(|index| screen.queue.get(index)).map(|(_, name)| name.clone()),
            )),
            _ => None,
        }
    }

    /// The files the LocalSend screen counted, for tests.
    #[cfg(test)]
    pub(crate) fn localsend_files(&self) -> Option<u32> {
        match &self.phase {
            Phase::LocalSend(screen) => Some(screen.files),
            _ => None,
        }
    }

    /// Whether "Save Password?" is up, for tests.
    #[cfg(test)]
    pub(crate) fn asks_to_save(&self) -> bool {
        matches!(self.phase, Phase::SavePrompt { .. })
    }

    /// Draws the phase, in portrait as every screen of the radio.
    pub fn draw(&mut self, canvas: &mut Canvas, theme: &Theme, language: Language) {
        let tls = self.tls;
        debug_assert_eq!(canvas.orientation(), Orientation::Portrait);
        let t = |text: Text| text.get(language);
        let modes = self.modes();
        match &mut self.phase {
            Phase::Modes(list) => {
                let rows = ModeRows { modes: &modes, language };
                list.draw(canvas, theme, t(Text::NetworkMode), &rows, "", t(Text::HintOpen));
            }
            Phase::Networks(_) if self.scan.status == ScanStatus::Scanning => {
                draw_message(canvas, t(Text::Scanning), t(Text::HintReturn))
            }
            Phase::Networks(_) if self.scan.status == ScanStatus::Retrying => {
                draw_message(canvas, t(Text::InitializingWifi), t(Text::HintReturn))
            }
            Phase::Networks(list) => {
                let rows = ScannedRows { back: t(Text::Back), found: &self.scan.networks, scan: t(Text::Scan) };
                let title = if self.scan.networks.is_empty() { Text::NoNetworksFound } else { Text::SelectNetwork };
                list.draw(canvas, theme, t(title), &rows, "", t(Text::HintOpen));
            }
            Phase::Password { entry, .. } => draw_keyboard(canvas, theme, &entry.0, language),
            Phase::Connecting { ssid, .. } => draw_message(canvas, t(Text::Connecting), &shown_text(ssid)),
            Phase::JoinFailed { .. } => draw_message(canvas, t(Text::ConnectionFailed), t(Text::HintReturn)),
            Phase::SavePrompt { yes, .. } => {
                canvas.clear_screen(Color::White);
                save_question(language).draw(canvas, theme, *yes);
            }
            Phase::StartingHotspot => draw_message(canvas, t(Text::Connecting), HOTSPOT_SSID),
            Phase::HotspotFailed => draw_message(canvas, t(Text::HotspotFailed), t(Text::HintReturn)),
            Phase::Serving(serving) => draw_server(canvas, theme, language, serving, &self.access_code),
            Phase::Calibre(screen) => draw_calibre(canvas, theme, language, screen),
            Phase::LocalSend(screen) => draw_localsend(canvas, theme, language, screen, tls),
            Phase::Printer(screen) => draw_printer(canvas, theme, language, screen),
            Phase::Release(screen) => draw_release(canvas, theme, language, screen),
            Phase::Time(screen) => draw_time(canvas, theme, language, screen, self.clock_format),
            Phase::Catalog(browser) => browser.draw(canvas, theme, language),
        }
    }
}

/// The time sync screen: the sync under way, the time set, or what went wrong.
fn draw_time(canvas: &mut Canvas, theme: &Theme, language: Language, screen: &TimeScreen, format: ClockFormat) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::SyncTime), true, Style::Bold);
    let line_y = MARGIN + canvas.line_height(builtin::UI) + 4;
    canvas.fill_rect(MARGIN, line_y, width - 2 * MARGIN, 1, Color::Black);

    let line = canvas.line_height(builtin::UI);
    let mut y = height / 2 - 80;
    let mut text = |canvas: &mut Canvas, words: &str| {
        let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
        y += (lines.max(1) * line).max(30) + 10;
    };
    let hint = match screen.clock {
        Clock::Set(utc) => {
            text(canvas, t(Text::TimeSet));
            if let Some((clock, date)) = clock_text(utc, format, language) {
                text(canvas, &clock);
                text(canvas, &date);
            }
            Text::HintReturn
        }
        _ if !screen.link => {
            text(canvas, t(Text::LinkLost));
            Text::HintReturn
        }
        Clock::Syncing => {
            text(canvas, t(Text::SyncingTime));
            text(canvas, &format!("{} {}", screen.network, screen.ip));
            Text::HintStopCalibre
        }
        Clock::Failed => {
            text(canvas, t(Text::TimeSyncFailed));
            Text::HintRestartCalibre
        }
    };
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
}

/// News of the check or the download; [`ReleaseStatus::Ready`] is the screen's, which leaves.
fn release_status(screen: &mut ReleaseScreen, status: ReleaseStatus) -> Transition {
    screen.update = match (&screen.update, status) {
        (Update::Checking, ReleaseStatus::Current { running }) => Update::Current { running },
        (Update::Checking, ReleaseStatus::Found { running, version, size }) => Update::Found { running, version, size },
        (Update::Downloading { shown, .. }, ReleaseStatus::Receiving { received, total }) => {
            let now = received.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0);
            // A download that began again after a lost link starts its bar again.
            let moved = now >= shown + DOWNLOAD_STEP || now < *shown;
            let shown = if moved { now } else { *shown };
            screen.update = Update::Downloading { received, total, shown };
            return if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay };
        }
        (Update::Checking | Update::Downloading { .. }, ReleaseStatus::Failed(failure)) => Update::Failed(failure),
        _ => return Transition::Stay,
    };
    Transition::Redraw(RefreshMode::Half)
}

fn draw_release(canvas: &mut Canvas, theme: &Theme, language: Language, screen: &ReleaseScreen) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::WifiUpdate), true, Style::Bold);
    let line = canvas.line_height(builtin::UI);
    canvas.fill_rect(MARGIN, MARGIN + line + 4, width - 2 * MARGIN, 1, Color::Black);

    let mut y = height / 2 - 80;
    let mut text = |canvas: &mut Canvas, words: &str| {
        let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
        y += (lines.max(1) * line).max(30) + 10;
        y
    };
    let hint = match &screen.update {
        Update::Current { running } => {
            text(canvas, t(Text::UpToDate));
            text(canvas, running);
            Text::HintReturn
        }
        _ if !screen.link => {
            text(canvas, t(Text::LinkLost));
            Text::HintReturn
        }
        Update::Checking => {
            text(canvas, t(Text::CheckingUpdate));
            text(canvas, &format!("{} {}", screen.network, screen.ip));
            Text::HintStopCalibre
        }
        Update::Found { running, version, size } => {
            let tenths = size.div_ceil(100_000);
            text(canvas, &format!("{}: {version}", t(Text::NewVersion)));
            text(canvas, &format!("{}.{} {}", tenths / 10, tenths % 10, t(Text::Megabytes)));
            text(canvas, &format!("{}: {running}", t(Text::ThisVersion)));
            Text::HintDownload
        }
        Update::Downloading { received, total, .. } => {
            let y = text(canvas, t(Text::Downloading));
            let done = received.min(total).saturating_mul(1000).checked_div(*total).unwrap_or(0) as i32;
            paperust_ui::draw_progress(canvas, theme, y, done, 1000);
            Text::HintStopCalibre
        }
        Update::Failed(failure) => {
            text(
                canvas,
                t(match failure {
                    ReleaseFailure::Network => Text::ReleaseUnreachable,
                    ReleaseFailure::NotTrusted => Text::ReleaseNotTrusted,
                    ReleaseFailure::Card => Text::ReleaseNotStored,
                }),
            );
            Text::HintRestartCalibre
        }
    };
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
}

/// News of a running session on the Calibre screen (`update` and the callbacks of
/// `CalibreSyncState`).
fn calibre_status(screen: &mut CalibreScreen, status: CalibreStatus) -> Transition {
    match status {
        CalibreStatus::Connected { library } => {
            if screen.status == Sync::Connected && screen.library == library {
                return Transition::Stay;
            }
            screen.library = library;
            screen.status = Sync::Connected;
        }
        CalibreStatus::Receiving { title, received, total } => {
            // The bar of the same book moves with a fast refresh.
            let same = matches!(&screen.status, Sync::Receiving { title: shown, .. } if *shown == title);
            screen.status = Sync::Receiving { title, received, total };
            if same {
                return Transition::Redraw(RefreshMode::Fast);
            }
        }
        // "Received N book(s)" while Calibre stays connected.
        CalibreStatus::Received => {
            screen.books = screen.books.saturating_add(1);
            screen.status = Sync::Connected;
        }
        // The shell forgets the book; nothing shows.
        CalibreStatus::Deleted { .. } => return Transition::Stay,
        CalibreStatus::NotFound => screen.status = Sync::NotFound,
        CalibreStatus::Disconnected => screen.status = Sync::Disconnected,
        CalibreStatus::Failed(failure) => screen.status = Sync::Failed(failure),
    }
    Transition::Redraw(RefreshMode::Half)
}

/// News of the printer on its screen (the `PrinterSink` callbacks). A printout stored is
/// counted and shown even when it is told after the printer stopped; other news of a stopped
/// printer is late and ignored.
fn printer_status(screen: &mut PrinterScreen, status: PrinterStatus) -> Transition {
    let running = screen.link && !screen.failed;
    if !running && !matches!(status, PrinterStatus::Printed { .. }) {
        return Transition::Stay;
    }
    match status {
        PrinterStatus::Ready => return Transition::Stay,
        PrinterStatus::Printing => {
            if screen.printing || screen.showing.is_some() {
                screen.printing = true;
                return Transition::Stay;
            }
            screen.printing = true;
        }
        PrinterStatus::Printed { paths } => {
            screen.printing = false;
            screen.print_failed = false;
            screen.pages = screen.pages.saturating_add(u32::try_from(paths.len()).unwrap_or(u32::MAX));
            let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
            for path in &paths {
                retain_printout(&mut screen.queue, &name(path));
            }
            // The first page of the job shows at once, with a full refresh (`onJobAccepted`);
            // the others follow it in the queue.
            let first = paths.first().map(|path| name(path)).unwrap_or_default();
            if let Some(index) = screen.queue.iter().position(|(_, kept)| *kept == first) {
                screen.showing = Some(index);
                return Transition::Redraw(RefreshMode::Full);
            }
        }
        PrinterStatus::PrintFailed => {
            screen.printing = false;
            screen.print_failed = true;
            if screen.showing.is_some() {
                return Transition::Stay;
            }
        }
        PrinterStatus::Failed => {
            screen.printing = false;
            screen.failed = true;
            screen.showing = None;
        }
    }
    Transition::Redraw(RefreshMode::Half)
}

/// The printer screen (`render` of `PrinterApp`): a printout centred on white with its hints,
/// or the title and the printer's details: network, address, uri, pages printed, printouts
/// kept, and the state.
fn draw_printer(canvas: &mut Canvas, theme: &Theme, language: Language, screen: &PrinterScreen) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    if let Some((_, name)) = screen.showing.and_then(|index| screen.queue.get(index)) {
        let bitmap = std::fs::File::open(screen.folder.join(name))
            .ok()
            .and_then(|file| paperust_image::BmpReader::new(std::io::BufReader::new(file), false).ok());
        let drawn = bitmap.is_some_and(|mut bitmap| {
            let x = ((width - bitmap.width()) / 2).max(0);
            let y = ((height - bitmap.height()) / 2).max(0);
            canvas.draw_bitmap_streamed(&mut bitmap, x, y)
        });
        if !drawn {
            paperust_ui::draw_centered_text(canvas, theme, height / 2, t(Text::InvalidImage));
        }
        // The hints over the page, on white.
        canvas.fill_rect(0, footer_y - 4, width, height - footer_y + 4, Color::White);
        canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(Text::HintPrintouts), true, Style::Regular);
        return;
    }
    canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::Printer), true, Style::Bold);
    let line_y = MARGIN + canvas.line_height(builtin::UI) + 4;
    canvas.fill_rect(MARGIN, line_y, width - 2 * MARGIN, 1, Color::Black);

    let line = canvas.line_height(builtin::UI);
    let mut y = height / 2 - 140;
    let mut text = |canvas: &mut Canvas, words: &str| {
        let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
        y += (lines.max(1) * line).max(30) + 10;
    };
    if !screen.link {
        text(canvas, t(Text::LinkLost));
    } else if screen.failed {
        text(canvas, t(Text::PrinterFailed));
    } else {
        text(canvas, &format!("{} {}", screen.network, screen.ip));
        if let Some(HotspotPassword(password)) = &screen.password {
            text(canvas, &format!("{}: {password}", t(Text::NetworkPassword)));
        }
        text(canvas, &format!("ipp://{}:{PRINTER_PORT}/ipp/print", screen.ip));
        if screen.pages > 0 {
            text(canvas, &format!("{} {}", t(Text::PagesPrinted), screen.pages));
        }
        text(canvas, &format!("{} {} ({PRINTER_FOLDER})", t(Text::Printouts), screen.queue.len()));
        if screen.print_failed {
            text(canvas, t(Text::PrintFailed));
        }
        text(canvas, t(if screen.printing { Text::Printing } else { Text::WaitingForPrint }));
    }
    let hint = if screen.link && screen.failed { Text::HintRestartCalibre } else { Text::HintStopCalibre };
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
}

/// News of the receiver on the LocalSend screen (`serveClient` and `handleUpload`). A file
/// stored is counted even when it is told after the receiver stopped (the link went, or a
/// restart); other news of a stopped receiver is late and ignored.
fn localsend_status(screen: &mut LocalSendScreen, status: LocalSendStatus) -> Transition {
    let running = screen.link && !screen.failed;
    if !running && !matches!(status, LocalSendStatus::Received { .. }) {
        return Transition::Stay;
    }
    match status {
        LocalSendStatus::Ready => return Transition::Stay,
        LocalSendStatus::Receiving { name, received, total } => {
            // The bar of the same file moves with a fast refresh.
            let same = matches!(&screen.receiving, Some((shown, ..)) if *shown == name);
            screen.receiving = Some((name, received, total));
            if same {
                return Transition::Redraw(RefreshMode::Fast);
            }
        }
        LocalSendStatus::Received { name, .. } => {
            screen.receiving = None;
            screen.files = screen.files.saturating_add(1);
            screen.last = name;
            screen.dropped = false;
        }
        LocalSendStatus::Dropped => {
            screen.receiving = None;
            screen.dropped = true;
        }
        LocalSendStatus::Failed => {
            screen.receiving = None;
            screen.failed = true;
        }
    }
    Transition::Redraw(RefreshMode::Half)
}

/// The LocalSend screen (`render` of `LocalsendApp`): the title, then the file under way with
/// its bar, or the files received and the last one, and how to find the reader: the network,
/// the address, its name, and without `tls` that LocalSend must not encrypt.
fn draw_localsend(canvas: &mut Canvas, theme: &Theme, language: Language, screen: &LocalSendScreen, tls: bool) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::LocalSend), true, Style::Bold);
    let line_y = MARGIN + canvas.line_height(builtin::UI) + 4;
    canvas.fill_rect(MARGIN, line_y, width - 2 * MARGIN, 1, Color::Black);

    let line = canvas.line_height(builtin::UI);
    let mut y = height / 2 - 120;
    let mut text = |canvas: &mut Canvas, words: &str| {
        let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
        y += (lines.max(1) * line).max(30) + 10;
    };
    if !screen.link {
        text(canvas, t(Text::LinkLost));
    } else if screen.failed {
        text(canvas, t(Text::LocalSendFailed));
    } else if let Some((name, received, total)) = &screen.receiving {
        text(canvas, if name.is_empty() { t(Text::Receiving) } else { name });
        // The bar counts in thousandths, which any size of file fits.
        let done = (*received).min(*total).saturating_mul(1000).checked_div(*total).unwrap_or(0) as i32;
        paperust_ui::draw_progress(canvas, theme, y, done, 1000);
        let size = format!("{} / {} {}", received / 1024, total / 1024, t(Text::Kilobytes));
        paperust_ui::draw_centered_text(canvas, theme, y + 50, &size);
    } else {
        if screen.files == 0 {
            text(canvas, t(Text::WaitingForFiles));
        } else {
            text(canvas, &format!("{} {} ({LOCALSEND_FOLDER})", t(Text::FilesReceived), screen.files));
            text(canvas, &screen.last);
        }
        if screen.dropped {
            text(canvas, t(Text::FileNotReceived));
        }
        text(canvas, &format!("{} {}", screen.network, screen.ip));
        if let Some(HotspotPassword(password)) = &screen.password {
            text(canvas, &format!("{}: {password}", t(Text::NetworkPassword)));
        }
        text(canvas, &format!("{} {LOCALSEND_ALIAS}", t(Text::DeviceName)));
        if !tls {
            text(canvas, t(Text::EncryptionOff));
        }
    }
    let hint = if screen.link && screen.failed { Text::HintRestartCalibre } else { Text::HintStopCalibre };
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
}

/// The Calibre screen (`render` of `CalibreView`): the title, then the state of the session
/// centred, the network and its address while Calibre is looked for, with how to make
/// Calibre visible; the bar of the book being received.
fn draw_calibre(canvas: &mut Canvas, theme: &Theme, language: Language, screen: &CalibreScreen) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::CalibreSync), true, Style::Bold);
    let line_y = MARGIN + canvas.line_height(builtin::UI) + 4;
    canvas.fill_rect(MARGIN, line_y, width - 2 * MARGIN, 1, Color::Black);

    let line = canvas.line_height(builtin::UI);
    // Lines centred, each block below the last, at most two lines each.
    let mut y = height / 2 - 60;
    let mut text = |canvas: &mut Canvas, words: &str| {
        let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
        y += (lines.max(1) * line).max(30) + 10;
    };
    let books = format!("{} {}", t(Text::BooksReceived), screen.books);
    if !screen.link {
        text(canvas, t(Text::LinkLost));
    } else {
        match &screen.status {
            Sync::Waiting => {
                text(canvas, t(Text::WaitingForCalibre));
                text(canvas, &format!("{} {}", screen.network, screen.ip));
                text(canvas, t(Text::CalibreHelp));
            }
            Sync::Connected => {
                text(canvas, t(Text::ConnectedToCalibre));
                if !screen.library.is_empty() {
                    text(canvas, &screen.library);
                }
                if screen.books > 0 {
                    text(canvas, &books);
                }
            }
            Sync::Receiving { title, received, total } => {
                text(canvas, if title.is_empty() { t(Text::Receiving) } else { title });
                // The bar counts in thousandths, which any size of book fits.
                let done = (*received).min(*total).saturating_mul(1000).checked_div(*total).unwrap_or(0) as i32;
                paperust_ui::draw_progress(canvas, theme, y, done, 1000);
                let size = format!("{} / {} {}", received / 1024, total / 1024, t(Text::Kilobytes));
                paperust_ui::draw_centered_text(canvas, theme, y + 50, &size);
            }
            Sync::NotFound => {
                text(canvas, t(Text::CalibreNotFound));
                text(canvas, t(Text::CalibreHelp));
            }
            // After books the session is complete (`setComplete`).
            Sync::Disconnected if screen.books > 0 => text(canvas, &books),
            Sync::Disconnected => text(canvas, t(Text::DisconnectedRestart)),
            Sync::Failed(CalibreFailure::Network) => text(canvas, t(Text::CalibreFailed)),
            Sync::Failed(CalibreFailure::Card) => text(canvas, t(Text::CalibreCardFailed)),
            Sync::Failed(CalibreFailure::Password) => text(canvas, t(Text::CalibreWrongPassword)),
        }
    }
    let hint = if !screen.link || screen.status.active() { Text::HintStopCalibre } else { Text::HintRestartCalibre };
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
}

/// The web server screen (`render` of `WebServerView`): a QR code centred at y = 80, then the
/// address, the network and the access code. On the hotspot the code joins its network
/// (`WIFI:T:WPA;S:<ssid>;P:<password>;;`) and the hotspot's name and password come first since
/// the phone must join it before opening the address; otherwise the code opens the address with
/// the access code in it, so that a scan needs no typing.
fn draw_server(canvas: &mut Canvas, theme: &Theme, language: Language, serving: &Serving, access_code: &str) {
    let t = |text: Text| text.get(language);
    canvas.clear_screen(Color::White);
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    let mut y = MARGIN;
    canvas.draw_text(builtin::UI, MARGIN, y, t(Text::WebServer), true, Style::Bold);
    y += canvas.line_height(builtin::UI) + 4;
    canvas.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, Color::Black);

    // A line centred, in the large font if it fits.
    let centred = |canvas: &mut Canvas, y: i32, text: &str, large: bool| -> i32 {
        let font = if large && canvas.text_width(builtin::READER_LARGE, text, Style::Bold) <= width - 2 * MARGIN {
            builtin::READER_LARGE
        } else {
            builtin::UI
        };
        let style = if font == builtin::READER_LARGE { Style::Bold } else { Style::Regular };
        let x = ((width - canvas.text_width(font, text, style)) / 2).max(MARGIN);
        canvas.draw_text(font, x, y, text, true, style);
        y + canvas.line_height(font) + 16
    };
    if serving.running {
        let url = format!("http://{}/", serving.ip);
        let qr_y = 80;
        let code = match (&serving.password, serving.hotspot) {
            (Some(HotspotPassword(password)), true) => {
                format!("WIFI:T:WPA;S:{};P:{password};;", wifi_qr_escape(&serving.network))
            }
            (None, true) => format!("WIFI:T:WPA;S:{};;", wifi_qr_escape(&serving.network)),
            // The page signs in with the code after `#`, which the browser keeps to itself.
            (_, false) => format!("{url}#code={access_code}"),
        };
        // Text too long for the code leaves its place blank.
        paperust_ui::draw_qr_code(canvas, theme, (width - QR_SIZE) / 2 + QR_PADDING, qr_y + QR_PADDING, &code);
        let y = qr_y + QR_SIZE + 15;
        let y = if serving.hotspot {
            let y = centred(canvas, y, &serving.network, false);
            let y = match &serving.password {
                Some(HotspotPassword(password)) => {
                    centred(canvas, y, &format!("{}: {password}", t(Text::NetworkPassword)), false)
                }
                None => y,
            };
            centred(canvas, y, &url, true)
        } else {
            let y = centred(canvas, y, &url, true);
            centred(canvas, y, &serving.network, false)
        };
        centred(canvas, y, &format!("{}: {access_code}", t(Text::AccessCode)), true);
    } else {
        centred(canvas, height / 3, t(Text::ServerStopped), true);
    }
    let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
    canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(Text::HintStopServer), true, Style::Regular);
}

/// Escapes the special characters of a `WIFI:` QR code field.
fn wifi_qr_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl screens::Screen for Transfer {
    fn kind(&self) -> Kind {
        Kind::Transfer
    }

    /// Joining a network, or the service that runs: they differ in the memory they take.
    fn name(&self) -> &'static str {
        match Transfer::service(self) {
            None if matches!(self.phase, Phase::Catalog(_)) => "catalog",
            None => "network",
            Some(Service::Web) => "web server",
            Some(Service::Calibre) => "calibre",
            Some(Service::LocalSend) => "localsend",
            Some(Service::Printer) => "printer",
            Some(Service::Time) => "time sync",
            Some(Service::ReleaseCheck) => "update check",
            Some(Service::ReleaseDownload) => "update download",
            Some(Service::Catalog) => "catalog request",
        }
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        let language = ctx.shown_settings().language();
        let transition = match event {
            event if matches!(self.phase, Phase::Catalog(_)) && !matches!(event, Event::Net(_)) => {
                let Phase::Catalog(browser) = &mut self.phase else { return Transition::Stay };
                browser.event(event, view, &ctx.theme, language)
            }
            Event::Button(event) => self.handle(event, language),
            Event::Back => self.back(),
            Event::Tap { x, y } => self.tap(view, &ctx.theme, x, y, language),
            // The image is here: the radio goes off and the platform installs it, with the checks
            // and the screen of an update from the card.
            Event::Net(NetEvent::Release(ReleaseStatus::Ready { image }))
                if self.service() == Some(Service::ReleaseDownload) =>
            {
                let request = crate::UpdateRequest { image, unsigned_confirmed: false };
                let screen = crate::firmware_update::UpdateScreen::started(Arc::clone(&self.storage), &request);
                ctx.firmware_request = Some(request);
                ctx.net_request = Some(NetRequest::Stop);
                return Transition::Replace(Box::new(screen), RefreshMode::Half);
            }
            Event::Net(event) => {
                // The code of the web server is drawn when the link is up, as the radio's being
                // on makes the device's generator truly random; it holds for the rest of the
                // screen.
                if self.access_code().is_empty()
                    && matches!(event, NetEvent::Connected { .. } | NetEvent::HotspotStarted { .. })
                {
                    self.set_access_code(crate::secrets::access_code(&mut *ctx.random));
                }
                self.net(event)
            }
            _ => return Transition::Stay,
        };
        if let Some(request) = self.take_request() {
            ctx.net_request = Some(request);
        }
        // Leaving turns the radio off.
        if matches!(transition, Transition::Pop) {
            ctx.net_request = Some(NetRequest::Stop);
        }
        transition
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        self.tls = ctx.limits.tls;
        Transfer::draw(self, canvas, &ctx.theme, ctx.shown_settings().language());
        Ok(Drawn::Frame)
    }

    fn service(&self) -> Option<Service> {
        Transfer::service(self)
    }

    /// Made anew for every visit of the screen, when its link comes up.
    fn web_access_code(&self) -> Option<&str> {
        if Transfer::service(self) == Some(Service::Web) {
            Some(self.access_code()).filter(|code| !code.is_empty())
        } else {
            None
        }
    }

    fn catalog_request(&self) -> Option<&CatalogRequest> {
        match &self.phase {
            Phase::Catalog(browser) => browser.request(),
            _ => None,
        }
    }

    /// A joined network or a hotspot up counts as activity for the auto-sleep.
    fn keeps_awake(&self) -> bool {
        self.link_up()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(ssid: &[u8], rssi: i8, secured: bool) -> ScannedNetwork {
        ScannedNetwork { ssid: ssid.to_vec(), rssi, secured }
    }

    #[test]
    fn a_found_name_that_is_not_utf8_shows_a_mark_per_broken_byte() {
        let found = [network(b"ab\xE2\x82", -50, false)];
        let mut row = Row::default();
        ScannedRows { back: "", found: &found, scan: "" }.row(1, &mut row);
        assert_eq!(row.label, "ab\u{FFFD}\u{FFFD}", "as the canvas draws the bytes, and the network screens");
    }

    #[test]
    fn signal_follows_the_map_of_cpp() {
        assert_eq!(signal_percent(-100), 0);
        assert_eq!(signal_percent(-128), 0);
        assert_eq!(signal_percent(-65), 50);
        assert_eq!(signal_percent(-31), 98);
        assert_eq!(signal_percent(-30), 100);
        assert_eq!(signal_percent(0), 100);
        assert_eq!(signal_percent(127), 100);
    }

    #[test]
    fn the_time_set_shows_in_the_clock_settings() {
        let at = 1_797_242_700; // 2026-12-14 10:05 UTC, a Monday.
        let zone = |hours| crate::time_zone::Zone::fixed(hours).unwrap();
        let format = ClockFormat { zone: zone(3), use_24h: true, date_format: 3 };
        let shown = clock_text(at, format, Language::English);
        assert_eq!(shown, Some(("13:05".into(), "MON 14.12.2026".into())));
        let format = ClockFormat { zone: zone(-12), use_24h: false, date_format: 0 };
        assert_eq!(clock_text(at, format, Language::Russian), Some(("10:05 PM".into(), "ВС 2026/12/13".into())));
        // In its zone, with daylight saving time in the summer.
        let sydney = crate::time_zone::Zone::by_name("Australia/Sydney").unwrap();
        let format = ClockFormat { zone: sydney, use_24h: true, date_format: 3 };
        assert_eq!(clock_text(at, format, Language::English).map(|(clock, _)| clock), Some("21:05".into()));
        let winter = at - 183 * 86_400;
        assert_eq!(clock_text(winter, format, Language::English).map(|(clock, _)| clock), Some("20:05".into()));
        let format = ClockFormat { zone: zone(14), use_24h: false, date_format: 0 };
        assert_eq!(clock_text(at, format, Language::English).map(|(clock, _)| clock), Some("12:05 AM".into()));
        assert_eq!(clock_text(i64::MAX, format, Language::English), None);
    }

    #[test]
    fn scans_are_cleaned_as_cpp_does() {
        let found = vec![
            network(b"Cafe", -80, false),
            network(b" \t", -20, false),
            network(b"", -20, true),
            network(b"Home", -60, true),
            network(b"Cafe", -50, true),
            network(b"Ho\0me", -40, false),
            network(&[0xff, 0xfe, b'x'], -90, true),
        ];
        let list = scan_list(found);
        let names: Vec<&[u8]> = list.iter().map(|network| network.ssid.as_slice()).collect();
        assert_eq!(names, [b"Ho".as_slice(), b"Cafe", b"Home", &[0xff, 0xfe, b'x']]);
        assert!(list[1].secured, "the strongest Cafe is kept with its security");

        let many: Vec<ScannedNetwork> =
            (0..40).map(|index| network(format!("n{index}").as_bytes(), -(index as i8), false)).collect();
        let list = scan_list(many);
        assert_eq!(list.len(), MAX_SCANNED);
        assert_eq!(list[0].ssid, b"n0");
        let long = scan_list(vec![network(&[b'a'; 40], -50, false)]);
        assert_eq!(long[0].ssid.len(), MAX_SSID_BYTES);
    }

    #[test]
    fn new_types_keep_passwords_out_of_debug() {
        assert_eq!(format!("{:?}", Secret(b"zebra42".to_vec())), "Secret(..)");
        let mut view = keyboard(Text::EnterPassword, Language::English, b"zebra42", true);
        view.append_char(b'!');
        let phase = Phase::Password { ssid: b"Home".to_vec(), entry: PasswordEntry(view) };
        assert!(!format!("{phase:?}").contains("zebra"));
        let phase = Phase::SavePrompt {
            ssid: b"Home".to_vec(),
            password: Secret(b"zebra42".to_vec()),
            yes: true,
            ip: "10.0.0.2".into(),
            running: true,
        };
        assert!(!format!("{phase:#?}").contains("zebra"));
        assert_eq!(format!("{:?}", NetRequest::Scan), "Scan");
        let shown = format!("{:?}", NetEvent::ScanDone(vec![network(&[b'A', 0xff], -50, true)]));
        assert!(shown.contains("A\u{fffd}"), "{shown}");
    }
}
