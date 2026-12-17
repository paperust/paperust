//! A kept frame on the wire: raw planes, PackBits, PNG or PGM.
//!
//! Every format is sent from the kept frame itself, shared with the mirror (`Rc`), in pieces:
//! no copy of the frame is made while it is sent, but for PackBits of a frame kept as it is
//! (the X4 Pro and the PC, which have the memory). PNG and PGM come out as the reader holds the
//! screen (the simulator's frames are PGM the same way), row by row. The PNG is made of stored
//! deflate blocks: no compressor runs on the device (the state of one is larger than the
//! ESP32-C3 can spare), and a mono frame is about the size of its raw planes.
//!
//! A frame kept in PackBits (the ESP32-C3) goes out as it is, or raw, decoded as it is sent.
//! PNG and PGM read pixels in the order the reader holds the screen, across the rows of the
//! panel, which a PackBits stream cannot give without decoding it whole: [`body`] refuses them
//! for such a frame.

use std::io;
use std::rc::Rc;

use paperust_net::http::BodyStream;

use crate::mirror::{Frame, FrameInfo};
use crate::rle;
use crate::script::{screen_size, to_panel};

/// How a frame is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Raw,
    Rle,
    Png,
    Pgm,
}

impl Format {
    pub fn parse(name: &[u8]) -> Option<Self> {
        match name {
            b"raw" => Some(Format::Raw),
            b"rle" => Some(Format::Rle),
            b"png" => Some(Format::Png),
            b"pgm" => Some(Format::Pgm),
            _ => None,
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Format::Raw | Format::Rle => "application/octet-stream",
            Format::Png => "image/png",
            Format::Pgm => "image/x-portable-graymap",
        }
    }
}

/// Whether a frame can be sent in `format`: PNG and PGM need a frame kept as it is.
pub fn sendable(frame: &Frame, format: Format) -> bool {
    !(frame.is_packed() && matches!(format, Format::Png | Format::Pgm))
}

/// The body of a frame in `format`; `None` if it cannot be sent so ([`sendable`]).
pub fn body(frame: Rc<Frame>, format: Format) -> Option<Box<dyn BodyStream>> {
    if !sendable(&frame, format) {
        return None;
    }
    Some(match (format, frame.is_packed()) {
        (Format::Raw, false) | (Format::Rle, true) => Box::new(Shared { frame, at: 0 }),
        (Format::Raw, true) => Box::new(Unpacking { frame, at: 0, decoder: rle::Decoder::default() }),
        (Format::Rle, false) => Box::new(Bytes { data: rle::encoded(frame.data()), at: 0 }),
        (Format::Png, _) => Box::new(Png::new(Pixels::new(frame))),
        (Format::Pgm, _) => Box::new(Pgm::new(Pixels::new(frame))),
    })
}

/// Pieces sent at a time.
const PIECE: usize = 4096;

/// The bytes of the kept frame, as they are.
#[derive(Debug)]
struct Shared {
    frame: Rc<Frame>,
    at: usize,
}

impl BodyStream for Shared {
    fn length(&self) -> Option<u64> {
        Some(self.frame.data().len() as u64)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let data = self.frame.data();
        let end = (self.at + PIECE).min(data.len());
        out.extend_from_slice(&data[self.at..end]);
        self.at = end;
        Ok(self.at < data.len())
    }
}

/// The planes of a frame kept in PackBits, decoded piece by piece as they are sent.
#[derive(Debug)]
struct Unpacking {
    frame: Rc<Frame>,
    at: usize,
    decoder: rle::Decoder,
}

impl BodyStream for Unpacking {
    fn length(&self) -> Option<u64> {
        Some(self.frame.info.raw_len() as u64)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let code = self.frame.data();
        // A piece of code stands for at most 128 times its size; the mirror packed it, so it
        // decodes to the length announced.
        let end = (self.at + PIECE / 64).min(code.len());
        self.decoder.feed(&code[self.at..end], &mut |bytes| {
            out.extend_from_slice(bytes);
            true
        });
        self.at = end;
        Ok(self.at < code.len())
    }
}

