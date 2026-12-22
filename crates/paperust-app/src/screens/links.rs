//! Links (G3): following a link of the book, going back, the list of the links of the page, and
//! the notice of a link out of the book.
//!
//! A link within the book goes to the page of its target, laying the book out to it first if the
//! pages do not reach it yet (long work, with its message); a link to a note opens its popup; a
//! link to nothing in the book, or out of it, shows a notice (with the URL). The page left is
//! kept to go back to ([`crate::reader::MAX_HISTORY`] of them, in memory only): the book menu has
//! "Return" while there is one, and on the X4 Pro Back returns too. On the X4 Pro a tap on a link
//! follows it ([`crate::screens::reading`]); on any board the book menu lists the links of the
//! page ("Links on this page").

use std::fmt::Write;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_layout::LinkTarget;
use paperust_platform::{Button, Color, InputEvent};
use paperust_ui::{ListState, Row, RowSource};

use crate::book::TargetScan;
use crate::ctx::{Ctx, note_progress};
use crate::error::AppError;
use crate::reader::{Follow, PageLink};
use crate::screens::message::Notice;
use crate::screens::{Drawn, Event, Kind, Screen, Transition, draw_message, note};
use crate::shell::{Opening, Work};
use crate::strings::Text;

/// Events of the search of a link's target read in one step of its work, between two looks at
/// the input: a few hundred milliseconds on the C3.
const SEARCH_BUDGET: usize = 4096;

/// Follows `target`, a link of the open book. A target found before and laid out shows at once.
/// A target to search for in a book of one file (read from its start), or on a small heap
/// ([`paperust_platform::Limits::note_block`], where the layout stops first), has a message
/// first and is searched for in steps that stop for input; in an EPUB book on a large heap, its
/// document is read at once.
pub(crate) fn follow(ctx: &mut Ctx, target: LinkTarget) -> Transition {
    let Some(reader) = ctx.book.as_deref() else { return Transition::Stay };
    let one_file = reader.source().format() != Some(paperust_formats::Format::Epub);
    if reader.follows_at_once(&target) || (ctx.limits.note_block.is_none() && !one_file) {
        return follow_now(ctx, target);
    }
    Transition::Work(Work::Link { target, scan: None })
}

/// Where the search of a link's target got ([`search_step`]).
pub(crate) enum Search {
    /// Not found yet: the work goes on.
    Going,
    /// The search ended: what shows.
    Done(Transition),
}

/// A step of the search of the target of a link, its message on the screen: first the layout
/// stopped on a small heap and the search begun, then events read until the target, the
/// search stopping when input waits (the screen under the message shows again).
pub(crate) fn search_step(ctx: &mut Ctx, target: &LinkTarget, scan: &mut Option<Box<TargetScan>>) -> Search {
    let block = ctx.limits.note_block;
    // Stopped: the screen under the message shows again, for the input to act on.
    let stopped = || Search::Done(Transition::Redraw(RefreshMode::Half));
    if ctx.input_waiting {
        return stopped();
    }
    let Some(reader) = ctx.book.as_deref_mut() else { return stopped() };
    let Some(scan) = scan else {
        if block.is_some() {
            reader.release_layout();
        }
        if !ctx.has_free_block(block) {
            return Search::Done(notice(Text::LinkNoMemory));
        }
        let Some(reader) = ctx.book.as_deref() else { return stopped() };
        return match reader.target_scan(target) {
            Ok(Some(begun)) => {
                *scan = Some(Box::new(begun));
                Search::Going
            }
            Ok(None) => Search::Done(follow_now(ctx, target.clone())),
            Err(error) => Search::Done(Transition::Error(error)),
        };
    };
    match scan.step(SEARCH_BUDGET, &mut || false) {
        Ok(None) => Search::Going,
        Ok(Some(place)) => {
            let followed = reader.follow_place(target, place);
            Search::Done(shown(ctx, followed))
        }
        Err(error) => Search::Done(Transition::Error(AppError::BookGone(error))),
    }
}

/// Follows `target` now, the layout of the book stopped first on a small heap: the page of the
/// target, the long work of laying the book out to it, the popup of a note, or a notice.
pub(crate) fn follow_now(ctx: &mut Ctx, target: LinkTarget) -> Transition {
    let block = ctx.limits.note_block;
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    if let LinkTarget::External(url) = target {
        return Transition::Push(Box::new(LinkNotice { url: url.to_string() }), RefreshMode::Fast);
    }
    let at_once = reader.follows_at_once(&target);
    if block.is_some() && !at_once {
        reader.release_layout();
    }
    if !at_once && !ctx.has_free_block(block) {
        return notice(Text::LinkNoMemory);
    }
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    let followed = reader.follow_link(&target);
    shown(ctx, followed)
}

/// What a link followed shows.
fn shown(ctx: &mut Ctx, followed: Result<Follow, AppError>) -> Transition {
    match followed {
        Ok(Follow::Moved) => moved(ctx),
        Ok(Follow::Far) => match ctx.book.take() {
            Some(reader) => Transition::Work(Work::Open(reader, Opening::Link)),
            None => Transition::Stay,
        },
        Ok(Follow::Note(note)) => note::open_now(ctx, note),
        Ok(Follow::Missing) => notice(Text::LinkNotFound),
        Ok(Follow::External(url)) => Transition::Push(Box::new(LinkNotice { url }), RefreshMode::Fast),
        Err(error) => Transition::Error(error),
    }
}

