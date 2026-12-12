//! The application: a file browser and a book reader, driven by three buttons.
//!
//! Browser: Up and Down move the selection, a short Power press opens it. Reader: a short Up
//! or Down press turns the page, holding Up or Down jumps to the previous or next chapter, a
//! short Power press opens the book menu: back to reading, to the library, to the reading
//! settings, or to a chapter of the table of contents. Holding Power sends the device to sleep
//! from anywhere. The open book and the page are remembered, so the device wakes up where
//! the reader stopped.

use std::path::PathBuf;

use paperust_gfx::Renderer;
use paperust_platform::{Button, InputEvent, RefreshMode};

use crate::Action;
use crate::browser::{Browser, Opened};
use crate::library::LastBook;
use crate::list::{ListState, Row};
use crate::reader::Reader;
use crate::screens::draw_message;
use crate::settings::Settings;

/// A half refresh replaces the fast one after this many page turns, to clear ghosting.
const TURNS_PER_CLEAN_REFRESH: u32 = 10;

/// Rows of the book menu before the chapters.
const MENU_CONTINUE: usize = 0;
const MENU_LIBRARY: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_FIRST_CHAPTER: usize = 3;
/// First row of the settings screen; the settings follow it.
const SETTINGS_BACK: usize = 0;

enum State {
    Browser,
    Reader(Box<Reader>),
    /// The menu of the open book: continue, library, settings, table of contents.
    BookMenu(Box<Reader>, ListState),
    /// The reading settings being edited; they apply when the screen is left.
    Settings(Box<Reader>, ListState, Settings),
    /// A message on screen says that the book is being laid out again; [`Shell::settle`] does
    /// it.
    Reopening(paperust_formats::BookSource),
    /// An error message; any button returns to the browser.
    Message,
}

pub struct Shell {
    data_root: PathBuf,
    last_book: LastBook,
    settings: Settings,
    footer: String,
    browser: Browser,
    state: State,
    turns: u32,
}

impl Shell {
    /// `sd_root` is the mount point of the SD card; working files go to `.paperust` on it.
    pub fn new(sd_root: impl Into<PathBuf>, footer: impl Into<String>) -> Self {
        let sd_root = sd_root.into();
        let data_root = sd_root.join(".paperust");
        Self {
            last_book: LastBook::new(&data_root, &sd_root),
            settings: Settings::load(&data_root),
            data_root,
            footer: footer.into(),
            browser: Browser::new(&sd_root),
            state: State::Browser,
            turns: 0,
        }
    }

    /// Draws the first screen, also after waking from sleep: the book that was open, on its
    /// page, or the browser.
    pub fn start(&mut self, renderer: &mut Renderer) -> Action {
        if matches!(self.state, State::Browser)
            && let Some(source) = self.last_book.load()
        {
            match Reader::open(&source, &self.data_root, renderer, &self.settings) {
                Ok(reader) => self.state = State::Reader(Box::new(reader)),
                // A book that no longer opens is forgotten; the browser shows instead.
                Err(_) => self.last_book.clear(),
            }
        }
        self.redraw(renderer, RefreshMode::Full)
    }

    /// Uses time without input: lays out more of the open book. Returns whether calling again
    /// would do more work; the platform may rest when it does not.
    pub fn idle(&mut self) -> bool {
        match &mut self.state {
            State::Reader(reader) | State::BookMenu(reader, _) | State::Settings(reader, ..) => {
                reader.idle().unwrap_or(false)
            }
            _ => false,
        }
    }

