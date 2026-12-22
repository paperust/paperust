//! The reading settings, from the book menu or from home: "Back" (or "Apply" once something
//! changed), the settings, the font family, the books folder, the time zone, the time sync, the
//! saved networks, the Calibre password, the firmware update and, on a board with one, the front
//! light. A row switches its setting to the next value or opens a screen over the settings. The
//! settings being edited are [`Ctx::edited`]; they apply when the screen is left.

mod sheet;

use std::fmt::Write;
use std::rc::Rc;

use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_platform::{Button, InputEvent};
use paperust_ui::{ListState, Mark, Row, RowSource};

use crate::browser::Browser;
use crate::calibre_password::PasswordScreen;
use crate::ctx::{Ctx, library_root};
use crate::error::AppError;
use crate::firmware_update::UpdateScreen;
use crate::networks::Networks;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::settings::{Control, LIGHT_STEP, LightRow, Setting, Settings};
use crate::shell::Work;
use crate::strings::Text;
use crate::transfer::{ClockFormat, Service, Transfer};
use sheet::{Outcome, Pick, Sheet};

/// What a row of the settings screen does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsAction {
    /// Leaves the screen: "Back", or "Apply" once something changed.
    Leave,
    /// A setting of a fixed list of values: one of two switches to the other in place, any
    /// other opens the list of its values.
    Cycle(Setting),
    /// The font family of the current font size.
    Font,
    BooksFolder,
    /// The time zone of the clock, chosen in a list of the zones of its region.
    TimeZone,
    /// The time sync over the network (the "Sync Now" of the C++ clock app, which has no
    /// counterpart here).
    SyncTime,
    /// The saved Wi-Fi networks.
    Networks,
    CalibrePassword,
    /// `Firmware Update` of the C++ settings menu.
    FirmwareUpdate,
    /// A row of the front light, on a board with one.
    Light(LightRow),
}

/// The rows after "Back" and the settings with a fixed list of values ([`Setting::ALL`]); the
/// front light ([`LightRow::ALL`]) follows them on a board with one.
const OTHER_ROWS: [SettingsAction; 7] = [
    SettingsAction::Font,
    SettingsAction::BooksFolder,
    SettingsAction::TimeZone,
    SettingsAction::SyncTime,
    SettingsAction::Networks,
    SettingsAction::CalibrePassword,
    SettingsAction::FirmwareUpdate,
];

/// The action of a row; `None` past the last row.
fn action_at(row: usize, light: bool) -> Option<SettingsAction> {
    let Some(row) = row.checked_sub(1) else { return Some(SettingsAction::Leave) };
    if let Some(setting) = Setting::ALL.get(row) {
        return Some(SettingsAction::Cycle(*setting));
    }
    let row = row - Setting::ALL.len();
    if let Some(action) = OTHER_ROWS.get(row) {
        return Some(*action);
    }
    LightRow::ALL.get(row - OTHER_ROWS.len()).filter(|_| light).map(|row| SettingsAction::Light(*row))
}

/// The place after `index` among `count` values, or before it; `None` past either end: values
/// do not wrap.
fn step_index(index: usize, count: usize, forward: bool) -> Option<usize> {
    if forward { Some(index + 1).filter(|next| *next < count) } else { index.checked_sub(1) }
}

/// Moves the value of the setting of a row one step back or forward, without wrapping (Left and
/// Right of the X3 and the X4); `fonts` and `folders` are the families and folders to choose
/// from. Whether the value changed.
fn step_value(
    settings: &mut Settings,
    action: SettingsAction,
    forward: bool,
    fonts: &[String],
    folders: &[String],
) -> bool {
    match action {
        SettingsAction::Cycle(setting) => {
            let Some(index) = step_index(settings.index_of(setting), setting.value_count(), forward) else {
                return false;
            };
            settings.set_index(setting, index);
        }
        SettingsAction::Font => {
            let current = settings.font_index(fonts).unwrap_or(0);
            let Some(index) = step_index(current, fonts.len() + 1, forward) else { return false };
            settings.set_font_index(fonts, index);
        }
        SettingsAction::BooksFolder => {
            let current = settings.books_folder_index(folders).unwrap_or(0);
            let Some(index) = step_index(current, folders.len() + 1, forward) else { return false };
            settings.set_books_folder_index(folders, index);
        }
        SettingsAction::TimeZone => return settings.step_time_zone(forward),
        SettingsAction::Light(row @ (LightRow::Brightness | LightRow::Warmth)) => {
            let level = settings.light_level(row);
            let next =
                if forward { level.saturating_add(LIGHT_STEP).min(100) } else { level.saturating_sub(LIGHT_STEP) };
            if next == level {
                return false;
            }
            settings.set_light_level(row, next);
        }
        SettingsAction::Light(LightRow::Timer) => {
            let count = crate::settings::LIGHT_TIMER_VALUES;
            let Some(index) = step_index(settings.light_timer_index(), count, forward) else { return false };
            settings.set_light_timer_index(index);
        }
        SettingsAction::Light(LightRow::Smooth) => {
            if settings.smooth_light() == forward {
                return false;
            }
            settings.set_smooth_light(forward);
        }
        SettingsAction::Leave
        | SettingsAction::SyncTime
        | SettingsAction::Networks
        | SettingsAction::CalibrePassword
        | SettingsAction::FirmwareUpdate => return false,
    }
    true
}

