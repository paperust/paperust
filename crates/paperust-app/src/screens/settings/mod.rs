//! The settings, from home or from the book menu, in two levels: the groups ([`Group`]: reading,
//! display, clock and time, device, network), each with a summary of its values, and the rows of
//! a group. From the book menu the settings open on the reading group, whose last row leads to
//! all the groups. A row of two values but the language switches in place; any other opens a list over the
//! rows, a level of the front light a stepper ([`sheet`]); actions open their screens. The first
//! row of the groups is "Back" (or "Apply" once something changed), of a group "‹ Settings". The
//! settings being edited are [`Ctx::edited`]; they apply when the screen is left.

mod sheet;

use std::fmt::Write;
use std::sync::Arc;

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

/// A group of settings, a row of the first level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Reading,
    Display,
    Clock,
    Device,
    Network,
}

impl Group {
    const ALL: [Group; 5] = [Group::Reading, Group::Display, Group::Clock, Group::Device, Group::Network];

    fn text(self) -> Text {
        match self {
            Group::Reading => Text::GroupReading,
            Group::Display => Text::GroupDisplay,
            Group::Clock => Text::GroupClock,
            Group::Device => Text::GroupDevice,
            Group::Network => Text::GroupNetwork,
        }
    }

    /// Its rows; the front light only on a board with one, last of the display.
    fn rows(self, light: bool) -> &'static [SettingsAction] {
        use SettingsAction::{
            BooksFolder, CalibrePassword, Cycle, FirmwareUpdate, Font, Light, Networks, SyncTime, TimeZone, WifiUpdate,
        };
        const READING: [SettingsAction; 9] = [
            Cycle(Setting::FontSize),
            Font,
            Cycle(Setting::LineSpacing),
            Cycle(Setting::Margins),
            Cycle(Setting::Indent),
            Cycle(Setting::Alignment),
            Cycle(Setting::Hyphenation),
            Cycle(Setting::TextSmoothing),
            Cycle(Setting::Orientation),
        ];
        const DISPLAY: [SettingsAction; 7] = [
            Cycle(Setting::Theme),
            Cycle(Setting::Language),
            Cycle(Setting::SleepScreen),
            Light(LightRow::Brightness),
            Light(LightRow::Warmth),
            Light(LightRow::Timer),
            Light(LightRow::Smooth),
        ];
        const CLOCK: [SettingsAction; 5] =
            [TimeZone, SyncTime, Cycle(Setting::Clock), Cycle(Setting::DateFormat), Cycle(Setting::BatteryClock)];
        const DEVICE: [SettingsAction; 4] = [Cycle(Setting::AutoSleep), BooksFolder, WifiUpdate, FirmwareUpdate];
        const NETWORK: [SettingsAction; 2] = [Networks, CalibrePassword];
        match self {
            Group::Reading => &READING,
            Group::Display if light => &DISPLAY,
            Group::Display => &DISPLAY[..3],
            Group::Clock => &CLOCK,
            Group::Device => &DEVICE,
            Group::Network => &NETWORK,
        }
    }
}

/// What the screen shows: the groups, or the rows of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Groups,
    /// The rows of a group; `direct` when the settings opened on it from the book menu: its
    /// first row leaves the settings and its last leads to the groups.
    Group {
        group: Group,
        direct: bool,
    },
}

impl Page {
    /// The action of a row; `None` past the last row.
    fn action(self, row: usize, light: bool) -> Option<SettingsAction> {
        match self {
            Page::Groups => match row {
                0 => Some(SettingsAction::Leave),
                _ => Group::ALL.get(row - 1).map(|group| SettingsAction::Open(*group)),
            },
            Page::Group { group, direct } => {
                let rows = group.rows(light);
                match row {
                    0 if direct => Some(SettingsAction::Leave),
                    0 => Some(SettingsAction::Groups),
                    _ if direct && row == rows.len() + 1 => Some(SettingsAction::Groups),
                    _ => rows.get(row - 1).copied(),
                }
            }
        }
    }

    /// How many rows it has.
    fn len(self, light: bool) -> usize {
        match self {
            Page::Groups => 1 + Group::ALL.len(),
            Page::Group { group, direct } => 1 + group.rows(light).len() + usize::from(direct),
        }
    }

    /// The row of an action, if it has one.
    fn row_of(self, action: SettingsAction, light: bool) -> Option<usize> {
        (0..self.len(light)).find(|row| self.action(*row, light) == Some(action))
    }
}

