//! The file transfer screen: `NetworkState` of C++ as the app launcher enters it. The mode
//! list ("Recent" with saved networks, "Create Hotspot"), the connection under way, and the
//! web server screen with its address.
//!
//! The screen does not touch the radio: it asks the platform for a [`NetRequest`] and hears
//! back a [`NetEvent`]. The platform times a connection out (15 s in C++) with
//! [`NetEvent::Failed`] and runs the web server while [`crate::Shell::serving`] is true.

use paperust_fonts::{Style, builtin};
use paperust_gfx::{Orientation, Renderer};
use paperust_platform::{Button, Color, InputEvent, RefreshMode};

use crate::list::{ListState, MARGIN, Row};
use crate::screens::draw_message;
use crate::strings::{Language, Text};
use crate::wifi::WifiStore;

/// Name of the hotspot the reader creates (`AP_SSID` in C++).
pub const HOTSPOT_SSID: &str = "Paperust";

/// What the shell asks of the radio. A newer request replaces one the platform has not taken
/// yet: it is the state the radio should be in.
#[derive(Clone, PartialEq, Eq)]
pub enum NetRequest {
    /// Join a network, leaving any other mode of the radio.
    Connect { ssid: Vec<u8>, password: Vec<u8> },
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
            NetRequest::StartHotspot => f.write_str("StartHotspot"),
            NetRequest::Stop => f.write_str("Stop"),
        }
    }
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
}

/// What the screen wants after an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Redraw(RefreshMode),
    /// Back to the app list; the shell stops the radio.
    Leave,
}

/// A row of the mode list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Back,
    /// Try the saved networks in their order (`tryAutoConnect`).
    Saved,
    Hotspot,
}

#[derive(Debug)]
struct Serving {
    /// The network joined, or the hotspot's name.
    network: String,
    ip: String,
    hotspot: bool,
    /// False after the link was lost ("Server stopped").
    running: bool,
}

#[derive(Debug)]
enum Phase {
    Modes(ListState),
    /// Joining the saved network `index`.
    Connecting {
        index: usize,
        ssid: Vec<u8>,
    },
    StartingHotspot,
    HotspotFailed,
    Serving(Serving),
}

/// The screen and the saved networks it tries.
#[derive(Debug)]
pub struct Transfer {
    store: WifiStore,
    phase: Phase,
    /// For the shell to pass on to the platform.
    request: Option<NetRequest>,
}

impl Transfer {
    /// The mode list on its first choice, as `enter` from the launcher.
    pub fn new(data_root: &std::path::Path) -> Self {
        let mut store = WifiStore::new(data_root);
        store.load();
        Self { store, phase: Phase::Modes(ListState::at(1)), request: None }
    }

    /// The request made by the last call, if any.
    pub fn take_request(&mut self) -> Option<NetRequest> {
        self.request.take()
    }

    /// The web server should run: its screen is up and so is the link.
    pub fn serving(&self) -> bool {
        matches!(self.phase, Phase::Serving(Serving { running: true, .. }))
    }

    fn modes(&self) -> Vec<Mode> {
        let mut modes = vec![Mode::Back];
        if !self.store.credentials().is_empty() {
            modes.push(Mode::Saved);
        }
        modes.push(Mode::Hotspot);
        modes
    }

    /// Back to the mode list on `mode`, with the radio off.
    fn back_to_modes(&mut self, mode: Mode) -> Outcome {
        let row = self.modes().iter().position(|candidate| *candidate == mode).unwrap_or(0);
        self.phase = Phase::Modes(ListState::at(row));
        self.request = Some(NetRequest::Stop);
        Outcome::Redraw(RefreshMode::Half)
    }

    /// Asks to join the saved network `index` (`connectToNetwork`).
    fn connect(&mut self, index: usize) -> Outcome {
        let Some(credential) = self.store.credentials().get(index) else { return Outcome::Nothing };
        self.request =
            Some(NetRequest::Connect { ssid: credential.ssid.clone(), password: credential.password.clone() });
        self.phase = Phase::Connecting { index, ssid: credential.ssid.clone() };
        Outcome::Redraw(RefreshMode::Half)
    }

    fn choose(&mut self, row: usize) -> Outcome {
        match self.modes().get(row) {
            Some(Mode::Back) => Outcome::Leave,
            Some(Mode::Saved) => self.connect(0),
            Some(Mode::Hotspot) => {
                self.request = Some(NetRequest::StartHotspot);
                self.phase = Phase::StartingHotspot;
                Outcome::Redraw(RefreshMode::Half)
            }
            None => Outcome::Nothing,
        }
    }

