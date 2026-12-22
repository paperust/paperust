//! The sheets over the settings screen: the lists of values a row opens ([`Pick`]), shown in a
//! [`Picker`] over the rows, and the level of the front light, set with a [`Stepper`]. A list
//! opens on the value in use, marked; choosing a value sets it and closes the sheet. Back or a
//! tap outside a sheet closes it without a change. The settings changed are those being edited,
//! [`Ctx::edited`]: the light shows each level at once.

use std::fmt::Write;

use paperust_fonts::Style;
use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::{Mark, Picker, PickerHit, Rect, Row, RowSource, Stepper, StepperHit, StepperView};

use crate::ctx::Ctx;
use crate::screens::Event;
use crate::settings::{LIGHT_STEP, LIGHT_TIMER_VALUES, LightRow, Setting, Settings};
use crate::strings::Text;
use crate::time_zone::{self, Region, Zone};

/// What a list sheet lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    /// The values of a setting of more than two values, or of the language.
    Value(Setting),
    /// The built-in font, then the families on the card.
    Font,
    /// The whole card, then the folders at its root.
    BooksFolder,
    LightTimer,
    /// The regions of the time zones; one opens its zones.
    Regions,
    /// The zones of a region, with their offsets from UTC now, after a row back to the regions
    /// (for a board without the Back key, the X4 Pro without its touch controller).
    Zones(Region),
}

impl Pick {
    /// How many values it lists.
    fn len(self, ctx: &Ctx) -> usize {
        match self {
            Pick::Value(setting) => setting.value_count(),
            Pick::Font => 1 + ctx.fonts_available.len(),
            Pick::BooksFolder => 1 + ctx.folders_available.len(),
            Pick::LightTimer => LIGHT_TIMER_VALUES,
            Pick::Regions => Region::ALL.len(),
            Pick::Zones(region) => 1 + region.zones().len(),
        }
    }

    /// The place of the value in use among them, if it is one of them.
    fn current(self, settings: &Settings, ctx: &Ctx) -> Option<usize> {
        let zone = settings.time_zone();
        match self {
            Pick::Value(setting) => Some(settings.index_of(setting)),
            Pick::Font => settings.font_index(&ctx.fonts_available),
            Pick::BooksFolder => settings.books_folder_index(&ctx.folders_available),
            Pick::LightTimer => Some(settings.light_timer_index()),
            Pick::Regions => Some(zone.region().index()),
            Pick::Zones(region) => (zone.region() == region).then(|| 1 + zone.index() - region.zones().start),
        }
    }

    /// Its title.
    fn title(self, settings: &Settings) -> &'static str {
        let language = settings.language();
        match self {
            Pick::Value(setting) => setting.label_text(language),
            Pick::Font => Text::Font.get(language),
            Pick::BooksFolder => Text::BooksFolder.get(language),
            Pick::LightTimer => Text::LightTimer.get(language),
            Pick::Regions => Text::TimeZone.get(language),
            Pick::Zones(region) => region.text().get(language),
        }
    }

    /// Whether the sheet shows a sample of the text under the values: the settings of the
    /// layout that the built-in font shows.
    fn sample(self) -> bool {
        matches!(self, Pick::Value(Setting::FontSize | Setting::LineSpacing | Setting::Margins | Setting::Indent))
    }

    /// Sets the value at `index`.
    fn set(self, settings: &mut Settings, index: usize, ctx: &Ctx) {
        match self {
            Pick::Value(setting) => settings.set_index(setting, index),
            Pick::Font => settings.set_font_index(&ctx.fonts_available, index),
            Pick::BooksFolder => settings.set_books_folder_index(&ctx.folders_available, index),
            Pick::LightTimer => settings.set_light_timer_index(index),
            Pick::Regions => {}
            Pick::Zones(region) => {
                if let Some(zone) = index.checked_sub(1).and_then(|index| Zone::at(region.zones().start + index)) {
                    settings.set_time_zone(zone);
                }
            }
        }
    }
}

/// The lines of the sample under the values of the layout.
const SAMPLE_LINES: i32 = 3;

/// The room of the sample: three lines of the largest font, the widest spacing, and a gap.
fn sample_height(view: &View) -> i32 {
    let line = view.line_height(paperust_builtin_fonts::READER_LARGE);
    SAMPLE_LINES * line * 23 / 20 + 2 * GAP
}

/// The space around the sample.
const GAP: i32 = 8;

/// A sheet open over the settings.
#[derive(Debug)]
pub(super) enum Sheet {
    /// A list of values.
    Pick { pick: Pick, picker: Picker },
    /// A level of the front light, and the level before, which Back restores.
    Level { row: LightRow, before: u8, stepper: Stepper },
}

