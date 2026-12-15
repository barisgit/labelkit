//! labelkit core: printer models, exact 1-bit rasters, and sans-IO protocol drivers.
//!
//! This crate performs no I/O, never sleeps, and never reads a clock. It describes what to
//! send to a printer and how to read its replies; `labelkit-usb` executes that against a
//! transport, `labelkit-render` produces rasters, and `labelkit-jobs` keeps receipts.
//!
//! - [`models`]: the registry of supported printer models and their media.
//! - [`Raster`] and [`Label`]: exact pixels, and pixels validated for a model and medium.
//! - [`Driver`]: encodes print and status sessions and decodes status frames.
//! - [`Device`]: the seam through which a connected printer is driven.

mod canvas;
mod device;
mod error;
mod label;
pub mod models;
mod protocol;
mod raster;
mod status;

pub use canvas::Canvas;
pub use device::{Device, PrintMode, preflight, validate_pages};
pub use error::{Error, ErrorCode, ErrorKind, Result};
pub use label::{Label, LabelInfo};
pub use models::{Band, Features, Media, Model};
pub use protocol::{Driver, Session, Step, brother::PtouchRaster};
pub use raster::{InkBounds, Raster};
pub use status::{Status, StatusKind};