/// Bytes made for the answer, sent in pieces.
#[derive(Debug)]
struct Bytes {
    data: Vec<u8>,
    at: usize,
}

impl BodyStream for Bytes {
    fn length(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let end = (self.at + PIECE).min(self.data.len());
        out.extend_from_slice(&self.data[self.at..end]);
        self.at = end;
        Ok(self.at < self.data.len())
    }
}

/// The pixels of a frame as the reader holds the screen, in four levels: 0 black, 1 and 2 the
/// darker and the lighter gray, 3 white.
#[derive(Debug)]
pub struct Pixels {
    info: FrameInfo,
    frame: Rc<Frame>,
    /// The planes decoded, for a frame kept in PackBits (not on the device: [`body`] refuses
    /// PNG and PGM of such a frame).
    decoded: Option<Vec<u8>>,
    width: i32,
    height: i32,
}

impl Pixels {
    pub fn new(frame: Rc<Frame>) -> Self {
        let (width, height) = screen_size(frame.info.orientation, frame.info.panel);
        let decoded = frame.is_packed().then(|| frame.raw().into_owned());
        Self { info: frame.info, frame, decoded, width, height }
    }

    fn planes(&self) -> &[u8] {
        self.decoded.as_deref().unwrap_or(self.frame.data())
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn gray(&self) -> bool {
        self.info.gray
    }

    /// The level of a pixel at screen coordinates.
    pub fn level(&self, x: i32, y: i32) -> u8 {
        let Some((px, py)) = to_panel(self.info.orientation, self.info.panel, x, y) else { return 3 };
        let stride = usize::from(self.info.panel.0).div_ceil(8);
        let index = py as usize * stride + px as usize / 8;
        let bit = |plane: usize| {
            let byte = self.planes().get(plane * self.info.plane_len() + index).copied().unwrap_or(0xFF);
            byte & (0x80 >> (px % 8)) != 0
        };
        if bit(0) {
            return 3;
        }
        // A gray pixel is black in the frame and marked in the most significant plane; the
        // least significant one marks the darker of the two levels.
        if self.info.gray && bit(2) {
            return if bit(1) { 1 } else { 2 };
        }
        0
    }

    /// The level as a byte of an 8-bit gray picture.
    pub fn gray_byte(level: u8) -> u8 {
        [0, 85, 170, 255][usize::from(level & 3)]
    }
}

/// A binary PGM (P5).
#[derive(Debug)]
struct Pgm {
    pixels: Pixels,
    row: i32,
}

impl Pgm {
    fn new(pixels: Pixels) -> Self {
        Self { pixels, row: -1 }
    }

    fn header(&self) -> String {
        format!("P5\n{} {}\n255\n", self.pixels.width, self.pixels.height)
    }
}

impl BodyStream for Pgm {
    fn length(&self) -> Option<u64> {
        Some((self.header().len() + (self.pixels.width * self.pixels.height) as usize) as u64)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        if self.row < 0 {
            out.extend_from_slice(self.header().as_bytes());
        } else {
            let y = self.row;
            out.extend((0..self.pixels.width).map(|x| Pixels::gray_byte(self.pixels.level(x, y))));
        }
        self.row += 1;
        Ok(self.row < self.pixels.height)
    }
}

/// The largest stored deflate block.
const BLOCK: usize = 65_535;

/// A grayscale PNG of 1 bit (mono) or 2 bits (four grays) a pixel, with stored deflate blocks.
#[derive(Debug)]
struct Png {
    pixels: Pixels,
    depth: u8,
    row_bytes: usize,
    /// The next row; -1 before the head.
    row: i32,
    crc: u32,
    adler: Adler,
    /// Bytes of the zlib stream data written and left in the current block.
    raw_done: usize,
    block_left: usize,
}

impl Png {
    fn new(pixels: Pixels) -> Self {
        let depth = if pixels.gray() { 2 } else { 1 };
        let row_bytes = (pixels.width as usize * usize::from(depth)).div_ceil(8);
        Self { pixels, depth, row_bytes, row: -1, crc: 0, adler: Adler::default(), raw_done: 0, block_left: 0 }
    }

