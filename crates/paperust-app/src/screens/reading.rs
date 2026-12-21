//! The page of the open book. A short Up or Down press turns the page, holding Up or Down jumps
//! to the previous or next chapter, a short Power press or Back opens the book menu. On a touch
//! screen a tap on a reference to a note opens the note ([`note`]), a tap on a link follows it
//! ([`links`]), a tap elsewhere on the left third turns back, on the right third forward, in the
//! middle opens the menu; a swipe to the left turns forward, to the right back; Back returns to
//! the page a link left, while there is one, instead of opening the menu.

use paperust_gfx::{Canvas, Orientation, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};

use crate::ctx::{Ctx, note_progress};
use crate::error::AppError;
use crate::screens::book_menu::{BookAction, BookMenu};
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::screens::{links, note};

/// The page of [`Ctx::book`], at the bottom of the stack while the book is open.
#[derive(Debug)]
pub(crate) struct Reading;

impl Reading {
    /// Turns the page, or with `chapter` jumps to the neighbouring chapter.
    fn turn(ctx: &mut Ctx, forward: bool, chapter: bool) -> Transition {
        let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
        let moved = if chapter { reader.jump_chapter(forward) } else { reader.turn(forward) };
        match moved {
            Ok(false) => Transition::Stay,
            Ok(true) => {
                ctx.session.on_activity(ctx.now_ms, !chapter);
                note_progress(&mut ctx.session, reader);
                // Saved on every turn, so that even a power loss keeps the place.
                reader.save_position();
                Transition::Turned { chapter }
            }
            Err(message) => Transition::Error(message),
        }
    }

    /// Opens the menu of the open book on the current chapter, or on "Continue reading".
    fn open_menu(ctx: &mut Ctx) -> Transition {
        let Some(reader) = ctx.book.as_deref_mut() else { return Transition::Stay };
        reader.save_position();
        // The menu lists the bookmarks with their pages.
        if let Err(error) = reader.convert_bookmarks() {
            return Transition::Error(error);
        }
        let action = reader.current_section().map_or(BookAction::Continue, BookAction::Chapter);
        Transition::Push(Box::new(BookMenu::on(ctx, action)), RefreshMode::Half)
    }
}

impl Screen for Reading {
    fn kind(&self) -> Kind {
        Kind::Reader
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        match event {
            // Pages turn on release, so that holding a button can mean something else.
            Event::Button(InputEvent::Release { button: Button::Down, long: false }) => Reading::turn(ctx, true, false),
            Event::Button(InputEvent::Release { button: Button::Up, long: false }) => Reading::turn(ctx, false, false),
            Event::Button(InputEvent::LongPress(Button::Down)) => Reading::turn(ctx, true, true),
            Event::Button(InputEvent::LongPress(Button::Up)) => Reading::turn(ctx, false, true),
            _ if event.is_short(Button::Power) => Reading::open_menu(ctx),
            Event::Back if ctx.has_touch && ctx.book.as_deref().is_some_and(|reader| reader.can_go_back()) => {
                links::go_back(ctx)
            }
            Event::Back => Reading::open_menu(ctx),
            Event::Tap { x, y } => {
                // A reference to a note opens it, a link is followed.
                if let Some(note) = ctx.book.as_deref().and_then(|reader| reader.note_at(x, y, view.screen_width())) {
                    return note::open(ctx, note);
                }
                if let Some(target) = ctx.book.as_deref().and_then(|reader| reader.link_at(x, y, view.screen_width())) {
                    return links::follow(ctx, target);
                }
                let third = view.screen_width() / 3;
                if x < third {
                    Reading::turn(ctx, false, false)
                } else if x >= view.screen_width() - third {
                    Reading::turn(ctx, true, false)
                } else {
                    Reading::open_menu(ctx)
                }
            }
            // Sliding the page to the left brings the next one.
            Event::Swipe { from, to } => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                if dx.abs() > dy.abs() { Reading::turn(ctx, dx < 0, false) } else { Transition::Stay }
            }
            _ => Transition::Stay,
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let Some(reader) = ctx.book.as_deref_mut() else { return Ok(Drawn::Frame) };
        reader.battery = ctx.battery;
        reader.draw(canvas)?;
        if ctx.settings.text_smoothing() && reader.font_is_antialiased() {
            Ok(Drawn::Gray { pictures: reader.page_has_pictures() })
        } else {
            Ok(Drawn::Frame)
        }
    }

    /// The page turns with the reading orientation.
    fn orientation(&self, ctx: &Ctx) -> Orientation {
        ctx.settings.orientation()
    }
}
