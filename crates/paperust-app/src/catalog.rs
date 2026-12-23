//! A book catalog on the network joined (OPDS): its feeds as lists of folders and books, the
//! search, the formats of a book and its download into the books folder.
//!
//! The platform does the requests ([`crate::Shell::catalog_request`]) with
//! `paperust_net::opds::net::Driver` and answers with [`crate::NetEvent::Catalog`]. A long feed
//! comes in windows ("More"); the pages passed are kept for Back as far as the memory of the board
//! allows and asked for again otherwise.

use std::fmt::Write;
use std::sync::atomic::{AtomicU32, Ordering};

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_net::opds::net::{Failure, Job, Update};
use paperust_net::opds::{Download, Entry, Kind, Page};
use paperust_platform::Button;
use paperust_ui::list::MARGIN;
use paperust_ui::{KeyboardLayout, KeyboardView, ListState, Mark, Rect, Row, RowSource, Theme};

use crate::catalogs::Catalog;
use crate::networks::{KeyboardInput, draw_keyboard, keyboard, keyboard_button, keyboard_tap};
use crate::screens::{Event, Transition};
use crate::strings::{Language, Text};

/// Pages Back goes through; an older one is forgotten.
const MAX_HISTORY: usize = 32;
/// Bytes of the addresses of those pages, which a server may make long.
const MAX_HISTORY_BYTES: usize = 8 * 1024;
/// The bar of a download is drawn again after this many thousandths more.
const DOWNLOAD_STEP: u64 = 50;
/// Without a size from the server, the bytes are shown again after this many more.
const DOWNLOAD_BYTES_STEP: u64 = 512 * 1024;

/// A request to a catalog: what `paperust_net::opds::net` needs of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogRequest {
    /// Tells its answer from that of an earlier request; never given twice.
    pub id: u32,
    pub catalog: Catalog,
    pub job: Job,
}

impl CatalogRequest {
    fn new(catalog: &Catalog, job: Job) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), catalog: catalog.clone(), job }
    }

    /// The user and the password for the catalog's own server, if it has them.
    pub fn credentials(&self) -> Option<paperust_net::fetch::Basic> {
        self.catalog.credentials()
    }
}

/// How much of a catalog a board keeps in memory.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Memory {
    /// Entries of a feed at a time.
    pub entries: usize,
    /// Bytes of the pages kept for Back.
    pub kept: usize,
}

/// A page passed, for Back.
#[derive(Debug)]
struct Visit {
    url: String,
    skip: usize,
    selected: usize,
    /// The page itself, while the memory allows.
    page: Option<Page>,
}

#[derive(Debug)]
enum Show {
    /// Waiting for a page; the row to select on it.
    Loading {
        selected: usize,
    },
    /// The page: "Back", the entries, then what goes on from it.
    Page(ListState),
    /// The formats of the book in the row: "Back", then the formats.
    Book {
        row: usize,
        list: ListState,
    },
    /// The words to search for.
    Words(Box<KeyboardView>),
    /// The format `format` of the book in the row on its way; `shown` tells when to draw again.
    Receiving {
        row: usize,
        format: usize,
        received: u64,
        total: Option<u64>,
        shown: u64,
    },
    Saved {
        row: usize,
        path: String,
    },
    /// `book`: the book in the row and its format, if it was a download; `selected`: the row to
    /// select on the page otherwise.
    Failed {
        selected: usize,
        failure: Failure,
        job: Box<Job>,
        book: Option<(usize, usize)>,
    },
}

/// What a row after the entries does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Further {
    /// The next window of this feed.
    More,
    /// The next feed.
    Next,
    Search,
}

fn further(page: &Page) -> impl Iterator<Item = Further> + use<> {
    let next = if page.left > 0 { Some(Further::More) } else { page.next.as_ref().map(|_| Further::Next) };
    next.into_iter().chain(page.search.as_ref().map(|_| Further::Search))
}

struct PageRows<'a> {
    page: &'a Page,
    language: Language,
}

