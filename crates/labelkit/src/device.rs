//! The seam through which a connected printer is driven.

use crate::{Label, Model, Result, Status};

/// A connected printer: a model, a driver, and a transport behind one interface.
///
/// `labelkit-usb` provides the USB implementation; `labelkit-jobs` drives any `Device`
/// through the print-once rules, and tests substitute fakes.
pub trait Device {
    /// The connected model.
    fn model(&self) -> &'static Model;
    /// The device serial number used for selection and receipts.
    fn serial(&self) -> &str;
    /// Request and decode a fresh status.
    fn status(&mut self) -> Result<Status>;
    /// Send one label and return only after the printer explicitly reports completion.
    /// Never retries: any error after the first byte leaves the outcome unknown.
    fn print(&mut self, label: &Label) -> Result<()>;
}
