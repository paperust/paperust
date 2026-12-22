//! Sleep and the clock: going to sleep on request or after the time of the settings, the sleep
//! screen (a custom image, the cover of the book, or a message), the clock shown instead of
//! sleep on external power or as the sleep screen on battery, and the front light.

use paperust_gfx::{Canvas, Orientation, Renderer};
use paperust_hal::RefreshMode;
use paperust_hal::storage::Storage;

use super::Shell;
use crate::Action;
use crate::library::book_dir;
use crate::screens::{Kind, draw_message};
use crate::settings::{Settings, SleepScreen};
use crate::strings::Text;
use crate::transfer::NetRequest;

/// A picture converted for the sleep screen (a cover or the custom image), centred on white
/// over the whole portrait screen; false, drawing nothing, if it cannot be read.
fn draw_sleep_picture(storage: &dyn Storage, canvas: &mut Canvas, path: &std::path::Path) -> bool {
    let Some(mut bitmap) = storage
        .open(path)
        .ok()
        .and_then(|file| paperust_image::BmpReader::new(std::io::BufReader::new(file), false).ok())
    else {
        return false;
    };
    let (width, height) = (canvas.screen_width(), canvas.screen_height());
    let rect = paperust_ui::centered_rect(bitmap.width(), bitmap.height(), 0, 0, width, height);
    canvas.clear_screen(paperust_platform::Color::White);
    canvas.draw_bitmap(&mut bitmap, rect.x, rect.y, rect.width, rect.height);
    true
}

/// Awake, the clock instead of sleep, or asleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Power {
    /// Awake. The light timer ran out (`light_off`): the light is off until the next input.
    Awake { light_off: bool },
    /// The clock is on the screen instead of sleep, on external power, showing this minute (UTC
    /// seconds / 60); the device stays awake, and only holding Power wakes it.
    Standby { minute: i64 },
    /// [`Action::Sleep`] was given: the light is off until [`Shell::start`]. `clock` is the
    /// clock drawn for the sleep on battery: see [`Shell::sleep_clock`].
    Asleep { clock: Option<crate::ClockFrame> },
}

/// When the device was last in use, which the auto-sleep and the light timer count from.
#[derive(Debug, Default)]
pub(super) struct Activity {
    /// The platform's clock at the last input or background work, for the auto-sleep
    /// (`lastActivityMs_` of C++).
    pub(super) active_ms: u64,
    /// The platform's clock at the last input (`lastUserActivityMs_` of C++), for the light
    /// timer.
    pub(super) input_ms: u64,
    /// Input, long work or [`Shell::idle`] came since [`Shell::idle_sleep`] last looked.
    pub(super) worked: bool,
}

impl Shell {
    /// Sleep asked for by holding Power or by the auto-sleep. An application saves first; when
    /// it cannot, it asks what to do and the device stays awake (`requestSleep` in C++).
    pub(super) fn go_to_sleep(&mut self, renderer: &mut Renderer) -> Action {
        if !self.nav.top_mut().prepare_sleep(&mut self.ctx) {
            return self.redraw(renderer, RefreshMode::Fast);
        }
        self.fall_asleep(renderer)
    }

    /// The auto-sleep (`getAutoSleepTimeoutMs` in the loop of C++): after the time of the
    /// settings without input, the device goes to sleep as when Power is held, with the clock
    /// on external power. A joined network or a hotspot up under a service screen, long work
    /// ([`Shell::settle`]), laying out a book in [`Shell::idle`] and input count as activity
    /// up to the first look after them, as they reset the idle timer of C++. The platform
    /// asks with [`crate::Step::IdleSleep`] every pass of its loop, after the input of the
    /// pass, with its clock in milliseconds, then carries out the request to the radio and the
    /// action as after an input event.
    pub(crate) fn idle_sleep(&mut self, renderer: &mut Renderer, now_ms: u64) -> Action {
        if let Power::Standby { .. } = self.power {
            return Action::None;
        }
        // The light timer counts from the last input only, as `userIdleTimeMs` in C++: the
        // radio and long work keep the device awake, not the light on.
        let light = self.light_settings();
        if let Some(timer) = light.light_timer_ms()
            && light.brightness() > 0
            && now_ms.saturating_sub(self.activity.input_ms) >= timer
            && let Power::Awake { light_off } = &mut self.power
        {
            *light_off = true;
        }
        let busy = std::mem::take(&mut self.activity.worked) || self.work.is_some() || self.nav.active().keeps_awake();
        if busy {
            self.activity.active_ms = now_ms;
            return Action::None;
        }
        let Some(timeout) = self.ctx.settings.auto_sleep_ms() else { return Action::None };
        if now_ms.saturating_sub(self.activity.active_ms) < timeout {
            return Action::None;
        }
        // An application that refused is asked again only after another wait.
        self.activity.active_ms = now_ms;
        self.go_to_sleep(renderer)
    }