/// What a row of the settings screen does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsAction {
    /// Leaves the screen: "Back", or "Apply" once something changed.
    Leave,
    /// Opens a group.
    Open(Group),
    /// Back to the groups from a group: "‹ Settings", or "All settings" of the reading group
    /// opened from the book menu.
    Groups,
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
    /// Look for a newer release over Wi-Fi.
    WifiUpdate,
    FirmwareUpdate,
    /// A row of the front light, on a board with one.
    Light(LightRow),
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
            // A family no longer on the card stays until another is chosen in the list.
            let Some(current) = settings.font_index(fonts) else { return false };
            let Some(index) = step_index(current, fonts.len() + 1, forward) else { return false };
            settings.set_font_index(fonts, index);
        }
        SettingsAction::BooksFolder => {
            // Neither is a folder the list does not have, such as one inside another, replaced.
            let Some(current) = settings.books_folder_index(folders) else { return false };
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
        | SettingsAction::Open(_)
        | SettingsAction::Groups
        | SettingsAction::SyncTime
        | SettingsAction::Networks
        | SettingsAction::CalibrePassword
        | SettingsAction::WifiUpdate
        | SettingsAction::FirmwareUpdate => return false,
    }
    true
}

/// The settings screen, over home or over the book menu.
#[derive(Debug)]
pub(crate) struct SettingsScreen {
    page: Page,
    list: ListState,
    /// Networks saved in `wifi.txt`: read when the screen opens and when it is on top again
    /// after a page over it, which may have changed them, not at every draw.
    saved_networks: usize,
    /// The sheet open over the rows, which takes every event.
    sheet: Option<Sheet>,
}

impl SettingsScreen {
    /// Opens the settings: from a book on the first row of the reading group, from home on
    /// the reading group among the groups. The fonts and folders to choose from are listed, and
    /// the settings in use are copied to be edited.
    pub(crate) fn open(ctx: &mut Ctx) -> Self {
        ctx.prepare_settings();
        ctx.edited = Some(ctx.settings.clone());
        let saved_networks = crate::wifi::saved_count(Arc::clone(&ctx.storage), &ctx.data_root);
        let page = if ctx.book.is_some() { Page::Group { group: Group::Reading, direct: true } } else { Page::Groups };
        Self { page, list: ListState::at(1), saved_networks, sheet: None }
    }

    /// The action of the row with the focus.
    fn focused_action(&self, ctx: &Ctx) -> Option<SettingsAction> {
        self.page.action(self.list.selected, ctx.has_front_light)
    }

    /// Acts on a row; `view` is the frame on the panel, which a sheet opens over.
    pub(crate) fn choose(&mut self, ctx: &mut Ctx, view: &View, row: usize) -> Transition {
        match self.page.action(row, ctx.has_front_light) {
            Some(action) => self.act(ctx, view, action),
            None => Transition::Stay,
        }
    }

    /// Shows `page` with the focus on `row`.
    fn show(&mut self, page: Page, row: usize) -> Transition {
        self.page = page;
        self.list = ListState::at(row);
        Transition::Redraw(RefreshMode::Half)
    }

    /// Back: from a group opened among the groups to them, on its row; from the groups, or the
    /// reading group opened from the book menu, out of the settings.
    fn back(&mut self, ctx: &mut Ctx) -> Transition {
        match self.page {
            Page::Group { group, direct: false } => {
                let row = Page::Groups.row_of(SettingsAction::Open(group), ctx.has_front_light).unwrap_or(1);
                self.show(Page::Groups, row)
            }
            Page::Groups | Page::Group { direct: true, .. } => SettingsScreen::leave(ctx),
        }
    }

