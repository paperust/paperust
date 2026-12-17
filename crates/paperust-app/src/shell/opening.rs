//! Opening a book and the long work a message on the screen announces: finding the place in a
//! book being opened, laying it out again after the settings changed, laying it out to its end
//! for "Go to". The work runs in batches through [`Shell::settle`], with its progress on the
//! screen now and then.

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;

use super::Shell;
use crate::Action;
use crate::error::AppError;
use crate::reader::Reader;
use crate::screens::book_menu::{BookAction, BookMenu};
use crate::screens::draw_working;
use crate::screens::go_to::GoTo;
use crate::screens::home::Home;
use crate::screens::message::Working;
use crate::screens::reading::Reading;
use crate::strings::Text;

/// Long work that a message on screen announces.
pub(crate) enum Work {
    /// Lay out the book again after the settings changed, and open it on the same place.
    Reopen(paperust_formats::BookSource),
    /// Find the place in a book being opened, which can mean laying out much of it.
    Open(Box<Reader>, Opening),
    /// Lay out the whole book and show the "Go to" screen, whose percents need all the pages.
    LayOut(Box<Reader>),
}

/// Why a book is being opened, which decides what follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opening {
    /// Chosen to read; from the home screen, an error returns there.
    Book { from_home: bool },
    /// The last book, at start.
    Start,
    /// Again, after the settings changed.
    Settings,
}

impl Work {
    /// Title and hint of the screen shown while the work goes on.
    fn texts(&self) -> (Text, Text) {
        match self {
            Work::Reopen(_) | Work::Open(_, Opening::Settings) => (Text::ApplyingSettings, Text::LayingOutAgain),
            Work::Open(..) => (Text::OpeningBook, Text::FindingThePlace),
            Work::LayOut(_) => (Text::GoTo, Text::LayingOutToEnd),
        }
    }

    /// How far the work got, as parts of a whole.
    fn progress(&self) -> (u64, u64) {
        match self {
            Work::Reopen(_) => (0, 1),
            Work::Open(reader, _) | Work::LayOut(reader) => reader.layout_progress(),
        }
    }
}

/// Least progress, in thousandths, worth showing on the panel during long work: each refresh
/// costs time of its own.
const PROGRESS_STEP: u64 = 50;

/// Most batches of layout between two refreshes of the progress bar.
const PROGRESS_BATCHES: usize = 64;

impl Shell {
    /// Shows the screen of long work, alone on the stack, which [`Shell::settle`] then does.
    pub(super) fn show_work(&mut self, renderer: &mut Renderer, work: Work) -> Action {
        let (title, hint) = work.texts();
        let language = self.ctx.settings.language();
        draw_working(renderer, title.get(language), hint.get(language), work.progress());
        self.work = Some(work);
        self.show_alone(Box::new(Working));
        Action::Refresh(RefreshMode::Fast)
    }

    /// Opens a book chosen in the library or at home.
    pub(super) fn open_book(&mut self, renderer: &mut Renderer, source: paperust_formats::BookSource) -> Action {
        match self.ctx.begin_reader(&source, renderer) {
            Ok(reader) if reader.is_opening() => {
                let opening = Opening::Book { from_home: self.home_opening };
                self.show_work(renderer, Work::Open(Box::new(reader), opening))
            }
            Ok(reader) => {
                let opening = Opening::Book { from_home: self.home_opening };
                self.finish_opening(renderer, Box::new(reader), opening)
            }
            Err(error) => self.not_opened(renderer, &source, &error),
        }
    }

    /// A book that does not open is not offered again among the recent ones.
    fn not_opened(
        &mut self,
        renderer: &mut Renderer,
        source: &paperust_formats::BookSource,
        error: &AppError,
    ) -> Action {
        let _ = self.ctx.recent.forget(source);
        self.ctx.browser.refresh();
        self.show_error(renderer, error)
    }

