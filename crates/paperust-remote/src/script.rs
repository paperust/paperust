//! The language of input scripts, shared by the simulator's `--script` and the remote API's
//! `POST /api/input`, so that a test written for one runs on the other: comma-separated steps
//! such as `up`, `power-hold`, `down-repeat:3`, `tap:240:400`, `swipe-left`, `idle`.
//!
//! Taps are given in screen coordinates of the device held upright (portrait), as the
//! simulator's window shows it; swipes go across the middle of the screen as the reader holds
//! it. [`tap`] and [`swipe`] turn them into the panel coordinates a touch controller reports.

use paperust_gfx::Orientation;
use paperust_platform::{Button, InputEvent};

/// One step of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Input(InputEvent),
    /// A tap at a point of the screen, in portrait screen coordinates.
    Tap(i32, i32),
    /// A swipe across the middle of the screen in a direction: (1, 0) is to the right.
    Swipe(i32, i32),
    /// Give the application idle time until it has no background work left.
    Idle,
    /// Restart the device, as a wake from deep sleep does.
    Restart,
    /// Let this many seconds pass.
    Wait(u64),
    /// Disconnect external power.
    Unplug,
}

impl Step {
    /// Input of the device itself: a button, a tap or a swipe, which the remote API takes. The
    /// other steps are the script runner's (the simulator's clock, a restart).
    pub fn is_input(&self) -> bool {
        matches!(self, Step::Input(_) | Step::Tap(..) | Step::Swipe(..))
    }
}

/// The buttons by their names in a script.
const BUTTONS: [(&str, Button); 7] = [
    ("up", Button::Up),
    ("down", Button::Down),
    ("power", Button::Power),
    ("back", Button::Back),
    ("confirm", Button::Confirm),
    ("left", Button::Left),
    ("right", Button::Right),
];

fn button(name: &str) -> Option<Button> {
    BUTTONS.iter().find(|(known, _)| *known == name).map(|(_, button)| *button)
}

/// The longest repeat a script may ask for (`up-repeat:N`): a held button repeats some ten times
/// a second, so this is well over a minute.
pub const MAX_REPEAT: u32 = 1000;

/// The steps of `script`, presses expanded into the events the buttons thread reports: a short
/// press is `Press`, `Release`; a hold adds `LongPress`; a repeat adds `Repeat`s after it.
pub fn parse(script: &str) -> Result<Vec<Step>, String> {
    parse_at_most(script, usize::MAX)
}

/// [`parse`], refusing a script of more than `max` steps before it makes them: input from the
/// network is bounded by the queue it goes to.
pub fn parse_at_most(script: &str, max: usize) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let too_many = || format!("too many steps: at most {max}");
    for step in script.split(',').map(str::trim).filter(|step| !step.is_empty()) {
        if steps.len() >= max {
            return Err(too_many());
        }
        match step {
            "idle" => steps.push(Step::Idle),
            "restart" => steps.push(Step::Restart),
            "unplug" => steps.push(Step::Unplug),
            "swipe-left" => steps.push(Step::Swipe(-1, 0)),
            "swipe-right" => steps.push(Step::Swipe(1, 0)),
            "swipe-up" => steps.push(Step::Swipe(0, -1)),
            "swipe-down" => steps.push(Step::Swipe(0, 1)),
            wait if wait.starts_with("wait:") => {
                let seconds =
                    wait["wait:".len()..].parse().map_err(|_| format!("a wait is written wait:S, not {wait}"))?;
                steps.push(Step::Wait(seconds));
            }
            tap if tap.starts_with("tap:") => {
                let mut numbers = tap[4..].split(':').map(str::parse::<i32>);
                match (numbers.next(), numbers.next(), numbers.next()) {
                    (Some(Ok(x)), Some(Ok(y)), None) => steps.push(Step::Tap(x, y)),
                    _ => return Err(format!("a tap is written tap:X:Y, not {tap}")),
                }
            }
            repeat if repeat.contains("-repeat:") => {
                let (name, count) = repeat.split_once("-repeat:").unwrap_or_default();
                let (Some(button), Ok(count)) = (button(name), count.parse::<u32>()) else {
                    return Err(format!("a repeat is written BUTTON-repeat:N, not {repeat}"));
                };
                if count > MAX_REPEAT {
                    return Err(format!("a repeat is at most {MAX_REPEAT}, not {count}"));
                }
                if steps.len().saturating_add(count as usize + 3) > max {
                    return Err(too_many());
                }
                steps.push(Step::Input(InputEvent::Press(button)));
                steps.push(Step::Input(InputEvent::LongPress(button)));
                steps.extend((0..count).map(|_| Step::Input(InputEvent::Repeat(button))));
                steps.push(Step::Input(InputEvent::Release { button, long: true }));
            }
            press => {
                let (name, long) = match press.strip_suffix("-hold") {
                    Some(name) => (name, true),
                    None => (press, false),
                };
                let button = button(name).ok_or_else(|| format!("unknown script step: {press}"))?;
                steps.push(Step::Input(InputEvent::Press(button)));
                if long {
                    steps.push(Step::Input(InputEvent::LongPress(button)));
                }
                steps.push(Step::Input(InputEvent::Release { button, long }));
            }
        }
    }
    if steps.len() > max {
        return Err(too_many());
    }
    Ok(steps)
}

