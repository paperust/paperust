//! Touch screen: the readings of the GT911 controller (its driver is
//! [`paperust_drivers::gt911`]), the mapping of its coordinates to the panel, and the
//! recognition of taps and swipes.
//!
//! Ported from `TouchBackend.cpp` and `TouchTransform.cpp` of the C++ firmware.

use paperust_drivers::gt911;

use crate::input::{Button, InputEvent};

/// How the coordinates of a touch controller map to the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchConfig {
    /// The controller's X axis runs along the panel's Y axis.
    pub swap_xy: bool,
    pub flip_x: bool,
    pub flip_y: bool,
    /// Largest value along the panel's X and Y axes, after the swap.
    pub raw_max_x: u16,
    pub raw_max_y: u16,
}

impl TouchConfig {
    /// GT911 of Xteink X4 Pro.
    pub const X4PRO: Self = Self { swap_xy: true, flip_x: false, flip_y: true, raw_max_x: 799, raw_max_y: 479 };

    /// Maps controller coordinates to panel coordinates; `None` outside the calibrated range.
    pub fn raw_to_panel(&self, raw_x: u16, raw_y: u16, panel_width: u16, panel_height: u16) -> Option<Point> {
        if panel_width == 0 || panel_height == 0 || self.raw_max_x == 0 || self.raw_max_y == 0 {
            return None;
        }
        let (source_x, source_y) = if self.swap_xy { (raw_y, raw_x) } else { (raw_x, raw_y) };
        if source_x > self.raw_max_x || source_y > self.raw_max_y {
            return None;
        }
        let scale =
            |value: u16, maximum: u16, size: u16| (u32::from(value) * u32::from(size - 1) / u32::from(maximum)) as i16;
        let mut x = scale(source_x, self.raw_max_x, panel_width);
        let mut y = scale(source_y, self.raw_max_y, panel_height);
        if self.flip_x {
            x = panel_width as i16 - 1 - x;
        }
        if self.flip_y {
            y = panel_height as i16 - 1 - y;
        }
        Some(Point { x, y })
    }
}

/// A point on the panel, in panel coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i16,
    pub y: i16,
}

/// What one poll of the controller found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RawTouch {
    /// The controller had a new frame. Without one, `contacts` and `home` repeat the last frame.
    pub fresh: bool,
    /// The controller answered.
    pub controller_ok: bool,
    /// Number of fingers on the panel.
    pub contacts: u8,
    pub raw_x: u16,
    pub raw_y: u16,
    /// The touch key below the screen is down.
    pub home: bool,
}

impl RawTouch {
    /// One poll of the GT911 ([`gt911::Gt911::poll`]); a failed poll is a controller that did
    /// not answer.
    pub fn from_gt911<E>(poll: Result<gt911::Touch, E>) -> Self {
        match poll {
            Ok(touch) => Self {
                fresh: touch.fresh,
                controller_ok: true,
                contacts: touch.contacts,
                raw_x: touch.x,
                raw_y: touch.y,
                home: touch.home,
            },
            Err(_) => Self::default(),
        }
    }
}

/// One touch reading in panel coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TouchSample {
    pub fresh: bool,
    pub controller_ok: bool,
    pub contacts: u8,
    pub position: Point,
}

/// What a reading means for the gesture in progress.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TapFrame {
    /// A finger went down.
    pub down: bool,
    /// The finger went up, or the gesture was cancelled.
    pub up: bool,
    /// The finger went up where it went down.
    pub tap: bool,
    pub position: Point,
    /// The finger went up after a quick, mostly straight slide.
    pub swipe: bool,
    pub start: Point,
    pub end: Point,
}

/// Recognises taps and swipes in a stream of touch readings.
#[derive(Debug, Clone, Default)]
pub struct TapClassifier {
    active: bool,
    moved: bool,
    ignore_until_idle: bool,
    last_good_at_ms: u64,
    down_at_ms: u64,
    swipe_valid: bool,
    last_release_at_ms: Option<u64>,
    down_position: Point,
    last_position: Point,
}

