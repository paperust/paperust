//! The sheets over the settings screen: the lists of values a row opens ([`Pick`]), shown in a
//! [`Picker`] over the rows. A sheet opens on the value in use, marked; choosing a value sets it
//! and closes the sheet, Back or a tap outside it closes it without a change.

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::{Mark, Picker, PickerHit, Row, RowSource};

use crate::ctx::Ctx;
use crate::screens::Event;
use crate::settings::Settings;
use crate::strings::Text;
use crate::time_zone::{self, Region, Zone};

/// What a sheet lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    /// The regions of the time zones; one opens its zones.
    Regions,
    /// The zones of a region, with their offsets from UTC now, after a row back to the regions
    /// (for a board without the Back key, the X4 Pro without its touch controller).
    Zones(Region),
}

impl Pick {
    /// How many values it lists.
    fn len(self) -> usize {
        match self {
            Pick::Regions => Region::ALL.len(),
            Pick::Zones(region) => 1 + region.zones().len(),
        }
    }

    /// The place of the value in use among them, if it is one of them.
    fn current(self, settings: &Settings) -> Option<usize> {
        let zone = settings.time_zone();
        match self {
            Pick::Regions => Some(zone.region().index()),
            Pick::Zones(region) => (zone.region() == region).then(|| 1 + zone.index() - region.zones().start),
        }
    }

    /// Its title.
    fn title(self) -> Text {
        match self {
            Pick::Regions => Text::TimeZone,
            Pick::Zones(region) => region.text(),
        }
    }
}

/// A sheet open over the settings.
#[derive(Debug)]
pub(super) struct Sheet {
    pick: Pick,
    picker: Picker,
}

/// What the sheet asks of the settings screen after an event.
pub(super) enum Outcome {
    /// Draw the screen again with the sheet as it is now, or none if it closed.
    Redraw(RefreshMode),
    Stay,
    /// Close the sheet.
    Close(RefreshMode),
}

impl Sheet {
    /// The sheet of `pick`, opened on the value in use, or on the first one.
    pub(super) fn open(pick: Pick, settings: &Settings) -> Self {
        let first = if matches!(pick, Pick::Zones(_)) { 1 } else { 0 };
        Self { pick, picker: Picker::at(pick.current(settings).unwrap_or(first)) }
    }

    /// The zones of the region of the time zone in use, on it.
    pub(super) fn time_zone(settings: &Settings) -> Self {
        Sheet::open(Pick::Zones(settings.time_zone().region()), settings)
    }

    /// The refresh that shows the sheet appear or go: the half one for a sheet as high as the
    /// screen, which changes most of it.
    pub(super) fn refresh(&self, view: &View, ctx: &Ctx) -> RefreshMode {
        if Picker::is_full(view, &ctx.theme, self.pick.len(), 0) { RefreshMode::Half } else { RefreshMode::Fast }
    }

    /// The value with the focus.
    #[cfg(test)]
    pub(super) fn selected(&self) -> usize {
        self.picker.selected()
    }

    /// Acts on an event; the sheet keeps every event from the screen under it.
    pub(super) fn event(&mut self, event: &Event, view: &View, ctx: &mut Ctx) -> Outcome {
        let count = self.pick.len();
        let moved = |moved: bool| if moved { Outcome::Redraw(RefreshMode::Fast) } else { Outcome::Stay };
        match *event {
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => {
                self.choose(self.picker.selected(), view, ctx)
            }
            Event::Back => self.back(view, ctx),
            Event::Tap { x, y } => match self.picker.hit(x, y) {
                PickerHit::Row(index) => self.choose(index, view, ctx),
                PickerHit::Sheet => Outcome::Stay,
                PickerHit::Outside => Outcome::Close(self.refresh(view, ctx)),
            },
            Event::Button(InputEvent::Press(button @ (Button::Up | Button::Down))) => {
                moved(self.picker.step(button == Button::Down, count))
            }
            // Held, a sheet of values at a time.
            Event::Button(
                InputEvent::LongPress(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)),
            ) => moved(self.picker.big_step(button == Button::Down, count)),
            Event::Button(
                InputEvent::Press(button @ (Button::Left | Button::Right))
                | InputEvent::Repeat(button @ (Button::Left | Button::Right)),
            ) => moved(self.picker.big_step(button == Button::Right, count)),
            _ => match event.list_page() {
                Some(down) => moved(self.picker.big_step(down, count)),
                None => Outcome::Stay,
            },
        }
    }

    /// Chooses the value at `index`: a region opens its zones, a zone is set.
    fn choose(&mut self, index: usize, view: &View, ctx: &mut Ctx) -> Outcome {
        let Some(edited) = ctx.edited.as_mut() else { return Outcome::Stay };
        match self.pick {
            Pick::Regions => {
                let Some(region) = Region::ALL.get(index) else { return Outcome::Stay };
                *self = Sheet::open(Pick::Zones(*region), edited);
                Outcome::Redraw(self.refresh(view, ctx))
            }
            Pick::Zones(_) if index == 0 => self.back(view, ctx),
            Pick::Zones(region) => {
                let Some(zone) = Zone::at(region.zones().start + index - 1) else { return Outcome::Stay };
                edited.set_time_zone(zone);
                Outcome::Close(self.refresh(view, ctx))
            }
        }
    }

    /// Back: from the zones of a region to the regions, from a list to the settings.
    fn back(&mut self, view: &View, ctx: &Ctx) -> Outcome {
        match self.pick {
            Pick::Zones(region) => {
                let mode = self.refresh(view, ctx);
                *self = Sheet { pick: Pick::Regions, picker: Picker::at(region.index()) };
                Outcome::Redraw(mode)
            }
            Pick::Regions => Outcome::Close(self.refresh(view, ctx)),
        }
    }

    /// Draws the sheet over the settings drawn on `canvas`.
    pub(super) fn draw(&mut self, canvas: &mut Canvas, ctx: &Ctx) {
        let settings = ctx.shown_settings();
        let language = settings.language();
        let hint = if ctx.has_button_row {
            Text::HintPickButtons
        } else if ctx.has_touch {
            Text::HintPickTouch
        } else {
            Text::HintPickPower
        };
        let rows = PickRows { pick: self.pick, settings, now: ctx.utc_now.unwrap_or(0) };
        self.picker.draw(canvas, &ctx.theme, self.pick.title().get(language), &rows, 0, hint.get(language));
    }
}

/// The rows of a sheet, the value in use marked.
struct PickRows<'a> {
    pick: Pick,
    settings: &'a Settings,
    /// UTC now, for the offsets of the zones; before the clock is set, the start of 1970: the
    /// offsets of January.
    now: i64,
}

impl RowSource for PickRows<'_> {
    fn len(&self) -> usize {
        self.pick.len()
    }

    fn row(&self, index: usize, row: &mut Row) {
        let language = self.settings.language();
        match self.pick {
            Pick::Regions => {
                if let Some(region) = Region::ALL.get(index) {
                    row.label.push_str(region.text().get(language));
                }
            }
            Pick::Zones(_) if index == 0 => {
                row.label.push_str("‹ ");
                row.label.push_str(Text::AllRegions.get(language));
            }
            Pick::Zones(region) => {
                if let Some(zone) = Zone::at(region.zones().start + index - 1) {
                    zone.write_city(&mut row.label);
                    // A fixed zone is named by its offset already.
                    if region != Region::Etc {
                        time_zone::write_offset(zone.offset_at(self.now), &mut row.note);
                    }
                }
            }
        }
        if self.pick.current(self.settings) == Some(index) {
            row.mark = Mark::Check;
        }
    }
}
