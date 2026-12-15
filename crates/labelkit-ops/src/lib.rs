//! The one interface the CLI and both bindings use, so none of them holds composition
//! logic or reaches past it.
//!
//! Composition only: each function wires the user's journal (`$XDG_STATE_HOME/labelkit/`),
//! the selected printer, and previews together. The rules live in the crates below; this crate
//! re-exports the types callers need from them.

mod printer;
pub use labelkit;
use labelkit::{Error, ErrorCode, LabelInfo, PrintMode, Result, Status};
use labelkit_jobs::{Archive, JobId, Journal, PrintRequest};
pub use labelkit_jobs::{HistoryEntry, HistoryQuery, Receipt, State};
pub use labelkit_render::{
    Artwork, FontInfo, Fonts, Label, Preview, Source, Template, render_svg, text,
};
use labelkit_usb::Target;
pub use printer::{ManagedPrinter, PrintResult, Printer};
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
    /// A batch or a step of a chain, in physical print order.
    Sequence {
        /// `batch`, `chain` or `finish`.
        mode: &'static str,
        /// Logical owner of an open chain.
        #[serde(skip_serializing_if = "Option::is_none")]
        chain: Option<String>,
        /// Ordered page details.
        pages: Vec<LabelInfo>,
        /// Receipt or offline validation details.
        #[serde(flatten)]
        outcome: SequenceOutcome,
    },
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

/// A sequence has one receipt, never independent page retries.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum SequenceOutcome {
    /// No printer or journal touched.
    DryRun {
        /// Intent identifier.
        job_id: String,
        /// Always true.
        dry_run: bool,
        /// Always false.
        printer_checked: bool,
        /// Source if reprinting.
        reprint_of: Option<String>,
    },
    /// One receipt for all pages.
    Sent {
        /// Print-once result.
        #[serde(flatten)]
        receipt: Receipt,
        /// Whether a new archive was saved.
        archived: bool,
    },
}

/// Status of the connected printer.
#[derive(Clone, Debug, Serialize)]
pub struct DeviceStatus {
    /// Model id.
    pub model: &'static str,
    /// USB serial or Bluetooth selector.
    pub serial: String,
    /// Idle, error-free, and able to print.
    pub ready: bool,
    /// Decoded status.
    #[serde(flatten)]
    pub status: Status,
}

/// Return the exact archived PNG for a one-based page, without rendering or printing.
pub fn export_png(source: &str, page: usize) -> Result<Vec<u8>> {
    let source = JobId::new(source)?;
    let index = page
        .checked_sub(1)
        .ok_or_else(|| Error::new(ErrorCode::Usage, "Page numbers start at 1."))?;
    let pages = Journal::open_default()?.archived_pages(&source)?;
    let count = pages.len();
    pages.into_iter().nth(index).map(|a| a.png).ok_or_else(|| {
        Error::new(
            ErrorCode::InvalidSequence,
            format!("Page {page} is outside 1..={count} for job {source}."),
        )
    })
}

/// Print the archived label of job `source` again, exactly, as the new intent in `options`.
pub fn reprint(source: &str, options: &PrintOptions<'_>) -> Result<Printed> {
    ManagedPrinter::connect(options.serial)?
        .no_history(options.no_history)
        .dry_run(options.dry_run)
        .reprint(source, options.job_id)?
        .outcome
        .ok_or_else(|| Error::new(ErrorCode::Internal, "Missing managed print outcome."))
}

fn archived_labels(source: &JobId) -> Result<Vec<Label>> {
    let archived = Journal::open_default()?.archived_pages(source)?;
    if archived.iter().any(|a| a.entry.state != State::Completed) {
        return Err(Error::new(
            ErrorCode::JobUncertain,
            "Cannot reprint an uncertain source. Check the original physical outcome.",
        ));
    }
    archived
        .iter()
        .map(|a| Label::from_png(&a.png, Some(&a.entry.model), Some(&a.entry.media)))
        .collect()
}

/// Select batch or chain semantics without binding-specific defaults.
pub fn page_mode(chain: Option<&str>, finish: bool) -> Result<PrintMode<'_>> {
    match (chain, finish) {
        (None, false) => Ok(PrintMode::Batch),
        (Some(id), false) => Ok(PrintMode::Chain(id)),
        (Some(id), true) => Ok(PrintMode::Finish(id)),
        (None, true) => Err(Error::new(
            ErrorCode::InvalidSequence,
            "Finishing requires a chain name.",
        )),
    }
}

/// Release a reservation after a person confirms a manual feed and cut. Does not send bytes.
pub fn confirm_cut(chain_id: &str, last_job_id: &str) -> Result<()> {
    let chain = JobId::new(chain_id)?;
    let tail = JobId::new(last_job_id)?;
    Journal::open_default()?.confirm_cut(&chain, &tail)
}

/// Read the status of the one connected printer (or the one with `serial`) under the lock.
pub fn status(serial: Option<&str>) -> Result<DeviceStatus> {
    let target = Target::select(serial)?;
    Journal::open_default()?.with_device(|| target.open(), printer::read_status)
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
    pages: &[Label],
    mode: PrintMode<'_>,
    options: &PrintOptions<'_>,
    reprint_of: Option<&JobId>,
) -> Result<Printed> {
    let job_id = JobId::new(options.job_id)?;
    let labels: Vec<_> = pages.iter().map(|p| &p.preview().label).collect();
    labelkit::validate_pages(&labels, mode)?;
    let (name, chain) = match mode {
        PrintMode::Single => ("single", None),
        PrintMode::Batch => ("batch", None),
        PrintMode::Chain(id) => ("chain", Some(id)),
        PrintMode::Finish(id) => ("finish", Some(id)),
    };
    if let Some(id) = chain {
        JobId::new(id)?;
        if options.serial.is_none_or(|s| s.trim().is_empty()) {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                "A chain requires an explicit --serial.",
            ));
        }
    }
    let first = labels[0];
    if let Some(serial) = options.serial {
        Target::for_model(first.model(), Some(serial))?;
    }
    let outcome = if options.dry_run {
        if mode == PrintMode::Single {
            return Ok(Printed::DryRun {
                label: first.info(),
                job_id: job_id.to_string(),
                dry_run: true,
                printer_checked: false,
                reprint_of: reprint_of.map(ToString::to_string),
            });
        }
        SequenceOutcome::DryRun {
            job_id: job_id.to_string(),
            dry_run: true,
            printer_checked: false,
            reprint_of: reprint_of.map(ToString::to_string),
        }
    } else {
        let requests: Vec<_> = pages
            .iter()
            .map(|page| {
                let preview = page.preview();
                let source = &preview.source;
                PrintRequest {
                    job_id: &job_id,
                    label: &preview.label,
                    serial: options.serial,
                    archive: (!options.no_history).then(|| Archive {
                        png: page.png(),
                        text: &source.text,
                        qr: source.qr.as_deref(),
                        svg: source.svg.as_deref(),
                        fonts: &source.fonts,
                    }),
                    reprint_of,
                }
            })
            .collect();
        let receipt = Journal::open_default()?.print_pages(&requests, mode, || {
            Target::for_model(first.model(), options.serial)?.open()
        })?;
        let archived = !options.no_history && !receipt.no_op;
        if mode == PrintMode::Single {
            return Ok(Printed::Receipt {
                receipt,
                archived,
                label: first.info(),
            });
        }
        SequenceOutcome::Sent { receipt, archived }
    };
    Ok(Printed::Sequence {
        mode: name,
        chain: chain.map(str::to_owned),
        pages: labels.iter().map(|l| l.info()).collect(),
        outcome,
    })
}
