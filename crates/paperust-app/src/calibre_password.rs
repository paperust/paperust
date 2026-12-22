//! The password Calibre asks of wireless devices, and its screen in the settings: set,
//! changed or cleared on the on-screen keyboard of the networks screen.
//!
//! It is kept apart from `settings.txt`, as the Wi-Fi passwords are, in `calibre.txt` of the
//! data folder, in base64:
//!
//! ```text
//! # Paperust Calibre password. Base64 hides it from a glance; it is not encryption.
//! version=1
//! password=c2VjcmV0
//! ```
//!
//! No file is no password. The file is hostile like anything on a card: one that is too long,
//! of another version or damaged counts as no password and is left for a new one to replace.
//! The password never goes to the log, and its Debug output hides it.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_hal::storage::{Storage, backup_path};
use paperust_platform::{Button, InputEvent};
use paperust_ui::{KeyboardView, ListState, Theme};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::networks::{KeyboardInput, draw_keyboard, keyboard, keyboard_button, keyboard_tap};
use crate::screens::{self, Drawn, Event, Kind, Transition};
use crate::strings::{Language, Text};
use crate::wifi::{base64_decode, base64_encode};

/// The file in the data folder.
pub const FILE: &str = "calibre.txt";
/// Longest password, in bytes: the password buffer of the Calibre client.
pub const MAX_PASSWORD_BYTES: usize = 64;
const MAX_FILE_BYTES: u64 = 1024;
const HEADER: &str = "# Paperust Calibre password. Base64 hides it from a glance; it is not encryption.\n";
const VERSION: &str = "1";

/// The Calibre password; empty for none.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CalibrePassword(Vec<u8>);

impl std::fmt::Debug for CalibrePassword {
    // The password stays out of logs and panic messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "CalibrePassword(none)" } else { "CalibrePassword(..)" })
    }
}

fn valid(password: &[u8]) -> bool {
    password.len() <= MAX_PASSWORD_BYTES && !password.contains(&0)
}

impl CalibrePassword {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn is_set(&self) -> bool {
        !self.0.is_empty()
    }

    /// The password of the data folder `data_root`, from the file or, when it is missing or
    /// damaged, its backup; none when neither reads.
    pub fn load(storage: &dyn Storage, data_root: &Path) -> Self {
        let path = data_root.join(FILE);
        read(storage, &path).or_else(|| read(storage, &backup_path(&path))).map(Self).unwrap_or_default()
    }

    /// Keeps `password` in the data folder, or removes the file for an empty one.
    pub fn save(storage: &dyn Storage, data_root: &Path, password: &[u8]) -> io::Result<Self> {
        if !valid(password) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = data_root.join(FILE);
        if password.is_empty() {
            storage.remove_durable(&path)?;
            return Ok(Self::default());
        }
        storage.write_durable(
            &path,
            format!("{HEADER}version={VERSION}\npassword={}\n", base64_encode(password)).as_bytes(),
        )?;
        Ok(Self(password.to_vec()))
    }
}

/// The password of a `calibre.txt`; `None` unless it is version 1 with one valid password.
fn parse(text: &str) -> Option<Vec<u8>> {
    // An editor on a PC may add a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut version = None;
    let mut password = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        match line.split_once('=') {
            Some(("version", value)) if version.is_none() => version = Some(value),
            Some(("password", value)) if password.is_none() => password = Some(base64_decode(value)?),
            _ => return None,
        }
    }
    password.filter(|password| version == Some(VERSION) && valid(password))
}

fn read(storage: &dyn Storage, path: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    storage.open(path).ok()?.take(MAX_FILE_BYTES + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    parse(std::str::from_utf8(&data).ok()?)
}

/// Rows of the screen: Back, Set (or Change), and Clear while a password is set.
const ROW_SET: usize = 1;
const ROW_CLEAR: usize = 2;

enum Screen {
    Menu(ListState),
    Keyboard(Box<KeyboardView>),
}

/// The Calibre password screen of the settings.
pub struct PasswordScreen {
    storage: Arc<dyn Storage>,
    data_root: PathBuf,
    password: CalibrePassword,
    screen: Screen,
    /// Replaces the title after a refused change.
    notice: Option<Text>,
}

impl std::fmt::Debug for PasswordScreen {
    // The keyboard holds the password being typed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordScreen").field("password", &self.password).finish_non_exhaustive()
    }
}

