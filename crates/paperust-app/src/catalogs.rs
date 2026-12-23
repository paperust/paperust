//! The book catalogs (OPDS): the addresses kept on the card and the screen that lists, adds,
//! changes and deletes them, on the on-screen keyboard of the networks screen. Opening one joins a
//! network ([`crate::transfer::Transfer`]) and shows it ([`crate::catalog::Browser`]).
//!
//! `catalogs.txt` of the data folder is text, one catalog per line, so that a long address can be
//! written on a computer: the address, then the user and the password in base64 if the catalog
//! asks for them.
//!
//! ```text
//! # Paperust book catalogs (OPDS): address, user and password. Base64 hides the password from a glance; it is not encryption.
//! catalog=http://192.168.1.5:8080/opds cmVhZGVy c2VjcmV0
//! ```
//!
//! A line that is no catalog is skipped, and stays in the file when the reader changes it; a file
//! that is no text is not changed at all. The password never goes to the log.

use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_hal::storage::Storage;
use paperust_net::fetch::{Basic, Url};
use paperust_platform::{Button, Color, InputEvent};
use paperust_ui::{Dialog, KeyboardView, ListState, Row, RowSource, Theme};

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::networks::{KeyboardInput, draw_keyboard, keyboard, keyboard_button, keyboard_tap};
use crate::screens::{self, Drawn, Event, Kind, Transition};
use crate::strings::{Language, Text};
use crate::transfer::Transfer;
use crate::wifi::{base64_decode, base64_encode};

/// Catalogs kept.
pub const MAX_CATALOGS: usize = 16;
/// Longest address, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 512;
/// Longest address typed on the reader, with its scheme.
const MAX_TYPED_ADDRESS: usize = 208;
/// Longest user name and password, in bytes.
pub const MAX_SECRET_BYTES: usize = 64;
/// The file of the catalogs in the data folder.
pub const FILE: &str = "catalogs.txt";
const MAX_FILE_BYTES: u64 = 16 * 1024;
const HEADER: &str = "# Paperust book catalogs (OPDS): address, user and password. \
                      Base64 hides the password from a glance; it is not encryption.";
const KEY: &str = "catalog=";

/// One catalog.
#[derive(Clone, PartialEq, Eq)]
pub struct Catalog {
    /// A URL that [`Url::parse`] takes.
    pub url: String,
    /// Empty for none.
    pub user: String,
    pub password: String,
}

impl std::fmt::Debug for Catalog {
    // The password stays out of logs and panic messages.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Catalog").field("url", &self.url).finish_non_exhaustive()
    }
}

fn secret_is_valid(text: &str) -> bool {
    text.len() <= MAX_SECRET_BYTES && !text.chars().any(char::is_control)
}

impl Catalog {
    fn is_valid(&self) -> bool {
        self.url.len() <= MAX_ADDRESS_BYTES
            && Url::parse(&self.url).is_some()
            && secret_is_valid(&self.user)
            // HTTP Basic ends the user at the first colon.
            && !self.user.contains(':')
            && secret_is_valid(&self.password)
    }

    /// The user and the password for the catalog's own server.
    pub(crate) fn credentials(&self) -> Option<Basic> {
        if self.user.is_empty() {
            return None;
        }
        Some(Basic::new(&Url::parse(&self.url)?, &self.user, &self.password))
    }

    /// The address as listed: without `http://`, which most have at home.
    pub(crate) fn shown(&self) -> &str {
        self.url.strip_prefix("http://").unwrap_or(&self.url).trim_end_matches('/')
    }
}

/// The URL of an address as typed. Without a scheme it is `http` for a server at home (an IPv4
/// address, a name without a dot or in `.local`, a port of its own) and on a board without `tls`,
/// `https` otherwise.
pub(crate) fn address(typed: &str, tls: bool) -> Option<String> {
    let typed = typed.trim();
    let url = if typed.contains("://") {
        Url::parse(typed)?
    } else {
        let server = typed.split(['/', '?']).next().unwrap_or_default();
        let (host, port) = server.split_once(':').unwrap_or((server, ""));
        let home = host.parse::<Ipv4Addr>().is_ok() || !host.contains('.') || host.ends_with(".local");
        let own_port = !matches!(port, "" | "443");
        let scheme = if tls && !home && !own_port { "https" } else { "http" };
        Url::parse(&format!("{scheme}://{typed}"))?
    };
    Some(url.to_string())
}