    /// Bytes of the filtered rows: a filter byte (0, none) and the row.
    fn raw_len(&self) -> usize {
        self.pixels.height as usize * (1 + self.row_bytes)
    }

    fn idat_len(&self) -> usize {
        2 + self.raw_len() + 5 * self.raw_len().div_ceil(BLOCK) + 4
    }

    fn head(&mut self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&(self.pixels.width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(self.pixels.height as u32).to_be_bytes());
        // Grayscale, deflate, no filter method, no interlace.
        ihdr.extend_from_slice(&[self.depth, 0, 0, 0, 0]);
        chunk(out, b"IHDR", &ihdr);
        out.extend_from_slice(&(self.idat_len() as u32).to_be_bytes());
        self.crc = crc_update(CRC_START, b"IDAT");
        out.extend_from_slice(b"IDAT");
        // zlib: deflate with a 32 KiB window, no dictionary, the fastest level.
        self.idat(out, &[0x78, 0x01]);
    }

    /// Data of the IDAT chunk, counted in its CRC.
    fn idat(&mut self, out: &mut Vec<u8>, data: &[u8]) {
        self.crc = crc_update(self.crc, data);
        out.extend_from_slice(data);
    }

    /// Data of the zlib stream, split into stored blocks.
    fn stored(&mut self, out: &mut Vec<u8>, mut data: &[u8]) {
        while !data.is_empty() {
            if self.block_left == 0 {
                let len = BLOCK.min(self.raw_len() - self.raw_done);
                let last = self.raw_done + len == self.raw_len();
                let len16 = len as u16;
                let mut header = [u8::from(last), 0, 0, 0, 0];
                header[1..3].copy_from_slice(&len16.to_le_bytes());
                header[3..5].copy_from_slice(&(!len16).to_le_bytes());
                self.idat(out, &header);
                self.block_left = len;
            }
            let take = self.block_left.min(data.len());
            self.adler.update(&data[..take]);
            self.idat(out, &data[..take]);
            self.raw_done += take;
            self.block_left -= take;
            data = &data[take..];
        }
    }

    fn row(&self, y: i32) -> Vec<u8> {
        let mut row = vec![0u8; 1 + self.row_bytes];
        let per_byte = 8 / i32::from(self.depth);
        for x in 0..self.pixels.width {
            let level = self.pixels.level(x, y);
            let value = if self.depth == 1 { u8::from(level == 3) } else { level };
            let shift = 8 - i32::from(self.depth) * (x % per_byte + 1);
            row[1 + (x / per_byte) as usize] |= value << shift;
        }
        row
    }
}

impl BodyStream for Png {
    fn length(&self) -> Option<u64> {
        Some((8 + 25 + 12 + self.idat_len() + 12) as u64)
    }

    fn next(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        if self.row < 0 {
            self.head(out);
        } else {
            let row = self.row(self.row);
            self.stored(out, &row);
        }
        self.row += 1;
        if self.row < self.pixels.height {
            return Ok(true);
        }
        let adler = self.adler.value().to_be_bytes();
        self.idat(out, &adler);
        out.extend_from_slice(&(self.crc ^ CRC_START).to_be_bytes());
        chunk(out, b"IEND", &[]);
        Ok(false)
    }
}

/// Appends a PNG chunk.
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc_update(crc_update(CRC_START, kind), data) ^ CRC_START;
    out.extend_from_slice(&crc.to_be_bytes());
}

const CRC_START: u32 = 0xFFFF_FFFF;