/// What the sheet asks of the settings screen after an event.
pub(super) enum Outcome {
    /// Draw the screen again with the sheet as it is now.
    Redraw(RefreshMode),
    Stay,
    /// Close the sheet.
    Close(RefreshMode),
}

/// The segments of a level: 10 % each.
const SEGMENTS: usize = 100 / LIGHT_STEP as usize;

impl Sheet {
    /// The list of `pick`, opened on the value in use, or on the first one.
    pub(super) fn pick(pick: Pick, ctx: &Ctx) -> Self {
        let first = usize::from(matches!(pick, Pick::Zones(_)));
        let selected = ctx.edited.as_ref().and_then(|settings| pick.current(settings, ctx)).unwrap_or(first);
        Sheet::Pick { pick, picker: Picker::at(selected) }
    }

    /// The zones of the region of the time zone in use, on it.
    pub(super) fn time_zone(ctx: &Ctx) -> Self {
        let region = ctx.shown_settings().time_zone().region();
        Sheet::pick(Pick::Zones(region), ctx)
    }

    /// The stepper of a level of the front light.
    pub(super) fn level(row: LightRow, view: &View, ctx: &Ctx) -> Self {
        let before = ctx.shown_settings().light_level(row);
        Sheet::Level { row, before, stepper: Stepper::new(view, &ctx.theme, SEGMENTS) }
    }

    /// The refresh that shows the sheet appear or go: the half one for a list as high as the
    /// screen, which changes most of it.
    pub(super) fn refresh(&self, view: &View, ctx: &Ctx) -> RefreshMode {
        match self {
            Sheet::Pick { pick, .. } => {
                let extra = if pick.sample() { sample_height(view) } else { 0 };
                if Picker::is_full(view, &ctx.theme, pick.len(ctx), extra) {
                    RefreshMode::Half
                } else {
                    RefreshMode::Fast
                }
            }
            Sheet::Level { .. } => RefreshMode::Fast,
        }
    }

    /// The value with the focus.
    #[cfg(test)]
    pub(super) fn selected(&self) -> usize {
        match self {
            Sheet::Pick { picker, .. } => picker.selected(),
            Sheet::Level { .. } => 0,
        }
    }

    /// The point of a tap on the value at `index` as the list was drawn last: the middle of
    /// its row; `None` for a value not shown or a sheet of a level.
    #[cfg(test)]
    pub(super) fn value_point(&self, view: &View, index: usize) -> Option<(i32, i32)> {
        let Sheet::Pick { picker, .. } = self else { return None };
        let x = view.screen_width() / 2;
        (0..view.screen_height()).find(|y| picker.hit(x, *y) == PickerHit::Row(index)).map(|y| (x, y + 4))
    }

    /// A point of a target of the stepper as it was drawn last; `None` on a list.
    #[cfg(test)]
    pub(super) fn level_point(&self, view: &View, target: StepperHit) -> Option<(i32, i32)> {
        let Sheet::Level { stepper, .. } = self else { return None };
        let (width, height) = (view.screen_width(), view.screen_height());
        (0..height)
            .step_by(2)
            .flat_map(|y| (0..width).step_by(2).map(move |x| (x, y)))
            .find(|(x, y)| stepper.hit(*x, *y) == target)
            .map(|(x, y)| (x + 4, y + 4))
    }

    /// Acts on an event; the sheet keeps every event from the screen under it.
    pub(super) fn event(&mut self, event: &Event, view: &View, ctx: &mut Ctx) -> Outcome {
        match self {
            Sheet::Pick { .. } => self.pick_event(event, view, ctx),
            Sheet::Level { .. } => self.level_event(event, ctx),
        }
    }

