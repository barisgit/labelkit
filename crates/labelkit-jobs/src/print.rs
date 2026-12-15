//! The print-once sequence.

use std::fmt::Write as _;

use labelkit::{Device, Error, ErrorCode, Label, PrintMode, Result, validate_pages};
use rusqlite::{Connection, params};
use sha2::{Digest as _, Sha256};

use crate::history::{self, Archive};
use crate::journal::state;
use crate::{JobId, Journal, Receipt, chain, receipt};

/// One print intent.
#[derive(Clone, Copy, Debug)]
pub struct PrintRequest<'a> {
    /// Stable id for this intent; reuse it on retries.
    pub job_id: &'a JobId,
    /// The exact label to print.
    pub label: &'a Label,
    /// Required printer serial, if the caller selected one.
    pub serial: Option<&'a str>,
    /// What to keep in history; `None` disables history for this print.
    pub archive: Option<Archive<'a>>,
    /// The job this one reprints.
    pub reprint_of: Option<&'a JobId>,
}

impl Journal {
    /// Print `request.label` at most once per job id.
    ///
    /// Order: lock; replay an existing receipt (completed returns a no-op without opening
    /// the device, uncertain or conflicting fails); open the device; require it ready and
    /// loaded with the label's media; commit an uncertain receipt and the history entry;
    /// send; mark completed. Any failure after the commit is `completion_unknown` and the
    /// receipt stays uncertain.
    pub fn print_once<D: Device>(
        &self,
        request: PrintRequest<'_>,
        open: impl FnOnce() -> Result<D>,
    ) -> Result<Receipt> {
        self.print_pages(&[request], PrintMode::Single, open)
    }

    /// Print one intent: one label, an ordered batch, or one step in a named chain.
    /// A chain requires an explicit serial and retains exclusive ownership until
    /// a successful final page or a manual [`Self::confirm_cut`].
    pub fn print_pages<D: Device>(
        &self,
        requests: &[PrintRequest<'_>],
        mode: PrintMode<'_>,
        open: impl FnOnce() -> Result<D>,
    ) -> Result<Receipt> {
        let _lock = self.lock()?;
        let labels: Vec<_> = requests.iter().map(|r| r.label).collect();
        validate_pages(&labels, mode)?;
        let request = &requests[0];
        validate_intent(requests, mode)?;
        let digest = digest(&labels, mode);
        let mut connection = self.connect()?;
        if let Some(existing) = receipt::get(&connection, request.job_id)? {
            return existing.replay(&digest, request.serial);
        }
        chain::check(&connection, mode, request)?;
        let mut device = open()?;
        if request.serial.is_some_and(|s| s != device.serial()) {
            return Err(Error::new(
                ErrorCode::PrinterSelection,
                "Opened printer does not match the selected serial.",
            ));
        }
        if device.model() != request.label.model() {
            return Err(Error::new(
                ErrorCode::ModelMismatch,
                format!(
                    "The printer is a {}; the label is for {}.",
                    device.model().name,
                    request.label.model().name
                ),
            ));
        }
        if !device.supports_mode(mode) {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                "The selected printer does not support this print mode.",
            ));
        }
        device.status()?.require_ready(request.label)?;
        reserve(&mut connection, requests, mode, &digest, device.serial())?;
        let printed = match mode {
            PrintMode::Single => device.print(request.label),
            _ => device.print_pages(&labels, mode),
        }
        .and_then(|()| complete(&mut connection, mode, request.job_id));
        printed.map_err(|cause| {
            Error::new(
                ErrorCode::CompletionUnknown,
                format!(
                    "Could not confirm completion of job {}; it may have printed ({cause}).",
                    request.job_id
                ),
            )
        })
    }

    /// Run `f` on a freshly opened device while holding the printer lock.
    pub fn with_device<D: Device, T>(
        &self,
        open: impl FnOnce() -> Result<D>,
        f: impl FnOnce(&mut D) -> Result<T>,
    ) -> Result<T> {
        let _lock = self.lock()?;
        f(&mut open()?)
    }
}

fn validate_intent(requests: &[PrintRequest<'_>], mode: PrintMode<'_>) -> Result<()> {
    let first = &requests[0];
    if requests.iter().any(|r| {
        r.job_id != first.job_id
            || r.serial != first.serial
            || r.reprint_of != first.reprint_of
            || r.archive.is_some() != first.archive.is_some()
    }) {
        return Err(Error::new(
            ErrorCode::InvalidSequence,
            "All pages must share a job id, printer, reprint source and history setting.",
        ));
    }
    if let PrintMode::Chain(name) | PrintMode::Finish(name) = mode {
        JobId::new(name)?;
        if first.serial.is_none_or(|s| s.trim().is_empty()) {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                "A chain requires an explicit printer serial.",
            ));
        }
    }
    Ok(())
}

fn digest(labels: &[&Label], mode: PrintMode<'_>) -> String {
    let mut hash = Sha256::new();
    hash.update(b"labelkit/pages/1\n");
    match mode {
        PrintMode::Single => return labels[0].digest(),
        PrintMode::Batch => hash.update(b"batch\n"),
        PrintMode::Chain(id) => hash.update(format!("chain\n{id}\n")),
        PrintMode::Finish(id) => hash.update(format!("finish\n{id}\n")),
    }
    for label in labels {
        hash.update(label.digest());
    }
    hash.finalize().iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

fn complete(connection: &mut Connection, mode: PrintMode<'_>, job_id: &JobId) -> Result<Receipt> {
    let tx = connection.transaction().map_err(state)?;
    let receipt = receipt::complete(&tx, job_id)?;
    if let PrintMode::Finish(name) = mode {
        chain::release(&tx, name, job_id)?;
    }
    tx.commit().map_err(state)?;
    Ok(receipt)
}

fn reserve(
    connection: &mut Connection,
    requests: &[PrintRequest<'_>],
    mode: PrintMode<'_>,
    digest: &str,
    serial: &str,
) -> Result<()> {
    let request = &requests[0];
    let tx = connection.transaction().map_err(state)?;
    // Point the guard at this job before inserting its receipt. Both changes are
    // invisible until commit and the foreign key is checked at that point.
    if matches!(mode, PrintMode::Chain(_) | PrintMode::Finish(_)) {
        tx.execute_batch("PRAGMA defer_foreign_keys = ON;")
            .map_err(state)?;
        chain::reserve(&tx, mode, request.job_id)?;
    }
    tx.execute(
        "INSERT INTO receipts (id, digest, serial, model, media, state, reprint_of) \
         VALUES (?1, ?2, ?3, ?4, ?5, 'uncertain', ?6)",
        params![
            request.job_id.as_str(),
            digest,
            serial,
            request.label.model().id,
            request.label.media().id,
            request.reprint_of.map(JobId::as_str),
        ],
    )
    .map_err(state)?;
    for (page, r) in (0..).zip(requests) {
        if let Some(archive) = &r.archive {
            history::insert(
                &tx,
                request.job_id,
                (mode == PrintMode::Batch).then_some(page),
                archive,
            )?;
        }
    }
    tx.commit().map_err(state)
}
