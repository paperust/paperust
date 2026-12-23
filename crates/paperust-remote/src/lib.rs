//! The remote image of the reader: the same firmware built with the feature `remote`, driven
//! and mirrored from a browser or a test over the network.
//!
//! - [`Remote`] wraps the board's [`paperust_runtime::Host`] in remote mode: the reader runs,
//!   every frame is mirrored ([`mirror`]), input comes from the network after the board's own,
//!   the device stays awake and the link of the image stays up.
//! - [`Display`] is the loop of display mode: no reader, the device shows the frames a client
//!   sends.
//! - [`cable`] is the test image, which a computer drives over the USB cable instead: no radio
//!   of its own, real sleep, files of the card.
//! - [`script`] is the language of input, shared with the simulator's `--script`.
//! - [`encode`] sends a kept frame as raw planes, PackBits ([`rle`]), PNG or PGM.
//! - [`server`] answers the remote API on the loop's thread, parking the requests that wait
//!   for the next frame or an idle moment; [`config`] is `remote.txt`, with the access code.
//!
//! Nothing here is specific to a chip: the firmware and the simulator give the board, the
//! facts of the image and the link.

mod api;
pub mod cable;
pub mod config;
pub mod display;
pub mod encode;
pub mod mirror;
mod page;
mod remote;
pub mod rle;
pub mod script;
pub mod server;

pub use cable::Cable;
pub use display::{CardPlanes, Display, MemoryPlanes, PlaneStore};
pub use mirror::Mirror;
pub use remote::{CRITICAL_BATTERY, Facts, Heap, InputError, Link, LinkKind, MAX_QUEUED, Mode, Remote, State};
pub use server::{REMOTE_PORT, Server};

/// The name of the API, in `/api/status`. The normal images must not contain it: a check of
/// `just fw` looks for it.
pub const API: &str = "paperust-remote-api";

#[cfg(test)]
mod api_tests;
#[cfg(test)]
mod cable_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod tests;
