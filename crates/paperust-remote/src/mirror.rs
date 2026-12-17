//! The mirror: a copy of every frame the panel was given, numbered, for the browser and for
//! tests. A frame passes through [`Mirror::show`] on its way to the panel; a grayscale frame is
//! copied plane by plane as the panel asks for each one, so the mirror holds what the panel was
//! given, no more (a panel without grayscale waveforms asks for the black-and-white plane only).

use std::borrow::Cow;
use std::rc::Rc;

use paperust_epd::gray::{Plane, PlaneSource};
use paperust_epd::{FrameRef, PanelError};
use paperust_gfx::Orientation;
use paperust_hal::RefreshMode;
use paperust_runtime::Screen;

use crate::rle;

/// How much memory the mirror may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Every frame as it is, with its grayscale planes (the X4 Pro, where frame-sized blocks go
    /// to PSRAM, and the PC).
    Full,
    /// The ESP32-C3: frames kept in PackBits, at most the size of one plane, and only while a
    /// client watches ([`Mirror::watch`]); grayscale planes that do not fit are dropped.
    Lite,
}

/// How long a client counts as watching after its last request for a frame, on [`Profile::Lite`].
pub const WATCH_MS: u64 = 10 * 60 * 1000;

/// What a frame was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInfo {
    /// The number of the frame: one more for every frame shown since the start.
    pub seq: u64,
    /// The panel's native width and height.
    pub panel: (u16, u16),
    /// Grayscale planes follow the black-and-white plane.
    pub gray: bool,
    /// The panel was given grayscale planes that the mirror did not keep ([`Profile::Lite`]).
    pub gray_dropped: bool,
    pub refresh: RefreshMode,
    /// How the application held the screen.
    pub orientation: Orientation,
}

impl FrameInfo {
    /// Bytes of one plane in the panel's layout.
    pub fn plane_len(&self) -> usize {
        usize::from(self.panel.0).div_ceil(8) * usize::from(self.panel.1)
    }

    /// Bytes of the raw frame: one plane, or three for a grayscale frame.
    pub fn raw_len(&self) -> usize {
        self.plane_len() * if self.gray { 3 } else { 1 }
    }
}

/// A frame kept by the mirror: its planes one after the other (black and white, then the least
/// and the most significant grayscale planes), as they are or in PackBits.
#[derive(Debug)]
pub struct Frame {
    pub info: FrameInfo,
    data: Vec<u8>,
    packed: bool,
}

impl Frame {
    /// A frame of `raw` planes.
    pub fn new(info: FrameInfo, raw: Vec<u8>) -> Self {
        Self { info, data: raw, packed: false }
    }

    /// The planes as they are.
    pub fn raw(&self) -> Cow<'_, [u8]> {
        if self.packed {
            // Packed by the mirror itself, so it decodes.
            Cow::Owned(rle::decoded(&self.data, self.info.raw_len()).unwrap_or_default())
        } else {
            Cow::Borrowed(&self.data)
        }
    }

    /// Whether the mirror keeps it in PackBits ([`Profile::Lite`]).
    pub fn is_packed(&self) -> bool {
        self.packed
    }

    /// The bytes kept: the planes, in PackBits if [`Frame::is_packed`].
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The planes in PackBits.
    pub fn packed(&self) -> Cow<'_, [u8]> {
        if self.packed { Cow::Borrowed(&self.data) } else { Cow::Owned(rle::encoded(&self.data)) }
    }

    /// Bytes the mirror holds for it.
    pub fn held(&self) -> usize {
        self.data.capacity()
    }
}

/// The frames shown, the last one kept.
#[derive(Debug)]
pub struct Mirror {
    profile: Profile,
    seq: u64,
    info: Option<FrameInfo>,
    frame: Option<Rc<Frame>>,
    watched_until: Option<u64>,
}