fn parse_line(line: &str) -> Option<Catalog> {
    let mut fields = line.trim().strip_prefix(KEY)?.split_whitespace();
    let url = Url::parse(fields.next()?)?.to_string();
    let mut secret = || match fields.next() {
        Some(field) => String::from_utf8(base64_decode(field)?).ok(),
        None => Some(String::new()),
    };
    let catalog = Catalog { url, user: secret()?, password: secret()? };
    (fields.next().is_none() && catalog.is_valid()).then_some(catalog)
}

/// The catalogs of the file, and the other lines, each with the number of catalogs before it.
fn parse_text(text: &str) -> (Vec<Catalog>, Vec<(usize, String)>) {
    let mut catalogs: Vec<Catalog> = Vec::new();
    let mut others = Vec::new();
    // An editor on a PC may add a byte order mark.
    for line in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        match parse_line(line) {
            Some(catalog)
                if catalogs.len() < MAX_CATALOGS && !catalogs.iter().any(|known| known.url == catalog.url) =>
            {
                catalogs.push(catalog);
            }
            _ => others.push((catalogs.len(), line.to_string())),
        }
    }
    (catalogs, others)
}

/// The catalogs and their file.
pub struct CatalogStore {
    storage: Arc<dyn Storage>,
    path: PathBuf,
    catalogs: Vec<Catalog>,
    /// The other lines of the file, each with the number of catalogs before it.
    others: Vec<(usize, String)>,
    /// The file is there and is no text of a sensible size: it is left alone.
    unreadable: bool,
}

impl std::fmt::Debug for CatalogStore {
    // A line that is no catalog may hold a password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatalogStore").field("catalogs", &self.catalogs).finish_non_exhaustive()
    }
}

impl CatalogStore {
    /// The catalogs of the data folder `data_root`; none if there is no file.
    pub fn load(storage: Arc<dyn Storage>, data_root: &Path) -> Self {
        let path = data_root.join(FILE);
        // The backup stands in for a missing file.
        let read = || -> io::Result<String> {
            let mut data = Vec::new();
            storage.open_durable(&path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut data)?;
            if data.len() as u64 > MAX_FILE_BYTES {
                return Err(io::ErrorKind::InvalidData.into());
            }
            String::from_utf8(data).map_err(|_| io::ErrorKind::InvalidData.into())
        };
        let text = read();
        let unreadable = text.as_ref().is_err_and(|error| error.kind() != io::ErrorKind::NotFound);
        let (catalogs, others) = parse_text(text.as_deref().unwrap_or(HEADER));
        Self { storage, path, catalogs, others, unreadable }
    }

    pub fn catalogs(&self) -> &[Catalog] {
        &self.catalogs
    }

    fn save(&self, catalogs: &[Catalog], others: &[(usize, String)]) -> io::Result<()> {
        let mut text = String::new();
        let mut others = others.iter().peekable();
        for index in 0..=catalogs.len() {
            while let Some((_, line)) = others.next_if(|(before, _)| *before <= index) {
                text.push_str(line);
                text.push('\n');
            }
            let Some(Catalog { url, user, password }) = catalogs.get(index) else { break };
            text.push_str(KEY);
            text.push_str(url);
            if !user.is_empty() {
                text.push(' ');
                text.push_str(&base64_encode(user.as_bytes()));
                if !password.is_empty() {
                    text.push(' ');
                    text.push_str(&base64_encode(password.as_bytes()));
                }
            }
            text.push('\n');
        }
        // A longer file would not be read again.
        if self.unreadable || text.len() as u64 > MAX_FILE_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.storage.write_durable(&self.path, text.as_bytes())
    }

    /// Saves `catalogs` and `others`, and keeps them only if that worked.
    fn replace(&mut self, catalogs: Vec<Catalog>, others: Vec<(usize, String)>) -> bool {
        let saved = self.save(&catalogs, &others).is_ok();
        if saved {
            (self.catalogs, self.others) = (catalogs, others);
        }
        saved
    }

    /// `catalog` in the place of `index`, or at the end.
    fn put(&mut self, index: Option<usize>, catalog: Catalog) -> bool {
        if !catalog.is_valid() {
            return false;
        }
        let mut catalogs = self.catalogs.clone();
        match index {
            Some(index) => match catalogs.get_mut(index) {
                Some(place) => *place = catalog,
                None => return false,
            },
            None if catalogs.len() < MAX_CATALOGS => catalogs.push(catalog),
            None => return false,
        }
        self.replace(catalogs, self.others.clone())
    }

