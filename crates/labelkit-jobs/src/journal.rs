//! The state directory: database, schema, and the printer lock.

use std::env;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

use labelkit::{Error, ErrorCode, Result};
use rusqlite::Connection;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS receipts (
    id TEXT PRIMARY KEY,
    digest TEXT NOT NULL,
    serial TEXT NOT NULL,
    model TEXT NOT NULL,
    media TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('uncertain', 'completed')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    completed_at TEXT,
    reprint_of TEXT
);
CREATE TABLE IF NOT EXISTS history (
    job_id TEXT PRIMARY KEY REFERENCES receipts (id),
    text TEXT NOT NULL,
    qr TEXT,
    fonts TEXT NOT NULL,
    svg TEXT,
    png BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS batch_pages (
    job_id TEXT NOT NULL REFERENCES receipts (id),
    page INTEGER NOT NULL,
    text TEXT NOT NULL,
    qr TEXT,
    fonts TEXT NOT NULL,
    svg TEXT,
    png BLOB NOT NULL,
    PRIMARY KEY (job_id, page)
);
CREATE TABLE IF NOT EXISTS active_chain (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    name TEXT NOT NULL,
    tail TEXT NOT NULL REFERENCES receipts (id)
);
-- Older CLI versions also reserve before transmitting, but do not know about chains.
CREATE TRIGGER IF NOT EXISTS guard_chain BEFORE INSERT ON receipts
WHEN EXISTS (SELECT 1 FROM active_chain WHERE tail <> NEW.id)
BEGIN SELECT RAISE(ABORT, 'Another job holds a label chain; finish it first.'); END;
PRAGMA user_version = 1;
";

/// Receipts, history, and the printer lock in one state directory.
#[derive(Debug)]
pub struct Journal {
    dir: PathBuf,
}

/// Exclusive use of the printer by this process; released on drop.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

impl Journal {
    /// Open the journal in the user's state directory, `$XDG_STATE_HOME/labelkit/`
    /// (`~/.local/state/labelkit/` when unset or empty).
    pub fn open_default() -> Result<Self> {
        Self::open(state_dir()?)
    }

    /// Open (creating if needed) the journal in `dir`.
    pub fn open(dir: PathBuf) -> Result<Self> {
        create_private_dir(&dir)?;
        let journal = Self { dir };
        journal.connect()?.execute_batch(SCHEMA).map_err(state)?;
        Ok(journal)
    }

    /// The state directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Take the printer lock without waiting; contention fails with `printer_locked`.
    pub fn lock(&self) -> Result<Lock> {
        let path = self.dir.join("printer.lock");
        let file = File::options()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| io(&path, &e))?;
        match file.try_lock() {
            Ok(()) => Ok(Lock { _file: file }),
            Err(TryLockError::WouldBlock) => Err(Error::new(
                ErrorCode::PrinterLocked,
                "Another labelkit process is using the printer.",
            )),
            Err(TryLockError::Error(e)) => Err(io(&path, &e)),
        }
    }

    pub(crate) fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(self.dir.join("labelkit.sqlite3")).map_err(state)?;
        // Reads (`job`, `history`) may overlap a print's commit; wait instead of failing.
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(state)?;
        connection
            .execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;")
            .map_err(state)?;
        Ok(connection)
    }
}

fn state_dir() -> Result<PathBuf> {
    let root = match env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => env::home_dir()
            .ok_or_else(|| Error::new(ErrorCode::InvalidXdgHome, "No home directory."))?
            .join(".local/state"),
    };
    if !root.is_absolute() {
        return Err(Error::new(
            ErrorCode::InvalidXdgHome,
            "XDG_STATE_HOME must be an absolute path.",
        ));
    }
    Ok(root.join("labelkit"))
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| io(dir, &e))
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).map_err(|e| io(dir, &e))
}

fn io(path: &Path, error: &std::io::Error) -> Error {
    Error::new(ErrorCode::Io, format!("{}: {error}", path.display()))
}

/// Map a database failure to `state_failed`.
#[expect(clippy::needless_pass_by_value, reason = "used as map_err(state)")]
pub(crate) fn state(error: rusqlite::Error) -> Error {
    Error::new(ErrorCode::State, format!("Job state database: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_fails_fast_when_held() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path().join("state")).unwrap();
        let held = journal.lock().unwrap();
        assert_eq!(journal.lock().unwrap_err().code, ErrorCode::PrinterLocked);
        drop(held);
        assert!(journal.lock().is_ok());
    }

    #[test]
    fn reopening_keeps_the_schema() {
        let dir = tempfile::tempdir().unwrap();
        Journal::open(dir.path().to_owned()).unwrap();
        Journal::open(dir.path().to_owned()).unwrap();
    }
}