    fn redraw(&mut self, renderer: &mut Renderer, mode: RefreshMode) -> Action {
        let drawn = match &mut self.state {
            State::Browser => {
                self.browser.draw(renderer, &self.footer);
                Ok(())
            }
            State::Reader(reader) => reader.draw(renderer),
            State::BookMenu(reader, list) => {
                let mut rows = vec![
                    Row::with_note("Continue reading", format!("{}", reader.page_index() + 1)),
                    Row::new("Library"),
                    Row::new("Settings"),
                ];
                rows.extend(reader.sections().iter().enumerate().map(|(index, section)| {
                    let title =
                        if section.title.is_empty() { format!("Section {}", index + 1) } else { section.title.clone() };
                    Row::with_note(title, format!("{}", section.page + 1))
                }));
                let footer = if reader.is_complete() {
                    "Up/Down: move, Power: open, hold: sleep"
                } else {
                    "Up/Down: move, Power: open, hold: sleep    (chapters are still being found)"
                };
                list.draw(renderer, &reader.source().name(), &rows, "", footer);
                Ok(())
            }
            State::Settings(_, list, edited) => {
                let changed = *edited != self.settings;
                let mut rows = vec![Row::new(if changed { "Apply and return to the book" } else { "Back" })];
                rows.extend((0..edited.len()).map(|index| {
                    let (label, value) = edited.row(index);
                    Row::with_note(label, value)
                }));
                list.draw(renderer, "Reading settings", &rows, "", "Up/Down: move, Power: change, hold: sleep");
                Ok(())
            }
            State::Message | State::Reopening(_) => Ok(()),
        };
        match drawn {
            Ok(()) => Action::Refresh(mode),
            Err(message) => self.show_error(renderer, &message),
        }
    }

    fn show_error(&mut self, renderer: &mut Renderer, message: &str) -> Action {
        draw_message(renderer, "Cannot read", message);
        self.state = State::Message;
        Action::Refresh(RefreshMode::Half)
    }

    fn open_selected(&mut self, renderer: &mut Renderer) -> Action {
        match self.browser.open_selected() {
            Opened::Nothing => Action::None,
            Opened::Folder => self.redraw(renderer, RefreshMode::Fast),
            Opened::Failed(message) => self.show_error(renderer, &message),
            Opened::Book(source) => match Reader::open(&source, &self.data_root, renderer, &self.settings) {
                Ok(reader) => {
                    // Remember the book first, so that even a power loss returns to it.
                    let _ = self.last_book.save(reader.source());
                    self.state = State::Reader(Box::new(reader));
                    self.turns = 0;
                    self.redraw(renderer, RefreshMode::Half)
                }
                Err(message) => self.show_error(renderer, &message),
            },
        }
    }

    /// Turns the page, or with `chapter` jumps to the neighbouring chapter.
    fn turn_page(&mut self, renderer: &mut Renderer, forward: bool, chapter: bool) -> Action {
        let State::Reader(reader) = &mut self.state else { return Action::None };
        let moved = if chapter { reader.jump_chapter(forward) } else { reader.turn(forward) };
        match moved {
            Ok(false) => Action::None,
            Ok(true) => {
                self.turns += 1;
                // Saved on every turn, so that even a power loss keeps the place.
                reader.save_position();
                // A chapter start is a new scene: clean the panel.
                let clean = chapter || self.turns.is_multiple_of(TURNS_PER_CLEAN_REFRESH);
                self.redraw(renderer, if clean { RefreshMode::Half } else { RefreshMode::Fast })
            }
            Err(message) => self.show_error(renderer, &message),
        }
    }

