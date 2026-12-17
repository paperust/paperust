//! The reading settings, from the book menu or from home: "Back" (or "Apply" once something
//! changed), the settings, the font family, the books folder, the time zone, the time sync, the
//! saved networks, the Calibre password, the firmware update and, on a board with one, the front
//! light. A row switches its setting to the next value or opens a screen over the settings. The
//! settings being edited are [`Ctx::edited`]; they apply when the screen is left.

use std::rc::Rc;

use paperust_gfx::Renderer;
use paperust_hal::RefreshMode;
use paperust_platform::Button;

use crate::browser::Browser;
use crate::calibre_password::PasswordScreen;
use crate::ctx::{Ctx, library_root};
use crate::firmware_update::UpdateScreen;
use crate::list::{ListState, Row};
use crate::networks::Networks;
use crate::screens::{Drawn, Event, Kind, Screen, Transition};
use crate::settings::{LightRow, Setting, Settings};
use crate::shell::Work;
use crate::strings::Text;
use crate::transfer::{ClockFormat, Service, Transfer};

/// First row of the settings screen; the settings follow it, then the font family.
pub(crate) const SETTINGS_BACK: usize = 0;

/// Row of the font family on the settings screen, the last one.
pub(crate) fn settings_font_row(_: &Settings) -> usize {
    Setting::ALL.len() + 1
}

/// Row of the books folder on the settings screen, after the font family.
pub(crate) fn settings_books_row(settings: &Settings) -> usize {
    settings_font_row(settings) + 1
}

/// Row of the time zone of the clock, after the books folder.
pub(crate) fn settings_time_zone_row(settings: &Settings) -> usize {
    settings_books_row(settings) + 1
}

/// Row of the time sync over the network, after the time zone (the "Sync Now" of the C++
/// clock app, which has no counterpart here).
pub(crate) fn settings_sync_time_row(settings: &Settings) -> usize {
    settings_time_zone_row(settings) + 1
}

/// Row of the saved Wi-Fi networks, after the time sync.
pub(crate) fn settings_wifi_row(settings: &Settings) -> usize {
    settings_sync_time_row(settings) + 1
}

/// Rows of the settings screen.
fn settings_rows(settings: &Settings, light: bool) -> usize {
    settings_light_row(settings) + if light { LightRow::ALL.len() } else { 0 }
}

/// Row of the Calibre password, after the saved networks.
pub(crate) fn settings_calibre_row(settings: &Settings) -> usize {
    settings_wifi_row(settings) + 1
}

/// Row of the firmware update, after the Calibre password (`Firmware Update` of the C++
/// settings menu).
pub(crate) fn settings_update_row(settings: &Settings) -> usize {
    settings_calibre_row(settings) + 1
}

/// First row of the front light, after the firmware update, on a board with one:
/// brightness, warmth, the timer and smoothing.
pub(crate) fn settings_light_row(settings: &Settings) -> usize {
    settings_update_row(settings) + 1
}

/// The settings screen, over home or over the book menu.
#[derive(Debug)]
pub(crate) struct SettingsScreen {
    list: ListState,
}

impl SettingsScreen {
    /// Opens the settings on their first row: the fonts and folders to choose from are listed,
    /// and the settings in use are copied to be edited.
    pub(crate) fn open(ctx: &mut Ctx) -> Self {
        ctx.prepare_settings();
        ctx.edited = Some(ctx.settings.clone());
        Self { list: ListState::at(SETTINGS_BACK + 1) }
    }

