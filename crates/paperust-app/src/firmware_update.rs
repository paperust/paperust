//! The firmware update screen of the settings (`FirmwareUpdateView` and the firmware part of
//! `SettingsState` in C++): the image `/firmware.bin` on the card, a press to start, the
//! progress, and how it ended. The platform does the update: it gets the request as
//! [`crate::Effect::Update`], verifies the image while writing it to the spare slot, reports the
//! progress and the end, and restarts after a success.
//!
//! The update at start from `/force_update.bin` is the platform's alone; the shell only draws
//! its notice ([`draw_notice`]).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use paperust_builtin_fonts as builtin;

use paperust_fonts::Style;
use paperust_gfx::{Canvas, View};
use paperust_hal::RefreshMode;
use paperust_hal::storage::Storage;
use paperust_platform::{Button, Color, InputEvent};
use paperust_ui::Theme;

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::screens::{self, Drawn, Event, Kind, Transition};
use crate::strings::{Language, Text};
use paperust_ui::list::MARGIN;

/// The image the settings update from, at the root of the card (`PAPYRIX_FIRMWARE_FILE`).
pub const FILE: &str = "firmware.bin";
/// The image the platform updates from at start, then removes (`PAPYRIX_EMERGENCY_FW_FILE`).
pub const FORCED_FILE: &str = "force_update.bin";
/// The bar is drawn again after this many thousandths more.
const PROGRESS_STEP: u64 = 50;

/// How an update ended, from the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareResult {
    /// Written and made the boot slot: the platform restarts.
    Updated,
    /// An image for another chip or board (`UPDATE_WRONG_DEVICE`).
    WrongDevice,
    /// An image without the signature it needs (`paperust_platform::firmware::signature`).
    Unsigned,
    /// An image signed with a key this build does not trust, or whose signature does not match.
    BadSignature,
    /// Anything else: a damaged image, the card, the flash. The boot slot is unchanged.
    Failed,
}

impl FirmwareResult {
    /// How an update ends when the image check refuses the image with `error`.
    pub fn refused(error: paperust_platform::firmware::ImageError) -> FirmwareResult {
        use paperust_platform::firmware::ImageError;
        match error {
            ImageError::BadChip | ImageError::BadBoard => FirmwareResult::WrongDevice,
            ImageError::Unsigned => FirmwareResult::Unsigned,
            ImageError::UnknownKey | ImageError::BadSignature => FirmwareResult::BadSignature,
            _ => FirmwareResult::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for Power, with the image on the card or without.
    Ready {
        found: bool,
    },
    /// The platform writes; `shown` is the progress last drawn, in thousandths.
    Updating {
        done: u64,
        total: u64,
        shown: u64,
    },
    Ended(FirmwareResult),
    /// Power found no image.
    NoFile,
}

/// The screen.
#[derive(Debug)]
pub struct UpdateScreen {
    storage: Rc<dyn Storage>,
    file: PathBuf,
    phase: Phase,
    /// The update asked of the platform, until it takes it.
    request: Option<PathBuf>,
}

impl UpdateScreen {
    pub fn new(storage: Rc<dyn Storage>, sd_root: &Path) -> Self {
        let file = sd_root.join(FILE);
        let found = storage.is_file(&file);
        Self { storage, file, phase: Phase::Ready { found }, request: None }
    }

    /// The image to update from, once Power asked for it.
    pub fn take_request(&mut self) -> Option<PathBuf> {
        self.request.take()
    }

    /// True while the platform writes, or restarts after it: the screen cannot be left.
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Updating { .. } | Phase::Ended(FirmwareResult::Updated))
    }

    fn ready(&mut self) {
        self.phase = Phase::Ready { found: self.storage.is_file(&self.file) };
    }

    pub fn back(&mut self) -> Transition {
        if self.busy() { Transition::Stay } else { Transition::Pop }
    }

    pub fn handle(&mut self, event: InputEvent) -> Transition {
        let pressed = matches!(event, InputEvent::Release { long: false, .. });
        if !pressed || self.busy() {
            return Transition::Stay;
        }
        let run = matches!(event, InputEvent::Release { button: Button::Power | Button::Confirm, .. });
        match self.phase {
            // Any button goes on after a failure (`PRESS_ANY_BUTTON`).
            Phase::Ended(_) | Phase::NoFile => self.ready(),
            Phase::Ready { found: true } if run => self.start(),
            // Three buttons have no Back: the others leave, as Back of C++ does.
            Phase::Ready { .. } => return Transition::Pop,
            Phase::Updating { .. } => return Transition::Stay,
        }
        Transition::Redraw(RefreshMode::Fast)
    }

    /// A tap starts, or goes on after a failure, as Power does.
    pub fn tap(&mut self) -> Transition {
        self.handle(InputEvent::Release { button: Button::Power, long: false })
    }