/// The CRC-32 table of PNG and zlib (polynomial 0xEDB88320).
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// The running CRC-32 `crc` (started at [`CRC_START`], finished by XOR with it) over `data`.
pub fn crc_update(mut crc: u32, data: &[u8]) -> u32 {
    for byte in data {
        crc = CRC_TABLE[((crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// The Adler-32 checksum of zlib.
#[derive(Debug, Clone, Copy)]
struct Adler {
    a: u32,
    b: u32,
}

impl Default for Adler {
    fn default() -> Self {
        Self { a: 1, b: 0 }
    }
}

impl Adler {
    fn update(&mut self, data: &[u8]) {
        for chunk in data.chunks(5552) {
            for byte in chunk {
                self.a += u32::from(*byte);
                self.b += self.a;
            }
            self.a %= 65_521;
            self.b %= 65_521;
        }
    }

    fn value(self) -> u32 {
        (self.b << 16) | self.a
    }
}

#[cfg(test)]
mod tests {
    use paperust_gfx::{Orientation, Renderer};
    use paperust_hal::RefreshMode;
    use paperust_platform::{Color, Framebuffer};

    use super::*;

    fn collect_body(frame: Rc<Frame>, format: Format) -> Vec<u8> {
        collect(body(frame, format).expect("sendable"))
    }

    fn collect(mut body: Box<dyn BodyStream>) -> Vec<u8> {
        let mut out = Vec::new();
        while body.next(&mut out).unwrap() {}
        assert_eq!(body.length(), Some(out.len() as u64), "the length told in advance");
        out
    }

    /// A frame of the panel `framebuffer`, gray when planes are given.
    fn frame(framebuffer: &Framebuffer, gray: Option<(&[u8], &[u8])>, orientation: Orientation) -> Rc<Frame> {
        let mut raw = framebuffer.as_bytes().to_vec();
        if let Some((lsb, msb)) = gray {
            raw.extend_from_slice(lsb);
            raw.extend_from_slice(msb);
        }
        let panel = (framebuffer.width(), framebuffer.height());
        let info = FrameInfo {
            seq: 1,
            panel,
            gray: gray.is_some(),
            gray_dropped: false,
            refresh: RefreshMode::Full,
            orientation,
        };
        Rc::new(Frame::new(info, raw))
    }

    /// Reads back a PNG: chunk CRCs, then the zlib stream inflated; the rows without filters.
    fn read_png(png: &[u8]) -> (u32, u32, u8, Vec<u8>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let mut at = 8;
        let (mut width, mut height, mut depth, mut zlib) = (0, 0, 0, Vec::new());
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let kind = &png[at + 4..at + 8];
            let data = &png[at + 8..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc_update(crc_update(CRC_START, kind), data) ^ CRC_START, "{kind:?}");
            match kind {
                b"IHDR" => {
                    width = u32::from_be_bytes(data[..4].try_into().unwrap());
                    height = u32::from_be_bytes(data[4..8].try_into().unwrap());
                    depth = data[8];
                }
                b"IDAT" => zlib.extend_from_slice(data),
                _ => {}
            }
            at += 12 + len;
        }
        let rows = miniz_oxide::inflate::decompress_to_vec_zlib(&zlib).expect("a valid zlib stream");
        (width, height, depth, rows)
    }

    #[test]
    fn a_mono_frame_becomes_a_png_and_a_pgm_as_the_reader_holds_it() {
        let mut screen = Renderer::new(Framebuffer::new(800, 480));
        let mut renderer = screen.canvas(Orientation::Portrait);
        renderer.fill_rect(10, 20, 30, 40, Color::Black);
        renderer.draw_pixel(479, 799, Color::Black);
        let kept = frame(screen.framebuffer(), None, Orientation::Portrait);

        let pgm = collect_body(kept.clone(), Format::Pgm);
        let renderer = screen.canvas(Orientation::Portrait);
        assert_eq!(pgm, renderer.to_pgm(), "the picture of the simulator");

        let (width, height, depth, rows) = read_png(&collect_body(kept, Format::Png));
        assert_eq!((width, height, depth), (480, 800, 1));
        assert_eq!(rows.len(), 800 * (1 + 60));
        for y in [0, 20, 59, 60, 799] {
            let row = &rows[y * 61..(y + 1) * 61];
            assert_eq!(row[0], 0, "no filter");
            for x in [0usize, 9, 10, 39, 40, 479] {
                let white = row[1 + x / 8] & (0x80 >> (x % 8)) != 0;
                let expected = renderer.pixel(x as i32, y as i32) == Some(Color::White);
                assert_eq!(white, expected, "{x},{y}");
            }
        }
    }

    #[test]
    fn a_gray_frame_has_four_levels() {
        // A landscape panel of 16 × 2 held counterclockwise: screen = panel.
        let mut bw = Framebuffer::new(16, 2);
        for x in 0..4 {
            bw.set(x, 0, Color::Black);
        }
        // Pixel 0 black, 1 dark gray, 2 light gray, 3 black (marked only in the lsb), the rest white.
        let lsb = [0b0101_0000, 0, 0, 0];
        let msb = [0b0110_0000, 0, 0, 0];
        let kept = frame(&bw, Some((&lsb, &msb)), Orientation::LandscapeCounterClockwise);
        let pixels = Pixels::new(kept.clone());
        assert_eq!((0..5).map(|x| pixels.level(x, 0)).collect::<Vec<_>>(), [0, 1, 2, 0, 3]);
        let pgm = collect_body(kept.clone(), Format::Pgm);
        assert!(pgm.ends_with(&[255; 16]) && pgm[12..17] == [0, 85, 170, 0, 255]);

        let (width, height, depth, rows) = read_png(&collect_body(kept.clone(), Format::Png));
        assert_eq!((width, height, depth), (16, 2, 2));
        assert_eq!(&rows[..5], &[0, 0b0001_1000, 0b1111_1111, 0xFF, 0xFF]);
        assert_eq!(collect_body(kept.clone(), Format::Raw).len(), 12);
        assert_eq!(rle::decoded(&collect_body(kept, Format::Rle), 12).unwrap().len(), 12);
    }

    #[test]
    fn a_picture_larger_than_a_stored_block_spans_several() {
        // 1584 × 1056 at 2 bits: 397 bytes a row, about 6 blocks.
        let mut bw = Framebuffer::new(1056, 1584);
        bw.set(5, 5, Color::Black);
        let plane = bw.as_bytes().len();
        let kept = frame(&bw, Some((&vec![0; plane], &vec![0xFF; plane])), Orientation::LandscapeCounterClockwise);
        let (_, height, _, rows) = read_png(&collect_body(kept, Format::Png));
        assert_eq!(rows.len(), height as usize * (1 + 264));
    }

    #[test]
    fn a_frame_kept_in_packbits_goes_out_raw_or_packed_without_a_copy() {
        use crate::mirror::Mirror;
        use paperust_platform::Profile;
        let mut renderer = Renderer::new(Framebuffer::new(800, 480));
        renderer.canvas(Orientation::Portrait).fill_rect(10, 20, 300, 40, Color::Black);
        let raw = renderer.framebuffer().as_bytes().to_vec();
        let mut mirror = Mirror::new(Profile::Lite);
        mirror.watch(0);
        let mut screen = crate::tests::Fake::new();
        mirror
            .show(
                &mut screen,
                (800, 480),
                paperust_epd::FrameRef::Mono(&raw),
                paperust_hal::RefreshMode::Full,
                Orientation::Portrait,
                0,
            )
            .unwrap();
        let kept = mirror.frame().unwrap();
        assert!(kept.is_packed());
        assert_eq!(collect_body(kept.clone(), Format::Raw), raw, "decoded as it is sent");
        assert_eq!(collect_body(kept.clone(), Format::Rle), kept.data(), "the kept code itself");
        assert!(body(kept.clone(), Format::Png).is_none() && body(kept, Format::Pgm).is_none());
    }
}