    /// Saves the open book and shows the sleep screen.
    pub(super) fn fall_asleep(&mut self, renderer: &mut Renderer) -> Action {
        // The radio is still up in this step: it goes off only after it, so its memory (the
        // Wi-Fi driver and lwIP on the C3) is not back while the sleep screen is drawn.
        let transfer = self.nav.active().kind() == Kind::Transfer;
        let radio_up = transfer || self.ctx.net_request.is_some();
        // The radio goes off before the device sleeps; it wakes where the network screen was
        // opened, on its row.
        if transfer {
            self.ctx.net_request = Some(NetRequest::Stop);
            while self.nav.top().kind() == Kind::Notice {
                self.nav.pop();
            }
            self.nav.pop();
            self.nav.top_mut().resume(&mut self.ctx);
        }
        // A book closed for the radio has its place saved, and opens again at the wake.
        let sleeping_book = match (&self.ctx.book, &self.parked) {
            (Some(reader), _) => {
                reader.save_position();
                Some(reader.source().clone())
            }
            (None, Some(parked)) => Some(parked.clone()),
            (None, None) => self.ctx.home.as_ref().map(|book| book.source.clone()),
        };
        if let Some(reader) = &mut self.ctx.book {
            // The card may go down with the device.
            reader.stop_layout();
        }
        if self.ctx.book.is_some() || self.parked.is_some() {
            self.ctx.end_session();
        }
        let time = self.wall_clock.filter(|utc| *utc >= paperust_platform::rtc::EARLIEST_VALID_UTC);
        if self.external_power
            && let Some(utc) = time
        {
            self.power = Power::Standby { minute: utc.div_euclid(60) };
            self.draw_clock(renderer, utc);
            return Action::Refresh(RefreshMode::Full);
        }
        // On battery in the "Power saving" mode the clock is the sleep screen, and the platform
        // sleeps with a timer for the next minute (`enterStandby`).
        if self.ctx.settings.clock_on_battery()
            && let Some(utc) = time
        {
            let frame = self.clock_frame(utc);
            crate::clock_sleep::draw_clock(&mut self.frame(renderer, Orientation::Portrait), &frame, false);
            self.power = Power::Asleep { clock: Some(frame) };
            return Action::Sleep;
        }
        // The custom image, without one the cover, without one the text; in portrait.
        let mut canvas = self.frame(renderer, Orientation::Portrait);
        let screen = self.ctx.settings.sleep_screen();
        let drawn = (screen == SleepScreen::CustomImage && self.draw_sleep_image(&mut canvas, !radio_up))
            || (screen != SleepScreen::Text
                && sleeping_book.is_some_and(|book| self.draw_sleep_cover(&mut canvas, &book, !radio_up)));
        if !drawn {
            let language = self.ctx.settings.language();
            draw_message(&mut canvas, Text::Sleeping.get(language), Text::HoldPowerToWake.get(language));
        }
        self.power = Power::Asleep { clock: None };
        Action::Sleep
    }

    /// The sleep screen of `SleepCover`: the cover of the book on the whole screen, made from
    /// the book if it has none yet (`generateCoverBmp`), but only with the radio off
    /// (`radio_off`): decoding a picture of the book needs memory the radio still holds. False,
    /// drawing nothing, without one.
    fn draw_sleep_cover(&self, canvas: &mut Canvas, book: &paperust_formats::BookSource, radio_off: bool) -> bool {
        let dir = book_dir(&self.ctx.data_root, book);
        let path = if radio_off {
            let (width, height) = (canvas.screen_width(), canvas.screen_height());
            let zip = crate::book::zip_limits(&self.ctx.limits);
            let images = crate::book::image_budget(&self.ctx.limits);
            let request = crate::book::cover::CoverRequest { max_width: width, max_height: height, zip, images };
            match crate::book::cover::book_cover(book, &dir, request, &mut || false) {
                crate::book::cover::CoverOutcome::Ready(path) => path,
                _ => return false,
            }
        } else {
            // The radio's memory is not back yet: a cover made before, but no book read for one.
            let Some(path) = crate::book::cover::cached_cover(&dir) else { return false };
            path
        };
        draw_sleep_picture(&*self.ctx.storage, canvas, &path)
    }

    /// The sleep screen of "Custom image": the picture from the web file manager on the whole
    /// screen, converted for it at a sleep with memory to spare ([`crate::sleep_image`]): not
    /// while the radio is up (`radio_off` false), and not without a block of
    /// [`paperust_platform::Limits::sleep_image_block`]. False, drawing nothing, without a frame of the picture.
    fn draw_sleep_image(&self, canvas: &mut Canvas, radio_off: bool) -> bool {
        let (width, height) = (canvas.screen_width(), canvas.screen_height());
        crate::sleep_image::frame(
            &*self.ctx.storage,
            &self.ctx.data_root,
            width,
            height,
            crate::book::image_budget(&self.ctx.limits),
            radio_off && self.sleep_image_memory(),
        )
        .is_some_and(|path| draw_sleep_picture(&*self.ctx.storage, canvas, &path))
    }

    /// Whether the allocator can give the block the custom sleep image needs for its conversion:
    /// always without a probe of the allocator or a limit of the profile.
    pub(super) fn sleep_image_memory(&self) -> bool {
        self.ctx.has_free_block(self.ctx.limits.sleep_image_block)
    }

