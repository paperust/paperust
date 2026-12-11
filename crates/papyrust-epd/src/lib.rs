//! E-paper panel controller drivers.
//!
//! Drivers talk to the panel through the [`Bus`] trait, so their command sequences can be
//! recorded and compared with the C++ firmware on a PC. [`SpiPanelBus`] implements the trait on
//! top of `embedded-hal`.

mod bus;
pub mod probe;
pub mod uc8279_x4pro;

pub use bus::{Bus, SpiPanelBus};