impl TapClassifier {
    /// A finger that moves further than this from where it went down is not tapping.
    pub const MOVEMENT_LIMIT: i16 = 24;
    /// A contact this soon after a release is a bounce.
    pub const DEBOUNCE_MS: u64 = 40;
    /// A contact is dropped when the controller fails for this long.
    pub const STALE_CONTACT_MS: u64 = 100;
    /// A swipe lasts at most this long and covers at least `SWIPE_MIN_DISTANCE`.
    pub const SWIPE_MAX_MS: u64 = 1000;
    pub const SWIPE_MIN_DISTANCE: i32 = 40;

    fn cancel_active(&mut self, now_ms: u64, ignore_until_idle: bool) -> TapFrame {
        let mut frame = TapFrame::default();
        if self.active {
            frame.up = true;
            frame.position = self.last_position;
        }
        self.active = false;
        self.moved = true;
        self.ignore_until_idle = ignore_until_idle;
        self.last_release_at_ms = Some(now_ms);
        frame
    }

    /// Feeds one reading. `enabled` is false while touches must not count, as during a panel
    /// refresh: a contact in progress is cancelled and ignored until the finger is lifted.
    pub fn update(&mut self, sample: TouchSample, now_ms: u64, enabled: bool) -> TapFrame {
        if !enabled {
            let frame = self.cancel_active(now_ms, true);
            if sample.fresh && sample.contacts == 0 {
                self.ignore_until_idle = false;
            }
            return frame;
        }
        if !sample.controller_ok {
            self.swipe_valid = false;
        }
        if !sample.fresh {
            if sample.controller_ok && sample.contacts == 0 && !self.active {
                self.ignore_until_idle = false;
            }
            if self.active && !sample.controller_ok && now_ms - self.last_good_at_ms >= Self::STALE_CONTACT_MS {
                return self.cancel_active(now_ms, true);
            }
            return TapFrame::default();
        }

        if sample.contacts == 0 {
            if !self.active {
                self.ignore_until_idle = false;
                self.moved = false;
                return TapFrame::default();
            }
            let tap = !self.moved;
            let dx = i32::from(self.last_position.x) - i32::from(self.down_position.x);
            let dy = i32::from(self.last_position.y) - i32::from(self.down_position.y);
            let (major, minor) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
            let frame = TapFrame {
                down: false,
                up: true,
                tap,
                position: if tap { self.down_position } else { self.last_position },
                swipe: self.moved
                    && self.swipe_valid
                    && now_ms - self.down_at_ms <= Self::SWIPE_MAX_MS
                    && major >= Self::SWIPE_MIN_DISTANCE
                    && major * 2 >= minor * 3,
                start: self.down_position,
                end: self.last_position,
            };
            self.active = false;
            self.last_release_at_ms = Some(now_ms);
            self.moved = false;
            return frame;
        }

        if sample.contacts != 1 {
            return self.cancel_active(now_ms, true);
        }
        if self.ignore_until_idle {
            return TapFrame::default();
        }

        if !self.active {
            if self.last_release_at_ms.is_some_and(|released| now_ms - released < Self::DEBOUNCE_MS) {
                self.ignore_until_idle = true;
                return TapFrame::default();
            }
            self.active = true;
            self.moved = false;
            self.last_good_at_ms = now_ms;
            self.down_at_ms = now_ms;
            self.swipe_valid = sample.controller_ok;
            self.down_position = sample.position;
            self.last_position = sample.position;
            return TapFrame { down: true, position: sample.position, ..TapFrame::default() };
        }

        self.last_good_at_ms = now_ms;
        self.last_position = sample.position;
        if (self.last_position.x - self.down_position.x).abs() > Self::MOVEMENT_LIMIT
            || (self.last_position.y - self.down_position.y).abs() > Self::MOVEMENT_LIMIT
        {
            self.moved = true;
        }
        TapFrame::default()
    }

