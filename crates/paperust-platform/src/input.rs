//! Buttons and the events derived from them.

/// Physical buttons. X4 Pro has Up, Down and Power; X3 and X4 also have the four front buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Up,
    Down,
    Power,
    Back,
    Confirm,
    Left,
    Right,
}

impl Button {
    pub const ALL: [Button; 7] =
        [Button::Up, Button::Down, Button::Power, Button::Back, Button::Confirm, Button::Left, Button::Right];

    const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// The button went down.
    Press(Button),
    /// The button was held for the long-press time. Reported once per press.
    LongPress(Button),
    /// The button is still held after its long press: reported every [`REPEAT_MS`] from then
    /// on, for the arrow buttons only, so that lists can be scrolled by holding.
    Repeat(Button),
    /// The button went up. `long` tells whether a long press was reported for this press.
    Release { button: Button, long: bool },
    /// A finger tapped the touch screen at this point, in panel coordinates.
    Tap { x: i16, y: i16 },
    /// A finger slid quickly across the touch screen, between these points in panel
    /// coordinates.
    Swipe { from: (i16, i16), to: (i16, i16) },
}

/// Time between [`InputEvent::Repeat`] events of a held button.
pub const REPEAT_MS: u64 = 150;

/// The state of a button that is down.
#[derive(Debug, Clone, Copy)]
struct Held {
    since: u64,
    long: bool,
    /// Time of the long press or of the last repeat.
    last: u64,
}

/// Turns sampled button states into events. The firmware feeds it GPIO levels, the simulator
/// key states; both pass the time explicitly.
#[derive(Debug, Clone)]
pub struct ButtonTracker {
    long_press_ms: u64,
    down: [Option<Held>; Button::ALL.len()],
    /// Buttons that produce no events until they are seen released.
    suppressed: [bool; Button::ALL.len()],
}

impl ButtonTracker {
    pub fn new(long_press_ms: u64) -> Self {
        Self { long_press_ms, down: [None; Button::ALL.len()], suppressed: [false; Button::ALL.len()] }
    }

    /// Ignores a button until it is released. The platform calls this for buttons that are held
    /// when the application starts: the press that woke the device is not a command.
    pub fn suppress_until_release(&mut self, button: Button) {
        self.suppressed[button.index()] = true;
        self.down[button.index()] = None;
    }

    /// Feeds the current state of one button and returns the event it causes, if any.
    pub fn update(&mut self, button: Button, pressed: bool, now_ms: u64) -> Option<InputEvent> {
        if self.suppressed[button.index()] {
            self.suppressed[button.index()] = pressed;
            return None;
        }
        let repeats = matches!(button, Button::Up | Button::Down | Button::Left | Button::Right);
        let slot = &mut self.down[button.index()];
        match (*slot, pressed) {
            (None, true) => {
                *slot = Some(Held { since: now_ms, long: false, last: now_ms });
                Some(InputEvent::Press(button))
            }
            (Some(held), true) if !held.long && now_ms.saturating_sub(held.since) >= self.long_press_ms => {
                *slot = Some(Held { long: true, last: now_ms, ..held });
                Some(InputEvent::LongPress(button))
            }
            // Counted from the time of the last repeat given out, so a slow reader (a redraw
            // takes longer than the interval) gets one repeat, not a backlog.
            (Some(held), true) if held.long && repeats && now_ms.saturating_sub(held.last) >= REPEAT_MS => {
                *slot = Some(Held { last: now_ms, ..held });
                Some(InputEvent::Repeat(button))
            }
            (Some(held), false) => {
                *slot = None;
                Some(InputEvent::Release { button, long: held.long })
            }
            _ => None,
        }
    }