impl RowSource for PageRows<'_> {
    fn len(&self) -> usize {
        1 + self.page.entries.len() + further(self.page).count()
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(index) = index.checked_sub(1) else {
            row.label.push_str(Text::Back.get(self.language));
            return;
        };
        let Some(Entry { title, author, kind }) = self.page.entries.get(index) else {
            let text = match further(self.page).nth(index - self.page.entries.len()) {
                Some(Further::More) => Text::MoreEntries,
                Some(Further::Next) => Text::NextPart,
                Some(Further::Search) => Text::Search,
                None => return,
            };
            row.label.push_str(text.get(self.language));
            return;
        };
        row.label.push_str(if title.is_empty() { "..." } else { title });
        if matches!(kind, Kind::Feed(_)) {
            row.mark = Mark::Chevron;
        } else if !author.is_empty() {
            let _ = write!(row.label, " - {author}");
        }
    }
}

struct FormatRows<'a> {
    formats: &'a [Download],
    language: Language,
}

impl RowSource for FormatRows<'_> {
    fn len(&self) -> usize {
        1 + self.formats.len()
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(index) = index.checked_sub(1) else {
            row.label.push_str(Text::Back.get(self.language));
            return;
        };
        let Some(download) = self.formats.get(index) else { return };
        let name = download.format.extension().to_ascii_uppercase();
        if !download.label.to_ascii_uppercase().contains(&name) {
            row.label.push_str(&name);
            row.label.push(' ');
        }
        row.label.push_str(&download.label);
        if let Some(size) = download.size {
            row.note = megabytes(size, self.language);
        }
    }
}

/// `1.2 MB`, rounded up.
fn megabytes(bytes: u64, language: Language) -> String {
    let tenths = bytes.div_ceil(100_000);
    format!("{}.{} {}", tenths / 10, tenths % 10, Text::Megabytes.get(language))
}

/// The screen of a catalog.
#[derive(Debug)]
pub(crate) struct Browser {
    catalog: Catalog,
    memory: Memory,
    /// False after the link was lost.
    pub link: bool,
    request: Option<CatalogRequest>,
    page: Page,
    /// The pages before this one; empty on the first.
    history: Vec<Visit>,
    show: Show,
    /// Replaces the title after a book that cannot be opened was chosen.
    notice: Option<Text>,
}

impl Browser {
    /// Asks for the first page of `catalog`.
    pub(crate) fn new(catalog: Catalog, memory: Memory) -> Self {
        let job = Job::Page { url: catalog.url.clone(), skip: 0, count: memory.entries };
        Self {
            request: Some(CatalogRequest::new(&catalog, job)),
            catalog,
            memory,
            link: true,
            page: Page::default(),
            history: Vec::new(),
            show: Show::Loading { selected: 1 },
            notice: None,
        }
    }

    /// The request the platform should be doing.
    pub(crate) fn request(&self) -> Option<&CatalogRequest> {
        self.request.as_ref().filter(|_| self.link)
    }

    fn ask(&mut self, job: Job) {
        self.request = Some(CatalogRequest::new(&self.catalog, job));
    }

    /// Goes on to the page `job` gives, from the row `selected` of this one.
    fn go(&mut self, job: Job, selected: usize) -> Transition {
        let page = std::mem::take(&mut self.page);
        if self.history.len() >= MAX_HISTORY {
            self.history.remove(0);
        }
        self.history.push(Visit { url: page.url.clone(), skip: page.skipped, selected, page: Some(page) });
        while self.history.len() > 1
            && self.history.iter().map(|visit| visit.url.len()).sum::<usize>() > MAX_HISTORY_BYTES
        {
            self.history.remove(0);
        }
        // The newest pages are kept.
        let mut kept = 0;
        for visit in self.history.iter_mut().rev() {
            kept += visit.page.as_ref().map_or(0, Page::bytes);
            if kept > self.memory.kept {
                visit.page = None;
            }
        }
        self.show = Show::Loading { selected: 1 };
        self.ask(job);
        Transition::Redraw(RefreshMode::Half)
    }

    /// Back to the page before; leaves the catalog from the first one.
    fn go_back(&mut self) -> Transition {
        self.request = None;
        let Some(Visit { url, skip, selected, page }) = self.history.pop() else { return Transition::Pop };
        match page {
            Some(page) => {
                self.page = page;
                self.show = Show::Page(ListState::at(selected));
            }
            None => {
                // Not beside the one that comes.
                self.page = Page::default();
                self.show = Show::Loading { selected };
                self.ask(Job::Page { url, skip, count: self.memory.entries });
            }
        }
        Transition::Redraw(RefreshMode::Half)
    }