    /// A button event other than Back and holding Power.
    pub fn handle(&mut self, event: InputEvent) -> Outcome {
        let short_power = event == InputEvent::Release { button: Button::Power, long: false }
            || event == InputEvent::Release { button: Button::Confirm, long: false };
        let count = self.modes().len();
        match &mut self.phase {
            Phase::Modes(list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, count) {
                        Outcome::Redraw(RefreshMode::Fast)
                    } else {
                        Outcome::Nothing
                    }
                }
                _ if short_power => {
                    let row = list.selected;
                    self.choose(row)
                }
                _ => Outcome::Nothing,
            },
            // Without a Back key on some boards, Power does what Back does here.
            _ if short_power => self.back(),
            _ => Outcome::Nothing,
        }
    }

    /// The Back key: cancel, or leave (`handleModeSelect`, `handleConnecting`,
    /// `handleServerRunning`).
    pub fn back(&mut self) -> Outcome {
        match self.phase {
            Phase::Modes(_) | Phase::Serving(_) => Outcome::Leave,
            Phase::Connecting { .. } => self.back_to_modes(Mode::Saved),
            Phase::StartingHotspot | Phase::HotspotFailed => self.back_to_modes(Mode::Hotspot),
        }
    }

    /// A tap at a height of the screen: a row of the mode list.
    pub fn tap(&mut self, y: i32) -> Outcome {
        let Phase::Modes(list) = &mut self.phase else { return Outcome::Nothing };
        match list.row_at(y) {
            Some(row) => {
                list.selected = row;
                self.choose(row)
            }
            None => Outcome::Nothing,
        }
    }

    /// News from the radio (`updateConnection`, `startHotspot`, the link check of `update`).
    /// Events that do not fit the screen, such as a late answer to a cancelled request, are
    /// ignored.
    pub fn event(&mut self, event: NetEvent) -> Outcome {
        match (&mut self.phase, event) {
            (Phase::Connecting { ssid, .. }, NetEvent::Connected { ip }) => {
                // The network that answered is tried first next time.
                let ssid = std::mem::take(ssid);
                self.store.promote(&ssid);
                let network = String::from_utf8_lossy(&ssid).into_owned();
                self.phase = Phase::Serving(Serving { network, ip, hotspot: false, running: true });
                Outcome::Redraw(RefreshMode::Half)
            }
            (Phase::Connecting { index, .. }, NetEvent::Failed | NetEvent::HotspotFailed | NetEvent::Lost) => {
                let next = *index + 1;
                if next < self.store.credentials().len() {
                    self.connect(next)
                } else {
                    // Every saved network failed: the modes again, as C++.
                    self.back_to_modes(Mode::Saved)
                }
            }
            (Phase::StartingHotspot, NetEvent::HotspotStarted { ssid, ip }) => {
                self.phase = Phase::Serving(Serving { network: ssid, ip, hotspot: true, running: true });
                Outcome::Redraw(RefreshMode::Half)
            }
            (Phase::StartingHotspot, NetEvent::HotspotFailed | NetEvent::Failed | NetEvent::Lost) => {
                self.phase = Phase::HotspotFailed;
                Outcome::Redraw(RefreshMode::Half)
            }
            (Phase::Serving(serving), NetEvent::Lost) if serving.running => {
                serving.running = false;
                Outcome::Redraw(RefreshMode::Half)
            }
            // The link is back: C++ starts the server again.
            (Phase::Serving(serving), NetEvent::Connected { ip }) if !serving.running && !serving.hotspot => {
                serving.ip = ip;
                serving.running = true;
                Outcome::Redraw(RefreshMode::Half)
            }
            (Phase::Serving(serving), NetEvent::HotspotStarted { ip, .. }) if !serving.running && serving.hotspot => {
                serving.ip = ip;
                serving.running = true;
                Outcome::Redraw(RefreshMode::Half)
            }
            _ => Outcome::Nothing,
        }
    }

    pub fn draw(&mut self, renderer: &mut Renderer, language: Language) {
        let t = |text: Text| text.get(language);
        let modes = self.modes();
        match &mut self.phase {
            Phase::Modes(list) => {
                let rows: Vec<Row> = modes
                    .iter()
                    .map(|mode| {
                        Row::new(t(match mode {
                            Mode::Back => Text::Back,
                            Mode::Saved => Text::RecentNetwork,
                            Mode::Hotspot => Text::CreateHotspot,
                        }))
                    })
                    .collect();
                list.draw(renderer, t(Text::NetworkMode), &rows, "", t(Text::HintOpen));
            }
            Phase::Connecting { ssid, .. } => {
                draw_message(renderer, t(Text::Connecting), &String::from_utf8_lossy(ssid))
            }
            Phase::StartingHotspot => draw_message(renderer, t(Text::Connecting), HOTSPOT_SSID),
            Phase::HotspotFailed => draw_message(renderer, t(Text::HotspotFailed), t(Text::HintReturn)),
            Phase::Serving(serving) => draw_server(renderer, language, serving),
        }
    }
}

/// The web server screen (`render` of `WebServerView`, without the QR code): the address and
/// the network, the hotspot's name first since the phone must join it before opening the
/// address.
fn draw_server(renderer: &mut Renderer, language: Language, serving: &Serving) {
    let t = |text: Text| text.get(language);
    renderer.set_orientation(Orientation::Portrait);
    renderer.clear_screen(Color::White);
    let (width, height) = (renderer.screen_width(), renderer.screen_height());
    let mut y = MARGIN;
    renderer.draw_text(builtin::UI, MARGIN, y, t(Text::WebServer), true, Style::Bold);
    y += renderer.line_height(builtin::UI) + 4;
    renderer.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, Color::Black);

    // A line centred, in the large font if it fits.
    let centred = |renderer: &mut Renderer, y: i32, text: &str, large: bool| -> i32 {
        let font = if large && renderer.text_width(builtin::READER_LARGE, text, Style::Bold) <= width - 2 * MARGIN {
            builtin::READER_LARGE
        } else {
            builtin::UI
        };
        let style = if font == builtin::READER_LARGE { Style::Bold } else { Style::Regular };
        let x = ((width - renderer.text_width(font, text, style)) / 2).max(MARGIN);
        renderer.draw_text(font, x, y, text, true, style);
        y + renderer.line_height(font) + 16
    };
    let y = height / 3;
    if serving.running {
        let url = format!("http://{}/", serving.ip);
        if serving.hotspot {
            let y = centred(renderer, y, &serving.network, false);
            centred(renderer, y, &url, true);
        } else {
            let y = centred(renderer, y, &url, true);
            centred(renderer, y, &serving.network, false);
        }
    } else {
        centred(renderer, y, t(Text::ServerStopped), true);
    }
    let footer_y = height - renderer.line_height(builtin::SMALL) - MARGIN;
    renderer.draw_text(builtin::SMALL, MARGIN, footer_y, t(Text::HintStopServer), true, Style::Regular);
}
