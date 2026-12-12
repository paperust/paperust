//! One-bit framebuffer in the panel's native layout.
//!
//! The layout matches the C++ firmware: 1 bit per pixel, most significant bit first, rows padded
//! to whole bytes, a cleared bit is black and a set bit is white.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Black,
    White,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Framebuffer {
    width: u16,
    height: u16,
    stride: usize,
    data: Vec<u8>,
}

impl Framebuffer {
    /// Creates a white framebuffer.
    pub fn new(width: u16, height: u16) -> Self {
        let stride = usize::from(width).div_ceil(8);
        Self { width, height, stride, data: vec![0xFF; stride * usize::from(height)] }
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    /// Bytes per row.
    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn clear(&mut self, color: Color) {
        self.data.fill(match color {
            Color::Black => 0x00,
            Color::White => 0xFF,
        });
    }

    /// Inverts every pixel.
    pub fn invert(&mut self) {
        for byte in &mut self.data {
            *byte = !*byte;
        }
    }

    /// Sets a pixel. Coordinates outside the panel are ignored.
    pub fn set(&mut self, x: i32, y: i32, color: Color) {
        let Some((index, mask)) = self.locate(x, y) else { return };
        match color {
            Color::Black => self.data[index] &= !mask,
            Color::White => self.data[index] |= mask,
        }
    }

    /// Returns the pixel, or `None` outside the panel.
    pub fn get(&self, x: i32, y: i32) -> Option<Color> {
        let (index, mask) = self.locate(x, y)?;
        Some(if self.data[index] & mask == 0 { Color::Black } else { Color::White })
    }

    fn locate(&self, x: i32, y: i32) -> Option<(usize, u8)> {
        let x = usize::try_from(x).ok().filter(|&x| x < usize::from(self.width))?;
        let y = usize::try_from(y).ok().filter(|&y| y < usize::from(self.height))?;
        Some((y * self.stride + x / 8, 0x80 >> (x % 8)))
    }

    /// Encodes the buffer as a binary PGM (P5) image, the format of the C++ screenshot oracle.
    pub fn to_pgm(&self) -> Vec<u8> {
        let mut out = format!("P5\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.reserve(usize::from(self.width) * usize::from(self.height));
        for y in 0..i32::from(self.height) {
            for x in 0..i32::from(self.width) {
                out.push(if self.get(x, y) == Some(Color::Black) { 0 } else { 255 });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_matches_cpp_firmware() {
        // 800x480 -> 48,000 bytes; X3 792x528 -> 99 bytes per row, 52,272 bytes.
        assert_eq!(Framebuffer::new(800, 480).as_bytes().len(), 48_000);
        let x3 = Framebuffer::new(792, 528);
        assert_eq!(x3.stride(), 99);
        assert_eq!(x3.as_bytes().len(), 52_272);
    }

    #[test]
    fn bit_layout_is_msb_first_and_zero_is_black() {
        let mut fb = Framebuffer::new(16, 2);
        fb.set(0, 0, Color::Black);
        fb.set(9, 1, Color::Black);
        assert_eq!(fb.as_bytes(), &[0x7F, 0xFF, 0xFF, 0xBF]);
        assert_eq!(fb.get(0, 0), Some(Color::Black));
        assert_eq!(fb.get(1, 0), Some(Color::White));
    }

    #[test]
    fn out_of_bounds_is_ignored() {
        let mut fb = Framebuffer::new(10, 3);
        let before = fb.clone();
        fb.set(-1, 0, Color::Black);
        fb.set(10, 0, Color::Black);
        fb.set(0, 3, Color::Black);
        assert_eq!(fb, before);
        assert_eq!(fb.get(10, 0), None);
    }

    #[test]
    fn pgm_has_header_and_one_byte_per_pixel() {
        let mut fb = Framebuffer::new(10, 3);
        fb.set(2, 1, Color::Black);
        let pgm = fb.to_pgm();
        let header = b"P5\n10 3\n255\n";
        assert!(pgm.starts_with(header));
        assert_eq!(pgm.len(), header.len() + 30);
        assert_eq!(pgm[header.len() + 12], 0);
    }
}
