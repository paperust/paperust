//! Test card for display bring-up.

use crate::framebuffer::{Color, Framebuffer};

/// Border, diagonals and a checkerboard block: enough to see orientation and bit order.
pub fn draw(fb: &mut Framebuffer) {
    let (w, h) = (i32::from(fb.width()), i32::from(fb.height()));
    fb.clear(Color::White);
    for x in 0..w {
        fb.set(x, 0, Color::Black);
        fb.set(x, h - 1, Color::Black);
        fb.set(x, x * h / w, Color::Black);
        fb.set(x, h - 1 - x * h / w, Color::Black);
    }
    for y in 0..h {
        fb.set(0, y, Color::Black);
        fb.set(w - 1, y, Color::Black);
    }
    for y in 16..80 {
        for x in 16..80 {
            if (x / 8 + y / 8) % 2 == 0 {
                fb.set(x, y, Color::Black);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_has_border_and_white_interior() {
        let mut fb = Framebuffer::new(800, 480);
        draw(&mut fb);
        assert_eq!(fb.get(0, 0), Some(Color::Black));
        assert_eq!(fb.get(799, 479), Some(Color::Black));
        assert_eq!(fb.get(400, 100), Some(Color::White));
    }
}
