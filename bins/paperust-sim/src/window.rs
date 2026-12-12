//! Interactive window: shows the panel and maps keys to buttons.

use std::time::{Duration, Instant};

use minifb::{Key, Window, WindowOptions};
use paperust_platform::{Button, ButtonTracker, Color};

use crate::device::Device;

/// Long-press time of the firmware's power button.
const LONG_PRESS_MS: u64 = 400;
const KEYS: [(Key, Button); 3] = [(Key::Up, Button::Up), (Key::Down, Button::Down), (Key::P, Button::Power)];

fn pixels(device: &Device) -> Vec<u32> {
    let shown = device.shown();
    let (width, height) = (shown.screen_width(), shown.screen_height());
    let mut buffer = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            // Paper white and ink black of an e-paper panel rather than pure white and black.
            buffer.push(if shown.pixel(x, y) == Some(Color::Black) { 0x0020_2020 } else { 0x00E8_E6E0 });
        }
    }
    buffer
}

pub fn run(mut device: Device) -> Result<(), String> {
    let (width, height) = (device.shown().screen_width() as usize, device.shown().screen_height() as usize);
    let mut window = Window::new("Paperust simulator", width, height, WindowOptions::default())
        .map_err(|error| format!("cannot open a window: {error}"))?;
    window.set_target_fps(60);

    let start = Instant::now();
    let mut tracker = ButtonTracker::new(LONG_PRESS_MS);
    let mut buffer = pixels(&device);
    println!("arrows = Up/Down, P = Power (hold to sleep or wake), Esc = quit");
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now_ms = start.elapsed().as_millis() as u64;
        let mut changed = false;
        for (key, button) in KEYS {
            if let Some(event) = tracker.update(button, window.is_key_down(key), now_ms) {
                changed |= device.handle(event);
            }
        }
        // As in the firmware: idle time goes to the application when no button is held.
        if !KEYS.iter().any(|(_, button)| tracker.is_down(*button)) {
            device.idle();
        }
        if changed {
            buffer = pixels(&device);
            window.set_title(&format!("Paperust simulator: {}", device.status()));
        }
        window.update_with_buffer(&buffer, width, height).map_err(|error| format!("window update failed: {error}"))?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
