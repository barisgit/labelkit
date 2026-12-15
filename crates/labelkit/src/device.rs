//! The seam through which a connected printer is driven.

use crate::{Error, ErrorCode, Label, Model, Result, Status};

/// How the printer should feed tape at the end of this intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintMode<'a> {
    /// One standalone label.
    Single,
    /// Cut between pages, feed at the end of the last one.
    Batch,
    /// Keep the last label in the printer for the next job in this chain.
    Chain(&'a str),
    /// Print one last label, then feed and cut the chain.
    Finish(&'a str),
}

/// Require one model, one tape and the right number of pages, also for offline previews.
pub fn validate_pages(labels: &[&Label], mode: PrintMode<'_>) -> Result<()> {
    let valid_count = match mode {
        PrintMode::Batch => labels.len() >= 2,
        _ => labels.len() == 1,
    };
    if !valid_count
        || labels
            .windows(2)
            .any(|p| p[0].model() != p[1].model() || p[0].media() != p[1].media())
    {
        return Err(Error::new(
            ErrorCode::InvalidSequence,
            "Use at least two pages for a batch, one otherwise, all for the same model and tape.",
        ));
    }
    Ok(())
}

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
    /// Preflight before reserving a receipt. Sequence-capable devices override
    /// this alongside `print_pages`; never send data during this check.
    fn supports_mode(&self, mode: PrintMode<'_>) -> bool {
        mode == PrintMode::Single
    }
    /// Execute an ordered intent. Never emulate a batch with standalone prints.
    fn print_pages(&mut self, labels: &[&Label], mode: PrintMode<'_>) -> Result<()> {
        validate_pages(labels, mode)?;
        if mode == PrintMode::Single {
            return self.print(labels[0]);
        }
        Err(Error::new(
            ErrorCode::InvalidSequence,
            "This device does not support page sequences.",
        ))
    }
}

/// Verify destination, mode, readiness and actual tape immediately before sending.
pub fn preflight(
    device: &mut impl Device,
    label: &Label,
    mode: PrintMode<'_>,
    serial: Option<&str>,
) -> Result<()> {
    if serial.is_some_and(|s| s != device.serial()) {
        return Err(Error::new(
            ErrorCode::PrinterSelection,
            "Opened printer does not match the selected serial.",
        ));
    }
    if device.model() != label.model() {
        return Err(Error::new(
            ErrorCode::ModelMismatch,
            format!(
                "The printer is a {}; the label is for {}.",
                device.model().name,
                label.model().name
            ),
        ));
    }
    if !device.supports_mode(mode) {
        return Err(Error::new(
            ErrorCode::InvalidSequence,
            "The selected printer does not support this print mode.",
        ));
    }
    device.status()?.require_ready(label)
}