impl Mirror {
    pub fn new(profile: Profile) -> Self {
        Self { profile, seq: 0, info: None, frame: None, watched_until: None }
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// The number of the last frame shown, 0 before the first.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// What the last frame was, also when it was not kept.
    pub fn info(&self) -> Option<FrameInfo> {
        self.info
    }

    /// The last frame, if it was kept.
    pub fn frame(&self) -> Option<Rc<Frame>> {
        self.frame.clone()
    }

    /// A client asked for a frame at `now_ms`: on [`Profile::Lite`] the frames shown in the next
    /// [`WATCH_MS`] are kept.
    pub fn watch(&mut self, now_ms: u64) {
        self.watched_until = Some(now_ms + WATCH_MS);
    }

    /// Whether a frame shown at `now_ms` is kept.
    pub fn keeps(&self, now_ms: u64) -> bool {
        self.profile == Profile::Full || self.watched_until.is_some_and(|until| now_ms < until)
    }

    /// Shows `frame` on `screen` and keeps a copy of what the panel was given; `panel` is the
    /// panel's native size.
    pub fn show(
        &mut self,
        screen: &mut dyn Screen,
        panel: (u16, u16),
        frame: FrameRef<'_>,
        refresh: RefreshMode,
        orientation: Orientation,
        now_ms: u64,
    ) -> Result<(), PanelError> {
        self.seq += 1;
        let mut info = FrameInfo { seq: self.seq, panel, gray: false, gray_dropped: false, refresh, orientation };
        let keep = self.keeps(now_ms);
        if !keep {
            self.frame = None;
        }
        // The buffer of the frame before, when no client holds it any more.
        let mut reused = match self.frame.take().map(Rc::try_unwrap) {
            Some(Ok(old)) => old.data,
            _ => Vec::new(),
        };
        let packed = self.profile == Profile::Lite;
        let shown = match frame {
            FrameRef::Mono(bytes) => {
                let shown = screen.show(FrameRef::Mono(bytes), refresh, orientation);
                if keep {
                    reused.clear();
                    copy(bytes, packed, &mut reused);
                }
                shown
            }
            FrameRef::Gray4 { planes, pictures } if keep => {
                // On the C3, the grayscale planes only if all of it fits in one plane's room
                // (PackBits of a plane at its worst): the copy stops as soon as it would not.
                let room = packed.then(|| info.plane_len() + info.plane_len().div_ceil(128));
                let mut copying = Copying {
                    planes,
                    packed,
                    room,
                    dropped: false,
                    bw: reused,
                    lsb: Vec::new(),
                    msb: Vec::new(),
                    gray: [false; 2],
                };
                let shown = screen.show(FrameRef::Gray4 { planes: &mut copying, pictures }, refresh, orientation);
                let Copying { mut bw, lsb, msb, gray, dropped, .. } = copying;
                if gray == [true; 2] {
                    info.gray = true;
                    if dropped || room.is_some_and(|room| bw.len() + lsb.len() + msb.len() > room) {
                        info.gray = false;
                        info.gray_dropped = true;
                    } else {
                        bw.extend_from_slice(&lsb);
                        bw.extend_from_slice(&msb);
                    }
                }
                reused = bw;
                shown
            }
            frame => screen.show(frame, refresh, orientation),
        };
        self.info = Some(info);
        if keep && !reused.is_empty() {
            self.frame = Some(Rc::new(Frame { info, data: reused, packed }));
        }
        shown
    }
}

/// Appends `bytes` to `out`, in PackBits if `packed`.
fn copy(bytes: &[u8], packed: bool, out: &mut Vec<u8>) {
    if packed {
        rle::encode(bytes, out);
    } else {
        out.extend_from_slice(bytes);
    }
}

/// The planes of a grayscale frame, copied as the panel asks for them.
struct Copying<'a> {
    planes: &'a mut dyn PlaneSource,
    packed: bool,
    /// The bytes all the planes may take ([`Profile::Lite`]).
    room: Option<usize>,
    /// The grayscale planes did not fit and are no longer copied.
    dropped: bool,
    bw: Vec<u8>,
    lsb: Vec<u8>,
    msb: Vec<u8>,
    /// The least and the most significant planes were asked for.
    gray: [bool; 2],
}