impl PasswordScreen {
    pub fn new(storage: Arc<dyn Storage>, data_root: &Path) -> Self {
        let password = CalibrePassword::load(&*storage, data_root);
        Self {
            storage,
            data_root: data_root.to_path_buf(),
            password,
            screen: Screen::Menu(ListState::at(ROW_SET)),
            notice: None,
        }
    }

    /// The password as last saved.
    pub fn password(&self) -> &CalibrePassword {
        &self.password
    }

    /// The keyboard while the password is typed, for tests.
    #[cfg(test)]
    pub fn keyboard(&mut self) -> Option<&mut KeyboardView> {
        match &mut self.screen {
            Screen::Keyboard(view) => Some(view),
            Screen::Menu(_) => None,
        }
    }

    fn rows(&self) -> usize {
        if self.password.is_set() { ROW_CLEAR + 1 } else { ROW_SET + 1 }
    }

    /// The Back key.
    pub fn back(&mut self) -> Transition {
        self.notice = None;
        match self.screen {
            Screen::Menu(_) => Transition::Pop,
            Screen::Keyboard(_) => {
                self.screen = Screen::Menu(ListState::at(ROW_SET));
                Transition::Redraw(RefreshMode::Fast)
            }
        }
    }

    pub fn handle(&mut self, event: InputEvent, language: Language) -> Transition {
        let rows = self.rows();
        match &mut self.screen {
            Screen::Menu(list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, rows) {
                        Transition::Redraw(RefreshMode::Fast)
                    } else {
                        Transition::Stay
                    }
                }
                InputEvent::Release { button: Button::Power | Button::Confirm, long: false } => {
                    let row = list.selected;
                    self.choose(row, language)
                }
                _ => Transition::Stay,
            },
            Screen::Keyboard(view) => match keyboard_button(view, event) {
                KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                KeyboardInput::Press => self.press_key(language),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Transition::Stay,
            },
        }
    }

    /// A tap at a point of the screen, in screen coordinates.
    pub fn tap(&mut self, frame: &View, theme: &Theme, x: i32, y: i32, language: Language) -> Transition {
        match &mut self.screen {
            Screen::Menu(list) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose(row, language)
                }
                None => Transition::Stay,
            },
            Screen::Keyboard(view) => match keyboard_tap(view, frame, theme, x, y) {
                KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                KeyboardInput::Press => self.press_key(language),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Transition::Stay,
            },
        }
    }

    fn choose(&mut self, row: usize, language: Language) -> Transition {
        self.notice = None;
        match row {
            0 => return self.back(),
            ROW_SET => {
                let title = Text::CalibrePassword;
                self.screen = Screen::Keyboard(keyboard(title, language, self.password.as_bytes(), true));
            }
            ROW_CLEAR if self.password.is_set() => match CalibrePassword::save(&*self.storage, &self.data_root, b"") {
                Ok(password) => {
                    self.password = password;
                    self.screen = Screen::Menu(ListState::at(ROW_SET));
                }
                Err(_) => self.notice = Some(Text::SaveFailed),
            },
            _ => return Transition::Stay,
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// The key under the cursor: a character, Backspace or Confirm, which keeps the password.
    fn press_key(&mut self, language: Language) -> Transition {
        let Screen::Keyboard(view) = &mut self.screen else { return Transition::Stay };
        if !view.confirm_key() {
            return Transition::Redraw(RefreshMode::Fast);
        }
        // The keyboard holds no more than MAX_PASSWORD_BYTES; saving refuses more all the same.
        match CalibrePassword::save(&*self.storage, &self.data_root, view.input()) {
            Ok(password) => {
                self.password = password;
                self.screen = Screen::Menu(ListState::at(0));
            }
            Err(_) => view.set_title(Text::SaveFailed.get(language)),
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    pub fn draw(&mut self, canvas: &mut Canvas, theme: &Theme, language: Language) {
        let t = |text: Text| text.get(language);
        let set = self.password.is_set();
        match &mut self.screen {
            Screen::Menu(list) => {
                let rows = [
                    t(Text::Back),
                    t(if set { Text::ChangePassword } else { Text::SetPassword }),
                    t(Text::ClearPassword),
                ];
                let rows = &rows[..if set { 3 } else { 2 }];
                let title = self.notice.map_or(t(Text::CalibrePassword), t);
                list.draw(canvas, theme, title, &rows, "", t(Text::HintOpen));
            }
            Screen::Keyboard(view) => draw_keyboard(canvas, theme, view, language),
        }
    }
}

impl screens::Screen for PasswordScreen {
    fn kind(&self) -> Kind {
        Kind::Page
    }

    fn name(&self) -> &'static str {
        "calibre password"
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        let language = ctx.shown_settings().language();
        let transition = match event {
            Event::Button(event) => self.handle(event, language),
            Event::Back => self.back(),
            Event::Tap { x, y } => self.tap(view, &ctx.theme, x, y, language),
            _ => return Transition::Stay,
        };
        // Every change of the password passes here, so the platform never misses one.
        ctx.calibre_password = self.password().clone();
        transition
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        PasswordScreen::draw(self, canvas, &ctx.theme, ctx.shown_settings().language());
        Ok(Drawn::Frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use paperust_hal::storage::StdStorage;

    const EN: Language = Language::English;

    fn data(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-calibre-password-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn short(screen: &mut PasswordScreen, button: Button) -> Transition {
        screen.handle(InputEvent::Press(button), EN);
        screen.handle(InputEvent::Release { button, long: false }, EN)
    }

    #[test]
    fn the_password_round_trips_and_clears() {
        let root = data("round");
        assert!(!CalibrePassword::load(&StdStorage, &root).is_set(), "no file, no password");
        let password = b"p\xc3\xa4ss word=#";
        assert_eq!(CalibrePassword::save(&StdStorage, &root, password).unwrap().as_bytes(), password);
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), password);
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        assert!(text.starts_with(HEADER) && text.contains("version=1\n"), "{text}");
        assert!(!text.contains("ss word"), "masked: {text}");
        assert!(!root.join("calibre.txt.tmp").exists());
        // Replaced, then cleared: no file.
        CalibrePassword::save(&StdStorage, &root, b"other").unwrap();
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"other");
        assert!(!CalibrePassword::save(&StdStorage, &root, b"").unwrap().is_set());
        assert!(!root.join(FILE).exists());
        assert!(CalibrePassword::save(&StdStorage, &root, &[b'x'; MAX_PASSWORD_BYTES + 1]).is_err());
        assert!(CalibrePassword::save(&StdStorage, &root, b"a\0b").is_err());
        assert!(CalibrePassword::save(&StdStorage, &root, &[b'x'; MAX_PASSWORD_BYTES]).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_save_keeps_the_old_password() {
        let root = data("failed");
        CalibrePassword::save(&StdStorage, &root, b"old").unwrap();
        // The temporary file cannot be made: nothing changes.
        std::fs::create_dir_all(root.join("calibre.txt.tmp")).unwrap();
        assert!(CalibrePassword::save(&StdStorage, &root, b"new").is_err());
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"old");
        // Nor does the screen say otherwise.
        let mut screen = PasswordScreen::new(Arc::new(StdStorage), &root);
        short(&mut screen, Button::Power);
        screen.keyboard().unwrap().append_char(b'x');
        type_confirm(&mut screen);
        let Screen::Keyboard(view) = &screen.screen else { panic!("refused, still typing") };
        assert_eq!(view.title, Text::SaveFailed.get(EN));
        assert_eq!(screen.password().as_bytes(), b"old");
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"old");
        std::fs::remove_dir_all(root.join("calibre.txt.tmp")).unwrap();
        // Cut short after the old file went to the backup: the backup is read; clearing
        // removes both.
        std::fs::rename(root.join(FILE), root.join("calibre.txt.bak")).unwrap();
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"old");
        CalibrePassword::save(&StdStorage, &root, b"").unwrap();
        assert!(!CalibrePassword::load(&StdStorage, &root).is_set());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_hostile_file_is_no_password() {
        let good = format!("version=1\npassword={}\n", base64_encode(b"secret"));
        assert_eq!(parse(&good), Some(b"secret".to_vec()));
        assert_eq!(parse(&format!("\u{feff}{HEADER}{good}")), Some(b"secret".to_vec()));
        let long = base64_encode(&[b'x'; MAX_PASSWORD_BYTES + 1]);
        for bad in [
            "password=c2VjcmV0\n".to_string(),
            "version=2\npassword=c2VjcmV0\n".to_string(),
            "version=1\npassword=c2VjcmV0\npassword=c2VjcmV0\n".to_string(),
            "version=1\npassword=c2Vj*mV0\n".to_string(),
            "version=1\npassword=c2VjcmV0\nother=1\n".to_string(),
            format!("version=1\npassword={}\n", base64_encode(b"a\0b")),
            format!("version=1\npassword={long}\n"),
            "version=1\n".to_string(),
        ] {
            assert_eq!(parse(&bad), None, "{bad:?}");
        }
        let root = data("hostile");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE), [0xffu8, 0xfe, 0x00]).unwrap();
        assert!(!CalibrePassword::load(&StdStorage, &root).is_set());
        std::fs::write(root.join(FILE), format!("{good}{}", "#".repeat(MAX_FILE_BYTES as usize))).unwrap();
        assert!(!CalibrePassword::load(&StdStorage, &root).is_set(), "too long to read");
        // A new password replaces the damaged file.
        CalibrePassword::save(&StdStorage, &root, b"new").unwrap();
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"new");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_password_stays_out_of_debug() {
        let root = data("debug");
        let saved = CalibrePassword::save(&StdStorage, &root, b"zebra42").unwrap();
        let mut screen = PasswordScreen::new(Arc::new(StdStorage), &root);
        short(&mut screen, Button::Power);
        let shown = format!("{saved:?} {saved:#?} {screen:?} {screen:#?}");
        assert!(!shown.contains("zebra42"), "{shown}");
        assert!(matches!(screen.screen, Screen::Keyboard(_)), "the keyboard holds it, out of sight");
        assert_eq!(format!("{:?}", CalibrePassword::default()), "CalibrePassword(none)");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_screen_sets_changes_and_clears() {
        let root = data("screen");
        let mut screen = PasswordScreen::new(Arc::new(StdStorage), &root);
        assert_eq!(screen.rows(), 2, "Back and Set");
        // Set: the keyboard, masked; a letter, then Confirm.
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        assert!(view.password && view.input().is_empty());
        view.append_char(b'k');
        type_confirm(&mut screen);
        assert_eq!(screen.password().as_bytes(), b"k");
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"k");
        assert!(matches!(&screen.screen, Screen::Menu(list) if list.selected == 0));
        // Change: the password comes filled in; Back leaves it as it was.
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        assert_eq!(view.input(), b"k");
        view.append_char(b'x');
        assert!(matches!(screen.back(), Transition::Redraw(RefreshMode::Fast)));
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes(), b"k", "unchanged");
        // The keyboard takes no more than the longest password.
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        for _ in 0..2 * MAX_PASSWORD_BYTES {
            view.append_char(b'x');
        }
        type_confirm(&mut screen);
        assert_eq!(CalibrePassword::load(&StdStorage, &root).as_bytes().len(), MAX_PASSWORD_BYTES);
        // Clear.
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Power);
        assert!(!screen.password().is_set());
        assert!(!root.join(FILE).exists());
        assert!(matches!(screen.back(), Transition::Pop));
    }

    /// Presses Confirm of the keyboard: held Up climbs to the control row, Down steps to it.
    fn type_confirm(screen: &mut PasswordScreen) {
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        view.keyboard = paperust_ui::KeyboardState::default();
        for _ in 0..3 {
            screen.handle(InputEvent::LongPress(Button::Up), EN);
        }
        short(screen, Button::Down);
        short(screen, Button::Down);
        short(screen, Button::Power);
    }
}
