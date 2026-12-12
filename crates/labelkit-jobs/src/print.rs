//! The print-once sequence.

use labelkit::{Device, Error, ErrorCode, Label, Result};
use rusqlite::params;

use crate::history::{self, Archive};
use crate::journal::state;
use crate::{JobId, Journal, Receipt, receipt};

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
        let _lock = self.lock()?;
        let digest = request.label.digest();
        let connection = self.connect()?;
        if let Some(existing) = receipt::get(&connection, request.job_id)? {
            return existing.replay(&digest, request.serial);
        }
        let mut device = open()?;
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
        device.status()?.require_ready(request.label)?;
        reserve(self, &request, &digest, device.serial())?;
        let printed = device
            .print(request.label)
            .and_then(|()| receipt::complete(&connection, request.job_id));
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

fn reserve(
    journal: &Journal,
    request: &PrintRequest<'_>,
    digest: &str,
    serial: &str,
) -> Result<()> {
    let mut connection = journal.connect()?;
    let tx = connection.transaction().map_err(state)?;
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
    if let Some(archive) = &request.archive {
        history::insert(&tx, request.job_id, archive)?;
    }
    tx.commit().map_err(state)
}