    pub fn handle(&mut self, renderer: &mut Renderer, event: InputEvent) -> Action {
        if event == InputEvent::LongPress(Button::Power) {
            if let State::Reader(reader) | State::BookMenu(reader, _) | State::Settings(reader, ..) = &self.state {
                reader.save_position();
            }
            draw_message(renderer, "Sleeping", "Hold Power to wake");
            return Action::Sleep;
        }
        let short_power = event == InputEvent::Release { button: Button::Power, long: false };
        match &mut self.state {
            State::Browser => match event {
                InputEvent::Press(Button::Up | Button::Down) => {
                    if self.browser.step(event == InputEvent::Press(Button::Down)) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => self.open_selected(renderer),
                _ => Action::None,
            },
            // Pages turn on release, so that holding a button can mean something else.
            State::Reader(reader) => match event {
                InputEvent::Release { button: Button::Down, long: false } => self.turn_page(renderer, true, false),
                InputEvent::Release { button: Button::Up, long: false } => self.turn_page(renderer, false, false),
                InputEvent::LongPress(Button::Down) => self.turn_page(renderer, true, true),
                InputEvent::LongPress(Button::Up) => self.turn_page(renderer, false, true),
                _ if short_power => {
                    reader.save_position();
                    // The menu opens on the current chapter, or on "Continue reading".
                    let selected = reader.current_section().map_or(MENU_CONTINUE, |index| MENU_FIRST_CHAPTER + index);
                    self.open_book_menu(renderer, ListState::at(selected))
                }
                _ => Action::None,
            },
            State::BookMenu(reader, list) => match event {
                InputEvent::Press(Button::Up | Button::Down) => {
                    let rows = MENU_FIRST_CHAPTER + reader.sections().len();
                    if list.step(event == InputEvent::Press(Button::Down), rows) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power => {
                    let selected = list.selected;
                    self.choose_in_book_menu(renderer, selected)
                }
                _ => Action::None,
            },
            State::Settings(_, list, edited) => match event {
                InputEvent::Press(Button::Up | Button::Down) => {
                    if list.step(event == InputEvent::Press(Button::Down), 1 + edited.len()) {
                        self.redraw(renderer, RefreshMode::Fast)
                    } else {
                        Action::None
                    }
                }
                _ if short_power && list.selected == SETTINGS_BACK => self.leave_settings(renderer),
                _ if short_power => {
                    edited.cycle(list.selected - 1);
                    self.redraw(renderer, RefreshMode::Fast)
                }
                _ => Action::None,
            },
            State::Message => match event {
                InputEvent::Press(Button::Up | Button::Down) => {
                    self.state = State::Browser;
                    self.redraw(renderer, RefreshMode::Half)
                }
                _ if short_power => {
                    self.state = State::Browser;
                    self.redraw(renderer, RefreshMode::Half)
                }
                _ => Action::None,
            },
            // The platform settles this state before it reads the next event.
            State::Reopening(_) => Action::None,
        }
    }

    fn open_book_menu(&mut self, renderer: &mut Renderer, list: ListState) -> Action {
        self.state = match std::mem::replace(&mut self.state, State::Browser) {
            State::Reader(reader) => State::BookMenu(reader, list),
            other => other,
        };
        self.redraw(renderer, RefreshMode::Half)
    }

    fn choose_in_book_menu(&mut self, renderer: &mut Renderer, selected: usize) -> Action {
        let State::BookMenu(mut reader, list) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        if selected == MENU_LIBRARY {
            reader.save_position();
            self.last_book.clear();
            return self.redraw(renderer, RefreshMode::Half);
        }
        if selected == MENU_SETTINGS {
            self.state = State::Settings(reader, ListState::at(SETTINGS_BACK + 1), self.settings.clone());
            return self.redraw(renderer, RefreshMode::Half);
        }
        if selected >= MENU_FIRST_CHAPTER {
            let page = reader.sections().get(selected - MENU_FIRST_CHAPTER).map(|section| section.page as usize);
            match page.map(|page| reader.go_to(page)) {
                Some(Ok(true)) => reader.save_position(),
                Some(Err(message)) => return self.show_error(renderer, &message),
                // The chapter is not there any more: stay in the menu.
                _ => {
                    self.state = State::BookMenu(reader, list);
                    return Action::None;
                }
            }
        }
        self.state = State::Reader(reader);
        self.redraw(renderer, RefreshMode::Half)
    }

    /// Leaves the settings screen. Changed settings are saved and the book is laid out again,
    /// opening on the same place; unchanged settings return to the book menu.
    fn leave_settings(&mut self, renderer: &mut Renderer) -> Action {
        let State::Settings(reader, _, edited) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        if edited == self.settings {
            self.state = State::BookMenu(reader, ListState::at(MENU_SETTINGS));
            return self.redraw(renderer, RefreshMode::Half);
        }
        // The place is saved with its position in the chapter, which survives the new layout.
        reader.save_position();
        let source = reader.source().clone();
        drop(reader);
        self.settings = edited;
        // A failed write keeps the settings for this session only.
        let _ = self.settings.save(&self.data_root);
        // Finding the place again can take a minute deep in a large book: say so first.
        draw_message(renderer, "Applying settings", "Laying out the book again");
        self.state = State::Reopening(source);
        Action::Refresh(RefreshMode::Fast)
    }

    /// Finishes work that the screen drawn by the last action announced. The platform calls
    /// this after showing every action; it returns [`Action::None`] when nothing was pending.
    pub fn settle(&mut self, renderer: &mut Renderer) -> Action {
        if !matches!(self.state, State::Reopening(_)) {
            return Action::None;
        }
        let State::Reopening(source) = std::mem::replace(&mut self.state, State::Browser) else {
            return Action::None;
        };
        match Reader::open(&source, &self.data_root, renderer, &self.settings) {
            Ok(reader) => {
                reader.save_position();
                self.state = State::Reader(Box::new(reader));
                self.redraw(renderer, RefreshMode::Half)
            }
            Err(message) => self.show_error(renderer, &message),
        }
    }

    /// The selected row of the book menu.
    #[cfg(test)]
    fn menu_selection(&self) -> Option<usize> {
        match &self.state {
            State::BookMenu(_, list) | State::Settings(_, list, _) => Some(list.selected),
            _ => None,
        }
    }

    /// True while the menu of the open book or its settings screen is on screen.
    pub fn in_book_menu(&self) -> bool {
        matches!(self.state, State::BookMenu(..) | State::Settings(..))
    }

    /// Index of the chapter the open book is in.
    pub fn current_chapter(&self) -> Option<usize> {
        match &self.state {
            State::Reader(reader) | State::BookMenu(reader, _) | State::Settings(reader, ..) => {
                reader.current_section()
            }
            _ => None,
        }
    }

    /// True when the whole open book is laid out.
    pub fn book_is_complete(&self) -> bool {
        match &self.state {
            State::Reader(reader) | State::BookMenu(reader, _) | State::Settings(reader, ..) => reader.is_complete(),
            _ => false,
        }
    }

    /// Page shown by the reader and the number of pages laid out so far; `None` in the browser.
    pub fn reading_position(&self) -> Option<(usize, usize)> {
        match &self.state {
            State::Reader(reader) | State::BookMenu(reader, _) | State::Settings(reader, ..) => {
                Some((reader.page_index(), reader.pages_known()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paperust_fonts::builtin;
    use paperust_platform::Framebuffer;

    fn renderer() -> Renderer<'static> {
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        for (id, family) in builtin::families() {
            renderer.insert_font(*id, *family);
        }
        renderer
    }

    fn card(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-shell-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let paragraph = "Съешь же ещё этих мягких французских булок, да выпей чаю. The quick brown fox jumps.\n\n";
        std::fs::write(root.join("book.txt"), paragraph.repeat(400)).unwrap();
        std::fs::write(root.join("empty.txt"), "").unwrap();
        let section =
            "<section><title><p>Глава</p></title><p>Текст <emphasis>курсивом</emphasis> и обычный.</p></section>";
        let fb2 = format!(
            "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}</body></FictionBook>",
            section.repeat(3)
        );
        std::fs::write(root.join("novel.fb2"), fb2).unwrap();
        root
    }

    const POWER: Button = Button::Power;
    const DOWN: Button = Button::Down;
    const UP: Button = Button::Up;

    /// A short press: the press and the release. Returns what the application asked for.
    fn press(shell: &mut Shell, renderer: &mut Renderer, button: Button) -> Action {
        let pressed = shell.handle(renderer, InputEvent::Press(button));
        let released = shell.handle(renderer, InputEvent::Release { button, long: false });
        let shown = if pressed == Action::None { released } else { pressed };
        // As the platform does: work announced by the screen is finished after showing it.
        match shell.settle(renderer) {
            Action::None => shown,
            settled => {
                assert_eq!(shown, Action::Refresh(RefreshMode::Fast), "a message is shown before long work");
                settled
            }
        }
    }

    /// Leaves the open book through its menu: Power, down to "Library", Power.
    fn leave_book(shell: &mut Shell, renderer: &mut Renderer) -> Action {
        press(shell, renderer, Button::Power);
        assert!(shell.in_book_menu());
        while shell.menu_selection() != Some(MENU_LIBRARY) {
            press(shell, renderer, Button::Down);
        }
        press(shell, renderer, Button::Power)
    }

    /// A long press: the press, the long-press report and the release.
    fn hold(shell: &mut Shell, renderer: &mut Renderer, button: Button) -> Action {
        shell.handle(renderer, InputEvent::Press(button));
        let held = shell.handle(renderer, InputEvent::LongPress(button));
        shell.handle(renderer, InputEvent::Release { button, long: true });
        held
    }

    #[test]
    fn opens_a_book_and_turns_pages() {
        let root = card("read");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        assert_eq!(shell.start(&mut renderer), Action::Refresh(RefreshMode::Full));
        assert_eq!(shell.reading_position(), None);

        // The first entry is book.txt.
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        let (page, known) = shell.reading_position().unwrap();
        assert_eq!(page, 0);
        assert!(known >= 4, "the first batch lays out several pages, got {known}");
        let first_page = renderer.framebuffer().clone();

        assert_eq!(press(&mut shell, &mut renderer, UP), Action::None, "no page before the first");
        for turn in 1..=12 {
            let expected = if turn % 10 == 0 { RefreshMode::Half } else { RefreshMode::Fast };
            assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(expected), "turn {turn}");
        }
        let (page, known) = shell.reading_position().unwrap();
        assert_eq!(page, 12);
        assert!(known > 15, "pages are laid out ahead of the reader, got {known}");
        assert!(renderer.framebuffer() != &first_page, "another page is on screen");

        for _ in 0..12 {
            press(&mut shell, &mut renderer, UP);
        }
        assert_eq!(shell.reading_position().unwrap().0, 0);
        // The status bar now counts more pages, so compare with a fresh look at the first page.
        let back_on_first = renderer.framebuffer().clone();
        assert!(back_on_first != first_page, "the page count in the status bar grew");
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, UP);
        assert!(renderer.framebuffer() == &back_on_first, "going forth and back shows the same page");

        assert_eq!(leave_book(&mut shell, &mut renderer), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.reading_position(), None);
        assert!(root.join(".paperust/cache").is_dir(), "working files go to .paperust on the card");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_to_the_last_page_and_stops() {
        let root = card("end");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        let mut turns = 0;
        while press(&mut shell, &mut renderer, DOWN) != Action::None {
            turns += 1;
            assert!(turns < 2000, "the book must end");
        }
        let (page, known) = shell.reading_position().unwrap();
        assert_eq!(page + 1, known, "the last page is the last laid-out page");
        assert!(known > 50, "400 paragraphs make more than 50 pages, got {known}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn opens_an_fb2_book() {
        let root = card("fb2");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        // Entries: book.txt, empty.txt, novel.fb2.
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        // Three sections, each on its own page.
        assert_eq!(shell.reading_position(), Some((0, 3)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remembers_the_book_and_the_page_across_restarts() {
        let root = card("resume");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..7 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let page_seven = renderer.framebuffer().clone();
        let known_before = shell.reading_position().unwrap().1;
        // Going to sleep saves the place.
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power)), Action::Sleep);

        // A restart, as after deep sleep: the same book on the same page, without parsing.
        let mut shell = Shell::new(&root, "test");
        assert_eq!(shell.start(&mut renderer), Action::Refresh(RefreshMode::Full));
        assert_eq!(shell.reading_position(), Some((7, known_before)));
        assert!(renderer.framebuffer() == &page_seven, "the same page is shown");

        // Reading goes on past the pages laid out before the restart.
        for _ in 0..20 {
            assert_ne!(press(&mut shell, &mut renderer, DOWN), Action::None);
        }
        assert_eq!(shell.reading_position().unwrap().0, 27);

        // Idle time lays out the rest of the book.
        assert!(!shell.book_is_complete());
        let mut steps = 0;
        while shell.idle() {
            steps += 1;
            assert!(steps < 10_000);
        }
        assert!(shell.book_is_complete());
        let total = shell.reading_position().unwrap().1;

        // Leaving the book forgets it as the last book but keeps its page.
        leave_book(&mut shell, &mut renderer);
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        assert_eq!(shell.reading_position(), None, "the browser shows after the book was closed");
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position(), Some((27, total)), "the book opens on its page, fully laid out");
        assert!(shell.book_is_complete());
        assert!(!shell.idle(), "nothing is left to lay out");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn holding_up_or_down_jumps_between_chapters() {
        let root = card("chapters");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Абзац текста главы, достаточно длинный, чтобы занять несколько строк на экране читалки.</p>"
                    .repeat(60)
            )
        };
        let fb2 = format!(
            "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
            chapter("Первая"),
            chapter("Вторая"),
            chapter("Третья")
        );
        std::fs::write(root.join("novel.fb2"), fb2).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.reading_position().unwrap().0, 0);

        // Forward: the starts of the second and third chapters, found while laying out.
        assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half));
        let second = shell.reading_position().unwrap().0;
        assert!(second > 3, "the first chapter has several pages, the second starts on page {second}");
        hold(&mut shell, &mut renderer, DOWN);
        let third = shell.reading_position().unwrap().0;
        assert!(third > second + 3);
        // There is no chapter after the last one: the page stays.
        assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
        assert_eq!(shell.reading_position().unwrap().0, third);
        while shell.idle() {}
        assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
        assert_eq!(shell.reading_position().unwrap().0, third);

        // Backward: from inside a chapter to its start, then to the previous ones.
        press(&mut shell, &mut renderer, DOWN);
        hold(&mut shell, &mut renderer, UP);
        assert_eq!(shell.reading_position().unwrap().0, third);
        hold(&mut shell, &mut renderer, UP);
        assert_eq!(shell.reading_position().unwrap().0, second);
        press(&mut shell, &mut renderer, DOWN);
        hold(&mut shell, &mut renderer, UP);
        assert_eq!(shell.reading_position().unwrap().0, second, "from inside a chapter, back to its start");
        hold(&mut shell, &mut renderer, UP);
        assert_eq!(shell.reading_position().unwrap().0, 0);
        assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);

        // The chapter starts are kept with the pages: a restart jumps without parsing.
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        hold(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.reading_position().unwrap().0, second);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_book_menu_lists_chapters_and_jumps_to_them() {
        let root = card("menu");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Абзац текста главы, достаточно длинный, чтобы занять несколько строк на экране читалки.</p>"
                    .repeat(60)
            )
        };
        let fb2 = format!(
            "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
            chapter("Первая"),
            chapter("Вторая"),
            chapter("Третья")
        );
        std::fs::write(root.join("novel.fb2"), fb2).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        while shell.idle() {}
        press(&mut shell, &mut renderer, DOWN);
        let page_in_first = renderer.framebuffer().clone();

