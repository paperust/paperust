//! The layout of a book on a thread of its own (G10), where the board has a processor to spare:
//! the ESP32-S3 of the X4 Pro. The ESP32-C3 lays out in the idle time of its one loop.
//!
//! Nothing is shared while it works: a batch gives the thread the parser, and gives it back with
//! the pages. The reader on the main thread puts them into the page file and writes everything
//! else on the card, as it does with the pages it lays out itself; the thread writes only the
//! converted pictures of the book. One batch is out at a time, so the reader can wait for it and
//! go on by itself: a turn past the pages laid out needs no other path.

use paperust_fonts::{FontFamily, TextShaper};
use paperust_gfx::FontId;
use paperust_layout::Page;

use crate::book::Book;

#[cfg(not(feature = "layout-thread"))]
#[path = "worker/none.rs"]
mod thread;
#[cfg(feature = "layout-thread")]
mod thread;

pub(super) use thread::Worker;

/// The thread the platform lets the reader lay out on.
#[derive(Debug, Clone, Copy)]
pub struct LayoutThread {
    /// Its stack in bytes: what the main thread has for the same work.
    pub stack_size: usize,
    /// Called on the thread as it ends (the firmware logs how much of the stack was used).
    pub at_end: Option<fn()>,
}

/// The fonts the pages are measured with.
#[cfg_attr(not(feature = "layout-thread"), expect(dead_code, reason = "only the thread reads them"))]
pub(super) struct LayoutFonts {
    pub family: FontFamily<'static>,
    pub id: FontId,
    pub sizes: &'static [FontId],
    pub base: Option<usize>,
    pub shaper: TextShaper,
}

/// What a batch made.
pub(super) struct Batch {
    pub parser: Box<Book>,
    /// The pages, those measured after a read of the font failed left out.
    pub pages: Vec<Page>,
    /// The book was read; not when it cannot be, or when the batch was stopped.
    pub parsed: bool,
}

/// The thread ended by itself: it panicked.
#[derive(Debug)]
pub(super) struct Gone;