    /// Acts on an action: leaves the screen, switches a setting to its next value, opens a
    /// sheet of values or a screen over the settings.
    fn act(&mut self, ctx: &mut Ctx, view: &View, action: SettingsAction) -> Transition {
        match action {
            SettingsAction::Leave => return SettingsScreen::leave(ctx),
            SettingsAction::Open(group) => return self.show(Page::Group { group, direct: false }, 1),
            SettingsAction::Groups => {
                let opened = match self.page {
                    // "All settings": the groups, on the reading group.
                    Page::Group { direct: true, .. } => Group::Reading,
                    Page::Group { group, .. } => group,
                    Page::Groups => return Transition::Stay,
                };
                let row = Page::Groups.row_of(SettingsAction::Open(opened), ctx.has_front_light).unwrap_or(1);
                return self.show(Page::Groups, row);
            }
            _ => {}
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
                let transfer = Transfer::new(Arc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, Service::Time)
                    .with_clock_format(format);
                return Transition::Push(Box::new(transfer), RefreshMode::Half);
            }
            SettingsAction::Networks => {
                let networks = Networks::new(Arc::clone(&ctx.storage), &ctx.data_root);
                return Transition::Push(Box::new(networks), RefreshMode::Half);
            }
            SettingsAction::CalibrePassword => {
                let screen = PasswordScreen::new(Arc::clone(&ctx.storage), &ctx.data_root);
                return Transition::Push(Box::new(screen), RefreshMode::Half);
            }
            SettingsAction::WifiUpdate => {
                let transfer =
                    Transfer::new(Arc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, Service::ReleaseCheck);
                return Transition::Push(Box::new(transfer), RefreshMode::Half);
            }
            SettingsAction::FirmwareUpdate => {
                let screen = UpdateScreen::new(Arc::clone(&ctx.storage), &ctx.sd_root);
                return Transition::Push(Box::new(screen), RefreshMode::Half);
            }
            SettingsAction::Leave
            | SettingsAction::Open(_)
            | SettingsAction::Groups
            | SettingsAction::Font
            | SettingsAction::BooksFolder
            | SettingsAction::TimeZone => return Transition::Stay,
        }
        // The theme shows at once; the whole screen changes, so the refresh is full.
        let mode = if edited.dark() != dark { RefreshMode::Full } else { RefreshMode::Fast };
        Transition::Redraw(mode)
    }

    /// Moves the value of the selected row one step back or forward, without wrapping.
    fn step(&mut self, ctx: &mut Ctx, forward: bool) -> Transition {
        let Some(action) = self.focused_action(ctx) else { return Transition::Stay };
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
                    ctx.browser = Browser::with_library(Arc::clone(&ctx.storage), &ctx.sd_root, &root, &ctx.data_root);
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
            ctx.browser = Browser::with_library(Arc::clone(&ctx.storage), &ctx.sd_root, &root, &ctx.data_root);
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
    page: Page,
    ctx: &'a Ctx,
    saved_networks: usize,
}

impl SettingsRows<'_> {
    /// The summary of a group: its main values, in `value`.
    fn summary(&self, group: Group, value: &mut String) {
        let edited = self.ctx.shown_settings();
        let language = edited.language();
        let shown = |setting: Setting| edited.row(setting, language).1;
        match group {
            Group::Reading => {
                value.push_str(shown(Setting::FontSize));
                value.push_str(", ");
                edited.font_row(language, value);
            }
            Group::Display => {
                value.push_str(shown(Setting::Theme));
                value.push_str(", ");
                value.push_str(shown(Setting::Language));
            }
            Group::Clock => {
                edited.time_zone_row(value);
                value.push_str(", ");
                value.push_str(shown(Setting::Clock));
            }
            Group::Device => {
                value.push_str(Text::AutoSleep.get(language));
                value.push_str(": ");
                value.push_str(shown(Setting::AutoSleep));
            }
            Group::Network => {
                let _ = write!(value, "{}: {}", Text::WifiShort.get(language), self.saved_networks);
            }
        }
    }
}

