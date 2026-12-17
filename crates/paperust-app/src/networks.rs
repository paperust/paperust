//! The saved Wi-Fi networks screen (the saved-network part of `NetworkState` in C++): the
//! list with "Add", the actions on a network, the name and the password typed on the
//! on-screen keyboard, and the question before forgetting one.
//!
//! The X4 Pro has three buttons, so the buttons differ from C++: Up and Down move through a
//! list or step through the keys (held, they move a whole row of keys), Power chooses or
//! presses the key; Left, Right and Confirm do what they do in C++ on boards that have them.
//! Moving a network up or down is in its actions instead of on Left and Right. "Connect" comes
//! with the radio.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::{Dialog, KeyboardHit, KeyboardState, KeyboardView, ListState, Row, RowSource, Theme};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{self, Drawn, Event, Kind, Transition};
use crate::strings::{Language, Text, shown_text};
use crate::wifi::{Credential, MAX_NETWORKS, MAX_SSID_BYTES, WifiStore};

/// Rows of the actions of a network, after "Back".
const ACTION_EDIT: usize = 1;
const ACTION_UP: usize = 2;
const ACTION_DOWN: usize = 3;
const ACTION_FORGET: usize = 4;
const ACTION_ROWS: usize = 5;

#[derive(Debug)]
enum Screen {
    /// "Back", the networks, "Add".
    Saved(ListState),
    Actions {
        ssid: Vec<u8>,
        list: ListState,
    },
    /// The name being typed; `original` is the network edited, empty when adding.
    Name {
        original: Vec<u8>,
        view: Box<KeyboardView>,
    },
    Password {
        original: Vec<u8>,
        ssid: Vec<u8>,
        view: Box<KeyboardView>,
    },
    /// `yes` is the marked answer.
    Forget {
        ssid: Vec<u8>,
        yes: bool,
    },
}

/// The question before forgetting the network `ssid`.
fn forget_question<'a>(ssid: &'a str, title: &'a str, language: Language) -> Dialog<'a> {
    Dialog { title, message: ssid, yes: Text::Yes.get(language), no: Text::No.get(language) }
}

/// The rows of the saved networks: "Back", the networks by name, "Add".
struct SavedRows<'a> {
    back: &'a str,
    saved: &'a [Credential],
    add: &'a str,
}

impl RowSource for SavedRows<'_> {
    fn len(&self) -> usize {
        self.saved.len() + 2
    }

    fn row(&self, index: usize, row: &mut Row) {
        match index.checked_sub(1).map(|index| self.saved.get(index)) {
            None => row.label.push_str(self.back),
            Some(Some(credential)) => row.label.push_str(&shown_text(&credential.ssid)),
            Some(None) => row.label.push_str(self.add),
        }
    }
}

/// The screen and the store it changes.
#[derive(Debug)]
pub struct Networks {
    store: WifiStore,
    screen: Screen,
    /// Replaces the title after a refused change (`SAVE_FAILED`, `NETWORK_LIMIT` and the like).
    notice: Option<Text>,
}

/// The keyboard titled `title`, with `text` typed in; masked for a password.
pub(crate) fn keyboard(title: Text, language: Language, text: &[u8], password: bool) -> Box<KeyboardView> {
    let mut view = KeyboardView::default();
    view.set_title(title.get(language));
    view.password = password;
    for byte in text {
        view.append_char(*byte);
    }
    Box::new(view)
}

/// What a button or a tap did on the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyboardInput {
    Nothing,
    /// The cursor moved.
    Moved,
    /// The key under the cursor is pressed: the caller calls [`KeyboardView::confirm_key`].
    Press,
    /// The Back key of the touch screen.
    Back,
}