    /// Acts on an event on a list: moves the focus, chooses, or goes back.
    fn pick_event(&mut self, event: &Event, view: &View, ctx: &mut Ctx) -> Outcome {
        let Sheet::Pick { pick, picker } = self else { return Outcome::Stay };
        let count = pick.len(ctx);
        let moved = |moved: bool| if moved { Outcome::Redraw(RefreshMode::Fast) } else { Outcome::Stay };
        match *event {
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => {
                let index = picker.selected();
                self.choose(index, view, ctx)
            }
            Event::Back => self.back(view, ctx),
            Event::Tap { x, y } => match picker.hit(x, y) {
                PickerHit::Row(index) => self.choose(index, view, ctx),
                PickerHit::Sheet => Outcome::Stay,
                PickerHit::Outside => Outcome::Close(self.refresh(view, ctx)),
            },
            Event::Button(InputEvent::Press(button @ (Button::Up | Button::Down))) => {
                moved(picker.step(button == Button::Down, count))
            }
            // Held, a sheet of values at a time.
            Event::Button(
                InputEvent::LongPress(button @ (Button::Up | Button::Down))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down)),
            ) => moved(picker.big_step(button == Button::Down, count)),
            Event::Button(
                InputEvent::Press(button @ (Button::Left | Button::Right))
                | InputEvent::Repeat(button @ (Button::Left | Button::Right)),
            ) => moved(picker.big_step(button == Button::Right, count)),
            _ => match event.list_page() {
                Some(down) => moved(picker.big_step(down, count)),
                None => Outcome::Stay,
            },
        }
    }

    /// Chooses the value at `index`: a region opens its zones, the first row of the zones the
    /// regions, any other value is set.
    fn choose(&mut self, index: usize, view: &View, ctx: &mut Ctx) -> Outcome {
        let Sheet::Pick { pick, .. } = *self else { return Outcome::Stay };
        match pick {
            Pick::Regions => {
                let Some(region) = Region::ALL.get(index) else { return Outcome::Stay };
                *self = Sheet::pick(Pick::Zones(*region), ctx);
                Outcome::Redraw(self.refresh(view, ctx))
            }
            Pick::Zones(_) if index == 0 => self.back(view, ctx),
            _ => {
                let mode = self.refresh(view, ctx);
                let Some(mut edited) = ctx.edited.take() else { return Outcome::Stay };
                let dark = edited.dark();
                pick.set(&mut edited, index, ctx);
                // The theme changes the whole screen.
                let mode = if edited.dark() != dark { RefreshMode::Full } else { mode };
                ctx.edited = Some(edited);
                Outcome::Close(mode)
            }
        }
    }

    /// Back: from the zones of a region to the regions, from a list to the settings.
    fn back(&mut self, view: &View, ctx: &Ctx) -> Outcome {
        match *self {
            Sheet::Pick { pick: Pick::Zones(region), .. } => {
                let mode = self.refresh(view, ctx);
                *self = Sheet::Pick { pick: Pick::Regions, picker: Picker::at(region.index()) };
                Outcome::Redraw(mode)
            }
            _ => Outcome::Close(self.refresh(view, ctx)),
        }
    }

    /// Acts on an event on a level: −, +, a segment, the buttons that step it; Back and a tap
    /// outside put the level before back.
    fn level_event(&mut self, event: &Event, ctx: &mut Ctx) -> Outcome {
        let Sheet::Level { row, before, stepper } = *self else { return Outcome::Stay };
        let Some(edited) = ctx.edited.as_mut() else { return Outcome::Stay };
        let level = edited.light_level(row);
        let mut set = |percent: u8| {
            if percent == level {
                return Outcome::Stay;
            }
            edited.set_light_level(row, percent);
            Outcome::Redraw(RefreshMode::Fast)
        };
        let up = level.saturating_add(LIGHT_STEP).min(100);
        let down = level.saturating_sub(LIGHT_STEP);
        match *event {
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => Outcome::Close(RefreshMode::Fast),
            Event::Back => {
                edited.set_light_level(row, before);
                Outcome::Close(RefreshMode::Fast)
            }
            Event::Tap { x, y } => match stepper.hit(x, y) {
                StepperHit::Minus => set(down),
                StepperHit::Plus => set(up),
                StepperHit::Segment(index) => set((index as u8 + 1).saturating_mul(LIGHT_STEP).min(100)),
                StepperHit::Done => Outcome::Close(RefreshMode::Fast),
                StepperHit::Sheet => Outcome::Stay,
                StepperHit::Outside => {
                    edited.set_light_level(row, before);
                    Outcome::Close(RefreshMode::Fast)
                }
            },
            Event::Button(
                InputEvent::Press(button @ (Button::Up | Button::Down | Button::Left | Button::Right))
                | InputEvent::Repeat(button @ (Button::Up | Button::Down | Button::Left | Button::Right)),
            ) => set(if matches!(button, Button::Up | Button::Right) { up } else { down }),
            _ => Outcome::Stay,
        }
    }

    /// Draws the sheet over the settings drawn on `canvas`.
    pub(super) fn draw(&mut self, canvas: &mut Canvas, ctx: &Ctx) {
        let settings = ctx.shown_settings();
        let language = settings.language();
        match self {
            Sheet::Pick { pick, picker } => {
                let hint = if ctx.has_button_row {
                    Text::HintPickButtons
                } else if ctx.has_touch {
                    Text::HintPickTouch
                } else {
                    Text::HintPickPower
                };
                let extra = if pick.sample() { sample_height(canvas) } else { 0 };
                let rows = PickRows { pick: *pick, settings, ctx, now: ctx.utc_now.unwrap_or(0) };
                let room = picker.draw(canvas, &ctx.theme, pick.title(settings), &rows, extra, hint.get(language));
                if let Pick::Value(setting) = *pick
                    && pick.sample()
                {
                    let mut sample = settings.clone();
                    sample.set_index(setting, picker.selected());
                    draw_sample(canvas, ctx, &sample, room);
                }
            }
            Sheet::Level { row, stepper, .. } => {
                let hint = if ctx.has_button_row {
                    Text::HintLevelButtons
                } else if ctx.has_touch {
                    Text::HintLevelTouch
                } else {
                    Text::HintLevelPower
                };
                let level = settings.light_level(*row);
                let mut value = String::new();
                let title = settings.light_row(*row, language, &mut value);
                let view = StepperView {
                    title,
                    value: &value,
                    filled: usize::from(level / LIGHT_STEP),
                    segments: SEGMENTS,
                    done: Text::Done.get(language),
                    hint: hint.get(language),
                };
                stepper.draw(canvas, &ctx.theme, &view);
            }
        }
    }
}

