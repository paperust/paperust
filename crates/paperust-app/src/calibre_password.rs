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

use paperust_gfx::Renderer;
use paperust_platform::{Button, InputEvent};
use paperust_ui::KeyboardView;

use crate::list::{ListState, Row};
use crate::networks::{KeyboardInput, Outcome, draw_keyboard, keyboard, keyboard_button, keyboard_tap};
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
    pub fn load(data_root: &Path) -> Self {
        let path = data_root.join(FILE);
        read(&path).or_else(|| read(&path.with_extension("txt.bak"))).map(Self).unwrap_or_default()
    }

    /// Keeps `password` in the data folder, or removes the file for an empty one.
    pub fn save(data_root: &Path, password: &[u8]) -> io::Result<Self> {
        if !valid(password) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = data_root.join(FILE);
        if password.is_empty() {
            // The backup first, so that it cannot bring the password back.
            let remove = |path: &Path| match std::fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
            remove(&path.with_extension("txt.bak"))?;
            remove(&path)?;
            return Ok(Self::default());
        }
        std::fs::create_dir_all(data_root)?;
        replace(&path, &format!("{HEADER}version={VERSION}\npassword={}\n", base64_encode(password)))?;
        Ok(Self(password.to_vec()))
    }
}

/// Puts `text` in place of the file at `path` as `wifi.rs` saves: a temporary file, the old
/// file to `.bak`, the new one in place, then the backup goes. A failure leaves the old file
/// (or its backup, which loading falls back to) as it was.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let temporary = path.with_extension("txt.tmp");
    let backup = path.with_extension("txt.bak");
    let written = std::fs::File::create(&temporary).and_then(|mut file| {
        io::Write::write_all(&mut file, text.as_bytes())?;
        file.sync_all()
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    // FAT cannot rename over an existing file: the old one steps aside first.
    let had_file = path.exists();
    if had_file {
        let _ = std::fs::remove_file(&backup);
        if let Err(error) = std::fs::rename(path, &backup) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
    }
    if let Err(error) = std::fs::rename(&temporary, path) {
        if had_file {
            let _ = std::fs::rename(&backup, path);
        }
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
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

fn read(path: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_FILE_BYTES + 1).read_to_end(&mut data).ok()?;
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
    pub fn new(data_root: &Path) -> Self {
        let password = CalibrePassword::load(data_root);
        Self {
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
    pub fn back(&mut self) -> Outcome {
        self.notice = None;
        match self.screen {
            Screen::Menu(_) => Outcome::Leave,
            Screen::Keyboard(_) => {
                self.screen = Screen::Menu(ListState::at(ROW_SET));
                Outcome::Redraw
            }
        }
    }

    pub fn handle(&mut self, event: InputEvent, language: Language) -> Outcome {
        let rows = self.rows();
        match &mut self.screen {
            Screen::Menu(list) => match event {
                InputEvent::Press(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)) => {
                    if list.step(button == Button::Down, rows) { Outcome::Redraw } else { Outcome::Nothing }
                }
                InputEvent::Release { button: Button::Power | Button::Confirm, long: false } => {
                    let row = list.selected;
                    self.choose(row, language)
                }
                _ => Outcome::Nothing,
            },
            Screen::Keyboard(view) => match keyboard_button(view, event) {
                KeyboardInput::Moved => Outcome::Redraw,
                KeyboardInput::Press => self.press_key(language),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Outcome::Nothing,
            },
        }
    }

    /// A tap at a point of the screen, in screen coordinates.
    pub fn tap(&mut self, renderer: &Renderer, x: i32, y: i32, language: Language) -> Outcome {
        match &mut self.screen {
            Screen::Menu(list) => match list.row_at(y) {
                Some(row) => {
                    list.selected = row;
                    self.choose(row, language)
                }
                None => Outcome::Nothing,
            },
            Screen::Keyboard(view) => match keyboard_tap(view, renderer, x, y) {
                KeyboardInput::Moved => Outcome::Redraw,
                KeyboardInput::Press => self.press_key(language),
                KeyboardInput::Back => self.back(),
                KeyboardInput::Nothing => Outcome::Nothing,
            },
        }
    }

    fn choose(&mut self, row: usize, language: Language) -> Outcome {
        self.notice = None;
        match row {
            0 => return self.back(),
            ROW_SET => {
                let title = Text::CalibrePassword;
                self.screen = Screen::Keyboard(keyboard(title, language, self.password.as_bytes(), true));
            }
            ROW_CLEAR if self.password.is_set() => match CalibrePassword::save(&self.data_root, b"") {
                Ok(password) => {
                    self.password = password;
                    self.screen = Screen::Menu(ListState::at(ROW_SET));
                }
                Err(_) => self.notice = Some(Text::SaveFailed),
            },
            _ => return Outcome::Nothing,
        }
        Outcome::Redraw
    }

    /// The key under the cursor: a character, Backspace or Confirm, which keeps the password.
    fn press_key(&mut self, language: Language) -> Outcome {
        let Screen::Keyboard(view) = &mut self.screen else { return Outcome::Nothing };
        if !view.confirm_key() {
            return Outcome::Redraw;
        }
        // The keyboard holds no more than MAX_PASSWORD_BYTES; saving refuses more all the same.
        match CalibrePassword::save(&self.data_root, view.input()) {
            Ok(password) => {
                self.password = password;
                self.screen = Screen::Menu(ListState::at(0));
            }
            Err(_) => view.set_title(Text::SaveFailed.get(language)),
        }
        Outcome::Redraw
    }

    pub fn draw(&mut self, renderer: &mut Renderer, language: Language) {
        let t = |text: Text| text.get(language);
        let set = self.password.is_set();
        match &mut self.screen {
            Screen::Menu(list) => {
                let mut rows = vec![Row::new(t(Text::Back))];
                rows.push(Row::new(t(if set { Text::ChangePassword } else { Text::SetPassword })));
                if set {
                    rows.push(Row::new(t(Text::ClearPassword)));
                }
                let title = self.notice.map_or(t(Text::CalibrePassword), t);
                list.draw(renderer, title, &rows, "", t(Text::HintOpen));
            }
            Screen::Keyboard(view) => draw_keyboard(renderer, view, language),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Language = Language::English;

    fn data(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paperust-calibre-password-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn short(screen: &mut PasswordScreen, button: Button) -> Outcome {
        screen.handle(InputEvent::Press(button), EN);
        screen.handle(InputEvent::Release { button, long: false }, EN)
    }

    #[test]
    fn the_password_round_trips_and_clears() {
        let root = data("round");
        assert!(!CalibrePassword::load(&root).is_set(), "no file, no password");
        let password = b"p\xc3\xa4ss word=#";
        assert_eq!(CalibrePassword::save(&root, password).unwrap().as_bytes(), password);
        assert_eq!(CalibrePassword::load(&root).as_bytes(), password);
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        assert!(text.starts_with(HEADER) && text.contains("version=1\n"), "{text}");
        assert!(!text.contains("ss word"), "masked: {text}");
        assert!(!root.join("calibre.txt.tmp").exists());
        // Replaced, then cleared: no file.
        CalibrePassword::save(&root, b"other").unwrap();
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"other");
        assert!(!CalibrePassword::save(&root, b"").unwrap().is_set());
        assert!(!root.join(FILE).exists());
        assert!(CalibrePassword::save(&root, &[b'x'; MAX_PASSWORD_BYTES + 1]).is_err());
        assert!(CalibrePassword::save(&root, b"a\0b").is_err());
        assert!(CalibrePassword::save(&root, &[b'x'; MAX_PASSWORD_BYTES]).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_save_keeps_the_old_password() {
        let root = data("failed");
        CalibrePassword::save(&root, b"old").unwrap();
        // The temporary file cannot be made: nothing changes.
        std::fs::create_dir_all(root.join("calibre.txt.tmp")).unwrap();
        assert!(CalibrePassword::save(&root, b"new").is_err());
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"old");
        // Nor does the screen say otherwise.
        let mut screen = PasswordScreen::new(&root);
        short(&mut screen, Button::Power);
        screen.keyboard().unwrap().append_char(b'x');
        type_confirm(&mut screen);
        let Screen::Keyboard(view) = &screen.screen else { panic!("refused, still typing") };
        assert_eq!(view.title, Text::SaveFailed.get(EN).as_bytes());
        assert_eq!(screen.password().as_bytes(), b"old");
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"old");
        std::fs::remove_dir_all(root.join("calibre.txt.tmp")).unwrap();
        // Cut short after the old file went to the backup: the backup is read; clearing
        // removes both.
        std::fs::rename(root.join(FILE), root.join("calibre.txt.bak")).unwrap();
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"old");
        CalibrePassword::save(&root, b"").unwrap();
        assert!(!CalibrePassword::load(&root).is_set());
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
        assert!(!CalibrePassword::load(&root).is_set());
        std::fs::write(root.join(FILE), format!("{good}{}", "#".repeat(MAX_FILE_BYTES as usize))).unwrap();
        assert!(!CalibrePassword::load(&root).is_set(), "too long to read");
        // A new password replaces the damaged file.
        CalibrePassword::save(&root, b"new").unwrap();
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"new");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_password_stays_out_of_debug() {
        let root = data("debug");
        let saved = CalibrePassword::save(&root, b"zebra42").unwrap();
        let mut screen = PasswordScreen::new(&root);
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
        let mut screen = PasswordScreen::new(&root);
        assert_eq!(screen.rows(), 2, "Back and Set");
        // Set: the keyboard, masked; a letter, then Confirm.
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        assert!(view.password && view.input().is_empty());
        view.append_char(b'k');
        type_confirm(&mut screen);
        assert_eq!(screen.password().as_bytes(), b"k");
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"k");
        assert!(matches!(&screen.screen, Screen::Menu(list) if list.selected == 0));
        // Change: the password comes filled in; Back leaves it as it was.
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        assert_eq!(view.input(), b"k");
        view.append_char(b'x');
        assert_eq!(screen.back(), Outcome::Redraw);
        assert_eq!(CalibrePassword::load(&root).as_bytes(), b"k", "unchanged");
        // The keyboard takes no more than the longest password.
        short(&mut screen, Button::Power);
        let Screen::Keyboard(view) = &mut screen.screen else { panic!("no keyboard") };
        for _ in 0..2 * MAX_PASSWORD_BYTES {
            view.append_char(b'x');
        }
        type_confirm(&mut screen);
        assert_eq!(CalibrePassword::load(&root).as_bytes().len(), MAX_PASSWORD_BYTES);
        // Clear.
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Down);
        short(&mut screen, Button::Power);
        assert!(!screen.password().is_set());
        assert!(!root.join(FILE).exists());
        assert_eq!(screen.back(), Outcome::Leave);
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