/// Back to the page the last link followed left, if there is one.
pub(crate) fn go_back(ctx: &mut Ctx) -> Transition {
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    match reader.go_back() {
        Ok(true) => moved(ctx),
        Ok(false) => Transition::Stay,
        Err(error) => Transition::Error(error),
    }
}

/// The reader moved to another page: activity, the place saved, the page shown.
pub(crate) fn moved(ctx: &mut Ctx) -> Transition {
    let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
    ctx.session.on_activity(ctx.now_ms, false);
    note_progress(&mut ctx.session, reader);
    reader.save_position();
    Transition::PopToRoot
}

fn notice(title: Text) -> Transition {
    Transition::Push(Box::new(Notice { title, hint: Text::HintReturn }), RefreshMode::Fast)
}

/// A link out of the book: not followed; its URL shows. Any key or a tap returns.
#[derive(Debug)]
pub(crate) struct LinkNotice {
    pub(crate) url: String,
}

impl Screen for LinkNotice {
    fn kind(&self) -> Kind {
        Kind::Notice
    }

    fn name(&self) -> &'static str {
        "link notice"
    }

    fn event(&mut self, event: Event, _: &View, _: &mut Ctx) -> Transition {
        match event {
            Event::Button(InputEvent::Press(Button::Up | Button::Down)) | Event::Back | Event::Tap { .. } => {
                Transition::Pop
            }
            _ if event.is_short(Button::Power) => Transition::Pop,
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let language = ctx.shown_settings().language();
        draw_message(canvas, Text::LinkOutside.get(language), Text::HintReturn.get(language));
        // The URL above the title, in lines as wide as the screen allows, cut at any character.
        let font = paperust_builtin_fonts::UI;
        let (margin, width) = (16, canvas.screen_width() - 32);
        let line_height = canvas.line_height(font);
        let (mut lines, mut line) = (Vec::new(), String::new());
        for character in self.url.chars() {
            line.push(character);
            if canvas.text_width(font, &line, paperust_fonts::Style::Regular) > width && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, character.to_string()));
            }
        }
        lines.push(line);
        let bottom = canvas.screen_height() / 2 - 2 * canvas.line_height(paperust_builtin_fonts::READER_LARGE);
        let top = (bottom - line_height * lines.len() as i32).max(margin);
        canvas.fill_rect(0, top, canvas.screen_width(), bottom - top, Color::White);
        for (index, line) in lines.iter().enumerate() {
            let y = top + line_height * index as i32;
            if y + line_height > bottom {
                break;
            }
            let x = (canvas.screen_width() - canvas.text_width(font, line, paperust_fonts::Style::Regular)) / 2;
            canvas.draw_text(font, x.max(margin), y, line, true, paperust_fonts::Style::Regular);
        }
        Ok(Drawn::Frame)
    }
}

/// The links of the page, over the book menu: "Back", then a row per link, by its words.
#[derive(Debug)]
pub(crate) struct LinksList {
    list: ListState,
    links: Vec<PageLink>,
}

impl LinksList {
    /// The links of the page.
    pub(crate) fn open(links: Vec<PageLink>) -> Transition {
        if links.is_empty() {
            return Transition::Stay;
        }
        Transition::Push(Box::new(Self { list: ListState::at(1), links }), RefreshMode::Half)
    }

    fn choose(&mut self, ctx: &mut Ctx, row: usize) -> Transition {
        match row.checked_sub(1).and_then(|index| self.links.get(index)) {
            Some(link) => follow(ctx, link.target.clone()),
            None => Transition::Pop,
        }
    }
}

/// The rows of the list: "Back", then each link by its words, a link out of the book marked.
struct LinkRows<'a> {
    links: &'a [PageLink],
    back: &'a str,
    web: &'a str,
}

impl RowSource for LinkRows<'_> {
    fn len(&self) -> usize {
        self.links.len() + 1
    }

    fn row(&self, index: usize, row: &mut Row) {
        match index.checked_sub(1).and_then(|index| self.links.get(index)) {
            None => row.label.push_str(self.back),
            Some(link) => {
                row.label.push_str(&link.label);
                if matches!(link.target, LinkTarget::External(_)) {
                    row.note.push_str(self.web);
                } else {
                    let _ = write!(row.note, "{index}");
                }
            }
        }
    }
}

impl Screen for LinksList {
    fn kind(&self) -> Kind {
        Kind::BookMenu
    }

    fn name(&self) -> &'static str {
        "links"
    }

    fn event(&mut self, event: Event, _: &View, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => Transition::Pop,
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, self.links.len() + 1),
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let language = ctx.settings.language();
        let t = |text: Text| text.get(language);
        let rows = LinkRows { links: &self.links, back: t(Text::Back), web: t(Text::LinkWeb) };
        self.list.draw(canvas, &ctx.theme, t(Text::LinksOnPage), &rows, "", t(Text::HintOpen));
        Ok(Drawn::Frame)
    }

    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