    fn remove(&mut self, index: usize) -> bool {
        let mut catalogs = self.catalogs.clone();
        if index >= catalogs.len() {
            return false;
        }
        catalogs.remove(index);
        let mut others = self.others.clone();
        for (before, _) in &mut others {
            *before -= usize::from(*before > index);
        }
        self.replace(catalogs, others)
    }
}

/// Rows of the actions of a catalog, after "Back".
const ACTION_OPEN: usize = 1;
const ACTION_EDIT: usize = 2;
const ACTION_DELETE: usize = 3;
const ACTIONS: [Text; 4] = [Text::Back, Text::OpenCatalog, Text::EditNetwork, Text::ForgetNetwork];

/// A catalog being typed: its place in the list if it has one, and its keyboard.
struct Entry {
    index: Option<usize>,
    catalog: Catalog,
    view: Box<KeyboardView>,
}

impl std::fmt::Debug for Entry {
    // The keyboard may hold the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry").field("index", &self.index).field("catalog", &self.catalog).finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum Screen {
    /// "Back", the catalogs, "Add".
    List(ListState),
    Actions {
        index: usize,
        list: ListState,
    },
    Address(Entry),
    User(Entry),
    Password(Entry),
    /// `yes` is the marked answer.
    Delete {
        index: usize,
        yes: bool,
    },
}

fn delete_question(catalog: &str, language: Language) -> Dialog<'_> {
    Dialog {
        title: Text::DeleteCatalog.get(language),
        message: catalog,
        yes: Text::Yes.get(language),
        no: Text::No.get(language),
    }
}

/// The rows of the catalogs: "Back", the addresses, "Add".
struct CatalogRows<'a> {
    back: &'a str,
    catalogs: &'a [Catalog],
    add: &'a str,
}

impl RowSource for CatalogRows<'_> {
    fn len(&self) -> usize {
        self.catalogs.len() + 2
    }

    fn row(&self, index: usize, row: &mut Row) {
        row.label.push_str(match index.checked_sub(1).map(|index| self.catalogs.get(index)) {
            None => self.back,
            Some(Some(catalog)) => catalog.shown(),
            Some(None) => self.add,
        });
    }
}

/// The keyboard of an address, with `text` typed in.
fn address_keyboard(language: Language, text: &str) -> Box<KeyboardView> {
    let mut view = keyboard(Text::CatalogAddress, language, b"", false);
    view.more_input = MAX_TYPED_ADDRESS - KeyboardView::MAX_INPUT_LEN;
    view.append_text(text.as_bytes());
    view
}

/// The screen of the catalogs.
#[derive(Debug)]
pub(crate) struct Catalogs {
    store: CatalogStore,
    screen: Screen,
    /// Replaces the title after a refused change.
    notice: Option<Text>,
}

impl Catalogs {
    pub(crate) fn new(storage: Arc<dyn Storage>, data_root: &Path) -> Self {
        let store = CatalogStore::load(storage, data_root);
        let notice = store.unreadable.then_some(Text::CatalogsUnreadable);
        Self { store, screen: Screen::List(ListState::at(1)), notice }
    }

    fn list_at(&mut self, row: usize) {
        self.screen = Screen::List(ListState::at(row));
    }

