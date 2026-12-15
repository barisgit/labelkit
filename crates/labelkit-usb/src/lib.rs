//! Transports, USB discovery, and the runner that executes driver sessions.
//!
//! [`Printer`] is a model, its driver, and a [`Transport`]: it runs the sans-IO sessions
//! the driver produces and implements [`labelkit::Device`]. This crate never builds
//! protocol bytes itself. [`Printer::open`] selects a USB printer by discovery: exactly
//! one match, or the one with the requested serial.

#[cfg(target_os = "linux")]
mod bluetooth;
mod selection;
pub use selection::Target;
mod printer;
mod transport;
mod usb;

pub use printer::Printer;
pub use transport::Transport;
pub use usb::{Discovered, UsbTransport, discover};
