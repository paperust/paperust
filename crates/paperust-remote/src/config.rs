//! The configuration of the remote image, `remote.txt` in the reader's data folder: the mode
//! the image starts in, its access code and when it opens its hotspot.
//!
//! The code is random at the first start and then kept, as the hotspot password is, so that a
//! test rig knows it across restarts; someone at the device can make a new one, and anyone with
//! the card can set one.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_hal::Rng;
use paperust_hal::storage::Storage;

use crate::Mode;

/// The file, in the reader's data folder.
pub const FILE: &str = "remote.txt";
const HEADER: &str = "# Paperust remote image\n";
const VERSION: &str = "1";
/// Lengths of a code set by hand.
const CODE_LENGTHS: std::ops::RangeInclusive<usize> = 4..=32;

/// When the image opens its hotspot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotspot {
    /// Only when no saved network was heard at start; a lost link is joined again, never left
    /// for the hotspot.
    Auto,
    /// Always, without trying the saved networks.
    Always,
    /// Never: the saved networks only.
    Never,
}

impl Hotspot {
    pub fn name(self) -> &'static str {
        match self {
            Hotspot::Auto => "auto",
            Hotspot::Always => "always",
            Hotspot::Never => "never",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Hotspot::Auto, Hotspot::Always, Hotspot::Never].into_iter().find(|hotspot| hotspot.name() == name)
    }
}

/// What `remote.txt` holds. Its `Debug` leaves the code out, so that a log does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub mode: Mode,
    /// The access code, in upper case.
    pub code: String,
    pub hotspot: Hotspot,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("mode", &self.mode)
            .field("code", &"<redacted>")
            .field("hotspot", &self.hotspot)
            .finish()
    }
}

impl Config {
    /// The configuration in `text`; unknown or bad values take their defaults (remote mode, the
    /// hotspot when no network is heard), and a missing or bad code is `None`.
    pub fn parse(text: &str) -> (Option<String>, Mode, Hotspot) {
        let value = |key: &str| text.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='));
        let code = value("code")
            .map(|code| code.trim().to_ascii_uppercase())
            .filter(|code| CODE_LENGTHS.contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric()));
        let mode = value("mode").and_then(|mode| Mode::parse(mode.trim().as_bytes())).unwrap_or(Mode::Remote);
        let hotspot = value("hotspot").and_then(|hotspot| Hotspot::parse(hotspot.trim())).unwrap_or(Hotspot::Auto);
        (code, mode, hotspot)
    }

    pub fn to_text(&self) -> String {
        format!(
            "{HEADER}version={VERSION}\nmode={}\ncode={}\nhotspot={}\n",
            self.mode.name(),
            self.code,
            self.hotspot.name()
        )
    }
}

/// `remote.txt` on the card, read and written through the reader's storage.
pub struct ConfigFile {
    storage: Arc<dyn Storage>,
    path: PathBuf,
    config: Config,
}

impl std::fmt::Debug for ConfigFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigFile").field("path", &self.path).field("config", &self.config).finish()
    }
}

impl ConfigFile {
    /// The configuration in the data folder `data_root`; a new code from `random` when it has
    /// none, written back so that the next start finds it.
    pub fn open(storage: Arc<dyn Storage>, data_root: &Path, random: &mut dyn Rng) -> io::Result<Self> {
        let path = data_root.join(FILE);
        let text = storage.read_durable_to_string(&path).unwrap_or_default();
        let (code, mode, hotspot) = Config::parse(&text);
        let fresh = code.is_none();
        let code = code.unwrap_or_else(|| paperust_app::secrets::access_code(random));
        let file = Self { storage, path, config: Config { mode, code, hotspot } };
        if fresh {
            file.save()?;
        }
        Ok(file)
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Starts the image in `mode` from the next start on.
    pub fn set_mode(&mut self, mode: Mode) -> io::Result<()> {
        self.config.mode = mode;
        self.save()
    }

    /// Replaces the code with a new random one; the code.
    pub fn new_code(&mut self, random: &mut dyn Rng) -> io::Result<String> {
        self.config.code = paperust_app::secrets::access_code(random);
        self.save()?;
        Ok(self.config.code.clone())
    }

    fn save(&self) -> io::Result<()> {
        if let Some(folder) = self.path.parent() {
            self.storage.create_dir_all(folder)?;
        }
        self.storage.write_durable(&self.path, self.config.to_text().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use paperust_hal::storage::MemoryStorage;

    use super::*;

    fn counting() -> impl FnMut(&mut [u8]) {
        let mut next = 0u8;
        move |bytes: &mut [u8]| {
            for byte in bytes {
                *byte = next;
                next = next.wrapping_add(1);
            }
        }
    }

    #[test]
    fn the_first_start_makes_a_code_that_the_next_finds() {
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        let root = Path::new("/card/.config/paperust");
        let mut random = counting();
        let first = ConfigFile::open(storage.clone(), root, &mut random).unwrap();
        assert_eq!(first.config().code, "ABCDEFGH");
        assert_eq!(first.config().mode, Mode::Remote);
        assert_eq!(first.config().hotspot, Hotspot::Auto);
        let again = ConfigFile::open(storage.clone(), root, &mut random).unwrap();
        assert_eq!(again.config(), first.config(), "kept, not made anew");

        let mut file = again;
        file.set_mode(Mode::Display).unwrap();
        let code = file.new_code(&mut random).unwrap();
        assert_ne!(code, "ABCDEFGH");
        let reread = ConfigFile::open(storage, root, &mut random).unwrap();
        assert_eq!((reread.config().mode, reread.config().code.as_str()), (Mode::Display, code.as_str()));
    }

    #[test]
    fn values_set_by_hand_are_checked() {
        assert_eq!(
            Config::parse("mode=display\ncode= test12 \nhotspot=always\n"),
            (Some("TEST12".into()), Mode::Display, Hotspot::Always)
        );
        assert_eq!(Config::parse("mode=x\ncode=ab\nhotspot=sometimes"), (None, Mode::Remote, Hotspot::Auto));
        assert_eq!(Config::parse("code=ab cd"), (None, Mode::Remote, Hotspot::Auto));
        let config = Config { mode: Mode::Display, code: "ABCD".into(), hotspot: Hotspot::Never };
        assert_eq!(Config::parse(&config.to_text()), (Some("ABCD".into()), Mode::Display, Hotspot::Never));
        let mut state =
            crate::State::new(crate::tests::facts(paperust_platform::Board::X4Pro), paperust_platform::Profile::Full);
        let storage: Arc<dyn Storage> = Arc::new(MemoryStorage::new());
        state.config =
            Some(ConfigFile::open(storage, Path::new("/card"), &mut |bytes: &mut [u8]| bytes.fill(b'Q')).unwrap());
        let code = state.config.as_ref().unwrap().config().code.clone();
        assert!(!format!("{config:?} {state:?}").contains("ABCD"));
        assert!(!format!("{state:?}").contains(&code), "the code stays out of logs");
    }
}
