//! In place of `thread.rs` in an image without the feature `layout-thread`: no worker can
//! exist, so the code of the reader that uses one is left out too.

use std::time::Duration;

use super::{Batch, Gone, LayoutFonts, LayoutThread};
use crate::book::Book;

pub enum Worker {}

impl Worker {
    pub fn start(_options: LayoutThread) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn progress(&self) -> Option<(u64, u64)> {
        match *self {}
    }

    pub fn begin(&mut self, _parser: Box<Book>, _fonts: LayoutFonts, _pages: u32) -> Result<(), Box<Book>> {
        match *self {}
    }

    pub fn take(&mut self, _wait: Option<Duration>) -> Result<Option<Batch>, Gone> {
        match *self {}
    }
}