    /// Acts on a row: leaves the screen, switches a setting to its next value, or opens a
    /// screen over the settings.
    pub(crate) fn choose(&mut self, ctx: &mut Ctx, selected: usize) -> Transition {
        if selected == SETTINGS_BACK {
            return SettingsScreen::leave(ctx);
        }
        let Some(edited) = ctx.edited.as_mut() else { return Transition::Stay };
        let dark = edited.dark();
        if let Some(setting) = selected.checked_sub(1).and_then(|index| Setting::ALL.get(index)) {
            edited.cycle(*setting);
        } else if selected == settings_font_row(edited) {
            edited.cycle_font(&ctx.fonts_available);
        } else if selected == settings_books_row(edited) {
            edited.cycle_books_folder(&ctx.folders_available);
        } else if selected == settings_time_zone_row(edited) {
            edited.cycle_time_zone();
        } else if selected == settings_sync_time_row(edited) {
            // The networks to join for the time sync.
            let format = ClockFormat {
                utc_offset: edited.utc_offset(),
                use_24h: edited.use_24h(),
                date_format: edited.date_format(),
            };
            let transfer = Transfer::new(Rc::clone(&ctx.storage), &ctx.sd_root, &ctx.data_root, Service::Time)
                .with_clock_format(format);
            return Transition::Push(Box::new(transfer), RefreshMode::Half);
        } else if selected == settings_wifi_row(edited) {
            let networks = Networks::new(Rc::clone(&ctx.storage), &ctx.data_root);
            return Transition::Push(Box::new(networks), RefreshMode::Half);
        } else if selected == settings_calibre_row(edited) {
            let screen = PasswordScreen::new(Rc::clone(&ctx.storage), &ctx.data_root);
            return Transition::Push(Box::new(screen), RefreshMode::Half);
        } else if selected == settings_update_row(edited) {
            let screen = UpdateScreen::new(Rc::clone(&ctx.storage), &ctx.sd_root);
            return Transition::Push(Box::new(screen), RefreshMode::Half);
        } else if ctx.has_front_light && (settings_light_row(edited)..settings_rows(edited, true)).contains(&selected) {
            edited.step_light(LightRow::ALL[selected - settings_light_row(edited)]);
        } else {
            return Transition::Stay;
        }
        // The theme shows at once; the whole screen changes, so the refresh is full.
        let mode = if edited.dark() != dark { RefreshMode::Full } else { RefreshMode::Fast };
        Transition::Redraw(mode)
    }

    /// Leaves the settings screen. Changed settings are saved; from a book they apply to it:
    /// laid out again on the same place when the layout changed, and the book menu again when
    /// nothing did.
    fn leave(ctx: &mut Ctx) -> Transition {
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

impl Screen for SettingsScreen {
    fn kind(&self) -> Kind {
        Kind::Settings
    }

    fn event(&mut self, event: Event, _: &Renderer, ctx: &mut Ctx) -> Transition {
        match event {
            _ if event.is_short(Button::Power) => self.choose(ctx, self.list.selected),
            Event::Back => SettingsScreen::leave(ctx),
            Event::Tap { y, .. } => match self.list.row_at(y) {
                Some(row) => {
                    self.list.selected = row;
                    self.choose(ctx, row)
                }
                None => Transition::Stay,
            },
            _ => {
                let moved = match (event.list_step(), event.list_page()) {
                    (Some(down), _) => self.list.step(down, settings_rows(ctx.shown_settings(), ctx.has_front_light)),
                    (_, Some(down)) => self.list.page(down),
                    _ => false,
                };
                if moved { Transition::Redraw(RefreshMode::Fast) } else { Transition::Stay }
            }
        }
    }

    fn draw(&mut self, renderer: &mut Renderer, ctx: &mut Ctx) -> Result<Drawn, String> {
        let edited = ctx.shown_settings();
        let changed = *edited != ctx.settings;
        // In the language being chosen, so that the choice shows at once.
        let language = edited.language();
        let t = |text: Text| text.get(language);
        let apply = if ctx.book.is_some() { Text::ApplyAndReturn } else { Text::ApplyAndReturnHome };
        let mut rows = vec![Row::new(t(if changed { apply } else { Text::Back }))];
        rows.extend(Setting::ALL.iter().map(|setting| {
            let (label, value) = edited.row(*setting, language);
            Row::with_note(label, value)
        }));
        let (label, value) = edited.font_row(language);
        rows.push(Row::with_note(label, value));
        let (label, value) = edited.books_row();
        rows.push(Row::with_note(t(label), value));
        let (label, value) = edited.time_zone_row();
        rows.push(Row::with_note(t(label), value));
        rows.push(Row::new(t(Text::SyncTime)));
        let saved = crate::wifi::saved_count(Rc::clone(&ctx.storage), &ctx.data_root);
        rows.push(Row::with_note(t(Text::WifiNetworks), format!("{saved}")));
        let calibre = if ctx.calibre_password.is_set() { Text::PasswordSet } else { Text::PasswordNotSet };
        rows.push(Row::with_note(t(Text::CalibrePassword), t(calibre)));
        rows.push(Row::new(t(Text::FirmwareUpdate)));
        if ctx.has_front_light {
            for row in LightRow::ALL {
                let (label, value) = edited.light_row(row, language);
                rows.push(Row::with_note(label, value));
            }
        }
        self.list.draw(renderer, t(Text::ReadingSettings), &rows, "", t(Text::HintChange));
        Ok(Drawn::Frame)
    }

    /// Back from a page of the settings, on its row, with the settings as they were edited.
    fn resume(&mut self, _: &mut Ctx) {
        self.list = ListState::at(self.list.selected);
    }

    #[cfg(test)]
    fn selected_row(&self) -> Option<usize> {
        Some(self.list.selected)
    }
}
