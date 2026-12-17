//! The QR code of the web server screen: `drawQRCode` of `src/ui/views/NetworkViews.cpp`.
//!
//! C++ uses the ricmoo `QRCode` library at a fixed version 4 with low error correction; the
//! symbol is built here by `qrcodegen` with the same version and level. The mask is chosen as
//! ricmoo does: its penalty score is an older revision of the one in `qrcodegen` (finder-like
//! patterns are matched as 11-bit windows), so the automatic mask of `qrcodegen` may differ.
//! Each mask is tried and scored with the ricmoo rules instead.

use paperust_gfx::Canvas;
use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};

use crate::Theme;

/// `QR_VERSION`.
const QR_VERSION: u8 = 4;
/// `QR_MODULES`: modules on a side of a version 4 symbol.
const QR_MODULES: i32 = 4 * QR_VERSION as i32 + 17;
/// `QR_MODULE_SIZE`: pixels on a side of a module.
const QR_MODULE_SIZE: i32 = 6;
/// `QR_PADDING`: the background border around the modules.
pub const QR_PADDING: i32 = 6;
/// Pixels on a side of the code with its border.
pub const QR_SIZE: i32 = QR_MODULES * QR_MODULE_SIZE + 2 * QR_PADDING;

/// The symbol of `data` as `qrcode_initText` builds it, or `None` when `data` does not fit
/// into version 4 (C++ never passes such data; ricmoo would write past its buffer).
fn qr_code(data: &str) -> Option<QrCode> {
    // ricmoo encodes the whole text in one segment: numeric, else alphanumeric, else bytes.
    let segment = if QrSegment::is_numeric(data) {
        QrSegment::make_numeric(data)
    } else if QrSegment::is_alphanumeric(data) {
        QrSegment::make_alphanumeric(data)
    } else {
        QrSegment::make_bytes(data.as_bytes())
    };
    let segments = [segment];
    let version = Version::new(QR_VERSION);
    let mut best: Option<(u32, QrCode)> = None;
    for mask in 0..8 {
        let code =
            QrCode::encode_segments_advanced(&segments, QrCodeEcc::Low, version, version, Some(Mask::new(mask)), false)
                .ok()?;
        let penalty = ricmoo_penalty(&code);
        // The first mask with the lowest score wins, as in `qrcode_initBytes`.
        if best.as_ref().is_none_or(|(lowest, _)| penalty < *lowest) {
            best = Some((penalty, code));
        }
    }
    best.map(|(_, code)| code)
}

/// `getPenaltyScore` of ricmoo `QRCode` 0.0.1.
fn ricmoo_penalty(code: &QrCode) -> u32 {
    let size = code.size();
    let module = |x: i32, y: i32| code.get_module(x, y);
    let mut result = 0;

    // Runs of five or more modules of one colour in rows, then in columns.
    for transpose in [false, true] {
        for a in 0..size {
            let at = |b: i32| if transpose { module(a, b) } else { module(b, a) };
            let mut colour = at(0);
            let mut run = 1;
            for b in 1..size {
                let current = at(b);
                if current != colour {
                    colour = current;
                    run = 1;
                } else {
                    run += 1;
                    if run == 5 {
                        result += 3;
                    } else if run > 5 {
                        result += 1;
                    }
                }
            }
        }
    }

    let mut dark = 0;
    for y in 0..size {
        let (mut bits_row, mut bits_column) = (0u16, 0u16);
        for x in 0..size {
            let colour = module(x, y);
            // 2x2 blocks of one colour.
            if x > 0
                && y > 0
                && colour == module(x - 1, y - 1)
                && colour == module(x, y - 1)
                && colour == module(x - 1, y)
            {
                result += 3;
            }
            // Finder-like patterns 1:1:3:1:1 with four light modules on one side.
            bits_row = ((bits_row << 1) & 0x7FF) | u16::from(colour);
            bits_column = ((bits_column << 1) & 0x7FF) | u16::from(module(y, x));
            if x >= 10 {
                for bits in [bits_row, bits_column] {
                    if bits == 0x05D || bits == 0x5D0 {
                        result += 40;
                    }
                }
            }
            dark += i32::from(colour);
        }
    }

    // Balance: 10 for each 5% step away from 45..55% dark.
    let total = size * size;
    let mut k = 0;
    while dark * 20 < (9 - k) * total || dark * 20 > (11 + k) * total {
        result += 10;
        k += 1;
    }
    result
}

/// `drawQRCode`: the code of `data` with its top left module at `x`, `y`, on a background
/// border of [`QR_PADDING`] in the paper colour. Draws nothing and returns false when `data`
/// does not fit.
pub fn draw_qr_code(r: &mut Canvas, t: &Theme, x: i32, y: i32, data: &str) -> bool {
    let Some(code) = qr_code(data) else {
        return false;
    };
    let size = code.size() * QR_MODULE_SIZE;
    r.fill_rect(x - QR_PADDING, y - QR_PADDING, size + 2 * QR_PADDING, size + 2 * QR_PADDING, t.paper);
    for row in 0..code.size() {
        for column in 0..code.size() {
            if code.get_module(column, row) {
                r.fill_rect(
                    x + column * QR_MODULE_SIZE,
                    y + row * QR_MODULE_SIZE,
                    QR_MODULE_SIZE,
                    QR_MODULE_SIZE,
                    t.ink,
                );
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_have_the_cpp_size() {
        let code = qr_code("http://192.168.4.1/").expect("a short URL fits");
        assert_eq!(code.size(), QR_MODULES);
        assert_eq!(code.error_correction_level(), QrCodeEcc::Low);
        assert_eq!(code.size() * QR_MODULE_SIZE + 2 * QR_PADDING, QR_SIZE);
        // Longest texts of the screen: a 32-byte SSID, the longest IPv4 address.
        assert!(qr_code(&format!("WIFI:S:{};;", "\u{ff}".repeat(16))).is_some());
        assert!(qr_code("http://255.255.255.255/").is_some());
        assert!(qr_code("").is_some(), "an empty text is an empty numeric segment, as in ricmoo");
    }

    #[test]
    fn mask_follows_ricmoo() {
        // The qr_modes golden of the C++ library has mask 0 here; qrcodegen alone picks 1.
        let text = "HTTP://10.0.0.2/";
        assert_eq!(qr_code(text).map(|code| code.mask().value()), Some(0));
        let version = Version::new(QR_VERSION);
        let segments = QrSegment::make_segments(text);
        let automatic = QrCode::encode_segments_advanced(&segments, QrCodeEcc::Low, version, version, None, false);
        assert_eq!(automatic.ok().map(|code| code.mask().value()), Some(1));
    }

    #[test]
    fn data_too_long_is_skipped() {
        // Version 4-L holds 78 bytes.
        assert!(qr_code(&"a".repeat(78)).is_some());
        assert!(qr_code(&"a".repeat(79)).is_none());
        assert!(qr_code(&"\u{ff}".repeat(500)).is_none());
        let mut r = paperust_gfx::Renderer::new(paperust_platform::Framebuffer::new(800, 480));
        let before = r.framebuffer().as_bytes().to_vec();
        let mut canvas = r.canvas(paperust_gfx::Orientation::Portrait);
        assert!(!draw_qr_code(&mut canvas, &Theme::light(), 10, 10, &"a".repeat(200)));
        assert!(canvas.dirty().is_empty(), "nothing written");
        assert_eq!(r.framebuffer().as_bytes(), before.as_slice());
    }
}