/// A sample paragraph in `room` as `settings` lay it out with the built-in font: its size, the
/// spacing of its lines, its first-line indent and its side margins (with a frame for the edges
/// of the page).
fn draw_sample(canvas: &mut Canvas, ctx: &Ctx, settings: &Settings, room: Rect) {
    let room = Rect { x: room.x + GAP, y: room.y + GAP, width: room.width - 2 * GAP, height: room.height - 2 * GAP };
    if room.width <= 0 || room.height <= 0 {
        return;
    }
    let black = ctx.theme.ink == paperust_platform::Color::Black;
    canvas.draw_rect(room.x, room.y, room.width, room.height, ctx.theme.ink);
    let font = settings.font_id();
    let line = (canvas.line_height(font) as f32 * settings.line_compression()) as i32;
    let em = canvas.text_width(font, "\u{2003}", Style::Regular).max(canvas.space_width(font) * 3);
    let indent = match settings.indent_level() {
        0 => 0,
        1 => em / 2,
        2 => em,
        _ => em * 3 / 2,
    };
    let left = room.x + settings.side_margin();
    let width = room.width - 2 * settings.side_margin();
    let text = Text::Sample.get(settings.language());
    let mut y = room.y + 2;
    let mut x = left + indent;
    let mut current = String::new();
    let space = canvas.space_width(font);
    for word in text.split(' ') {
        let word_width = canvas.text_width(font, word, Style::Regular);
        let start = if current.is_empty() { x } else { x + canvas.text_width(font, &current, Style::Regular) + space };
        if !current.is_empty() && start + word_width > left + width {
            if y + line > room.y + room.height {
                return;
            }
            canvas.draw_text(font, x, y, &current, black, Style::Regular);
            current.clear();
            y += line;
            x = left;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() && y + line <= room.y + room.height {
        canvas.draw_text(font, x, y, &current, black, Style::Regular);
    }
}

/// The rows of a list sheet, the value in use marked.
struct PickRows<'a> {
    pick: Pick,
    settings: &'a Settings,
    ctx: &'a Ctx,
    /// UTC now, for the offsets of the zones; before the clock is set, the start of 1970: the
    /// offsets of January.
    now: i64,
}

impl RowSource for PickRows<'_> {
    fn len(&self) -> usize {
        self.pick.len(self.ctx)
    }

    fn row(&self, index: usize, row: &mut Row) {
        let language = self.settings.language();
        let label = &mut row.label;
        match self.pick {
            Pick::Value(setting) => label.push_str(setting.value_text(index, language)),
            Pick::Font if index == 0 => label.push_str(Text::BuiltInFont.get(language)),
            Pick::Font => label.push_str(self.ctx.fonts_available.get(index - 1).map_or("", String::as_str)),
            Pick::BooksFolder => {
                let folder = index.checked_sub(1).and_then(|index| self.ctx.folders_available.get(index));
                let _ = write!(label, "/{}", folder.map_or("", String::as_str));
            }
            Pick::LightTimer => label.push_str(Settings::light_timer_text(index, language)),
            Pick::Regions => {
                if let Some(region) = Region::ALL.get(index) {
                    label.push_str(region.text().get(language));
                }
            }
            Pick::Zones(_) if index == 0 => {
                label.push_str("‹ ");
                label.push_str(Text::AllRegions.get(language));
            }
            Pick::Zones(region) => {
                if let Some(zone) = Zone::at(region.zones().start + index - 1) {
                    zone.write_city(label);
                    // A fixed zone is named by its offset already.
                    if region != Region::Etc {
                        time_zone::write_offset(zone.offset_at(self.now), &mut row.note);
                    }
                }
            }
        }
        if self.pick.current(self.settings, self.ctx) == Some(index) {
            row.mark = Mark::Check;
        }
    }
}