    fn start(&mut self) {
        // The card may have changed since the screen opened.
        let Ok(meta) = self.storage.metadata(&self.file) else {
            self.phase = Phase::NoFile;
            return;
        };
        if !meta.is_file() {
            self.phase = Phase::NoFile;
            return;
        }
        self.phase = Phase::Updating { done: 0, total: meta.len, shown: 0 };
        self.request = Some(self.file.clone());
    }

    /// The platform wrote `done` of `total` bytes; true when the bar moved enough to be drawn.
    pub fn progress(&mut self, done: u64, total: u64) -> bool {
        let Phase::Updating { shown, .. } = self.phase else { return false };
        let now = done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0);
        let moved = now >= shown + PROGRESS_STEP;
        self.phase = Phase::Updating { done, total, shown: if moved { now } else { shown } };
        moved
    }

    pub fn finished(&mut self, result: FirmwareResult) {
        self.phase = Phase::Ended(result);
    }

    pub fn draw(&self, canvas: &mut Canvas, theme: &Theme, language: Language) {
        let t = |text: Text| text.get(language);
        canvas.clear_screen(Color::White);
        let (width, height) = (canvas.screen_width(), canvas.screen_height());
        canvas.draw_text(builtin::UI, MARGIN, MARGIN, t(Text::FirmwareUpdate), true, Style::Bold);
        let line_y = MARGIN + canvas.line_height(builtin::UI) + 4;
        canvas.fill_rect(MARGIN, line_y, width - 2 * MARGIN, 1, Color::Black);

        let line = canvas.line_height(builtin::UI);
        let mut y = line_y + 2 * line;
        let mut text = |canvas: &mut Canvas, words: &str| {
            let lines = paperust_ui::draw_centered_text(canvas, theme, y, words);
            y += (lines.max(1) * line).max(30) + 10;
        };
        text(canvas, t(Text::FirmwareWarning));
        let hint = match self.phase {
            Phase::Ready { found: true } => {
                text(canvas, t(Text::FirmwareFound));
                Some(Text::HintRunUpdate)
            }
            Phase::Ready { found: false } => {
                text(canvas, t(Text::NoFirmwareFile));
                Some(Text::HintAnyButtonBack)
            }
            Phase::NoFile => {
                text(canvas, t(Text::NoFirmwareFile));
                text(canvas, t(Text::PressAnyButton));
                None
            }
            Phase::Updating { done, total, .. } => {
                text(canvas, t(Text::FlashingUpdate));
                let done = done.min(total).saturating_mul(1000).checked_div(total).unwrap_or(0) as i32;
                paperust_ui::draw_progress(canvas, theme, y, done, 1000);
                None
            }
            Phase::Ended(FirmwareResult::Updated) => {
                text(canvas, t(Text::UpdateComplete));
                None
            }
            Phase::Ended(result) => {
                text(
                    canvas,
                    t(match result {
                        FirmwareResult::WrongDevice => Text::UpdateWrongDevice,
                        FirmwareResult::Unsigned => Text::UpdateUnsigned,
                        FirmwareResult::BadSignature => Text::UpdateBadSignature,
                        _ => Text::UpdateFailed,
                    }),
                );
                text(canvas, t(Text::PressAnyButton));
                None
            }
        };
        if let Some(hint) = hint {
            let footer_y = height - canvas.line_height(builtin::SMALL) - MARGIN;
            canvas.draw_text(builtin::SMALL, MARGIN, footer_y, t(hint), true, Style::Regular);
        }
    }
}

/// What the platform does after the update at start from [`FORCED_FILE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcedEnd {
    /// Updated and the file is gone: restart into the new image.
    Restart,
    /// Not updated, the file is gone: start the reader as it was.
    Boot,
    /// The file stayed on the card: no restart, which would update again from it at every
    /// start. The boot slot goes back to the running image (if it was switched), the screen
    /// says so, and the reader starts as it was.
    FileKept,
}

/// The end of the update at start: `result` of the update, and whether the file was removed.
pub fn forced_end(result: FirmwareResult, removed: bool) -> ForcedEnd {
    match (result, removed) {
        (_, false) => ForcedEnd::FileKept,
        (FirmwareResult::Updated, true) => ForcedEnd::Restart,
        _ => ForcedEnd::Boot,
    }
}

impl screens::Screen for UpdateScreen {
    fn kind(&self) -> Kind {
        Kind::Page
    }

    fn event(&mut self, event: Event, _: &View, ctx: &mut Ctx) -> Transition {
        let transition = match event {
            Event::Button(event) => self.handle(event),
            Event::Back => self.back(),
            Event::Tap { .. } => self.tap(),
            // The bar, now and then.
            Event::FirmwareProgress { done, total } => {
                return if self.progress(done, total) {
                    Transition::Redraw(RefreshMode::Fast)
                } else {
                    Transition::Stay
                };
            }
            Event::FirmwareFinished(result) => {
                self.finished(result);
                return Transition::Redraw(RefreshMode::Half);
            }
            _ => return Transition::Stay,
        };
        // Every request passes here, so the platform never misses one however the page is left.
        if let Some(file) = self.take_request() {
            ctx.firmware_request = Some(file);
        }
        transition
    }