/// Maps screen coordinates in `orientation` to the coordinates of a panel of `panel` (its
/// native width and height), as `Renderer::to_panel` does; `None` off the screen.
pub fn to_panel(orientation: Orientation, panel: (u16, u16), x: i32, y: i32) -> Option<(i32, i32)> {
    let (width, height) = (i32::from(panel.0), i32::from(panel.1));
    let (screen_width, screen_height) = screen_size(orientation, panel);
    if x < 0 || y < 0 || x >= screen_width || y >= screen_height {
        return None;
    }
    Some(match orientation {
        Orientation::LandscapeCounterClockwise => (x, y),
        Orientation::Portrait => (y, height - 1 - x),
        Orientation::LandscapeClockwise => (width - 1 - x, height - 1 - y),
        Orientation::PortraitInverted => (width - 1 - y, x),
    })
}

/// The width and height of the screen in `orientation` on a panel of `panel`.
pub fn screen_size(orientation: Orientation, panel: (u16, u16)) -> (i32, i32) {
    let (width, height) = (i32::from(panel.0), i32::from(panel.1));
    match orientation {
        Orientation::Portrait | Orientation::PortraitInverted => (height, width),
        Orientation::LandscapeClockwise | Orientation::LandscapeCounterClockwise => (width, height),
    }
}

/// A tap at portrait screen coordinates, as a touch controller reports it; `None` off the
/// screen.
pub fn tap(panel: (u16, u16), x: i32, y: i32) -> Option<InputEvent> {
    let (x, y) = to_panel(Orientation::Portrait, panel, x, y)?;
    Some(InputEvent::Tap { x: x as i16, y: y as i16 })
}

/// A swipe across a third of the screen through its middle, in a direction as the reader sees
/// the screen held in `orientation`: on a landscape page, to the left of the landscape page.
pub fn swipe(orientation: Orientation, panel: (u16, u16), dx: i32, dy: i32) -> Option<InputEvent> {
    let (width, height) = screen_size(orientation, panel);
    let (reach_x, reach_y) = (dx * width / 6, dy * height / 6);
    let point = |(x, y): (i32, i32)| to_panel(orientation, panel, x, y).map(|(x, y)| (x as i16, y as i16));
    let from = point((width / 2 - reach_x, height / 2 - reach_y))?;
    let to = point((width / 2 + reach_x, height / 2 + reach_y))?;
    Some(InputEvent::Swipe { from, to })
}

