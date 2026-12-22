//! What the screens share: the card and its stores, the settings, the open book's reading
//! session, the library and the requests the shell passes on to the platform.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;

use paperust_gfx::{Canvas, FontId, Renderer};
use paperust_hal::storage::{Kind, Storage};
use paperust_platform::{Limits, Profile};

use crate::browser::Browser;
use crate::fonts::{self, ReaderFont};
use crate::library::{LastBook, RecentBook, RecentBooks, book_dir};
use crate::reader::Reader;
use crate::settings::Settings;
use crate::stats::{self, Session};
use crate::strings::Text;
use crate::transfer::NetRequest;

/// The context of every screen: all the shell keeps but the screens themselves.
pub(crate) struct Ctx {
    /// The card, with the reader's data folder on it.
    pub(crate) storage: Arc<dyn Storage>,
    /// Random bytes of the platform, for the hotspot password and the access codes.
    pub(crate) random: crate::secrets::Random,
    pub(crate) sd_root: PathBuf,
    pub(crate) data_root: PathBuf,
    pub(crate) last_book: LastBook,
    pub(crate) recent: RecentBooks,
    pub(crate) stats: stats::Store,
    /// The open book: from its page and the screens over it (the book menu, its settings and
    /// their pages, "Go to", the statistics) until it is closed. Outside the screens, so that a
    /// screen over the book does not move it, and laid out once however the screens change.
    pub(crate) book: Option<Box<Reader>>,
    /// Time read in the open book.
    pub(crate) session: Session,
    /// The platform's clock at the event being handled, in milliseconds.
    pub(crate) now_ms: u64,
    pub(crate) settings: Settings,
    /// The settings being edited on the settings screen and the screens opened from it; they
    /// apply when the settings screen is left.
    pub(crate) edited: Option<Settings>,
    /// The reader font family from the card by name: in the renderer, or `None` if it did not
    /// load, so that it is not read again until the settings screen lists the fonts.
    pub(crate) card_font: Option<(String, Option<ReaderFont>)>,
    /// The counts of the glyph cache of the last family from the card that was let go.
    pub(crate) last_glyph_cache: Option<paperust_fonts::CacheStats>,
    /// Families on the card and those in use, listed when the settings screen opens.
    pub(crate) fonts_available: Vec<String>,
    /// Folders at the top of the card and the one in use, listed when the settings screen opens.
    pub(crate) folders_available: Vec<String>,
    pub(crate) footer: String,
    /// Battery charge from the platform: `None` without a gauge, `Some(None)` while unknown.
    pub(crate) battery: Option<Option<u16>>,
    pub(crate) browser: Browser,
    /// The book of the home screen, read when it is entered.
    pub(crate) home: Option<HomeBook>,
    /// The board has a touch screen: games show their touch arrows.
    pub(crate) has_touch: bool,
    /// Input waits, as the platform said before the last step of long work: work that can stop
    /// for it (the search of the target of a link) does.
    pub(crate) input_waiting: bool,
    /// The board has a front light: its settings show, and so do its rows in the book menu.
    pub(crate) has_front_light: bool,
    /// The board has Back, Confirm, Left and Right below the screen (the X3 and the X4).
    pub(crate) has_button_row: bool,
    /// UTC seconds of the platform's clock at the last pass, once it was set: the offsets of the
    /// time zones shown are those of now.
    pub(crate) utc_now: Option<i64>,
    /// A request to the radio, for [`crate::Shell::take_net_request`].
    pub(crate) net_request: Option<NetRequest>,
    /// Calibre changed the books folder since the library was last listed: it is listed
    /// again when shown, once however many books came.
    pub(crate) library_stale: bool,
    /// The password Calibre asks for, read at start and kept in step with its page.
    pub(crate) calibre_password: crate::CalibrePassword,
    /// The firmware image to update from, for [`crate::Shell::take_firmware_update`].
    pub(crate) firmware_request: Option<crate::UpdateRequest>,
    /// The question about the imported PapyriX files was answered since `new`: it is not asked
    /// again, even when its list could not be removed from the card.
    pub(crate) import_answered: bool,
    /// Colours and metrics of the interface: always the light theme, which the platform shows
    /// inverted for the dark one.
    pub(crate) theme: paperust_ui::Theme,
    /// The limits of the board's memory profile ([`Ctx::set_limits`]).
    pub(crate) limits: Limits,
    /// Where the open book is laid out in idle time; `None`: on the thread of the shell.
    pub(crate) layout_thread: Option<crate::LayoutThread>,
    /// The largest block the platform's allocator can give now; `None` where a shortage is not
    /// a concern (a PC, PSRAM).
    pub(crate) largest_free_block: Option<Arc<dyn Fn() -> usize + Send + Sync>>,
    /// The pattern files of hyphenation from the card, read for the books opened (G9).
    pub(crate) hyphen: crate::hyphen::CardPatterns,
    /// The search in the open book (G4), until the book closes.
    pub(crate) search: Option<Box<crate::search::Search>>,
    /// The queries searched for last, the last first ([`crate::search::MAX_RECENT_QUERIES`]),
    /// in memory only.
    pub(crate) recent_queries: Vec<String>,
}