    fn draw(&mut self, canvas: &mut Canvas, ctx: &mut Ctx) -> Result<Drawn, AppError> {
        UpdateScreen::draw(self, canvas, &ctx.theme, ctx.shown_settings().language());
        Ok(Drawn::Frame)
    }
}

/// The notice of the update at start (`showEmergencyUpdateNotice`): drawn once before the
/// platform writes, with no progress.
pub fn draw_notice(canvas: &mut Canvas, language: Language) {
    let t = |text: Text| text.get(language);
    // Drawn by the platform before the shell starts, in the light theme.
    let theme = Theme::light();
    canvas.clear_screen(Color::White);
    let center = canvas.screen_height() / 2;
    paperust_ui::draw_centered_text(
        canvas,
        &theme,
        center - 24 - canvas.line_height(builtin::UI),
        t(Text::FirmwareUpdateInProgress),
    );
    paperust_ui::draw_centered_text(canvas, &theme, center + 24, t(Text::DoNotPowerOff));
}

/// The message when [`FORCED_FILE`] could not be removed ([`ForcedEnd::FileKept`]).
pub fn draw_file_kept(canvas: &mut Canvas, language: Language) {
    crate::screens::draw_message(canvas, Text::FirmwareUpdate.get(language), Text::ForcedFileKept.get(language));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    use paperust_hal::storage::StdStorage;

    #[test]
    fn the_update_at_start_restarts_only_when_its_file_is_gone() {
        assert_eq!(forced_end(FirmwareResult::Updated, true), ForcedEnd::Restart);
        assert_eq!(forced_end(FirmwareResult::Updated, false), ForcedEnd::FileKept);
        assert_eq!(forced_end(FirmwareResult::Failed, true), ForcedEnd::Boot);
        assert_eq!(forced_end(FirmwareResult::WrongDevice, false), ForcedEnd::FileKept);
        assert_eq!(forced_end(FirmwareResult::Unsigned, true), ForcedEnd::Boot);
    }

    #[test]
    fn refused_images_end_by_their_error() {
        use paperust_platform::firmware::ImageError;
        assert_eq!(FirmwareResult::refused(ImageError::BadBoard), FirmwareResult::WrongDevice);
        assert_eq!(FirmwareResult::refused(ImageError::BadChip), FirmwareResult::WrongDevice);
        assert_eq!(FirmwareResult::refused(ImageError::Unsigned), FirmwareResult::Unsigned);
        assert_eq!(FirmwareResult::refused(ImageError::UnknownKey), FirmwareResult::BadSignature);
        assert_eq!(FirmwareResult::refused(ImageError::BadSignature), FirmwareResult::BadSignature);
        assert_eq!(FirmwareResult::refused(ImageError::BadChecksum), FirmwareResult::Failed);
    }

    fn card(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("paperust-firmware-screen-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn short(screen: &mut UpdateScreen, button: Button) -> Transition {
        screen.handle(InputEvent::Press(button));
        screen.handle(InputEvent::Release { button, long: false })
    }

    #[test]
    fn power_asks_for_the_update_and_the_screen_holds_until_it_ends() {
        let root = card("flow");
        let mut screen = UpdateScreen::new(Rc::new(StdStorage), &root);
        assert_eq!(screen.phase, Phase::Ready { found: false });
        assert!(matches!(short(&mut screen, Button::Power), Transition::Pop), "nothing to update from");
        std::fs::write(root.join(FILE), vec![0u8; 3000]).unwrap();
        let mut screen = UpdateScreen::new(Rc::new(StdStorage), &root);
        assert_eq!(screen.phase, Phase::Ready { found: true });
        // The image goes before Power: the screen says so, any button goes on.
        std::fs::remove_file(root.join(FILE)).unwrap();
        assert!(matches!(short(&mut screen, Button::Power), Transition::Redraw(RefreshMode::Fast)));
        assert_eq!(screen.phase, Phase::NoFile);
        assert_eq!(screen.take_request(), None);
        std::fs::write(root.join(FILE), vec![0u8; 3000]).unwrap();
        short(&mut screen, Button::Down);
        assert_eq!(screen.phase, Phase::Ready { found: true });

        short(&mut screen, Button::Power);
        assert_eq!(screen.take_request(), Some(root.join(FILE)));
        assert_eq!(screen.take_request(), None, "asked once");
        assert!(screen.busy());
        assert!(matches!(screen.back(), Transition::Stay), "no leaving while it writes");
        assert!(matches!(short(&mut screen, Button::Power), Transition::Stay));
        assert!(screen.progress(200, 3000), "past 5 %");
        assert!(!screen.progress(300, 3000));
        assert!(screen.progress(3000, 3000));
        screen.finished(FirmwareResult::WrongDevice);
        assert!(!screen.busy());
        short(&mut screen, Button::Up);
        assert_eq!(screen.phase, Phase::Ready { found: true });
        assert!(matches!(screen.back(), Transition::Pop));
        assert!(matches!(short(&mut screen, Button::Down), Transition::Pop));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