    /// True while the button is down.
    pub fn is_down(&self, button: Button) -> bool {
        self.down[button.index()].is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_press_gives_press_and_release() {
        let mut tracker = ButtonTracker::new(400);
        assert_eq!(tracker.update(Button::Up, true, 0), Some(InputEvent::Press(Button::Up)));
        assert_eq!(tracker.update(Button::Up, true, 100), None);
        assert!(tracker.is_down(Button::Up));
        assert_eq!(
            tracker.update(Button::Up, false, 200),
            Some(InputEvent::Release { button: Button::Up, long: false })
        );
        assert_eq!(tracker.update(Button::Up, false, 300), None);
    }

    #[test]
    fn long_press_is_reported_once() {
        let mut tracker = ButtonTracker::new(400);
        tracker.update(Button::Power, true, 1000);
        assert_eq!(tracker.update(Button::Power, true, 1399), None);
        assert_eq!(tracker.update(Button::Power, true, 1400), Some(InputEvent::LongPress(Button::Power)));
        assert_eq!(tracker.update(Button::Power, true, 3000), None);
        assert_eq!(
            tracker.update(Button::Power, false, 3100),
            Some(InputEvent::Release { button: Button::Power, long: true })
        );
    }

    #[test]
    fn a_held_arrow_repeats_after_its_long_press() {
        let mut tracker = ButtonTracker::new(400);
        tracker.update(Button::Down, true, 0);
        assert_eq!(tracker.update(Button::Down, true, 400), Some(InputEvent::LongPress(Button::Down)));
        assert_eq!(tracker.update(Button::Down, true, 549), None);
        assert_eq!(tracker.update(Button::Down, true, 550), Some(InputEvent::Repeat(Button::Down)));
        assert_eq!(tracker.update(Button::Down, true, 600), None);
        assert_eq!(tracker.update(Button::Down, true, 700), Some(InputEvent::Repeat(Button::Down)));
        // A late look (a long redraw) gives one repeat, and the next one comes an interval later.
        assert_eq!(tracker.update(Button::Down, true, 2000), Some(InputEvent::Repeat(Button::Down)));
        assert_eq!(tracker.update(Button::Down, true, 2100), None);
        assert_eq!(tracker.update(Button::Down, true, 2150), Some(InputEvent::Repeat(Button::Down)));
        assert_eq!(
            tracker.update(Button::Down, false, 2200),
            Some(InputEvent::Release { button: Button::Down, long: true })
        );
        // A new press starts over.
        assert_eq!(tracker.update(Button::Down, true, 3000), Some(InputEvent::Press(Button::Down)));
        assert_eq!(tracker.update(Button::Down, true, 3200), None);
    }

    #[test]
    fn power_and_the_front_buttons_do_not_repeat() {
        let mut tracker = ButtonTracker::new(400);
        for button in [Button::Power, Button::Back, Button::Confirm] {
            tracker.update(button, true, 0);
            assert_eq!(tracker.update(button, true, 400), Some(InputEvent::LongPress(button)));
            assert_eq!(tracker.update(button, true, 5000), None);
        }
        tracker.update(Button::Left, true, 0);
        tracker.update(Button::Left, true, 400);
        assert_eq!(tracker.update(Button::Left, true, 550), Some(InputEvent::Repeat(Button::Left)));
    }

    #[test]
    fn a_button_held_at_start_gives_no_events_until_released() {
        let mut tracker = ButtonTracker::new(400);
        tracker.suppress_until_release(Button::Power);
        // Still held from the wake-up press: nothing, however long.
        assert_eq!(tracker.update(Button::Power, true, 0), None);
        assert_eq!(tracker.update(Button::Power, true, 1000), None);
        assert!(!tracker.is_down(Button::Power));
        // The release ends the suppression without an event.
        assert_eq!(tracker.update(Button::Power, false, 1100), None);
        // The next press is a normal one.
        assert_eq!(tracker.update(Button::Power, true, 2000), Some(InputEvent::Press(Button::Power)));
        assert_eq!(
            tracker.update(Button::Power, false, 2100),
            Some(InputEvent::Release { button: Button::Power, long: false })
        );
    }

    #[test]
    fn buttons_are_independent() {
        let mut tracker = ButtonTracker::new(400);
        tracker.update(Button::Up, true, 0);
        assert_eq!(tracker.update(Button::Down, true, 500), Some(InputEvent::Press(Button::Down)));
        assert_eq!(tracker.update(Button::Up, true, 500), Some(InputEvent::LongPress(Button::Up)));
    }
}