impl Ctx {
    /// Whether the allocator can give a block of `block` bytes: always without a probe of the
    /// allocator or a block to ask for.
    pub(crate) fn has_free_block(&self, block: Option<usize>) -> bool {
        match (&self.largest_free_block, block) {
            (Some(probe), Some(block)) => probe() >= block,
            _ => true,
        }
    }

    /// Keeps to the limits of the board's memory profile, and so do the browser and the recent
    /// list.
    pub(crate) fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        self.hyphen.with(|patterns| patterns.set_limits(&limits));
        let zip = crate::book::zip_limits(&limits);
        self.browser.set_zip_limits(zip);
        self.recent.set_zip_limits(zip);
    }

    /// The settings the screens show: those being edited, so that a change shows at once.
    pub(crate) fn shown_settings(&self) -> &Settings {
        self.edited.as_ref().unwrap_or(&self.settings)
    }

    /// The context of a card whose data folder `data_root` is already in place, with the
    /// settings and the Calibre password read from it.
    pub(crate) fn new(storage: Arc<dyn Storage>, sd_root: PathBuf, footer: String) -> Self {
        let data_root = sd_root.join(crate::DATA_DIR);
        let settings = Settings::load(&*storage, &data_root);
        let calibre_password = crate::CalibrePassword::load(&*storage, &data_root);
        let library = library_root(&*storage, &sd_root, &settings);
        let limits = Profile::Full.limits();
        let hyphen = crate::hyphen::HyphenPatterns::new(Arc::clone(&storage), &data_root, &limits);
        Self {
            last_book: LastBook::new(Arc::clone(&storage), &data_root, &sd_root),
            browser: Browser::with_library(Arc::clone(&storage), &sd_root, &library, &data_root),
            settings,
            edited: None,
            recent: RecentBooks::new(Arc::clone(&storage), &data_root, &sd_root),
            stats: stats::Store::new(Arc::clone(&storage), &data_root, &sd_root),
            storage,
            random: Box::new(paperust_hal::SystemRng),
            book: None,
            session: Session::default(),
            now_ms: 0,
            card_font: None,
            last_glyph_cache: None,
            fonts_available: Vec::new(),
            folders_available: Vec::new(),
            sd_root,
            data_root,
            footer,
            battery: None,
            home: None,
            has_touch: false,
            input_waiting: false,
            has_front_light: false,
            has_button_row: false,
            utc_now: None,
            net_request: None,
            library_stale: false,
            calibre_password,
            firmware_request: None,
            import_answered: false,
            theme: paperust_ui::Theme::light(),
            limits,
            layout_thread: None,
            largest_free_block: None,
            hyphen: crate::hyphen::CardPatterns::new(hyphen),
            search: None,
            recent_queries: Vec::new(),
        }
    }
}

/// Identifier of a reader font from the card in the renderer; the built-in ones are hashes.
const CARD_READER_FONT: FontId = FontId::new(1);

/// The top of the library: the books folder of the settings if the card has it, otherwise
/// the whole card.
pub(crate) fn library_root(storage: &dyn Storage, sd_root: &std::path::Path, settings: &Settings) -> PathBuf {
    let folder = sd_root.join(settings.books_folder());
    if storage.is_dir(&folder) { folder } else { sd_root.to_path_buf() }
}