    /// The Back key.
    pub(crate) fn back(&mut self) -> Transition {
        self.notice = None;
        let page = |row: usize| Show::Page(ListState::at(row));
        self.show = match &self.show {
            Show::Loading { .. } | Show::Page(_) | Show::Failed { book: None, .. } => return self.go_back(),
            Show::Book { row, .. } | Show::Saved { row, .. } => page(*row),
            Show::Words(_) => page(PageRows { page: &self.page, language: Language::English }.len() - 1),
            Show::Receiving { row, format, .. } | Show::Failed { book: Some((row, format)), .. } => {
                Show::Book { row: *row, list: ListState::at(format + 1) }
            }
        };
        self.request = None;
        Transition::Redraw(RefreshMode::Half)
    }

    fn formats(&self, row: usize) -> &[Download] {
        match row.checked_sub(1).and_then(|index| self.page.entries.get(index)) {
            Some(Entry { kind: Kind::Book(formats), .. }) => formats,
            _ => &[],
        }
    }

    /// Power, Confirm or a tap on the row `row` of the list on the screen.
    fn choose(&mut self, row: usize, language: Language) -> Transition {
        self.notice = None;
        if row == 0 {
            return self.back();
        }
        let count = self.memory.entries;
        if let Show::Book { row: book, .. } = self.show {
            return self.download(book, row - 1);
        }
        let entries = self.page.entries.len();
        match self.page.entries.get(row - 1).map(|entry| &entry.kind) {
            Some(Kind::Feed(url)) => {
                let job = Job::Page { url: url.clone(), skip: 0, count };
                return self.go(job, row);
            }
            Some(Kind::Book(_)) => self.show = Show::Book { row, list: ListState::at(1) },
            Some(Kind::Other) => {
                self.notice = Some(Text::NoFormat);
                return Transition::Redraw(RefreshMode::Fast);
            }
            None => match further(&self.page).nth(row - 1 - entries) {
                Some(Further::More) => {
                    let job = Job::Page { url: self.page.url.clone(), skip: self.page.skipped + entries, count };
                    return self.go(job, row);
                }
                Some(Further::Next) => {
                    let Some(url) = self.page.next.clone() else { return Transition::Stay };
                    return self.go(Job::Page { url, skip: 0, count }, row);
                }
                Some(Further::Search) => {
                    let mut view = keyboard(Text::Search, language, b"", false);
                    view.layout = KeyboardLayout::Search;
                    self.show = Show::Words(view);
                }
                None => return Transition::Stay,
            },
        }
        Transition::Redraw(RefreshMode::Half)
    }

    /// Downloads the format `format` of the book in the row `row`.
    fn download(&mut self, row: usize, format: usize) -> Transition {
        let Some(download) = self.formats(row).get(format) else { return Transition::Stay };
        let (url, total) = (download.url.clone(), download.size);
        let format_wanted = download.format;
        let (author, title) =
            self.page.entries.get(row - 1).map(|book| (book.author.clone(), book.title.clone())).unwrap_or_default();
        self.show = Show::Receiving { row, format, received: 0, total, shown: 0 };
        self.ask(Job::Book { url, format: format_wanted, author, title });
        Transition::Redraw(RefreshMode::Half)
    }

    /// The key under the cursor of the search: a character, Backspace or Confirm.
    fn press_key(&mut self) -> Transition {
        let Show::Words(view) = &mut self.show else { return Transition::Stay };
        if !view.confirm_key() {
            return Transition::Redraw(RefreshMode::Fast);
        }
        let words = String::from_utf8_lossy(view.input()).trim().to_string();
        let Some(search) = self.page.search.clone().filter(|_| !words.is_empty()) else { return Transition::Stay };
        let job = Job::Search { base: self.page.url.clone(), search, words, count: self.memory.entries };
        let row = PageRows { page: &self.page, language: Language::English }.len() - 1;
        self.go(job, row)
    }

    /// Power, Confirm or a tap where there is no list: again after a failure, otherwise as Back.
    fn press(&mut self) -> Transition {
        let Show::Failed { job, book, selected, .. } = &self.show else { return self.back() };
        let (job, selected) = ((**job).clone(), *selected);
        if let Some((row, format)) = *book {
            return self.download(row, format);
        }
        self.show = Show::Loading { selected };
        self.ask(job);
        Transition::Redraw(RefreshMode::Half)
    }