    /// The time and the power supply, from the platform: UTC seconds (`None` without a set
    /// clock) and whether external power is connected. With both, sleep shows a clock instead of
    /// the sleep screen and the device stays awake: see [`crate::Step::Tick`].
    pub fn set_clock(&mut self, utc_seconds: Option<i64>, external_power: bool) {
        self.wall_clock = utc_seconds;
        self.ctx.utc_now = utc_seconds.filter(|utc| *utc >= paperust_platform::rtc::EARLIEST_VALID_UTC);
        self.external_power = external_power;
    }

    /// The clock is on the screen instead of sleep: the platform gives [`crate::Step::Tick`]
    /// every pass of its loop, and input as usual, which wakes on holding Power.
    pub fn shows_clock(&self) -> bool {
        matches!(self.power, Power::Standby { .. })
    }

    /// Keeps the clock current after [`Shell::set_clock`]: a new minute redraws it; without
    /// external power the device goes to sleep as usual.
    pub(crate) fn tick(&mut self, renderer: &mut Renderer) -> Action {
        let Power::Standby { minute: shown } = self.power else { return Action::None };
        if !self.external_power {
            return self.fall_asleep(renderer);
        }
        match self.wall_clock {
            Some(utc) if utc.div_euclid(60) != shown => {
                self.power = Power::Standby { minute: utc.div_euclid(60) };
                self.draw_clock(renderer, utc);
                Action::Refresh(RefreshMode::Fast)
            }
            _ => Action::None,
        }
    }

    /// The clock at `utc` with the settings and the battery as they are.
    fn clock_frame(&self, utc: i64) -> crate::ClockFrame {
        let frame = crate::ClockFrame {
            utc_seconds: utc,
            zone: self.ctx.settings.time_zone(),
            use_24h: self.ctx.settings.use_24h(),
            date_format: self.ctx.settings.date_format(),
            russian: self.ctx.settings.language() == crate::strings::Language::Russian,
            battery_percent: -1,
        };
        frame.at(utc, self.ctx.battery.flatten())
    }

    /// The clock of the C++ clock app in its standby form, in the time zone of the settings.
    fn draw_clock(&mut self, renderer: &mut Renderer, utc: i64) {
        let frame = self.clock_frame(utc);
        let external_power = self.external_power;
        crate::clock_sleep::draw_clock(&mut self.frame(renderer, Orientation::Portrait), &frame, external_power);
    }

    /// After [`Action::Sleep`]: the clock it drew, when the device sleeps on battery in the
    /// "Power saving" mode. The platform then wakes at the next minute
    /// ([`crate::next_minute_delay`] of its time), draws the frame at the new time
    /// ([`crate::draw_clock_frame`] of [`crate::ClockFrame::at`]) without starting the shell,
    /// and sleeps again; the power button wakes as from any sleep. `None`: sleep until Power.
    pub fn sleep_clock(&self) -> Option<crate::ClockFrame> {
        match self.power {
            Power::Asleep { clock } => clock,
            _ => None,
        }
    }

    /// The battery charge the status bar of a book shows from its next drawing; `None` while
    /// the gauge has no valid value.
    pub fn set_battery(&mut self, percentage: Option<u16>) {
        self.ctx.battery = Some(percentage.map(|percentage| percentage.min(100)));
    }

    /// The level the platform should give the front light now, as `FrontLight` of C++ drives
    /// it: the brightness and warmth of the settings (those being edited, so that a change
    /// shows at once), off after the light timer until the next input, while the clock shows
    /// asleep on external power (`ClockStandby` shuts the light down), and from
    /// [`Action::Sleep`] on. The platform asks after every call it makes and before carrying
    /// out the action, so that the light is off before the device sleeps.
    pub fn front_light(&self) -> crate::Light {
        let settings = self.light_settings();
        let off = !self.ctx.has_front_light || self.power != Power::Awake { light_off: false };
        crate::Light {
            brightness: if off { 0 } else { settings.brightness() },
            warmth: settings.warmth(),
            // The clock goes off at once (`shutdown(false)` in `ClockStandby`).
            smooth: settings.smooth_light() && !matches!(self.power, Power::Standby { .. }),
        }
    }

    /// Whether the platform shows the frame inverted, white on black: the dark theme of the
    /// settings (those being edited, so that a change shows at once). The sleep screen and the
    /// clock asleep keep their colours: a cover or a picture is not shown as a negative, and the
    /// clock of a timer wake is drawn on the sleep screen's frame. A grayscale frame
    /// ([`Action::RefreshGray`]) is then shown black and white: the gray waveforms only lighten
    /// black.
    pub fn inverted(&self) -> bool {
        self.light_settings().dark() && matches!(self.power, Power::Awake { .. })
    }

    /// The settings the light and the theme follow: those being edited, so that a change shows
    /// at once.
    fn light_settings(&self) -> &Settings {
        self.ctx.shown_settings()
    }
}