    /// Ends the work of opening a book and shows its page.
    fn finish_opening(&mut self, renderer: &mut Renderer, mut reader: Box<Reader>, opening: Opening) -> Action {
        let opened = loop {
            match reader.open_step() {
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        match opened {
            Ok(()) => self.opened(renderer, reader, opening),
            Err(error) => self.failed_opening(renderer, &reader, opening, &error),
        }
    }

    /// A book that did not open.
    fn failed_opening(
        &mut self,
        renderer: &mut Renderer,
        reader: &Reader,
        opening: Opening,
        error: &AppError,
    ) -> Action {
        match opening {
            Opening::Book { from_home } => {
                let source = reader.source().clone();
                self.home_opening = from_home;
                let action = self.not_opened(renderer, &source, error);
                self.home_opening = false;
                action
            }
            // A book that no longer opens is forgotten; home shows instead.
            Opening::Start => {
                self.ctx.last_book.clear();
                self.ctx.load_home();
                self.show_alone(Box::new(Home));
                self.redraw(renderer, RefreshMode::Full)
            }
            Opening::Settings => self.show_error(renderer, error),
        }
    }

    /// Shows the page of a book that opened.
    fn opened(&mut self, renderer: &mut Renderer, reader: Box<Reader>, opening: Opening) -> Action {
        let mut mode = RefreshMode::Half;
        match opening {
            Opening::Book { .. } => {
                // Remember the book first, so that even a power loss returns to it.
                let _ = self.ctx.last_book.save(reader.source());
                self.ctx.record_recent(&reader);
                self.ctx.session.begin(reader.source(), self.ctx.now_ms);
                self.turns = 0;
            }
            Opening::Start => {
                if !self.ctx.session.is_active() {
                    self.ctx.session.begin(reader.source(), self.ctx.now_ms);
                }
                // As every start: a clean panel.
                mode = RefreshMode::Full;
            }
            Opening::Settings => reader.save_position(),
        }
        self.ctx.book = Some(reader);
        self.show_alone(Box::new(Reading));
        self.redraw(renderer, mode)
    }

    /// Goes on with work that the screen drawn by the last action announced. The platform
    /// calls this after showing every action, and again after showing what it returns, until
    /// it returns [`Action::None`]: long work comes back now and then with the progress bar.
    pub(crate) fn settle(&mut self, renderer: &mut Renderer) -> Action {
        let Some(mut work) = self.work.take() else { return Action::None };
        // The platform runs the work to its end before it looks at the auto-sleep again, which
        // then counts the work as activity up to then.
        self.worked = true;
        if let Work::Reopen(source) = &work {
            let source = source.clone();
            work = match self.ctx.begin_reader(&source, renderer) {
                Ok(reader) => Work::Open(Box::new(reader), Opening::Settings),
                Err(error) => return self.show_error(renderer, &error),
            };
        }
        let thousandths =
            |(done, total): (u64, u64)| done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0);
        let shown = thousandths(work.progress());
        for _ in 0..PROGRESS_BATCHES {
            let step = match &mut work {
                Work::Open(reader, _) => reader.open_step(),
                Work::LayOut(reader) => reader.lay_out_step(),
                Work::Reopen(_) => Ok(false),
            };
            match step {
                Ok(true) if thousandths(work.progress()) >= shown + PROGRESS_STEP => {
                    return self.show_work(renderer, work);
                }
                Ok(true) => {}
                Ok(false) => return self.finish_work(renderer, work),
                Err(error) => {
                    return match work {
                        Work::Open(reader, opening) => self.failed_opening(renderer, &reader, opening, &error),
                        _ => self.show_error(renderer, &error),
                    };
                }
            }
        }
        self.show_work(renderer, work)
    }

    /// Ends long work: the book on its place, or the "Go to" screen.
    fn finish_work(&mut self, renderer: &mut Renderer, work: Work) -> Action {
        match work {
            Work::Open(reader, opening) => self.finish_opening(renderer, reader, opening),
            Work::LayOut(reader) => self.open_go_to(renderer, reader),
            Work::Reopen(_) => self.go_home(renderer),
        }
    }

    /// Shows the "Go to" screen of a book laid out to its end, on the row of the current page,
    /// over the book menu as if chosen there.
    fn open_go_to(&mut self, renderer: &mut Renderer, reader: Box<Reader>) -> Action {
        self.ctx.book = Some(reader);
        let go_to = match GoTo::open(&mut self.ctx) {
            Ok(go_to) => go_to,
            Err(error) => return self.show_error(renderer, &error),
        };
        self.show_alone(Box::new(Reading));
        self.nav.push(Box::new(BookMenu::on(&self.ctx, BookAction::GoTo)));
        self.nav.push(Box::new(go_to));
        self.redraw(renderer, RefreshMode::Half)
    }
}