    pub(crate) fn event(&mut self, event: Event, view: &View, theme: &Theme, language: Language) -> Transition {
        let press = event.is_short(Button::Power) || event.is_short(Button::Confirm);
        let rows = match &self.show {
            Show::Book { row, .. } => 1 + self.formats(*row).len(),
            _ => PageRows { page: &self.page, language }.len(),
        };
        match (&mut self.show, event) {
            (_, Event::Back) => self.back(),
            (Show::Page(list) | Show::Book { list, .. }, event) => {
                let moved = match (&event, event.list_step(), event.list_page()) {
                    (Event::Tap { y, .. }, ..) => {
                        let Some(row) = list.row_at(*y) else { return Transition::Stay };
                        list.selected = row;
                        return self.choose(row, language);
                    }
                    _ if press => {
                        let row = list.selected;
                        return self.choose(row, language);
                    }
                    (_, Some(down), _) => list.step(down, rows),
                    // Sliding a list up brings the rows below.
                    (_, _, Some(down)) => list.page(down),
                    _ => false,
                };
                if !moved {
                    return Transition::Stay;
                }
                self.notice = None;
                Transition::Redraw(RefreshMode::Fast)
            }
            (Show::Words(keys), event) => {
                let input = match event {
                    Event::Button(event) => keyboard_button(keys, event),
                    Event::Tap { x, y } => keyboard_tap(keys, view, theme, x, y),
                    _ => KeyboardInput::Nothing,
                };
                match input {
                    KeyboardInput::Moved => Transition::Redraw(RefreshMode::Fast),
                    KeyboardInput::Press => self.press_key(),
                    KeyboardInput::Back => self.back(),
                    KeyboardInput::Nothing => Transition::Stay,
                }
            }
            (_, Event::Tap { .. }) => self.press(),
            _ if press => self.press(),
            _ => Transition::Stay,
        }
    }

    /// The link went down (`false`) or came back: a request under way starts anew then.
    pub(crate) fn link(&mut self, up: bool) -> Transition {
        if self.link == up {
            return Transition::Stay;
        }
        self.link = up;
        if let Show::Receiving { received, shown, .. } = &mut self.show {
            (*received, *shown) = (0, 0);
        }
        // A list on the screen does not need the link until something is chosen.
        if self.request.is_some() { Transition::Redraw(RefreshMode::Half) } else { Transition::Stay }
    }