/// Folders at the top of the card that can hold the books, by name.
fn card_folders(storage: &dyn Storage, sd_root: &std::path::Path) -> Vec<String> {
    // A card with more folders offers the first ones read; the entries are read with a bound.
    const MAX_FOLDERS: usize = 64;
    const MAX_ENTRIES: usize = 1024;
    let mut names: Vec<String> = Vec::new();
    let mut entries = 0;
    let _ = storage.list(sd_root, &mut |name, kind| {
        entries += 1;
        let name = name.to_str().filter(|name| crate::settings::valid_books_folder(name));
        if let Some(name) = name.filter(|_| kind == Kind::Dir) {
            names.push(name.to_string());
        }
        if entries < MAX_ENTRIES && names.len() < MAX_FOLDERS {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Notes how far into the book the reader is, once its length is known.
pub(crate) fn note_progress(session: &mut Session, reader: &Reader) {
    if reader.is_complete() && reader.pages_known() > 0 {
        let percent = (reader.page_index() + 1) * 100 / reader.pages_known();
        session.update_progress(u8::try_from(percent.min(100)).unwrap_or(100));
    }
}

/// The book on the home screen: the last one read.
pub(crate) struct HomeBook {
    pub(crate) source: paperust_formats::BookSource,
    pub(crate) title: String,
    pub(crate) author: String,
    /// Size and change time of the book file the title and author were read from.
    pub(crate) stamp: Option<(u64, std::time::SystemTime)>,
    /// The thumbnail of its cover, if it has one.
    pub(crate) thumbnail: Option<PathBuf>,
}

/// Name at the top of the home screen.
const BRAND: &str = "Paperust";

impl Ctx {
    /// The reader font of the settings: the family from the card chosen for the font size, put
    /// into the renderer, or the built-in font when there is none or it does not load.
    pub(crate) fn reader_font(&mut self, renderer: &mut Renderer) -> ReaderFont {
        // Called only with no book open: no reader draws with the family being replaced, and
        // the old and the new one are never in memory together.
        let name = self.settings.font_family().to_string();
        if self.card_font.as_ref().is_some_and(|(loaded, _)| *loaded != name) {
            // The family no longer chosen leaves memory.
            self.card_font = None;
            renderer.remove_font(CARD_READER_FONT);
        }
        if !name.is_empty() {
            if self.card_font.is_none() {
                let budget = self.limits.glyph_cache;
                let font = fonts::load(&*self.storage, &self.data_root, &name, budget).ok().map(|loaded| {
                    let font = ReaderFont {
                        id: CARD_READER_FONT,
                        key: loaded.key,
                        family: loaded.family,
                        cache: Some(loaded.cache),
                        sizes: &[CARD_READER_FONT],
                    };
                    renderer.insert_font(CARD_READER_FONT, font.family.clone());
                    font
                });
                self.card_font = Some((name, font));
            }
            if let Some((_, Some(font))) = &self.card_font {
                return font.clone();
            }
        }
        let id = self.settings.font_id();
        let family = paperust_builtin_fonts::families()
            .iter()
            .find(|(builtin, _)| *builtin == id)
            .map(|(_, family)| family.clone())
            .unwrap_or_else(|| paperust_builtin_fonts::families()[0].1.clone());
        ReaderFont { id, key: String::new(), family, cache: None, sizes: &paperust_builtin_fonts::READER_SIZES }
    }

    /// Gives up the family from the card whose file stopped reading: it leaves the renderer and
    /// memory, and the built-in font is used until the settings screen lists the fonts again,
    /// as for a family that did not load.
    pub(crate) fn forget_card_font(&mut self, renderer: &mut Renderer) {
        if let Some((_, font)) = &mut self.card_font {
            *font = None;
            renderer.remove_font(CARD_READER_FONT);
        }
    }

    /// Lets the family from the card go while no book is open: its files close, so the web
    /// server may replace them and the screens without a book hold no font files and no cache.
    /// The next book loads it again. A family that failed stays remembered as failed.
    pub(crate) fn release_card_font(&mut self, renderer: &mut Renderer) {
        if let Some((_, Some(font))) = &self.card_font {
            self.last_glyph_cache = font.cache.as_ref().map(paperust_fonts::GlyphCache::stats);
            self.card_font = None;
            renderer.remove_font(CARD_READER_FONT);
        }
    }

    /// Starts opening a book; the rest is [`Reader::open_step`].
    pub(crate) fn begin_reader(
        &mut self,
        source: &paperust_formats::BookSource,
        renderer: &mut Renderer,
    ) -> Result<Reader, crate::error::AppError> {
        let font = self.reader_font(renderer);
        let limits = crate::book::BookLimits::of(&self.limits);
        let card = crate::reader::Card {
            storage: Arc::clone(&self.storage),
            data_root: &self.data_root,
            patterns: &self.hyphen,
        };
        let mut reader = Reader::begin(card, source, renderer, &self.settings, &font, limits)?;
        reader.set_layout_thread(self.layout_thread);
        Ok(reader)
    }

    /// Puts the book first in the recent list, with the page it is on.
    pub(crate) fn record_recent(&self, reader: &Reader) {
        let total = if reader.is_complete() { reader.pages_known() } else { 0 };
        let book = RecentBook {
            source: reader.source().clone(),
            title: reader.source().name(),
            page: reader.page_index() + 1,
            total,
        };
        let _ = self.recent.record(book);
    }

    /// Ends the reading session and saves what was read, with how far into the open book the
    /// reader got.
    pub(crate) fn end_session(&mut self) {
        if let Some(reader) = &self.book {
            note_progress(&mut self.session, reader);
        }
        if let Some((book, session)) = self.session.end(self.now_ms) {
            let _ = self.stats.record(&book, &session);
        }
    }

    /// Closes the open book for the library: its place saved, put first among the recent
    /// books, not opened again at start, its reading session ended.
    pub(crate) fn close_book(&mut self) {
        if let Some(reader) = &self.book {
            reader.save_position();
            self.last_book.clear();
            self.record_recent(reader);
        }
        self.end_session();
        self.book = None;
        self.search = None;
        self.browser.refresh();
    }

    /// Books came or went in the books folder: the library lists them, from the books folder
    /// if the folder has just been made.
    pub(crate) fn library_changed(&mut self) {
        self.library_stale = false;
        let root = library_root(&*self.storage, &self.sd_root, &self.settings);
        if root == self.browser.root() {
            self.browser.refresh();
        } else {
            self.browser = Browser::with_library(Arc::clone(&self.storage), &self.sd_root, &root, &self.data_root);
        }
    }

    /// The recent list, the last book and the home book without the deleted `paths`; false
    /// when no path is on the card.
    pub(crate) fn forget(&mut self, paths: &[String]) -> bool {
        let deleted: Vec<PathBuf> = paths
            .iter()
            .filter_map(|path| crate::library::on_card(&self.sd_root, path.trim_start_matches('/')))
            .collect();
        if deleted.is_empty() {
            return false;
        }
        let gone = |path: &std::path::Path| deleted.iter().any(|deleted| path.starts_with(deleted));
        let books = self.recent.load();
        let kept: Vec<RecentBook> = books.iter().filter(|book| !gone(&book.source.path)).cloned().collect();
        if kept.len() != books.len() {
            let _ = self.recent.save(&kept);
        }
        if self.last_book.stored().is_some_and(|path| gone(&path)) {
            self.last_book.clear();
        }
        if self.home.as_ref().is_some_and(|book| gone(&book.source.path)) {
            self.home = None;
        }
        true
    }

    /// Lists the fonts and folders the settings screen offers.
    pub(crate) fn prepare_settings(&mut self) {
        self.fonts_available = fonts::list(&*self.storage, &self.data_root);
        self.folders_available = card_folders(&*self.storage, &self.sd_root);
        // A value in use that the card does not have, or a folder inside another, is offered
        // too: the list opens on it, and it can be kept.
        for family in self.settings.font_families() {
            if !family.is_empty() && !self.fonts_available.contains(family) {
                self.fonts_available.push(family.clone());
            }
        }
        if self.settings.books_folder_index(&self.folders_available).is_none() {
            self.folders_available.push(self.settings.books_folder().to_string());
        }
        // A family that did not load may have been fixed on the card: try it again.
        if self.card_font.as_ref().is_some_and(|(_, font)| font.is_none()) {
            self.card_font = None;
        }
    }

    /// Reads the book of the home screen: the newest recent one still on the card, with the
    /// thumbnail of its cover if one was made while the book was read (as `HomeState` only
    /// picks a thumbnail; [`Self::idle`] makes it).
    pub(crate) fn load_home(&mut self) {
        let previous = self.home.take();
        self.home = self.recent.first_present().map(|book| {
            let thumbnail = book_dir(&self.data_root, &book.source).join(crate::book::cover::THUMBNAIL_FILE);
            // The title and author are read from the book again only when it changed, as the C++
            // metadata cache is checked against the file.
            let stamp = self.storage.metadata(&book.source.path).ok().and_then(|meta| Some((meta.len, meta.modified?)));
            let (title, author) = match previous {
                Some(home) if home.source == book.source && home.stamp.is_some() && home.stamp == stamp => {
                    (home.title, home.author)
                }
                _ => {
                    let zip = crate::book::zip_limits(&self.limits);
                    let metadata = paperust_formats::cover::book_metadata(&book.source, zip);
                    (metadata.title, metadata.author)
                }
            };
            HomeBook {
                source: book.source,
                title,
                author,
                stamp,
                thumbnail: self.storage.is_file(&thumbnail).then_some(thumbnail),
            }
        });
    }

    /// The home screen as drawn now.
    pub(crate) fn home_view(&self, language: crate::strings::Language) -> paperust_ui::HomeView<'static> {
        let t = |text: Text| text.get(language);
        let book = self.home.as_ref();
        paperust_ui::HomeView {
            brand: BRAND,
            title: book.map_or_else(String::new, |book| {
                paperust_ui::copy_utf8_safe(&book.title, paperust_ui::MAX_TITLE_BYTES)
            }),
            author: book.map_or_else(String::new, |book| {
                paperust_ui::copy_utf8_safe(&book.author, paperust_ui::MAX_AUTHOR_BYTES)
            }),
            has_book: book.is_some(),
            has_cover: false,
            title_font_id: None,
            // Unknown or without a gauge: "--%", as C++ shows an unknown charge.
            battery_percent: self.battery.flatten().map_or(-1, i32::from),
            battery_charging: false,
            labels: [t(Text::Read), t(Text::Library), t(Text::Apps), t(Text::Settings)],
            no_book: t(Text::NoBookOpen),
            no_cover: t(Text::NoCover),
            hint: t(Text::PressLibraryToExplore),
        }
    }

    /// Draws the home screen: the cover into the card first, as `HomeState` does.
    pub(crate) fn draw_home(&mut self, canvas: &mut Canvas) {
        let mut view = self.home_view(self.settings.language());
        if let Some(path) = self.home.as_ref().and_then(|book| book.thumbnail.clone()) {
            let card = paperust_ui::CardDimensions::calculate(canvas.screen_width(), canvas.screen_height());
            let area = card.cover_area();
            canvas.clear_screen(self.theme.paper);
            canvas.clear_area(area.x, area.y, area.width, area.height, 0xFF);
            let bitmap = self
                .storage
                .open(&path)
                .ok()
                .and_then(|file| paperust_image::BmpReader::new(std::io::BufReader::new(file), false).ok())
                .filter(|bitmap| {
                    bitmap.bpp() == 1
                        && bitmap.is_top_down()
                        && bitmap.has_complete_pixel_data()
                        && bitmap.width() <= area.width
                        && bitmap.height() <= area.height
                });
            if let Some(mut bitmap) = bitmap {
                let (width, height) = (bitmap.width(), bitmap.height());
                let x = area.x + (area.width - width) / 2;
                let y = area.y + (area.height - height) / 2;
                canvas.draw_bitmap(&mut bitmap, x, y, width, height);
                view.has_cover = true;
            } else if let Some(book) = &mut self.home {
                // A thumbnail that does not draw is not tried again until home is entered.
                book.thumbnail = None;
            }
        }
        paperust_ui::draw_home(canvas, &self.theme, &view);
    }

    pub(crate) fn app_context(&self) -> crate::apps::Context<'_> {
        crate::apps::Context {
            storage: &*self.storage,
            data_root: &self.data_root,
            language: self.settings.language(),
            has_touch: self.has_touch,
            theme: &self.theme,
        }
    }
}