/// Rows of the settings screen.
fn rows(light: bool) -> usize {
    1 + Setting::ALL.len() + OTHER_ROWS.len() + if light { LightRow::ALL.len() } else { 0 }
}

/// The settings screen, over home or over the book menu.
#[derive(Debug)]
pub(crate) struct SettingsScreen {
    list: ListState,
    /// Networks saved in `wifi.txt`: read when the screen opens and when it is on top again
    /// after a page over it, which may have changed them, not at every draw.
    saved_networks: usize,
    /// The sheet open over the rows, which takes every event.
    sheet: Option<Sheet>,
}

impl SettingsScreen {
    /// Opens the settings on their first setting: the fonts and folders to choose from are
    /// listed, and the settings in use are copied to be edited.
    pub(crate) fn open(ctx: &mut Ctx) -> Self {
        ctx.prepare_settings();
        ctx.edited = Some(ctx.settings.clone());
        let saved_networks = crate::wifi::saved_count(Rc::clone(&ctx.storage), &ctx.data_root);
        Self { list: ListState::at(1), saved_networks, sheet: None }
    }

    /// Acts on a row; `view` is the frame on the panel, which a sheet opens over.
    pub(crate) fn choose(&mut self, ctx: &mut Ctx, view: &View, row: usize) -> Transition {
        match action_at(row, ctx.has_front_light) {
            Some(action) => self.act(ctx, view, action),
            None => Transition::Stay,
        }
    }

    /// Acts on an action: leaves the screen, switches a setting to its next value, opens a
    /// sheet of values or a screen over the settings.
    fn act(&mut self, ctx: &mut Ctx, view: &View, action: SettingsAction) -> Transition {
        if action == SettingsAction::Leave {
            return SettingsScreen::leave(ctx);
        }
        let sheet = match action {
            SettingsAction::Cycle(setting) if setting.control() == Control::Picker => {
                Some(Sheet::pick(Pick::Value(setting), ctx))
            }
            SettingsAction::Font => Some(Sheet::pick(Pick::Font, ctx)),
            SettingsAction::BooksFolder => Some(Sheet::pick(Pick::BooksFolder, ctx)),
            SettingsAction::TimeZone => Some(Sheet::time_zone(ctx)),
            SettingsAction::Light(LightRow::Timer) => Some(Sheet::pick(Pick::LightTimer, ctx)),
            SettingsAction::Light(row @ (LightRow::Brightness | LightRow::Warmth)) => {
                Some(Sheet::level(row, view, ctx))
            }
            _ => None,
        };
        if let Some(sheet) = sheet {
            let mode = sheet.refresh(view, ctx);
            self.sheet = Some(sheet);
            return Transition::Redraw(mode);
        }
        let Some(edited) = ctx.edited.as_mut() else { return Transition::Stay };
        let dark = edited.dark();
        match action {
            // A setting of two values, and the smoothing of the light: switched in place.
            SettingsAction::Cycle(setting) => edited.cycle(setting),
            SettingsAction::Light(row) => edited.step_light(row),
            SettingsAction::SyncTime => {
                // The networks to join for the time sync.
                let format = ClockFormat {
                    zone: edited.time_zone(),
                    use_24h: edited.use_24h(),
                    date_format: edited.date_format(),
                };
                let transfer = Transfer::new(Rc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, Service::Time)
                    .with_clock_format(format);
                return Transition::Push(Box::new(transfer), RefreshMode::Half);
            }
            SettingsAction::Networks => {
                let networks = Networks::new(Rc::clone(&ctx.storage), &ctx.data_root);
                return Transition::Push(Box::new(networks), RefreshMode::Half);
            }
            SettingsAction::CalibrePassword => {
                let screen = PasswordScreen::new(Rc::clone(&ctx.storage), &ctx.data_root);
                return Transition::Push(Box::new(screen), RefreshMode::Half);
            }
            SettingsAction::FirmwareUpdate => {
                let screen = UpdateScreen::new(Rc::clone(&ctx.storage), &ctx.sd_root);
                return Transition::Push(Box::new(screen), RefreshMode::Half);
            }
            SettingsAction::Leave | SettingsAction::Font | SettingsAction::BooksFolder | SettingsAction::TimeZone => {
                return Transition::Stay;
            }
        }
        // The theme shows at once; the whole screen changes, so the refresh is full.
        let mode = if edited.dark() != dark { RefreshMode::Full } else { RefreshMode::Fast };
        Transition::Redraw(mode)
    }

