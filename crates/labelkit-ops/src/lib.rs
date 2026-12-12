//! The one interface the CLI and both bindings use, so none of them holds composition
//! logic or reaches past it.
//!
//! Composition only: each function wires the user's journal (`$XDG_STATE_HOME/labelkit/`),
//! the USB printer, and previews together. The rules live in the crates below; this crate
//! re-exports the types callers need from them.

pub use labelkit;
use labelkit::{Device as _, Error, ErrorCode, LabelInfo, Model, Result, Status, models};
use labelkit_jobs::{Archive, JobId, Journal, PrintRequest};
pub use labelkit_jobs::{HistoryEntry, HistoryQuery, Receipt, State};
pub use labelkit_render::{FontInfo, Fonts, Preview, Source, render_svg, text};
use labelkit_usb::{Printer, discover};
use serde::Serialize;

/// How to print.
#[derive(Clone, Copy, Debug, Default)]
pub struct PrintOptions<'a> {
    /// Stable id for this intent; reuse it on retries.
    pub job_id: &'a str,
    /// Required printer serial.
    pub serial: Option<&'a str>,
    /// Validate offline only: no device, receipts, or history.
    pub dry_run: bool,
    /// Skip archiving this print in history.
    pub no_history: bool,
}

/// The result of a print request.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Printed {
    /// Validated offline; nothing was sent or recorded.
    DryRun {
        /// The label that would print.
        #[serde(flatten)]
        label: LabelInfo,
        /// The intent's id.
        job_id: String,
        /// Always true.
        dry_run: bool,
        /// Always false: no device was consulted.
        printer_checked: bool,
        /// The archived job being reprinted.
        reprint_of: Option<String>,
    },
    /// Printed now, or already completed earlier (`no_op`).
    Receipt {
        /// The durable receipt.
        #[serde(flatten)]
        receipt: Receipt,
        /// The label.
        label: LabelInfo,
        /// Whether this print is in history.
        archived: bool,
    },
}

/// Status of the connected printer.
#[derive(Clone, Debug, Serialize)]
pub struct DeviceStatus {
    /// Model id.
    pub model: &'static str,
    /// USB serial.
    pub serial: String,
    /// Idle, error-free, and able to print.
    pub ready: bool,
    /// Decoded status.
    #[serde(flatten)]
    pub status: Status,
}

/// Print `preview` (whose exact bytes are `png`) at most once per job id.
pub fn print(preview: &Preview, png: &[u8], options: &PrintOptions<'_>) -> Result<Printed> {
    send(preview, png, options, None)
}

/// Print the archived label of job `source` again, exactly, as the new intent in `options`.
pub fn reprint(source: &str, options: &PrintOptions<'_>) -> Result<Printed> {
    let source = JobId::new(source)?;
    let archived = Journal::open_default()?.archived(&source)?;
    let preview = Preview::from_png(
        &archived.png,
        Some(&archived.entry.model),
        Some(&archived.entry.media),
    )?;
    send(&preview, &archived.png, options, Some(&source))
}

/// Read the status of the one connected printer (or the one with `serial`) under the lock.
pub fn status(serial: Option<&str>) -> Result<DeviceStatus> {
    let model = connected_model(serial)?;
    Journal::open_default()?.with_device(
        || Printer::open(model, serial),
        |printer| {
            let status = printer.status()?;
            Ok(DeviceStatus {
                model: model.id,
                serial: printer.serial().to_owned(),
                ready: status.ready(),
                status,
            })
        },
    )
}

/// The receipt for a job id.
pub fn job(job_id: &str) -> Result<Receipt> {
    let job_id = JobId::new(job_id)?;
    Journal::open_default()?.receipt(&job_id)?.ok_or_else(|| {
        Error::new(
            ErrorCode::JobNotFound,
            format!("No receipt for job {job_id}."),
        )
    })
}

/// Search history, newest first.
pub fn history(query: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
    Journal::open_default()?.history(query)
}

fn send(
    preview: &Preview,
    png: &[u8],
    options: &PrintOptions<'_>,
    reprint_of: Option<&JobId>,
) -> Result<Printed> {
    let job_id = JobId::new(options.job_id)?;
    let label = &preview.label;
    if options.dry_run {
        return Ok(Printed::DryRun {
            label: label.info(),
            job_id: job_id.to_string(),
            dry_run: true,
            printer_checked: false,
            reprint_of: reprint_of.map(ToString::to_string),
        });
    }
    let source = &preview.source;
    let archive = (!options.no_history).then_some(Archive {
        png,
        text: &source.text,
        qr: source.qr.as_deref(),
        svg: source.svg.as_deref(),
        fonts: &source.fonts,
    });
    let request = PrintRequest {
        job_id: &job_id,
        label,
        serial: options.serial,
        archive,
        reprint_of,
    };
    let receipt = Journal::open_default()?
        .print_once(request, || Printer::open(label.model(), options.serial))?;
    Ok(Printed::Receipt {
        archived: archive.is_some() && !receipt.no_op,
        receipt,
        label: label.info(),
    })
}

/// The model of the one connected supported printer (or the one with `serial`).
fn connected_model(serial: Option<&str>) -> Result<&'static Model> {
    let found: Vec<_> = discover()?
        .into_iter()
        .filter(|d| serial.is_none_or(|s| d.serial.as_deref() == Some(s)))
        .collect();
    match found.as_slice() {
        [one] => models::find(one.model),
        _ => Err(Error::new(
            ErrorCode::PrinterSelection,
            format!("Found {} matching printers; expected one.", found.len()),
        )),
    }
}