    /// News of the request `id`; that of an earlier one is ignored.
    pub(crate) fn update(&mut self, id: u32, update: Update) -> Transition {
        let Some(request) = self.request.take_if(|request| request.id == id) else { return Transition::Stay };
        match update {
            Update::Progress { received: now, total: size } => {
                self.request = Some(request);
                let Show::Receiving { received, total, shown, .. } = &mut self.show else { return Transition::Stay };
                *received = now;
                *total = size.or(*total);
                let (done, step) = match *total {
                    Some(total) => (now.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0), DOWNLOAD_STEP),
                    None => (now, DOWNLOAD_BYTES_STEP),
                };
                if done < *shown + step {
                    return Transition::Stay;
                }
                *shown = done;
                return Transition::Redraw(RefreshMode::Fast);
            }
            Update::Page(page) => {
                let selected = if let Show::Loading { selected } = self.show { selected } else { 1 };
                self.page = *page;
                self.show = Show::Page(ListState::at(selected));
            }
            Update::Saved { path } => {
                let Show::Receiving { row, .. } = self.show else { return Transition::Stay };
                self.show = Show::Saved { row, path };
            }
            Update::Failed(failure) => {
                let book = match self.show {
                    Show::Receiving { row, format, .. } => Some((row, format)),
                    _ => None,
                };
                let selected = if let Show::Loading { selected } = self.show { selected } else { 1 };
                self.show = Show::Failed { selected, failure, job: Box::new(request.job), book };
            }
        }
        Transition::Redraw(RefreshMode::Half)
    }

    pub(crate) fn draw(&mut self, canvas: &mut Canvas, theme: &Theme, language: Language) {
        let t = |text: Text| text.get(language);
        let name = if self.page.title.is_empty() { self.catalog.shown() } else { &self.page.title };
        let waiting = self.request.is_some();
        let mut lines: Vec<String> = Vec::new();
        let mut bar = None;
        let hint = match &mut self.show {
            Show::Page(list) => {
                let title = self.notice.map_or(name, t);
                let rows = PageRows { page: &self.page, language };
                list.draw(canvas, theme, title, &rows, "", t(Text::HintOpen));
                return;
            }
            Show::Words(view) => return draw_keyboard(canvas, theme, view, language),
            Show::Book { row, list } => {
                let Some(book) = self.page.entries.get(*row - 1) else { return };
                return draw_book(canvas, theme, language, book, list);
            }
            _ if waiting && !self.link => {
                lines.push(t(Text::LinkLost).into());
                Text::HintStopCalibre
            }
            Show::Loading { .. } => {
                lines.push(t(Text::LoadingCatalog).into());
                Text::HintStopCalibre
            }
            Show::Receiving { row, received, total, .. } => {
                lines.push(self.page.entries.get(*row - 1).map(|book| book.title.clone()).unwrap_or_default());
                let mut size = megabytes(*received, language);
                if let Some(total) = *total {
                    let _ = write!(size, " / {}", megabytes(total, language));
                    bar = received.min(&mut total.clone()).saturating_mul(1000).checked_div(total);
                }
                lines.push(size);
                Text::HintStopCalibre
            }
            Show::Saved { path, .. } => {
                lines.extend([t(Text::BookSaved).to_string(), path.clone()]);
                Text::HintReturn
            }
            Show::Failed { failure, .. } => {
                let text = match failure {
                    Failure::Address | Failure::Network => Text::CatalogUnreachable,
                    Failure::Tls => Text::CatalogNeedsTls,
                    Failure::Password => Text::CatalogPassword,
                    Failure::Status(_) => Text::CatalogRefused,
                    Failure::NotACatalog => Text::NotACatalog,
                    Failure::NotTheBook => Text::NotTheBook,
                    Failure::TooLarge => Text::CatalogTooLarge,
                    Failure::Full => Text::CardFull,
                    Failure::Card => Text::BookNotStored,
                };
                let mut line = t(text).to_string();
                if let Failure::Status(status) = failure {
                    let _ = write!(line, " {status}");
                }
                lines.push(line);
                Text::HintTryAgain
            }
        };
        canvas.clear_screen(theme.paper);
        let (ui, small) = (theme.metrics.ui_font, theme.metrics.small_font);
        let (width, height) = (canvas.screen_width(), canvas.screen_height());
        let line = canvas.line_height(ui);
        canvas.draw_text(ui, MARGIN, MARGIN, name, true, paperust_fonts::Style::Bold);
        canvas.fill_rect(MARGIN, MARGIN + line + 4, width - 2 * MARGIN, 1, theme.ink);
        let mut y = height / 2 - 80;
        for text in &lines {
            y += paperust_ui::draw_centered_text(canvas, theme, y, text).max(1) * line + 10;
        }
        if let Some(done) = bar {
            paperust_ui::draw_progress(canvas, theme, y, done as i32, 1000);
        }
        let footer_y = height - canvas.line_height(small) - MARGIN;
        canvas.draw_text(small, MARGIN, footer_y, t(hint), true, paperust_fonts::Style::Regular);
    }
}

/// The book on the screen: its title and author over the list of its formats.
fn draw_book(canvas: &mut Canvas, theme: &Theme, language: Language, book: &Entry, list: &mut ListState) {
    let (ui, small) = (theme.metrics.ui_font, theme.metrics.small_font);
    canvas.clear_screen(theme.paper);
    let (width, height, line) = (canvas.screen_width(), canvas.screen_height(), canvas.line_height(ui));
    let mut y = MARGIN;
    for text in [&book.title, &book.author] {
        y += paperust_ui::draw_centered_text(canvas, theme, y, text) * line + 4;
    }
    canvas.fill_rect(MARGIN, y, width - 2 * MARGIN, 1, theme.ink);
    y += 8;
    let footer_y = height - canvas.line_height(small) - MARGIN;
    let formats = if let Kind::Book(formats) = &book.kind { formats.as_slice() } else { &[] };
    let area = Rect { x: 0, y, width, height: footer_y - y };
    list.draw_rows(canvas, theme, area, &FormatRows { formats, language }, "");
    let hint = Text::HintDownloadBook.get(language);
    canvas.draw_text(small, MARGIN, footer_y, hint, true, paperust_fonts::Style::Regular);
}