    fn back(&mut self, language: Language) -> Transition {
        self.notice = None;
        match std::mem::replace(&mut self.screen, Screen::List(ListState::at(0))) {
            Screen::List(_) => return Transition::Pop,
            Screen::Actions { index, .. } => self.list_at(index + 1),
            Screen::Address(Entry { index: Some(index), .. }) => {
                self.screen = Screen::Actions { index, list: ListState::at(ACTION_EDIT) }
            }
            Screen::Address(_) => self.list_at(self.store.catalogs().len() + 1),
            Screen::User(entry) => {
                let view = address_keyboard(language, &entry.catalog.url);
                self.screen = Screen::Address(Entry { view, ..entry });
            }
            Screen::Password(entry) => {
                let view = keyboard(Text::CatalogUser, language, entry.catalog.user.as_bytes(), false);
                self.screen = Screen::User(Entry { view, ..entry });
            }
            Screen::Delete { index, .. } => self.screen = Screen::Actions { index, list: ListState::at(ACTION_DELETE) },
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    fn choose(&mut self, row: usize, ctx: &mut Ctx, language: Language) -> Transition {
        self.notice = None;
        if row == 0 {
            return self.back(language);
        }
        let count = self.store.catalogs().len();
        match &self.screen {
            Screen::List(_) if row <= count => {
                self.screen = Screen::Actions { index: row - 1, list: ListState::at(ACTION_OPEN) };
            }
            Screen::List(_) if self.store.unreadable => self.notice = Some(Text::CatalogsUnreadable),
            Screen::List(_) if count >= MAX_CATALOGS => self.notice = Some(Text::CatalogLimit),
            Screen::List(_) => {
                let catalog = Catalog { url: String::new(), user: String::new(), password: String::new() };
                self.screen = Screen::Address(Entry { index: None, catalog, view: address_keyboard(language, "") });
            }
            Screen::Actions { index, .. } => {
                let index = *index;
                let Some(catalog) = self.store.catalogs().get(index).cloned() else { return Transition::Stay };
                match row {
                    ACTION_OPEN => {
                        let transfer = Transfer::for_catalog(ctx, catalog);
                        return Transition::Push(Box::new(transfer), RefreshMode::Half);
                    }
                    ACTION_EDIT if catalog.url.len() > MAX_TYPED_ADDRESS => self.notice = Some(Text::CatalogTooLong),
                    ACTION_EDIT => {
                        let view = address_keyboard(language, &catalog.url);
                        self.screen = Screen::Address(Entry { index: Some(index), catalog, view });
                    }
                    ACTION_DELETE => self.screen = Screen::Delete { index, yes: false },
                    _ => return Transition::Stay,
                }
            }
            _ => return Transition::Stay,
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// The key under the cursor: a character, Backspace or Confirm.
    fn press_key(&mut self, tls: bool, language: Language) -> Transition {
        let (Screen::Address(entry) | Screen::User(entry) | Screen::Password(entry)) = &mut self.screen else {
            return Transition::Stay;
        };
        if entry.view.confirm_key() {
            let text = String::from_utf8_lossy(entry.view.input()).into_owned();
            self.confirm(text, tls, language);
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// `text` typed on the keyboard is confirmed: the next field, or the catalog is saved.
    fn confirm(&mut self, text: String, tls: bool, language: Language) {
        let refuse = |entry: &mut Entry, why: Text| entry.view.set_title(why.get(language));
        match std::mem::replace(&mut self.screen, Screen::List(ListState::at(0))) {
            Screen::Address(mut entry) => {
                let url = address(&text, tls);
                let known = |url: &String| {
                    let mut catalogs = self.store.catalogs().iter().enumerate();
                    catalogs.any(|(index, catalog)| catalog.url == *url && Some(index) != entry.index)
                };
                match url {
                    None => refuse(&mut entry, Text::InvalidAddress),
                    Some(url) if url.len() > MAX_TYPED_ADDRESS => refuse(&mut entry, Text::AddressTooLong),
                    Some(url) if known(&url) => refuse(&mut entry, Text::CatalogKnown),
                    Some(url) => {
                        entry.catalog.url = url;
                        entry.view = keyboard(Text::CatalogUser, language, entry.catalog.user.as_bytes(), false);
                        self.screen = Screen::User(entry);
                        return;
                    }
                }
                self.screen = Screen::Address(entry);
            }
            Screen::User(mut entry) if text.contains(':') => {
                refuse(&mut entry, Text::InvalidUser);
                self.screen = Screen::User(entry);
            }
            Screen::User(mut entry) => {
                if text.is_empty() {
                    entry.catalog.password.clear();
                }
                entry.catalog.user = text;
                if entry.catalog.user.is_empty() {
                    self.save(entry, Screen::User, language);
                } else {
                    entry.view = keyboard(Text::EnterPassword, language, entry.catalog.password.as_bytes(), true);
                    self.screen = Screen::Password(entry);
                }
            }
            Screen::Password(mut entry) => {
                entry.catalog.password = text;
                self.save(entry, Screen::Password, language);
            }
            other => self.screen = other,
        }
    }

    /// Saves the catalog typed and shows its actions, "Open" first; back to the keyboard, `again`,
    /// if it cannot be written.
    fn save(&mut self, mut entry: Entry, again: fn(Entry) -> Screen, language: Language) {
        if self.store.put(entry.index, entry.catalog.clone()) {
            let index = entry.index.unwrap_or(self.store.catalogs().len().saturating_sub(1));
            self.screen = Screen::Actions { index, list: ListState::at(ACTION_OPEN) };
        } else {
            entry.view.set_title(Text::SaveFailed.get(language));
            self.screen = again(entry);
        }
    }

    fn answer(&mut self, language: Language) -> Transition {
        let Screen::Delete { index, yes } = self.screen else { return Transition::Stay };
        if !yes {
            return self.back(language);
        }
        if self.store.remove(index) {
            // On the catalog that took its place, or the last one.
            self.list_at((index + 1).min(self.store.catalogs().len().max(1)));
        } else {
            self.notice = Some(Text::SaveFailed);
            self.screen = Screen::Actions { index, list: ListState::at(ACTION_DELETE) };
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    fn keyboard_input(&mut self, input: KeyboardInput, tls: bool, language: Language) -> Transition {
        match input {
            KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
            KeyboardInput::Press => self.press_key(tls, language),
            KeyboardInput::Back => self.back(language),
            KeyboardInput::Nothing => Transition::Stay,
        }
    }
}

impl screens::Screen for Catalogs {
    fn kind(&self) -> Kind {
        Kind::Page
    }

    fn name(&self) -> &'static str {
        "catalogs"
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        let language = ctx.shown_settings().language();
        if event == Event::Back {
            return self.back(language);
        }
        let choose = event.is_short(Button::Power) || event.is_short(Button::Confirm);
        let tls = ctx.limits.tls;
        match &mut self.screen {
            Screen::List(list) | Screen::Actions { list, .. } => {
                let moved = match (&event, event.list_step()) {
                    (Event::Tap { y, .. }, _) => {
                        let Some(row) = list.row_at(*y) else { return Transition::Stay };
                        list.selected = row;
                        return self.choose(row, ctx, language);
                    }
                    (_, Some(down)) => {
                        let actions = matches!(self.screen, Screen::Actions { .. });
                        let rows = if actions { ACTIONS.len() } else { self.store.catalogs().len() + 2 };
                        let (Screen::List(list) | Screen::Actions { list, .. }) = &mut self.screen else {
                            return Transition::Stay;
                        };
                        list.step(down, rows)
                    }
                    _ if choose => {
                        let row = list.selected;
                        return self.choose(row, ctx, language);
                    }
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
            Screen::Address(entry) | Screen::User(entry) | Screen::Password(entry) => {
                let input = match event {
                    Event::Button(event) => keyboard_button(&mut entry.view, event),
                    Event::Tap { x, y } => keyboard_tap(&mut entry.view, view, &ctx.theme, x, y),
                    _ => KeyboardInput::Nothing,
                };
                self.keyboard_input(input, tls, language)
            }
            Screen::Delete { index, yes } => match event {
                Event::Button(InputEvent::Press(button)) if button != Button::Power && button != Button::Confirm => {
                    *yes = matches!(button, Button::Up | Button::Left);
                    Transition::Redraw(RefreshMode::Fast)
                }
                Event::Tap { x, y } => {
                    let shown = self.store.catalogs().get(*index).map(Catalog::shown).unwrap_or_default();
                    match delete_question(shown, language).answer_at(view, &ctx.theme, x, y) {
                        Some(answer) => {
                            *yes = answer;
                            self.answer(language)
                        }
                        None => Transition::Stay,
                    }
                }
                _ if choose => self.answer(language),
                _ => Transition::Stay,
            },
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let language = ctx.shown_settings().language();
        self.draw_screen(canvas, &ctx.theme, language);
        Ok(Drawn::Frame)
    }
}

impl Catalogs {
    fn draw_screen(&mut self, canvas: &mut Canvas, theme: &Theme, language: Language) {
        let t = |text: Text| text.get(language);
        let notice = self.notice.map(t);
        let shown = |index: usize| self.store.catalogs().get(index).map(Catalog::shown).unwrap_or_default();
        match &mut self.screen {
            Screen::List(list) => {
                let rows =
                    CatalogRows { back: t(Text::Back), catalogs: self.store.catalogs(), add: t(Text::AddNetwork) };
                list.draw(canvas, theme, notice.unwrap_or(t(Text::Catalogs)), &rows, "", t(Text::HintOpen));
            }
            Screen::Actions { index, list } => {
                list.draw(canvas, theme, notice.unwrap_or(shown(*index)), &ACTIONS.map(t), "", t(Text::HintOpen));
            }
            Screen::Address(entry) | Screen::User(entry) | Screen::Password(entry) => {
                draw_keyboard(canvas, theme, &entry.view, language);
            }
            Screen::Delete { index, yes } => {
                canvas.clear_screen(Color::White);
                delete_question(shown(*index), language).draw(canvas, theme, *yes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_hal::storage::StdStorage;

    #[test]
    fn an_address_gets_its_scheme() {
        for (typed, tls, url) in [
            ("192.168.1.5:8080/opds", true, "http://192.168.1.5:8080/opds"),
            ("192.168.1.5", true, "http://192.168.1.5/"),
            ("nas/opds", true, "http://nas/opds"),
            ("nas.local", true, "http://nas.local/"),
            ("Example.org/opds", true, "https://example.org/opds"),
            ("example.org:443", true, "https://example.org/"),
            ("example.org:8080", true, "http://example.org:8080/"),
            ("example.org/opds", false, "http://example.org/opds"),
            (" http://example.org ", true, "http://example.org/"),
            ("https://example.org", false, "https://example.org/"),
        ] {
            assert_eq!(address(typed, tls).as_deref(), Some(url), "{typed}");
        }
        for bad in ["", "a b", "ftp://a", "http://", "http://u:p@a/", ":80"] {
            assert_eq!(address(bad, true), None, "{bad:?}");
        }
    }

    #[test]
    fn the_file_keeps_the_catalogs_and_skips_what_is_none() {
        let root = std::env::temp_dir().join(format!("paperust-catalogs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let load = || CatalogStore::load(Arc::new(StdStorage), &root);
        let mut store = load();
        assert!(store.catalogs().is_empty());
        let catalog = |url: &str, user: &str, password: &str| Catalog {
            url: url.into(),
            user: user.into(),
            password: password.into(),
        };
        let first = catalog("http://a/opds", "", "");
        let second = catalog("https://b/", "\u{44f} me", "p w");
        assert!(store.put(None, first.clone()) && store.put(None, second.clone()));
        assert!(!store.put(None, catalog("nowhere", "", "")), "no address");
        assert!(!store.put(None, catalog("http://c/", "a:b", "")), "a colon in the user");
        assert_eq!(load().catalogs(), [first.clone(), second.clone()]);
        assert!(!format!("{second:?}").contains("p w"));
        assert!(second.credentials().is_some() && first.credentials().is_none());
        assert!(store.put(Some(0), catalog("http://c/", "u", "")) && store.remove(1) && !store.remove(1));
        assert_eq!(load().catalogs(), [catalog("http://c/", "u", "")]);

        let file = root.join(FILE);
        let hostile = "\u{feff}# x\ncatalog=\ncatalog=ftp://a/\ncatalog=http://a/ !!\ncatalog=http://a/ YQ== YQ== YQ==\n\
                       other=1\ncatalog=http://a/ YQ== Yg==\ncatalog=http://a/\n";
        std::fs::write(&file, hostile).unwrap();
        assert_eq!(load().catalogs(), [catalog("http://a/", "a", "b")]);
        // A change on the reader keeps every line that is none of its own.
        let kept = "# mine\ncatalog=http://a/ reader secret\ncatalog=http://b/\nfuture=1\ncatalog=http://c/\n# end\n";
        std::fs::write(&file, kept).unwrap();
        let mut store = load();
        assert!(!format!("{store:?}").contains("secret"));
        assert!(store.put(None, catalog("http://d/", "", "")) && store.remove(0));
        let expected =
            "# mine\ncatalog=http://a/ reader secret\nfuture=1\ncatalog=http://c/\n# end\ncatalog=http://d/\n";
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
        let many: String = (0..100).map(|index| format!("catalog=http://a/{index}\n")).collect();
        std::fs::write(&file, &many).unwrap();
        let mut store = load();
        assert_eq!(store.catalogs().len(), MAX_CATALOGS);
        assert!(store.remove(0));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), many.strip_prefix("catalog=http://a/0\n").unwrap());
        // No text, or too much of it: nothing is listed and the file is left alone.
        for bad in [b"# \xCC\xEE\xE8\ncatalog=http://a/\n".to_vec(), vec![b'#'; MAX_FILE_BYTES as usize + 1]] {
            std::fs::write(&file, &bad).unwrap();
            let mut store = load();
            assert!(store.unreadable && store.catalogs().is_empty());
            assert!(!store.put(None, first.clone()));
            assert_eq!(std::fs::read(&file).unwrap(), bad);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