#[cfg(test)]
mod tests {
    use paperust_gfx::Renderer;
    use paperust_platform::Framebuffer;

    use super::*;

    #[test]
    fn a_script_expands_to_button_events() {
        let events = parse("up, power-hold, idle, restart").unwrap();
        assert_eq!(
            events,
            [
                Step::Input(InputEvent::Press(Button::Up)),
                Step::Input(InputEvent::Release { button: Button::Up, long: false }),
                Step::Input(InputEvent::Press(Button::Power)),
                Step::Input(InputEvent::LongPress(Button::Power)),
                Step::Input(InputEvent::Release { button: Button::Power, long: true }),
                Step::Idle,
                Step::Restart,
            ]
        );
        assert!(parse("jump").is_err());
        assert_eq!(
            parse("tap:10:700, swipe-left, swipe-down, wait:3, unplug").unwrap(),
            [Step::Tap(10, 700), Step::Swipe(-1, 0), Step::Swipe(0, 1), Step::Wait(3), Step::Unplug]
        );
        let down = |event| Step::Input(event);
        assert_eq!(
            parse("down-repeat:2").unwrap(),
            [
                down(InputEvent::Press(Button::Down)),
                down(InputEvent::LongPress(Button::Down)),
                down(InputEvent::Repeat(Button::Down)),
                down(InputEvent::Repeat(Button::Down)),
                down(InputEvent::Release { button: Button::Down, long: true }),
            ]
        );
        for bad in ["up-repeat:x", "jump-repeat:2", "tap:10", "tap:10:x", "tap:1:2:3", "wait:x", "up-holdx"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_button_of_the_boards_has_a_name() {
        for (name, button) in BUTTONS {
            assert_eq!(
                parse(&format!("{name}-hold")).unwrap(),
                [
                    Step::Input(InputEvent::Press(button)),
                    Step::Input(InputEvent::LongPress(button)),
                    Step::Input(InputEvent::Release { button, long: true }),
                ]
            );
        }
        assert!(parse("up, tap:1:1, swipe-up").unwrap().iter().all(Step::is_input));
        assert!(!Step::Idle.is_input() && !Step::Wait(1).is_input() && !Step::Restart.is_input());
    }

    #[test]
    fn points_map_to_the_panel_as_the_renderer_maps_them() {
        let panel = (800, 480);
        for orientation in [
            Orientation::Portrait,
            Orientation::PortraitInverted,
            Orientation::LandscapeClockwise,
            Orientation::LandscapeCounterClockwise,
        ] {
            let mut renderer = Renderer::new(Framebuffer::new(panel.0, panel.1));
            renderer.set_orientation(orientation);
            for (x, y) in [(0, 0), (10, 700), (479, 799), (799, 479), (-1, 3), (480, 0), (100, 470)] {
                assert_eq!(to_panel(orientation, panel, x, y), renderer.to_panel(x, y), "{orientation:?} {x},{y}");
            }
        }
        assert_eq!(tap(panel, 10, 700), Some(InputEvent::Tap { x: 700, y: 469 }));
        assert_eq!(tap(panel, 480, 0), None);
        assert_eq!(
            swipe(Orientation::Portrait, panel, -1, 0),
            Some(InputEvent::Swipe { from: (400, 239 - 80), to: (400, 239 + 80) })
        );
    }

    #[test]
    fn repeats_and_scripts_are_bounded() {
        assert!(parse("up-repeat:4000000000").unwrap_err().contains("at most 1000"));
        assert_eq!(parse("up-repeat:1000").unwrap().len(), 1003);
        assert_eq!(parse_at_most("up,down", 6).unwrap().len(), 4);
        assert!(parse_at_most("up,down,power", 5).unwrap_err().contains("too many steps"));
        assert!(parse_at_most("down-repeat:100", 64).is_err());
        // A long script stops at the limit, not at its end.
        assert!(parse_at_most(&"up,".repeat(100_000), 64).is_err());
    }
}