impl RowSource for SettingsRows<'_> {
    fn len(&self) -> usize {
        self.page.len(self.ctx.has_front_light)
    }

    fn row(&self, index: usize, row: &mut Row) {
        let Some(action) = self.page.action(index, self.ctx.has_front_light) else { return };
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
            SettingsAction::Open(group) => {
                row.mark = Mark::Chevron;
                self.summary(group, value);
                t(group.text())
            }
            SettingsAction::Groups if matches!(self.page, Page::Group { direct: true, .. }) => {
                row.mark = Mark::Chevron;
                t(Text::AllSettings)
            }
            SettingsAction::Groups => {
                label.push_str("‹ ");
                t(Text::Settings)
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
            SettingsAction::WifiUpdate => {
                row.mark = Mark::Chevron;
                t(Text::WifiUpdate)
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
            Event::Back => self.back(ctx),
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, view, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, self.page.len(ctx.has_front_light)),
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        let t = |text: Text| text.get(ctx.shown_settings().language());
        let title = match self.page {
            Page::Groups => Text::Settings,
            Page::Group { group, .. } => group.text(),
        };
        // The keys of the board: Confirm and Left/Right on the X3 and the X4, a tap on the X4
        // Pro, Power without its touch controller.
        let hint = if ctx.has_button_row {
            Text::HintSettingsButtons
        } else if ctx.has_touch {
            Text::HintSettingsTouch
        } else {
            Text::HintChange
        };
        let rows = SettingsRows { page: self.page, ctx, saved_networks: self.saved_networks };
        self.list.draw(canvas, &ctx.theme, t(title), &rows, "", t(hint));
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.draw(canvas, ctx);
        }
        Ok(Drawn::Frame)
    }

    /// Back from a page of the settings, on its row, with the settings as they were edited
    /// and the networks as the page left them.
    fn resume(&mut self, ctx: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
        self.saved_networks = crate::wifi::saved_count(Arc::clone(&ctx.storage), &ctx.data_root);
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
        if self.sheet.is_some() { None } else { self.focused_action(ctx) }
    }

    /// Whether the page shown has a row of `action`.
    pub(crate) fn has_row(&self, ctx: &Ctx, action: SettingsAction) -> bool {
        self.page.row_of(action, ctx.has_front_light).is_some()
    }

    /// The row to choose on the way to the row of `action`, which the page shown does not
    /// have: among the groups its group, in a group the way back to the groups.
    pub(crate) fn way_to(&self, ctx: &Ctx, action: SettingsAction) -> SettingsAction {
        match self.page {
            Page::Groups => Group::ALL
                .into_iter()
                .find(|group| group.rows(ctx.has_front_light).contains(&action))
                .map_or(SettingsAction::Leave, SettingsAction::Open),
            Page::Group { .. } => SettingsAction::Groups,
        }
    }

    /// The rows of every page, as `ctx` shows them with `saved_networks`: the groups, every
    /// group, and the reading group opened from a book.
    pub(crate) fn every_row(ctx: &Ctx, saved_networks: usize) -> Vec<Row> {
        let mut pages = vec![Page::Groups, Page::Group { group: Group::Reading, direct: true }];
        pages.extend(Group::ALL.map(|group| Page::Group { group, direct: false }));
        let mut every = Vec::new();
        for page in pages {
            let rows = SettingsRows { page, ctx, saved_networks };
            for index in 0..rows.len() {
                let mut row = Row::default();
                rows.row(index, &mut row);
                every.push(row);
            }
        }
        every
    }

    /// Where to tap a target of the stepper open over the rows.
    pub(crate) fn level_point(&self, view: &View, target: paperust_ui::StepperHit) -> Option<(i32, i32)> {
        self.sheet.as_ref().and_then(|sheet| sheet.level_point(view, target))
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

    /// Left and Right keep a books folder and a font family their lists do not have.
    #[test]
    fn a_value_not_in_its_list_is_not_stepped_over() {
        let mut settings = Settings::parse("books_folder=/books/scifi\nreader_font_small=Gone\n");
        let before = settings.clone();
        let names = ["Books".to_string(), "Comics".to_string()];
        for action in [SettingsAction::BooksFolder, SettingsAction::Font] {
            for forward in [true, false] {
                assert!(!step_value(&mut settings, action, forward, &names, &names), "{action:?}");
            }
        }
        assert!(settings == before);
    }

    /// The groups lead to their rows, the reading group opened from a book to the groups; the
    /// front light only on a board with one.
    #[test]
    fn the_groups_hold_every_row_once() {
        assert_eq!(Page::Groups.action(0, false), Some(SettingsAction::Leave));
        assert_eq!(Page::Groups.action(1, false), Some(SettingsAction::Open(Group::Reading)));
        assert_eq!(Page::Groups.len(false), 6);
        let reading = Page::Group { group: Group::Reading, direct: false };
        assert_eq!(reading.action(0, false), Some(SettingsAction::Groups));
        assert_eq!(reading.action(1, false), Some(SettingsAction::Cycle(Setting::FontSize)));
        assert_eq!(reading.action(10, false), None);
        let direct = Page::Group { group: Group::Reading, direct: true };
        assert_eq!(direct.action(0, false), Some(SettingsAction::Leave));
        assert_eq!(direct.action(10, false), Some(SettingsAction::Groups), "All settings, last");
        assert_eq!(direct.len(false), 11);
        let display = |light| Page::Group { group: Group::Display, direct: false }.len(light);
        assert_eq!((display(false), display(true)), (4, 8));
        // Every setting, and every other row, in exactly one group.
        for light in [false, true] {
            let mut actions: Vec<SettingsAction> =
                Group::ALL.iter().flat_map(|group| group.rows(light).iter().copied()).collect();
            let count = actions.len();
            actions.dedup();
            assert_eq!(actions.len(), count);
            for setting in Setting::ALL {
                assert!(actions.contains(&SettingsAction::Cycle(*setting)), "{setting:?}");
            }
            assert_eq!(count, Setting::ALL.len() + 7 + if light { 4 } else { 0 });
        }
    }
}