    /// Moves the value of the selected row one step back or forward, without wrapping.
    fn step(&mut self, ctx: &mut Ctx, forward: bool) -> Transition {
        let Some(action) = action_at(self.list.selected, ctx.has_front_light) else { return Transition::Stay };
        let Some(edited) = ctx.edited.as_mut() else { return Transition::Stay };
        let dark = edited.dark();
        if !step_value(edited, action, forward, &ctx.fonts_available, &ctx.folders_available) {
            return Transition::Stay;
        }
        Transition::Redraw(if edited.dark() != dark { RefreshMode::Full } else { RefreshMode::Fast })
    }

    /// Leaves the settings screen. Changed settings are saved; from a book they apply to it:
    /// laid out again on the same place when the layout changed, and the book menu again when
    /// nothing did.
    pub(crate) fn leave(ctx: &mut Ctx) -> Transition {
        let edited = ctx.edited.take().unwrap_or_else(|| ctx.settings.clone());
        if ctx.book.is_none() {
            // From home: saved if changed, and home again.
            if edited != ctx.settings {
                let root = library_root(&*ctx.storage, &ctx.sd_root, &edited);
                if root != library_root(&*ctx.storage, &ctx.sd_root, &ctx.settings) {
                    ctx.browser = Browser::with_library(Rc::clone(&ctx.storage), &ctx.sd_root, &root, &ctx.data_root);
                }
                ctx.settings = edited;
                let _ = ctx.settings.save(&*ctx.storage, &ctx.data_root);
            }
            return Transition::Pop;
        }
        if edited == ctx.settings {
            return Transition::Pop;
        }
        let root = library_root(&*ctx.storage, &ctx.sd_root, &edited);
        if root != library_root(&*ctx.storage, &ctx.sd_root, &ctx.settings) {
            // The library starts at the new folder.
            ctx.browser = Browser::with_library(Rc::clone(&ctx.storage), &ctx.sd_root, &root, &ctx.data_root);
        }
        if !edited.changes_layout(&ctx.settings) {
            // Only how the page is drawn changed: the pages stay.
            ctx.settings = edited;
            let _ = ctx.settings.save(&*ctx.storage, &ctx.data_root);
            return Transition::PopToRoot;
        }
        // The place is saved with its position in the chapter, which survives the new layout;
        // the book closes before it is laid out again, so the two are never in memory together.
        let Some(reader) = ctx.book.take() else { return Transition::Stay };
        reader.save_position();
        let source = reader.source().clone();
        drop(reader);
        ctx.settings = edited;
        // A failed write keeps the settings for this session only.
        let _ = ctx.settings.save(&*ctx.storage, &ctx.data_root);
        // Finding the place again can take a minute deep in a large book: say so first.
        Transition::Work(Work::Reopen(source))
    }
}

/// The rows of the settings screen, each written from its action, in the language being
/// chosen.
struct SettingsRows<'a> {
    ctx: &'a Ctx,
    saved_networks: usize,
}

