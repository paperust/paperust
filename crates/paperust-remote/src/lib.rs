//! The remote image of the reader: the same firmware built with the feature `remote`, driven
//! and mirrored from a browser or a test over the network.
//!
//! - [`Remote`] wraps the board's [`paperust_runtime::Host`] in remote mode: the reader runs,
//!   every frame is mirrored ([`mirror`]), input comes from the network after the board's own,
//!   the device stays awake and the link of the image stays up.
//! - [`script`] is the language of input, shared with the simulator's `--script`.
//! - [`encode`] sends a kept frame as raw planes, PackBits ([`rle`]), PNG or PGM.
//!
//! Nothing here is specific to a chip: the firmware and the simulator give the board, the
//! facts of the image and the link.

pub mod encode;
pub mod mirror;
mod remote;
pub mod rle;
pub mod script;

pub use mirror::{Mirror, Profile};
pub use remote::{CRITICAL_BATTERY, Facts, Heap, InputError, Link, LinkKind, MAX_QUEUED, Mode, Remote, State};

#[cfg(test)]
mod tests;
