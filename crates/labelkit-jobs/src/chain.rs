//! The held label belongs to exactly one named chain in this journal. Its tail
//! receipt is the source of truth for both printer identity and uncertainty.

use labelkit::{Error, ErrorCode, PrintMode, Result};
use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use crate::journal::state;
use crate::{JobId, Journal, PrintRequest, State, receipt};

impl Journal {
    /// Acknowledge a manual feed and cut. Only the exact current tail can release
    /// ownership. This never changes the receipt, even if its outcome is uncertain.
    pub fn confirm_cut(&self, chain: &JobId, last_job: &JobId) -> Result<()> {
        let _lock = self.lock()?;
        release(&self.connect()?, chain.as_str(), last_job)
    }
}

pub(crate) fn release(connection: &Connection, name: &str, tail: &JobId) -> Result<()> {
    let changed = connection
        .execute(
            "DELETE FROM active_chain WHERE name = ?1 AND tail = ?2",
            params![name, tail.as_str()],
        )
        .map_err(state)?;
    if changed != 1 {
        return Err(active(connection)?.map_or_else(|| not_open(name), |chain| chain.conflict()));
    }
    Ok(())
}

struct Active {
    name: String,
    tail: String,
}

impl Active {
    fn conflict(&self) -> Error {
        Error::new(
            ErrorCode::ChainConflict,
            format!(
                "Chain {} holds the printer at job {}. Check its outcome, printer and tape before continuing.",
                self.name, self.tail
            ),
        )
    }
}

fn not_open(name: &str) -> Error {
    Error::new(
        ErrorCode::ChainConflict,
        format!("Chain {name} is not open."),
    )
}

fn active(connection: &Connection) -> Result<Option<Active>> {
    connection
        .query_row("SELECT name, tail FROM active_chain", [], |row| {
            Ok(Active {
                name: row.get(0)?,
                tail: row.get(1)?,
            })
        })
        .optional()
        .map_err(state)
}

pub(crate) fn check(
    connection: &Connection,
    mode: PrintMode<'_>,
    request: &PrintRequest<'_>,
) -> Result<()> {
    let Some(chain) = active(connection)? else {
        return match mode {
            PrintMode::Finish(name) => Err(not_open(name)),
            _ => Ok(()),
        };
    };
    if !matches!(mode, PrintMode::Chain(id) | PrintMode::Finish(id) if id == chain.name) {
        return Err(chain.conflict());
    }
    let tail =
        receipt::get(connection, &JobId::new(&chain.tail)?)?.ok_or_else(|| chain.conflict())?;
    if tail.state != State::Completed
        || request.serial != Some(tail.serial.as_str())
        || request.label.model().id != tail.model
        || request.label.media().id != tail.media
    {
        return Err(chain.conflict());
    }
    Ok(())
}

pub(crate) fn reserve(tx: &Transaction<'_>, mode: PrintMode<'_>, job: &JobId) -> Result<()> {
    if let PrintMode::Chain(name) | PrintMode::Finish(name) = mode {
        tx.execute(
            "INSERT INTO active_chain (slot, name, tail) VALUES (1, ?1, ?2)
             ON CONFLICT(slot) DO UPDATE SET tail = excluded.tail",
            params![name, job.as_str()],
        )
        .map_err(state)?;
    }
    Ok(())
}
