//! Interactive window: shows the panel, maps keys to buttons and the mouse to the touch screen.

use std::time::{Duration, Instant};

use minifb::{Key, MouseButton, MouseMode, Window, WindowOptions};
use paperust_gfx::Orientation;
use paperust_platform::touch::{Point, TapClassifier, TouchSample};
use paperust_platform::{Button, ButtonTracker, Color};

use crate::device::Device;

/// Long-press time of the firmware's power button.
const LONG_PRESS_MS: u64 = 400;
const KEYS: [(Key, Button); 3] = [(Key::Up, Button::Up), (Key::Down, Button::Down), (Key::P, Button::Power)];

/// The window shows the panel in portrait, the coordinates [`Device::touch_event`] takes, so a
/// click reaches the panel point a touch at that spot would on the device.
const WINDOW_ORIENTATION: Orientation = Orientation::Portrait;

fn pixels(device: &Device) -> Vec<u32> {
    let (frame, view) = (device.shown().framebuffer(), device.shown().view(WINDOW_ORIENTATION));
    let (width, height) = (view.screen_width(), view.screen_height());
    let mut buffer = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let pixel = view.to_panel(x, y).and_then(|(x, y)| frame.get(x, y));
            // Paper white and ink black of an e-paper panel rather than pure white and black.
            buffer.push(if pixel == Some(Color::Black) { 0x0020_2020 } else { 0x00E8_E6E0 });
        }
    }
    buffer
}

pub fn run(mut device: Device) -> Result<(), String> {
    let view = device.shown().view(WINDOW_ORIENTATION);
    let (width, height) = (view.screen_width() as usize, view.screen_height() as usize);
    let mut window = Window::new("Paperust simulator", width, height, WindowOptions::default())
        .map_err(|error| format!("cannot open a window: {error}"))?;
    window.set_target_fps(60);

    let start = Instant::now();
    let mut tracker = ButtonTracker::new(LONG_PRESS_MS);
    // The mouse with its left button down is a finger; the firmware's classifier tells taps
    // from swipes.
    let mut finger = TapClassifier::default();
    let mut buffer = pixels(&device);
    println!("arrows = Up/Down, P = Power (hold to sleep or wake), Esc = quit");
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now_ms = start.elapsed().as_millis() as u64;
        device.set_clock(now_ms);
        let mut changed = false;
        for (key, button) in KEYS {
            if let Some(event) = tracker.update(button, window.is_key_down(key), now_ms) {
                changed |= device.handle(event);
            }
        }
        let position = window.get_mouse_pos(MouseMode::Discard).filter(|_| window.get_mouse_down(MouseButton::Left));
        let sample = TouchSample {
            fresh: true,
            controller_ok: true,
            contacts: u8::from(position.is_some()),
            position: position.map_or(Point::default(), |(x, y)| Point { x: x as i16, y: y as i16 }),
        };
        let frame = finger.update(sample, now_ms, true);
        let point = |point: Point| (i32::from(point.x), i32::from(point.y));
        let touch = if frame.tap {
            device.touch_event(point(frame.position), None)
        } else if frame.swipe {
            device.touch_event(point(frame.start), Some(point(frame.end)))
        } else {
            None
        };
        if let Some(event) = touch {
            changed |= device.handle(event);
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