impl PlaneSource for Copying<'_> {
    fn plane(&mut self, plane: Plane) -> &[u8] {
        let bytes = self.planes.plane(plane);
        let target = match plane {
            Plane::Bw => &mut self.bw,
            Plane::GrayLsb => {
                self.gray[0] = true;
                &mut self.lsb
            }
            Plane::GrayMsb => {
                self.gray[1] = true;
                &mut self.msb
            }
            // A step on the way: the pictures are drawn in the end.
            Plane::BwWithoutImages => return bytes,
        };
        let gray = !matches!(plane, Plane::Bw);
        if gray && self.dropped {
            return bytes;
        }
        target.clear();
        let Some(room) = self.room else {
            copy(bytes, self.packed, target);
            return bytes;
        };
        if !gray {
            rle::encode(bytes, target);
            return bytes;
        }
        let used = self.bw.len() + self.lsb.len() + self.msb.len();
        let target = if matches!(plane, Plane::GrayLsb) { &mut self.lsb } else { &mut self.msb };
        if !rle::encode_at_most(bytes, target, room.saturating_sub(used)) {
            self.dropped = true;
            self.lsb = Vec::new();
            self.msb = Vec::new();
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use paperust_app::Light;

    use super::*;

    const PANEL: (u16, u16) = (16, 2);

    /// A panel that records what it was given, asking for planes in a given order.
    struct Panel {
        order: Vec<Plane>,
        given: Vec<Vec<u8>>,
    }

    impl Screen for Panel {
        fn grayscale(&self) -> bool {
            !self.order.is_empty()
        }

        fn show(&mut self, frame: FrameRef<'_>, _: RefreshMode, _: Orientation) -> Result<(), PanelError> {
            match frame {
                FrameRef::Mono(bytes) => self.given.push(bytes.to_vec()),
                FrameRef::Gray4 { planes, .. } => {
                    for plane in &self.order {
                        self.given.push(planes.plane(*plane).to_vec());
                    }
                }
            }
            Ok(())
        }

        fn light(&mut self, _: Light) {}
    }

    /// Planes of 4 bytes each, filled with a byte of their own.
    struct Source;

    impl PlaneSource for Source {
        fn plane(&mut self, plane: Plane) -> &[u8] {
            match plane {
                Plane::Bw => &[1; 4],
                Plane::BwWithoutImages => &[9; 4],
                Plane::GrayLsb => &[2; 4],
                Plane::GrayMsb => &[3; 4],
            }
        }
    }

    fn gray_order() -> Vec<Plane> {
        vec![Plane::BwWithoutImages, Plane::Bw, Plane::GrayLsb, Plane::GrayMsb, Plane::Bw]
    }

    #[test]
    fn a_frame_goes_to_the_panel_and_is_kept_numbered() {
        let mut panel = Panel { order: Vec::new(), given: Vec::new() };
        let mut mirror = Mirror::new(Profile::Full);
        assert_eq!((mirror.seq(), mirror.info()), (0, None));
        let frame = [0xF0, 0x0F, 0xFF, 0x00];
        mirror.show(&mut panel, PANEL, FrameRef::Mono(&frame), RefreshMode::Fast, Orientation::Portrait, 0).unwrap();
        assert_eq!(panel.given, [frame.to_vec()]);
        let kept = mirror.frame().expect("kept");
        assert_eq!((kept.info.seq, kept.info.gray, kept.info.refresh), (1, false, RefreshMode::Fast));
        assert_eq!(&*kept.raw(), &frame);
        assert_eq!(rle::decoded(&kept.packed(), 4).as_deref(), Some(&frame[..]));
    }

    #[test]
    fn the_planes_of_a_gray_frame_are_kept_as_the_panel_asked_for_them() {
        let mut panel = Panel { order: gray_order(), given: Vec::new() };
        let mut mirror = Mirror::new(Profile::Full);
        let gray = FrameRef::Gray4 { planes: &mut Source, pictures: true };
        mirror.show(&mut panel, PANEL, gray, RefreshMode::Half, Orientation::Portrait, 0).unwrap();
        assert_eq!(panel.given.len(), 5, "the panel got every plane it asked for");
        let kept = mirror.frame().unwrap();
        assert!(kept.info.gray);
        assert_eq!(&*kept.raw(), &[1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3]);

        // A panel without grayscale waveforms takes the black-and-white plane only.
        let mut mono = Panel { order: vec![Plane::Bw], given: Vec::new() };
        let gray = FrameRef::Gray4 { planes: &mut Source, pictures: false };
        mirror.show(&mut mono, PANEL, gray, RefreshMode::Fast, Orientation::Portrait, 0).unwrap();
        let kept = mirror.frame().unwrap();
        assert_eq!((kept.info.seq, kept.info.gray), (2, false));
        assert_eq!(&*kept.raw(), &[1; 4]);
    }

    #[test]
    fn the_lite_mirror_keeps_packed_frames_only_while_watched() {
        let mut panel = Panel { order: gray_order(), given: Vec::new() };
        let mut mirror = Mirror::new(Profile::Lite);
        let white = [0xFF; 4];
        mirror.show(&mut panel, PANEL, FrameRef::Mono(&white), RefreshMode::Full, Orientation::Portrait, 0).unwrap();
        assert_eq!(mirror.seq(), 1);
        assert!(mirror.frame().is_none(), "nobody watches");
        assert_eq!(mirror.info().map(|info| info.seq), Some(1));

        mirror.watch(1_000);
        mirror
            .show(&mut panel, PANEL, FrameRef::Mono(&white), RefreshMode::Full, Orientation::Portrait, 2_000)
            .unwrap();
        let kept = mirror.frame().unwrap();
        assert_eq!(&*kept.packed(), &[253, 0xFF]);
        assert_eq!(&*kept.raw(), &white);

        // Gray planes that do not fit in one plane's room are dropped.
        let gray = FrameRef::Gray4 { planes: &mut Source, pictures: false };
        mirror.show(&mut panel, PANEL, gray, RefreshMode::Fast, Orientation::Portrait, 3_000).unwrap();
        let kept = mirror.frame().unwrap();
        assert!(!kept.info.gray && kept.info.gray_dropped);
        assert_eq!(&*kept.raw(), &[1; 4]);

        mirror
            .show(&mut panel, PANEL, FrameRef::Mono(&white), RefreshMode::Full, Orientation::Portrait, 1_000 + WATCH_MS)
            .unwrap();
        assert!(mirror.frame().is_none(), "the watch ran out");
    }

    #[test]
    fn a_gray_frame_that_fits_is_kept_packed() {
        const BIG: (u16, u16) = (800, 480);
        struct White;
        impl PlaneSource for White {
            fn plane(&mut self, plane: Plane) -> &[u8] {
                static WHITE: [u8; 48_000] = [0xFF; 48_000];
                static CLEAR: [u8; 48_000] = [0; 48_000];
                if matches!(plane, Plane::Bw) { &WHITE } else { &CLEAR }
            }
        }
        let mut panel = Panel { order: gray_order(), given: Vec::new() };
        let mut mirror = Mirror::new(Profile::Lite);
        mirror.watch(0);
        let gray = FrameRef::Gray4 { planes: &mut White, pictures: false };
        mirror.show(&mut panel, BIG, gray, RefreshMode::Fast, Orientation::Portrait, 0).unwrap();
        let kept = mirror.frame().unwrap();
        assert!(kept.info.gray);
        assert!(kept.held() < 8_192, "{}", kept.held());
        assert_eq!(kept.raw().len(), 3 * 48_000);
    }
}
