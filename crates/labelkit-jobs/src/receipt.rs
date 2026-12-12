//! Durable receipts: the print-once state machine.

use labelkit::{Error, ErrorCode, Result};
use rusqlite::{Connection, OptionalExtension as _, Row, params};
use serde::Serialize;

use crate::journal::state;
use crate::{JobId, Journal};

/// Where a job id stands. Only `Completed` lets a retry return without printing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Reserved before sending; it may or may not have printed. Blocks retries.
    Uncertain,
    /// The printer explicitly reported completion.
    Completed,
}

/// The durable record of one print intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    /// The intent's id.
    pub job_id: String,
    /// Where it stands.
    pub state: State,
    /// Digest of the label that was (or may have been) printed.
    pub digest: String,
    /// Serial of the printer it was sent to.
    pub serial: String,
    /// Model id.
    pub model: String,
    /// Media id.
    pub media: String,
    /// UTC time the intent was reserved.
    pub created_at: String,
    /// UTC time the printer reported completion.
    pub completed_at: Option<String>,
    /// The job this one reprinted.
    pub reprint_of: Option<String>,
    /// True when this call printed nothing because the id had already completed.
    pub no_op: bool,
}

const COLUMNS: &str =
    "id, state, digest, serial, model, media, created_at, completed_at, reprint_of";

impl Receipt {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let state: String = row.get(1)?;
        Ok(Self {
            job_id: row.get(0)?,
            state: if state == "completed" {
                State::Completed
            } else {
                State::Uncertain
            },
            digest: row.get(2)?,
            serial: row.get(3)?,
            model: row.get(4)?,
            media: row.get(5)?,
            created_at: row.get(6)?,
            completed_at: row.get(7)?,
            reprint_of: row.get(8)?,
            no_op: false,
        })
    }

    /// Decide whether a request for this id may proceed. `Ok(None)` never happens here:
    /// a completed matching receipt is returned as a no-op; everything else is an error.
    pub(crate) fn replay(mut self, digest: &str, serial: Option<&str>) -> Result<Self> {
        if self.digest != digest || serial.is_some_and(|s| s != self.serial) {
            return Err(Error::new(
                ErrorCode::JobConflict,
                format!(
                    "Job id {} already belongs to different content or another printer.",
                    self.job_id
                ),
            ));
        }
        if self.state != State::Completed {
            return Err(Error::new(
                ErrorCode::JobUncertain,
                format!(
                    "Job {} may already have printed; automatic retry is blocked.",
                    self.job_id
                ),
            ));
        }
        self.no_op = true;
        Ok(self)
    }
}

impl Journal {
    /// The receipt for a job id, if it was ever reserved.
    pub fn receipt(&self, job_id: &JobId) -> Result<Option<Receipt>> {
        get(&self.connect()?, job_id)
    }
}

pub(crate) fn get(connection: &Connection, job_id: &JobId) -> Result<Option<Receipt>> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM receipts WHERE id = ?1"),
            [job_id.as_str()],
            Receipt::from_row,
        )
        .optional()
        .map_err(state)
}

pub(crate) fn complete(connection: &Connection, job_id: &JobId) -> Result<Receipt> {
    connection
        .execute(
            "UPDATE receipts SET state = 'completed', \
             completed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![job_id.as_str()],
        )
        .map_err(state)?;
    get(connection, job_id)?
        .ok_or_else(|| Error::new(ErrorCode::State, format!("Receipt {job_id} vanished.")))
}
