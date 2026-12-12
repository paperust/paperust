//! The simulated device: renderer, application and the frame currently on the "panel".

use std::path::Path;

use paperust_app::{Action, Shell};
use paperust_fonts::builtin;
use paperust_gfx::Renderer;
use paperust_platform::{Board, Button, Framebuffer, InputEvent, RefreshMode};

pub struct Device {
    renderer: Renderer<'static>,
    app: Shell,
    /// What the panel shows: the framebuffer at the last refresh.
    shown: Renderer<'static>,
    last_refresh: Option<RefreshMode>,
    asleep: bool,
}

impl Device {
    pub fn new(board: Board, sd_root: &Path) -> Self {
        let (width, height) = board.panel_size();
        let new_renderer = || {
            let mut renderer = Renderer::new(Framebuffer::new(width, height));
            for (id, family) in builtin::families() {
                renderer.insert_font(*id, *family);
            }
            renderer
        };
        let mut device = Self {
            renderer: new_renderer(),
            app: Shell::new(sd_root, format!("simulator, {}", board.name())),
            shown: new_renderer(),
            last_refresh: None,
            asleep: false,
        };
        let action = device.app.start(&mut device.renderer);
        device.apply(action);
        device
    }

    /// Feeds a button event to the application. Returns true if the panel changed.
    pub fn handle(&mut self, event: InputEvent) -> bool {
        if self.asleep {
            // Only a long press of Power wakes the device, as the firmware's wake check does.
            if event != InputEvent::LongPress(Button::Power) {
                return false;
            }
            self.asleep = false;
            let action = self.app.start(&mut self.renderer);
            return self.apply(action);
        }
        let action = self.app.handle(&mut self.renderer, event);
        let changed = self.apply(action);
        // Long work that the screen just announced.
        let action = self.app.settle(&mut self.renderer);
        self.apply(action) || changed
    }

    /// A touch-screen event for points given in screen coordinates; the application gets
    /// panel coordinates, as from a touch controller. `None` if a point is off the screen.
    pub fn touch_event(&self, from: (i32, i32), to: Option<(i32, i32)>) -> Option<InputEvent> {
        let panel = |(x, y): (i32, i32)| self.renderer.to_panel(x, y).map(|(x, y)| (x as i16, y as i16));
        let from = panel(from)?;
        Some(match to {
            Some(to) => InputEvent::Swipe { from, to: panel(to)? },
            None => InputEvent::Tap { x: from.0, y: from.1 },
        })
    }

    /// Size of the screen as the application sees it.
    pub fn screen_size(&self) -> (i32, i32) {
        (self.renderer.screen_width(), self.renderer.screen_height())
    }

    fn apply(&mut self, action: Action) -> bool {
        let mode = match action {
            Action::None => return false,
            Action::Refresh(mode) => mode,
            Action::Sleep => {
                self.asleep = true;
                RefreshMode::Full
            }
        };
        *self.shown.framebuffer_mut() = self.renderer.framebuffer().clone();
        self.last_refresh = Some(mode);
        true
    }

    /// Gives the application idle time. Returns whether it has more background work.
    pub fn idle(&mut self) -> bool {
        !self.asleep && self.app.idle()
    }

    /// The frame on the panel.
    #[cfg(feature = "window")]
    pub fn shown(&self) -> &Renderer<'static> {
        &self.shown
    }

    pub fn shown_pgm(&self) -> Vec<u8> {
        self.shown.to_pgm()
    }

    pub fn status(&self) -> String {
        let refresh = self.last_refresh.map_or("none".to_string(), |mode| format!("{mode:?}").to_lowercase());
        format!("refresh {refresh}{}", if self.asleep { ", asleep" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(button: Button) -> [InputEvent; 2] {
        [InputEvent::Press(button), InputEvent::Release { button, long: false }]
    }

    #[test]
    fn sleeps_and_wakes_only_on_a_long_power_press() {
        let root = std::env::temp_dir().join(format!("paperust-sim-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("paperust.txt"), "hello").unwrap();
        let mut device = Device::new(Board::X4Pro, &root);
        let first = device.shown_pgm();
        assert_eq!(device.status(), "refresh full");

        assert!(!device.handle(InputEvent::Press(Button::Power)));
        assert!(device.handle(InputEvent::LongPress(Button::Power)));
        assert_eq!(device.status(), "refresh full, asleep");
        assert_ne!(device.shown_pgm(), first, "the sleep screen is shown");
        device.handle(InputEvent::Release { button: Button::Power, long: true });

        for event in press(Button::Up).into_iter().chain(press(Button::Power)) {
            assert!(!device.handle(event), "{event:?} must not wake the device");
        }
        assert!(device.handle(InputEvent::LongPress(Button::Power)));
        assert_eq!(device.shown_pgm(), first, "waking shows the first screen again");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