    /// Forgets everything; a finger already on the panel is ignored until it is lifted.
    pub fn reset(&mut self) {
        *self = Self { ignore_until_idle: true, ..Self::default() };
    }
}

/// Turns controller readings into input events with panel coordinates.
#[derive(Debug, Clone)]
pub struct TouchTracker {
    config: TouchConfig,
    panel_width: u16,
    panel_height: u16,
    classifier: TapClassifier,
    /// The touch key below the screen is down.
    home_down: bool,
    /// The key was seen released since the start: a key held at start is not a command.
    home_ready: bool,
}

impl TouchTracker {
    pub fn new(config: TouchConfig, panel_width: u16, panel_height: u16) -> Self {
        // A finger resting on the panel at start is not a command.
        let mut classifier = TapClassifier::default();
        classifier.reset();
        Self { config, panel_width, panel_height, classifier, home_down: false, home_ready: false }
    }

    /// Feeds one reading and returns the tap or swipe it completes, or the release of the
    /// touch key below the screen, reported as a short press of [`Button::Back`].
    pub fn update(&mut self, raw: RawTouch, now_ms: u64, enabled: bool) -> Option<InputEvent> {
        if raw.controller_ok {
            let released = self.home_ready && self.home_down && !raw.home;
            if raw.home || self.home_down {
                // A palm on the key also touches the screen above it.
                self.classifier.reset();
            }
            self.home_down = raw.home;
            if !raw.home {
                self.home_ready = true;
            }
            if released && enabled {
                return Some(InputEvent::Release { button: Button::Back, long: false });
            }
        }
        let mut sample = TouchSample {
            fresh: raw.fresh,
            controller_ok: raw.controller_ok,
            contacts: raw.contacts,
            position: Point::default(),
        };
        if raw.fresh && raw.contacts == 1 {
            match self.config.raw_to_panel(raw.raw_x, raw.raw_y, self.panel_width, self.panel_height) {
                Some(position) => sample.position = position,
                // A point outside the panel is no reading at all.
                None => sample.fresh = false,
            }
        }
        let frame = self.classifier.update(sample, now_ms, enabled);
        if frame.tap {
            Some(InputEvent::Tap { x: frame.position.x, y: frame.position.y })
        } else if frame.swipe {
            Some(InputEvent::Swipe { from: (frame.start.x, frame.start.y), to: (frame.end.x, frame.end.y) })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(x: i16, y: i16) -> TouchSample {
        TouchSample { fresh: true, controller_ok: true, contacts: 1, position: Point { x, y } }
    }

    fn contacts(count: u8) -> TouchSample {
        TouchSample { fresh: true, controller_ok: true, contacts: count, position: Point::default() }
    }

    const IDLE: TouchSample =
        TouchSample { fresh: true, controller_ok: true, contacts: 0, position: Point { x: 0, y: 0 } };
    const FAILURE: TouchSample =
        TouchSample { fresh: false, controller_ok: false, contacts: 0, position: Point { x: 0, y: 0 } };

    #[test]
    fn x4pro_coordinates_map_as_in_the_cpp_firmware() {
        let config = TouchConfig::X4PRO;
        // Cases of TouchTransformTest.cpp.
        assert_eq!(config.raw_to_panel(0, 0, 800, 480), Some(Point { x: 0, y: 479 }));
        assert_eq!(config.raw_to_panel(479, 799, 800, 480), Some(Point { x: 799, y: 0 }));
        assert_eq!(config.raw_to_panel(480, 799, 800, 480), None);
        assert_eq!(config.raw_to_panel(479, 800, 800, 480), None);
        assert_eq!(config.raw_to_panel(100, 300, 800, 480), Some(Point { x: 300, y: 379 }));
        assert_eq!(config.raw_to_panel(0, 0, 0, 480), None);
    }

    #[test]
    fn gt911_polls_become_readings() {
        let touch = gt911::Touch { fresh: true, contacts: 1, x: 480, y: 800, home: true };
        let raw = RawTouch::from_gt911::<()>(Ok(touch));
        assert_eq!(raw, RawTouch { fresh: true, controller_ok: true, contacts: 1, raw_x: 480, raw_y: 800, home: true });
        assert_eq!(RawTouch::from_gt911(Err(())), RawTouch::default(), "no answer: the controller failed");
    }

    #[test]
    fn a_touch_and_release_in_place_is_a_tap() {
        let mut classifier = TapClassifier::default();
        let down = classifier.update(contact(100, 200), 0, true);
        assert!(down.down && !down.tap && down.position == Point { x: 100, y: 200 });
        // Small movement stays a tap, reported at the place of the first contact.
        assert_eq!(classifier.update(contact(110, 215), 20, true), TapFrame::default());
        let up = classifier.update(IDLE, 60, true);
        assert!(up.up && up.tap && !up.swipe);
        assert_eq!(up.position, Point { x: 100, y: 200 });
        // Idle readings report nothing.
        assert_eq!(classifier.update(IDLE, 80, true), TapFrame::default());
    }

    #[test]
    fn a_quick_straight_slide_is_a_swipe() {
        let mut classifier = TapClassifier::default();
        classifier.update(contact(300, 400), 0, true);
        classifier.update(contact(200, 410), 50, true);
        classifier.update(contact(100, 420), 100, true);
        let up = classifier.update(IDLE, 150, true);
        assert!(up.up && !up.tap && up.swipe);
        assert_eq!((up.start, up.end), (Point { x: 300, y: 400 }, Point { x: 100, y: 420 }));

        // A slow slide is neither a tap nor a swipe.
        classifier.update(contact(300, 400), 1000, true);
        classifier.update(contact(100, 400), 1500, true);
        let slow = classifier.update(IDLE, 2100, true);
        assert!(slow.up && !slow.tap && !slow.swipe);

        // Neither is a diagonal one: the major axis must be 1.5 times the minor.
        classifier.update(contact(100, 100), 3000, true);
        classifier.update(contact(200, 180), 3050, true);
        let diagonal = classifier.update(IDLE, 3100, true);
        assert!(!diagonal.tap && !diagonal.swipe);

        // A short slide just past the tap limit is too short for a swipe.
        classifier.update(contact(100, 100), 4000, true);
        classifier.update(contact(130, 100), 4050, true);
        let short = classifier.update(IDLE, 4100, true);
        assert!(!short.tap && !short.swipe);
    }

    #[test]
    fn bounces_second_fingers_and_disabled_time_are_ignored() {
        let mut classifier = TapClassifier::default();
        classifier.update(contact(10, 10), 0, true);
        assert!(classifier.update(IDLE, 50, true).tap);
        // A contact right after the release is a bounce, ignored until the finger is lifted.
        assert_eq!(classifier.update(contact(10, 10), 70, true), TapFrame::default());
        assert_eq!(classifier.update(contact(10, 10), 200, true), TapFrame::default());
        assert_eq!(classifier.update(IDLE, 250, true), TapFrame::default());
        // After that touches count again.
        assert!(classifier.update(contact(10, 10), 400, true).down);

        // A second finger cancels the touch; nothing counts until all fingers are up.
        let cancelled = classifier.update(contacts(2), 420, true);
        assert!(cancelled.up && !cancelled.tap && !cancelled.swipe);
        assert_eq!(classifier.update(contact(10, 10), 440, true), TapFrame::default());
        assert_eq!(classifier.update(IDLE, 460, true), TapFrame::default());

        // A touch in progress when touches are disabled is cancelled, and a finger that stays
        // down through it does not tap when touches are enabled again.
        assert!(classifier.update(contact(50, 50), 600, true).down);
        let disabled = classifier.update(contact(50, 50), 620, false);
        assert!(disabled.up && !disabled.tap);
        assert_eq!(classifier.update(contact(50, 50), 640, true), TapFrame::default());
        assert_eq!(classifier.update(IDLE, 660, true), TapFrame::default());
        assert!(classifier.update(contact(50, 50), 800, true).down);
        assert!(classifier.update(IDLE, 850, true).tap);
    }

    #[test]
    fn a_failing_controller_drops_the_contact_after_a_while() {
        let mut classifier = TapClassifier::default();
        classifier.update(contact(10, 10), 0, true);
        // A short failure is ridden out.
        assert_eq!(classifier.update(FAILURE, 50, true), TapFrame::default());
        let stale = classifier.update(FAILURE, 100, true);
        assert!(stale.up && !stale.tap);
        // The finger has to be lifted before the next touch counts.
        assert_eq!(classifier.update(contact(10, 10), 150, true), TapFrame::default());
        assert_eq!(classifier.update(IDLE, 200, true), TapFrame::default());
        assert!(classifier.update(contact(10, 10), 300, true).down);
    }

    #[test]
    fn a_key_held_at_start_is_not_a_command() {
        let key = |home: bool| RawTouch { fresh: true, controller_ok: true, home, ..RawTouch::default() };
        let mut tracker = TouchTracker::new(TouchConfig::X4PRO, 800, 480);
        assert_eq!(tracker.update(key(true), 0, true), None);
        assert_eq!(tracker.update(key(false), 50, true), None);
        assert_eq!(tracker.update(key(true), 100, true), None);
        assert!(tracker.update(key(false), 150, true).is_some());
    }

    #[test]
    fn the_tracker_reports_taps_and_swipes_in_panel_coordinates() {
        let raw = |x: u16, y: u16| RawTouch {
            fresh: true,
            controller_ok: true,
            contacts: 1,
            raw_x: x,
            raw_y: y,
            home: false,
        };
        let lifted = RawTouch { fresh: true, controller_ok: true, ..RawTouch::default() };
        let mut tracker = TouchTracker::new(TouchConfig::X4PRO, 800, 480);
        // A finger on the panel at start is ignored until it is lifted.
        assert_eq!(tracker.update(raw(100, 300), 0, true), None);
        assert_eq!(tracker.update(lifted, 50, true), None);

        assert_eq!(tracker.update(raw(100, 300), 200, true), None);
        assert_eq!(tracker.update(lifted, 250, true), Some(InputEvent::Tap { x: 300, y: 379 }));

        assert_eq!(tracker.update(raw(400, 300), 500, true), None);
        assert_eq!(tracker.update(raw(100, 300), 600, true), None);
        assert_eq!(tracker.update(lifted, 650, true), Some(InputEvent::Swipe { from: (300, 79), to: (300, 379) }));

        // The key below the screen: a short press of Back when it is released.
        let key = |home: bool| RawTouch { fresh: true, controller_ok: true, home, ..RawTouch::default() };
        let back = Some(InputEvent::Release { button: Button::Back, long: false });
        assert_eq!(tracker.update(key(true), 700, true), None);
        assert_eq!(tracker.update(RawTouch { fresh: false, ..key(true) }, 710, true), None, "held");
        assert_eq!(tracker.update(key(false), 760, true), back);
        assert_eq!(tracker.update(key(false), 770, true), None);
        // Not while the screen is changing.
        assert_eq!(tracker.update(key(true), 780, false), None);
        assert_eq!(tracker.update(key(false), 790, false), None);
        // A failed poll in between does not release the key.
        assert_eq!(tracker.update(key(true), 800, true), None);
        assert_eq!(tracker.update(RawTouch::default(), 810, true), None);
        assert_eq!(tracker.update(key(false), 820, true), back);

        // The screen counts again once the controller reports no contact.
        assert_eq!(tracker.update(RawTouch { controller_ok: true, ..RawTouch::default() }, 850, true), None);

        // Readings outside the calibrated range are skipped.
        assert_eq!(tracker.update(raw(100, 300), 900, true), None);
        assert_eq!(tracker.update(raw(600, 300), 920, true), None);
        assert_eq!(tracker.update(lifted, 950, true), Some(InputEvent::Tap { x: 300, y: 379 }));
    }
}