/// A button on the keyboard: Up and Down step through the keys (held, they move a whole row),
/// Power or Confirm presses the key; Left and Right move on boards that have them.
pub(crate) fn keyboard_button(view: &mut KeyboardView, event: InputEvent) -> KeyboardInput {
    let state = &mut view.keyboard;
    match event {
        InputEvent::Release { button: Button::Up, long: false }
        | InputEvent::Press(Button::Left)
        | InputEvent::Repeat(Button::Left) => {
            state.move_left();
            KeyboardInput::Moved
        }
        InputEvent::Release { button: Button::Down, long: false }
        | InputEvent::Press(Button::Right)
        | InputEvent::Repeat(Button::Right) => {
            state.move_right();
            KeyboardInput::Moved
        }
        InputEvent::LongPress(Button::Up) | InputEvent::Repeat(Button::Up) => {
            state.move_up();
            KeyboardInput::Moved
        }
        InputEvent::LongPress(Button::Down) | InputEvent::Repeat(Button::Down) => {
            state.move_down();
            KeyboardInput::Moved
        }
        InputEvent::Release { button: Button::Power | Button::Confirm, long: false } => KeyboardInput::Press,
        _ => KeyboardInput::Nothing,
    }
}

/// A tap at a point of the screen on the keyboard, in screen coordinates.
pub(crate) fn keyboard_tap(
    view: &mut KeyboardView,
    renderer: &Renderer,
    theme: &Theme,
    x: i32,
    y: i32,
) -> KeyboardInput {
    let (width, height) = (renderer.screen_width(), renderer.screen_height());
    let margin = theme.metrics.margin_side;
    match view.hit_test(x, y, width, height, margin) {
        KeyboardHit::Key { row, column } => {
            view.keyboard = KeyboardState { cursor_x: column, cursor_y: row };
            KeyboardInput::Press
        }
        KeyboardHit::Select => KeyboardInput::Press,
        KeyboardHit::Back => KeyboardInput::Back,
        KeyboardHit::MoveLeft => {
            view.keyboard.move_left();
            KeyboardInput::Moved
        }
        KeyboardHit::MoveRight => {
            view.keyboard.move_right();
            KeyboardInput::Moved
        }
        KeyboardHit::None => KeyboardInput::Nothing,
    }
}

/// Draws the keyboard screen.
pub(crate) fn draw_keyboard(renderer: &mut Renderer, theme: &Theme, view: &KeyboardView, language: Language) {
    let t = |text: Text| text.get(language);
    let labels = [t(Text::Back), t(Text::Select), "<", ">"];
    paperust_ui::draw_keyboard_view(renderer, theme, view, labels);
}

impl Networks {
    pub fn new(storage: std::rc::Rc<dyn paperust_hal::storage::Storage>, data_root: &std::path::Path) -> Self {
        let mut store = WifiStore::new(storage, data_root);
        store.load();
        Self { store, screen: Screen::Saved(ListState::at(1)), notice: None }
    }

    #[cfg(test)]
    pub fn store(&self) -> &WifiStore {
        &self.store
    }

    fn saved_rows(&self) -> usize {
        self.store.credentials().len() + 2
    }

    fn back_to_saved(&mut self, row: usize) {
        self.screen = Screen::Saved(ListState::at(row.min(self.saved_rows() - 1)));
    }

    fn row_of(&self, ssid: &[u8]) -> usize {
        self.store.credentials().iter().position(|credential| credential.ssid == ssid).map_or(1, |index| index + 1)
    }