impl RowSource for SettingsRows<'_> {
    fn len(&self) -> usize {
        rows(self.ctx.has_front_light)
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(action) = action_at(index, self.ctx.has_front_light) else { return };
        let ctx = self.ctx;
        let edited = ctx.shown_settings();
        let language = edited.language();
        let t = |text: Text| text.get(language);
        let (label, value) = (&mut row.label, &mut row.note);
        let shown = match action {
            SettingsAction::Leave => {
                let apply = if ctx.book.is_some() { Text::ApplyAndReturn } else { Text::ApplyAndReturnHome };
                t(if *edited != ctx.settings { apply } else { Text::Back })
            }
            SettingsAction::Cycle(setting) => {
                let (label, shown) = edited.row(setting, language);
                value.push_str(shown);
                label
            }
            SettingsAction::Font => edited.font_row(language, value),
            SettingsAction::BooksFolder => t(edited.books_row(value)),
            SettingsAction::TimeZone => t(edited.time_zone_row(value)),
            SettingsAction::SyncTime => {
                row.mark = Mark::Chevron;
                t(Text::SyncTime)
            }
            SettingsAction::Networks => {
                row.mark = Mark::Chevron;
                let _ = write!(value, "{}", self.saved_networks);
                t(Text::WifiNetworks)
            }
            SettingsAction::CalibrePassword => {
                row.mark = Mark::Chevron;
                value.push_str(t(if ctx.calibre_password.is_set() { Text::PasswordSet } else { Text::PasswordNotSet }));
                t(Text::CalibrePassword)
            }
            SettingsAction::FirmwareUpdate => {
                row.mark = Mark::Chevron;
                t(Text::FirmwareUpdate)
            }
            SettingsAction::Light(row) => edited.light_row(row, language, value),
        };
        label.push_str(shown);
    }
}

impl Screen for SettingsScreen {
    fn kind(&self) -> Kind {
        Kind::Settings
    }

    fn event(&mut self, event: Event, view: &View, ctx: &mut Ctx) -> Transition {
        if let Some(sheet) = self.sheet.as_mut() {
            return match sheet.event(&event, view, ctx) {
                Outcome::Stay => Transition::Stay,
                Outcome::Redraw(mode) => Transition::Redraw(mode),
                Outcome::Close(mode) => {
                    self.sheet = None;
                    Transition::Redraw(mode)
                }
            };
        }
        match event {
            _ if event.is_short(Button::Power) || event.is_short(Button::Confirm) => {
                self.choose(ctx, view, self.list.selected)
            }
            Event::Button(
                InputEvent::Press(button @ (Button::Left | Button::Right))
                | InputEvent::Repeat(button @ (Button::Left | Button::Right)),
            ) => self.step(ctx, button == Button::Right),
            Event::Back => SettingsScreen::leave(ctx),
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, view, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, rows(ctx.has_front_light)),
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let t = |text: Text| text.get(ctx.shown_settings().language());
        let rows = SettingsRows { ctx, saved_networks: self.saved_networks };
        self.list.draw(canvas, &ctx.theme, t(Text::ReadingSettings), &rows, "", t(Text::HintChange));
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.draw(canvas, ctx);
        }
        Ok(Drawn::Frame)
    }

    /// Back from a page of the settings, on its row, with the settings as they were edited
    /// and the networks as the page left them.
    fn resume(&mut self, ctx: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
        self.saved_networks = crate::wifi::saved_count(Rc::clone(&ctx.storage), &ctx.data_root);
    }

    /// The selected row of the sheet open over the list, or of the list.
    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.sheet.as_ref().map_or(self.list.selected, Sheet::selected))
    }
}

/// What the tests look at.
#[cfg(test)]
impl SettingsScreen {
    /// The action of the row with the focus; `None` while a sheet is open.
    pub(crate) fn focused(&self, ctx: &Ctx) -> Option<SettingsAction> {
        if self.sheet.is_some() { None } else { action_at(self.list.selected, ctx.has_front_light) }
    }

    /// Where to tap the value at `index` in the list open over the rows.
    pub(crate) fn value_point(&self, view: &View, index: usize) -> Option<(i32, i32)> {
        self.sheet.as_ref().and_then(|sheet| sheet.value_point(view, index))
    }

    /// The value with the focus in the sheet open over the rows.
    pub(crate) fn sheet_selected(&self) -> Option<usize> {
        self.sheet.as_ref().map(Sheet::selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows stay where they were when they were numbered: the light rows last, only on a
    /// board with a front light.
    #[test]
    fn the_rows_keep_their_places() {
        assert_eq!((rows(false), rows(true)), (23, 27));
        assert_eq!(action_at(0, false), Some(SettingsAction::Leave));
        assert_eq!(action_at(1, false), Some(SettingsAction::Cycle(Setting::FontSize)));
        assert_eq!(action_at(15, false), Some(SettingsAction::Cycle(Setting::Theme)));
        assert_eq!(action_at(16, false), Some(SettingsAction::Font));
        assert_eq!(action_at(22, false), Some(SettingsAction::FirmwareUpdate));
        assert_eq!(action_at(23, false), None);
        assert_eq!(action_at(23, true), Some(SettingsAction::Light(LightRow::Brightness)));
        assert_eq!(action_at(26, true), Some(SettingsAction::Light(LightRow::Smooth)));
        assert_eq!(action_at(27, true), None);
    }
}