        // The menu opens on the current chapter; "Continue reading" returns to the same page.
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.menu_selection(), Some(MENU_FIRST_CHAPTER));
        assert_eq!(press(&mut shell, &mut renderer, UP), Action::Refresh(RefreshMode::Fast));
        press(&mut shell, &mut renderer, UP);
        press(&mut shell, &mut renderer, UP);
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu());
        assert_eq!(shell.reading_position().unwrap().0, 1);
        assert!(renderer.framebuffer() == &page_in_first);

        // Choosing the third chapter opens its first page.
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.menu_selection(), Some(MENU_FIRST_CHAPTER + 2));
        press(&mut shell, &mut renderer, POWER);
        let third = shell.reading_position().unwrap().0;
        assert!(third > 8 && !shell.in_book_menu());
        // From there the menu opens on the third chapter, and wraps to "Continue reading".
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.menu_selection(), Some(MENU_FIRST_CHAPTER + 2));
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));

        // Sleep from the menu keeps the place; the device wakes in the book.
        assert_eq!(hold(&mut shell, &mut renderer, POWER), Action::Sleep);
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        assert_eq!(shell.reading_position().unwrap().0, third);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Opens the settings from a book, presses Power on the given rows, and applies.
    fn change_settings(shell: &mut Shell, renderer: &mut Renderer, rows: &[usize]) -> Action {
        press(shell, renderer, POWER);
        while shell.menu_selection() != Some(MENU_SETTINGS) {
            press(shell, renderer, UP);
        }
        press(shell, renderer, POWER);
        for row in rows {
            while shell.menu_selection() != Some(*row) {
                press(shell, renderer, DOWN);
            }
            assert_eq!(press(shell, renderer, POWER), Action::Refresh(RefreshMode::Fast));
        }
        while shell.menu_selection() != Some(SETTINGS_BACK) {
            press(shell, renderer, DOWN);
        }
        press(shell, renderer, POWER)
    }

    #[test]
    fn changing_the_font_size_keeps_the_place_in_the_chapter() {
        let root = card("settings");
        let chapter = |title: &str| {
            format!(
                "<section><title><p>{title}</p></title>{}</section>",
                "<p>Абзац текста главы, достаточно длинный, чтобы занять несколько строк на экране читалки.</p>"
                    .repeat(80)
            )
        };
        let fb2 = format!(
            "<?xml version=\"1.0\"?><FictionBook><description><title-info><lang>ru</lang></title-info></description><body>{}{}{}</body></FictionBook>",
            chapter("Первая"),
            chapter("Вторая"),
            chapter("Третья")
        );
        std::fs::write(root.join("novel.fb2"), fb2).unwrap();
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, POWER);
        while shell.idle() {}
        // Go to the second chapter and half-way into it.
        hold(&mut shell, &mut renderer, DOWN);
        let chapter_start = shell.reading_position().unwrap().0;
        for _ in 0..chapter_start / 2 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let (page, total) = shell.reading_position().unwrap();
        assert_eq!(shell.current_chapter(), Some(1));

        // Font size is the first setting; two presses go from Small to Large.
        assert_eq!(change_settings(&mut shell, &mut renderer, &[1, 1]), Action::Refresh(RefreshMode::Half));
        assert!(!shell.in_book_menu(), "applying returns to the book");
        while shell.idle() {}
        let (large_page, large_total) = shell.reading_position().unwrap();
        assert!(large_total > total, "larger type makes more pages: {large_total} after {total}");
        assert_eq!(shell.current_chapter(), Some(1), "still in the second chapter");
        let (before, after) = (page * 1000 / total, large_page * 1000 / large_total);
        assert!(before.abs_diff(after) < 30, "about the same place: {before} and {after} thousandths");

        // The settings are saved: a restart uses them and opens on the same page.
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        assert_eq!(shell.reading_position(), Some((large_page, large_total)));

        // Back to Small: Large -> Extra small -> Small. The page is the old one, or next to it.
        change_settings(&mut shell, &mut renderer, &[1, 1]);
        while shell.idle() {}
        let (small_page, small_total) = shell.reading_position().unwrap();
        assert_eq!(small_total, total);
        assert!(small_page.abs_diff(page) <= 2, "page {small_page} after {page}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unchanged_settings_return_to_the_menu() {
        let root = card("nosettings");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, DOWN);
        let page = shell.reading_position().unwrap();
        // Change a setting and change it back: alignment has two values.
        change_settings(&mut shell, &mut renderer, &[2, 2]);
        assert!(shell.in_book_menu());
        assert_eq!(shell.menu_selection(), Some(MENU_SETTINGS));
        assert_eq!(shell.reading_position().unwrap(), page);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_book_without_chapters_has_a_menu_of_three_rows() {
        let root = card("plainmenu");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        press(&mut shell, &mut renderer, POWER);
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE));
        for _ in 0..3 {
            press(&mut shell, &mut renderer, DOWN);
        }
        assert_eq!(shell.menu_selection(), Some(MENU_CONTINUE), "three rows wrap around");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_book_without_chapters_ignores_chapter_jumps() {
        let root = card("nochapters");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..4 {
            press(&mut shell, &mut renderer, DOWN);
        }
        // A text file has no chapters: holding a button moves nowhere, laid out or not.
        assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
        assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);
        while shell.idle() {}
        assert_eq!(hold(&mut shell, &mut renderer, DOWN), Action::None);
        assert_eq!(hold(&mut shell, &mut renderer, UP), Action::None);
        assert_eq!(shell.reading_position().unwrap().0, 4);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_lost_page_file_does_not_lose_the_place() {
        let root = card("lost");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        for _ in 0..30 {
            press(&mut shell, &mut renderer, DOWN);
        }
        let page_thirty = renderer.framebuffer().clone();
        drop(shell);

        // The page file is gone, as after a power loss before it reached the card.
        for book in std::fs::read_dir(root.join(".paperust/cache")).unwrap().flatten() {
            std::fs::write(book.path().join("pages.bin"), b"").unwrap();
        }
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        assert_eq!(shell.reading_position().map(|(page, _)| page), Some(30));
        // Only the page count in the status bar may differ; compare after it settles.
        while shell.idle() {}
        press(&mut shell, &mut renderer, DOWN);
        press(&mut shell, &mut renderer, UP);
        let restored = renderer.framebuffer().clone();
        let mut reference = Shell::new(&root, "test");
        reference.start(&mut renderer);
        assert!(renderer.framebuffer() == &restored, "a restart shows the same page");
        assert!(restored != page_thirty || shell.book_is_complete());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_changed_book_is_laid_out_again() {
        let root = card("changed");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, POWER);
        while shell.idle() {}
        let total = shell.reading_position().unwrap().1;
        leave_book(&mut shell, &mut renderer);

        // Half of the text: the old pages must not be used.
        let text = std::fs::read_to_string(root.join("book.txt")).unwrap();
        std::fs::write(root.join("book.txt"), &text[..text.len() / 2]).unwrap();
        press(&mut shell, &mut renderer, POWER);
        while shell.idle() {}
        let shorter = shell.reading_position().unwrap().1;
        assert!(shorter < total && shorter > total / 3, "{shorter} pages after {total}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_books_from_archives() {
        let root = card("archives");
        let books = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/books"));
        for file in std::fs::read_dir(&root).unwrap().flatten() {
            std::fs::remove_file(file.path()).unwrap();
        }
        for archive in ["features.md.zip", "reference.fb2.zip", "reference.txt.zip"] {
            std::fs::copy(books.join(archive), root.join(archive)).unwrap();
        }
        std::fs::copy(books.join("reference.txt"), root.join("plain.txt")).unwrap();

        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        // Entries by name: features.md.zip, plain.txt, reference.fb2.zip, reference.txt.zip.
        let mut pages_laid_out = Vec::new();
        for _ in 0..4 {
            assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
            let (page, known) = shell.reading_position().expect("the entry opens as a book");
            assert_eq!(page, 0);
            pages_laid_out.push(known);
            press(&mut shell, &mut renderer, DOWN);
            assert_eq!(shell.reading_position().unwrap().0, 1, "the second page opens");
            leave_book(&mut shell, &mut renderer);
            press(&mut shell, &mut renderer, DOWN);
        }
        assert_eq!(pages_laid_out[1], pages_laid_out[3], "the zipped text file lays out like the plain one");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_empty_file_shows_a_message_and_returns() {
        let root = card("empty");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        press(&mut shell, &mut renderer, DOWN);
        assert_eq!(press(&mut shell, &mut renderer, POWER), Action::Refresh(RefreshMode::Half));
        assert_eq!(shell.reading_position(), None);
        assert_eq!(press(&mut shell, &mut renderer, DOWN), Action::Refresh(RefreshMode::Half), "any button goes back");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_long_power_press_sleeps_from_anywhere() {
        let root = card("sleep");
        let mut renderer = renderer();
        let mut shell = Shell::new(&root, "test");
        shell.start(&mut renderer);
        assert_eq!(shell.handle(&mut renderer, InputEvent::LongPress(Button::Power)), Action::Sleep);
        // The release of a long press must not open the selected entry.
        let release = InputEvent::Release { button: Button::Power, long: true };
        assert_eq!(shell.handle(&mut renderer, release), Action::None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