    /// The Back key.
    pub fn back(&mut self, language: Language) -> Transition {
        self.notice = None;
        match std::mem::replace(&mut self.screen, Screen::Saved(ListState::at(0))) {
            Screen::Saved(_) => return Transition::Pop,
            Screen::Actions { ssid, .. } => {
                let row = self.row_of(&ssid);
                self.back_to_saved(row);
            }
            Screen::Name { original, .. } if original.is_empty() => {
                let row = self.saved_rows() - 1;
                self.back_to_saved(row);
            }
            Screen::Name { original, .. } => {
                self.screen = Screen::Actions { ssid: original, list: ListState::at(ACTION_EDIT) }
            }
            Screen::Password { original, ssid, view } => {
                // The cursor stays where it was, as C++ keeps one keyboard for both.
                let mut name = keyboard(Text::EnterSsid, language, &ssid, false);
                name.keyboard = view.keyboard;
                self.screen = Screen::Name { original, view: name };
            }
            Screen::Forget { ssid, .. } => self.screen = Screen::Actions { ssid, list: ListState::at(ACTION_FORGET) },
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    pub fn handle(&mut self, event: InputEvent, language: Language) -> Transition {
        let short = |button| event == InputEvent::Release { button, long: false };
        let choose = short(Button::Power) || short(Button::Confirm);
        match &mut self.screen {
            Screen::Saved(_) | Screen::Actions { .. } => {
                let rows = match &self.screen {
                    Screen::Saved(_) => self.saved_rows(),
                    _ => ACTION_ROWS,
                };
                let (Screen::Saved(list) | Screen::Actions { list, .. }) = &mut self.screen else {
                    return Transition::Stay;
                };
                match event {
                    InputEvent::Press(button @ (Button::Up | Button::Down))
                    | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                        if list.step(button == Button::Down, rows) {
                            Transition::Redraw(RefreshMode::Fast)
                        } else {
                            Transition::Stay
                        }
                    }
                    _ if choose => {
                        let row = list.selected;
                        self.choose(row, language)
                    }
                    _ => Transition::Stay,
                }
            }
            Screen::Name { view, .. } | Screen::Password { view, .. } => match keyboard_button(view, event) {
                KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                KeyboardInput::Press => self.press_key(language),
                KeyboardInput::Back => self.back(language),
                KeyboardInput::Nothing => Transition::Stay,
            },
            Screen::Forget { yes, .. } => match event {
                InputEvent::Press(Button::Up | Button::Left) => {
                    *yes = true;
                    Transition::Redraw(RefreshMode::Fast)
                }
                InputEvent::Press(Button::Down | Button::Right) => {
                    *yes = false;
                    Transition::Redraw(RefreshMode::Fast)
                }
                _ if choose => self.answer_forget(language),
                _ => Transition::Stay,
            },
        }
    }

    /// A tap at a point of the screen, in screen coordinates.
    pub fn tap(&mut self, renderer: &Renderer, theme: &Theme, x: i32, y: i32, language: Language) -> Transition {
        match &mut self.screen {
            Screen::Saved(list) | Screen::Actions { list, .. } => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose(row, language)
                }
                None => Transition::Stay,
            },
            Screen::Name { view, .. } | Screen::Password { view, .. } => {
                match keyboard_tap(view, renderer, theme, x, y) {
                    KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                    KeyboardInput::Press => self.press_key(language),
                    KeyboardInput::Back => self.back(language),
                    KeyboardInput::Nothing => Transition::Stay,
                }
            }
            Screen::Forget { ssid, yes } => {
                let ssid = shown_text(ssid);
                match forget_question(&ssid, Text::ForgetNetwork.get(language), language)
                    .answer_at(renderer, theme, x, y)
                {
                    Some(answer) => {
                        *yes = answer;
                        self.answer_forget(language)
                    }
                    None => Transition::Stay,
                }
            }
        }
    }

    /// Power on a row of the list or of the actions.
    fn choose(&mut self, row: usize, language: Language) -> Transition {
        self.notice = None;
        if row == 0 {
            return self.back(language);
        }
        match &self.screen {
            Screen::Saved(_) => {
                let count = self.store.credentials().len();
                if row == count + 1 {
                    if count >= MAX_NETWORKS {
                        self.notice = Some(Text::NetworkLimit);
                    } else {
                        self.screen = Screen::Name {
                            original: Vec::new(),
                            view: keyboard(Text::EnterSsid, language, b"", false),
                        };
                    }
                } else if let Some(credential) = self.store.credentials().get(row - 1) {
                    self.screen = Screen::Actions { ssid: credential.ssid.clone(), list: ListState::at(ACTION_EDIT) };
                }
            }
            Screen::Actions { ssid, .. } => {
                let ssid = ssid.clone();
                match row {
                    ACTION_EDIT => {
                        self.screen =
                            Screen::Name { view: keyboard(Text::EnterSsid, language, &ssid, false), original: ssid };
                    }
                    ACTION_UP | ACTION_DOWN => {
                        let direction = if row == ACTION_UP { -1 } else { 1 };
                        let index = self.row_of(&ssid) - 1;
                        let can_move = (direction < 0 && index > 0)
                            || (direction > 0 && index + 1 < self.store.credentials().len());
                        if can_move && !self.store.move_by(&ssid, direction) {
                            self.notice = Some(Text::SaveFailed);
                        }
                    }
                    ACTION_FORGET => self.screen = Screen::Forget { ssid, yes: false },
                    _ => return Transition::Stay,
                }
            }
            _ => return Transition::Stay,
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// The key under the cursor: a character, Backspace or Confirm (`handleEditSsid`,
    /// `handleEditPassword`).
    fn press_key(&mut self, language: Language) -> Transition {
        let screen = std::mem::replace(&mut self.screen, Screen::Saved(ListState::at(0)));
        self.screen = match screen {
            Screen::Name { original, mut view } => {
                if !view.confirm_key() {
                    Screen::Name { original, view }
                } else if view.input().is_empty() || view.input().len() > MAX_SSID_BYTES {
                    view.set_title(Text::InvalidSsid.get(language));
                    Screen::Name { original, view }
                } else if view.input() != original.as_slice() && self.store.find(view.input()).is_some() {
                    view.set_title(Text::SsidAlreadySaved.get(language));
                    Screen::Name { original, view }
                } else {
                    let ssid = view.input().to_vec();
                    let password =
                        self.store.find(&original).map(|credential| credential.password.clone()).unwrap_or_default();
                    Screen::Password { original, ssid, view: keyboard(Text::EnterPassword, language, &password, true) }
                }
            }
            Screen::Password { original, ssid, mut view } => {
                if !view.confirm_key() {
                    Screen::Password { original, ssid, view }
                } else {
                    let saved = if original.is_empty() {
                        self.store.add(&ssid, view.input())
                    } else {
                        self.store.update(&original, &ssid, view.input())
                    };
                    if saved {
                        let row = self.row_of(&ssid);
                        Screen::Saved(ListState::at(row))
                    } else {
                        view.set_title(Text::SaveFailed.get(language));
                        Screen::Password { original, ssid, view }
                    }
                }
            }
            other => other,
        };
        Transition::Redraw(RefreshMode::Fast)
    }

    fn answer_forget(&mut self, _language: Language) -> Transition {
        let Screen::Forget { ssid, yes } = &self.screen else { return Transition::Stay };
        let ssid = ssid.clone();
        if !*yes {
            self.notice = None;
            self.screen = Screen::Actions { ssid, list: ListState::at(ACTION_FORGET) };
            return Transition::Redraw(RefreshMode::Fast);
        }
        let row = self.row_of(&ssid);
        if self.store.remove(&ssid) {
            // On the network that took its place, or the last one (`handleForgetPrompt`).
            let row = row.min(self.store.credentials().len().max(1));
            self.back_to_saved(row);
        } else {
            self.notice = Some(Text::SaveFailed);
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// The selected row of a list, for tests.
    #[cfg(test)]
    pub fn selected(&self) -> Option<usize> {
        match &self.screen {
            Screen::Saved(list) | Screen::Actions { list, .. } => Some(list.selected),
            _ => None,
        }
    }

    pub fn draw(&mut self, renderer: &mut Renderer, theme: &Theme, language: Language) {
        let t = |text: Text| text.get(language);
        let notice = self.notice.map(t);
        match &mut self.screen {
            Screen::Saved(list) => {
                let rows = SavedRows { back: t(Text::Back), saved: self.store.credentials(), add: t(Text::AddNetwork) };
                list.draw(renderer, theme, notice.unwrap_or(t(Text::WifiNetworks)), &rows, "", t(Text::HintOpen));
            }
            Screen::Actions { ssid, list } => {
                let rows = [Text::Back, Text::EditNetwork, Text::MoveUp, Text::MoveDown, Text::ForgetNetwork].map(t);
                let title = shown_text(ssid);
                list.draw(renderer, theme, notice.unwrap_or(&title), &rows, "", t(Text::HintOpen));
            }
            Screen::Name { view, .. } | Screen::Password { view, .. } => draw_keyboard(renderer, theme, view, language),
            Screen::Forget { ssid, yes } => {
                renderer.clear_screen(paperust_platform::Color::White);
                let title = notice.unwrap_or(t(Text::ForgetNetwork));
                forget_question(&shown_text(ssid), title, language).draw(renderer, theme, *yes);
            }
        }
    }
}

impl screens::Screen for Networks {
    fn kind(&self) -> Kind {
        Kind::Page
    }

    fn event(&mut self, event: Event, renderer: &Renderer, ctx: &mut Ctx) -> Transition {
        let language = ctx.shown_settings().language();
        match event {
            Event::Button(event) => self.handle(event, language),
            Event::Back => self.back(language),
            Event::Tap { x, y } => self.tap(renderer, &ctx.theme, x, y, language),
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        Networks::draw(self, renderer, &ctx.theme, ctx.shown_settings().language());
        Ok(Drawn::Frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    use paperust_hal::storage::StdStorage;

    fn data(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-networks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    const EN: Language = Language::English;

    fn short(networks: &mut Networks, button: Button) -> Transition {
        networks.handle(InputEvent::Press(button), EN);
        networks.handle(InputEvent::Release { button, long: false }, EN)
    }

    /// Types `text` (lower-case letters only) with Up/Down and Power, then presses Confirm.
    fn type_and_confirm(networks: &mut Networks, text: &str) {
        for byte in text.bytes() {
            let (Screen::Name { view, .. } | Screen::Password { view, .. }) = &mut networks.screen else {
                panic!("no keyboard")
            };
            // From the first letter: Down steps forward through the keys.
            view.keyboard = KeyboardState::default();
            for _ in 0..(byte - b'a') {
                short(networks, Button::Down);
            }
            short(networks, Button::Power);
        }
        // Held Up climbs to the control row; Down steps to Confirm.
        for _ in 0..3 {
            networks.handle(InputEvent::LongPress(Button::Up), EN);
        }
        short(networks, Button::Down);
        short(networks, Button::Down);
        short(networks, Button::Power);
    }

    #[test]
    fn a_name_that_is_not_utf8_reads_the_same_in_the_list_title_and_question() {
        // A cut three-byte sequence: `from_utf8_lossy` made one U+FFFD of it, the renderer two.
        let ssid = b"ab\xE2\x82".to_vec();
        let saved = [Credential { ssid: ssid.clone(), password: Vec::new() }];
        let mut row = Row::default();
        SavedRows { back: "", saved: &saved, add: "" }.row(1, &mut row);
        assert_eq!(row.label, "ab\u{FFFD}\u{FFFD}");
        assert_eq!(shown_text(&ssid), row.label, "the title of its actions and the question");
    }

    #[test]
    fn networks_are_added_edited_moved_and_forgotten() {
        let root = data("flow");
        let mut networks = Networks::new(Rc::new(StdStorage), &root);
        assert_eq!(networks.selected(), Some(1), "on Add when nothing is saved");
        short(&mut networks, Button::Power);
        type_and_confirm(&mut networks, "home");
        assert!(matches!(networks.screen, Screen::Password { .. }));
        type_and_confirm(&mut networks, "secret");
        assert_eq!(networks.selected(), Some(1));
        assert_eq!(networks.store().find(b"home").unwrap().password, b"secret");

        // A second network, then an empty name is refused and a saved one too.
        short(&mut networks, Button::Down);
        short(&mut networks, Button::Power);
        type_and_confirm(&mut networks, "");
        assert!(matches!(&networks.screen, Screen::Name { view, .. } if view.title == Text::InvalidSsid.get(EN)));
        type_and_confirm(&mut networks, "home");
        assert!(matches!(&networks.screen, Screen::Name { view, .. } if view.title == Text::SsidAlreadySaved.get(EN)));
        // Backspace through the keyboard: the control row's first key.
        let Screen::Name { view, .. } = &mut networks.screen else { panic!() };
        while !view.input().is_empty() {
            view.backspace();
        }
        type_and_confirm(&mut networks, "cafe");
        type_and_confirm(&mut networks, "");
        assert_eq!(networks.selected(), Some(2));
        assert_eq!(networks.store().credentials().len(), 2);

        // Move "cafe" up: its actions, Move up.
        short(&mut networks, Button::Power);
        assert!(matches!(networks.screen, Screen::Actions { .. }));
        short(&mut networks, Button::Down);
        short(&mut networks, Button::Power);
        assert_eq!(networks.store().credentials()[0].ssid, b"cafe");
        assert!(matches!(networks.back(EN), Transition::Redraw(RefreshMode::Fast)));
        assert_eq!(networks.selected(), Some(1), "back on the moved network");

        // Edit it: the name and the password come filled in.
        short(&mut networks, Button::Power);
        short(&mut networks, Button::Power);
        let Screen::Name { view, .. } = &networks.screen else { panic!() };
        assert_eq!(view.input(), b"cafe");
        type_and_confirm(&mut networks, "s");
        let Screen::Password { view, .. } = &networks.screen else { panic!() };
        assert!(view.input().is_empty() && view.password);
        type_and_confirm(&mut networks, "pw");
        assert_eq!(networks.store().credentials()[0].ssid, b"cafes");
        assert_eq!(networks.store().credentials()[0].password, b"pw");

        // Forget it: No keeps it, Yes forgets.
        short(&mut networks, Button::Power);
        for _ in 0..3 {
            short(&mut networks, Button::Down);
        }
        short(&mut networks, Button::Power);
        assert!(matches!(networks.screen, Screen::Forget { yes: false, .. }));
        short(&mut networks, Button::Power);
        assert!(matches!(networks.screen, Screen::Actions { .. }));
        short(&mut networks, Button::Power);
        short(&mut networks, Button::Up);
        short(&mut networks, Button::Power);
        assert!(networks.store().find(b"cafes").is_none());
        assert_eq!(networks.store().credentials().len(), 1);

        // Back from the list leaves; a fresh screen reads the file.
        assert!(matches!(networks.back(EN), Transition::Pop));
        assert_eq!(Networks::new(Rc::new(StdStorage), &root).store().credentials().len(), 1);
    }

    #[test]
    fn the_ninth_network_is_refused_and_screens_draw() {
        let root = data("limit");
        let mut store = WifiStore::new(Rc::new(StdStorage), &root);
        for index in 0..MAX_NETWORKS {
            assert!(store.add(format!("n{index}").as_bytes(), b""));
        }
        let mut networks = Networks::new(Rc::new(StdStorage), &root);
        let mut renderer = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(480, 800));
        for (id, family) in paperust_builtin_fonts::families() {
            renderer.insert_font(*id, family.clone());
        }
        networks.draw(&mut renderer, &Theme::light(), EN);
        let add = MAX_NETWORKS + 1;
        while networks.selected() != Some(add) {
            short(&mut networks, Button::Down);
        }
        short(&mut networks, Button::Power);
        assert_eq!(networks.notice, Some(Text::NetworkLimit));
        assert!(matches!(networks.screen, Screen::Saved(_)));
        networks.draw(&mut renderer, &Theme::light(), Language::Russian);

        // Touch: a key of the keyboard types it, the dialog's buttons answer.
        short(&mut networks, Button::Up);
        short(&mut networks, Button::Power);
        short(&mut networks, Button::Power);
        networks.draw(&mut renderer, &Theme::light(), EN);
        let key = KeyboardView::key_bounds(2, 3, renderer.screen_width(), Theme::light().metrics.margin_side);
        networks.tap(&renderer, &Theme::light(), key.x + 1, key.y + 1, EN);
        let Screen::Name { view, .. } = &networks.screen else { panic!() };
        assert_eq!(view.input(), b"n7n", "the name came filled in, then n");
        assert!(matches!(networks.back(EN), Transition::Redraw(RefreshMode::Fast)));
        for _ in 0..3 {
            short(&mut networks, Button::Down);
        }
        short(&mut networks, Button::Power);
        networks.draw(&mut renderer, &Theme::light(), EN);
        let [yes, _] = forget_question("n7", "", EN).buttons(&renderer, &Theme::light());
        networks.tap(&renderer, &Theme::light(), yes.x + 1, yes.y + 1, EN);
        assert!(networks.store().find(b"n7").is_none());
    }
}
