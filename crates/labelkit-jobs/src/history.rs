//! The archive that can reproduce any printed label.

use labelkit::{Error, ErrorCode, Result};
use rusqlite::{Row, Transaction, params};
use serde::Serialize;

use crate::journal::state;
use crate::{JobId, Journal, State};

/// What a print keeps so it can be found and reproduced exactly.
#[derive(Clone, Copy, Debug)]
pub struct Archive<'a> {
    /// The exact PNG that was printed.
    pub png: &'a [u8],
    /// Searchable text of the label.
    pub text: &'a str,
    /// QR payload, when the label has one from the text shortcut.
    pub qr: Option<&'a str>,
    /// Source SVG, when the label was rendered from one.
    pub svg: Option<&'a str>,
    /// Font family names used to render it.
    pub fonts: &'a [String],
}

/// A history search. Dates are `YYYY-MM-DD`, inclusive, in UTC.
#[derive(Clone, Debug, Default)]
pub struct HistoryQuery {
    /// Case-insensitive substring of the text, QR payload, or job id.
    pub text: Option<String>,
    /// Earliest day.
    pub since: Option<String>,
    /// Latest day.
    pub until: Option<String>,
    /// Most entries to return, newest first; 0 means 20.
    pub limit: u32,
}

/// One archived print, without its image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    /// The print's job id.
    pub job_id: String,
    /// Searchable text.
    pub text: String,
    /// QR payload.
    pub qr: Option<String>,
    /// Font family names.
    pub fonts: Vec<String>,
    /// Model id.
    pub model: String,
    /// Media id.
    pub media: String,
    /// Label digest.
    pub digest: String,
    /// Outcome: completed or uncertain.
    pub state: State,
    /// UTC time the print was reserved.
    pub created_at: String,
    /// The job this one reprinted.
    pub reprint_of: Option<String>,
    /// Whether the source SVG is archived.
    pub has_svg: bool,
}

/// An archived print with everything needed to reproduce it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archived {
    /// The entry.
    pub entry: HistoryEntry,
    /// The exact PNG that was printed.
    pub png: Vec<u8>,
    /// The source SVG, when given.
    pub svg: Option<String>,
}

// A v1 reader must never mistake page zero for a complete standalone job.
const SELECT: &str = "WITH pages AS NOT MATERIALIZED (
    SELECT job_id, 0 AS page, text, qr, fonts, svg, png FROM history
    UNION ALL
    SELECT job_id, page, text, qr, fonts, svg, png FROM batch_pages
    ) SELECT r.id, h.text, h.qr, h.fonts, r.model, r.media, r.digest, r.state, \
     r.created_at, r.reprint_of, h.svg, h.png FROM pages h JOIN receipts r ON r.id = h.job_id";

impl Journal {
    /// Search history, newest first. Each job appears once, with its first matching page.
    pub fn history(&self, query: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
        let since = query.since.as_deref().map(day).transpose()?;
        let until = query.until.as_deref().map(day).transpose()?;
        let pattern = query
            .text
            .as_deref()
            .map(|t| format!("%{}%", escape_like(t)));
        let limit = if query.limit == 0 { 20 } else { query.limit };
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(&format!(
                "{SELECT} WHERE (h.job_id, h.page) IN (SELECT job_id, min(page) FROM pages \
                 WHERE ?1 IS NULL OR text LIKE ?1 ESCAPE '\\' OR qr LIKE ?1 ESCAPE '\\' \
                 OR job_id LIKE ?1 ESCAPE '\\' GROUP BY job_id) \
                 AND (?2 IS NULL OR r.created_at >= ?2) \
                 AND (?3 IS NULL OR r.created_at < date(?3, '+1 day')) \
                 ORDER BY r.created_at DESC, r.rowid DESC LIMIT ?4"
            ))
            .map_err(state)?;
        let rows = statement
            .query_map(params![pattern, since, until, limit], |row| {
                Ok(entry(row)?.0)
            })
            .map_err(state)?;
        rows.collect::<rusqlite::Result<_>>().map_err(state)
    }

    /// Return a single archived label. Never silently truncate a batch.
    pub fn archived(&self, job_id: &JobId) -> Result<Archived> {
        let mut pages = self.archived_pages(job_id)?;
        if pages.len() != 1 {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                format!("Job {job_id} is a batch; use archived_pages for all pages."),
            ));
        }
        Ok(pages.remove(0))
    }

    /// All archived pages for one print intent, in print order.
    pub fn archived_pages(&self, job_id: &JobId) -> Result<Vec<Archived>> {
        let connection = self.connect()?;
        let mut statement = connection
            .prepare(&format!("{SELECT} WHERE r.id = ?1 ORDER BY h.page"))
            .map_err(state)?;
        let pages = statement
            .query_map([job_id.as_str()], |row| {
                let (entry, svg) = entry(row)?;
                Ok(Archived {
                    entry,
                    png: row.get(11)?,
                    svg,
                })
            })
            .map_err(state)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(state)?;
        if pages.is_empty() {
            return Err(Error::new(
                ErrorCode::JobNotFound,
                format!("No history entry for job {job_id}."),
            ));
        }
        Ok(pages)
    }
}

pub(crate) fn insert(
    tx: &Transaction<'_>,
    job_id: &JobId,
    page: Option<i64>,
    archive: &Archive<'_>,
) -> Result<()> {
    let fonts = serde_json::to_string(archive.fonts)
        .map_err(|e| Error::new(ErrorCode::Internal, e.to_string()))?;
    let Archive {
        text, qr, svg, png, ..
    } = *archive;
    match page {
        Some(index) => tx.execute(
            "INSERT INTO batch_pages (job_id, page, text, qr, fonts, svg, png)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![job_id.as_str(), index, text, qr, fonts, svg, png],
        ),
        None => tx.execute(
            "INSERT INTO history (job_id, text, qr, fonts, svg, png) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![job_id.as_str(), text, qr, fonts, svg, png],
        ),
    }
    .map_err(state)?;
    Ok(())
}

fn entry(row: &Row<'_>) -> rusqlite::Result<(HistoryEntry, Option<String>)> {
    let fonts: String = row.get(3)?;
    let state: String = row.get(7)?;
    let svg: Option<String> = row.get(10)?;
    let entry = HistoryEntry {
        job_id: row.get(0)?,
        text: row.get(1)?,
        qr: row.get(2)?,
        fonts: serde_json::from_str(&fonts).unwrap_or_default(),
        model: row.get(4)?,
        media: row.get(5)?,
        digest: row.get(6)?,
        state: if state == "completed" {
            State::Completed
        } else {
            State::Uncertain
        },
        created_at: row.get(8)?,
        reprint_of: row.get(9)?,
        has_svg: svg.is_some(),
    };
    Ok((entry, svg))
}

fn day(value: &str) -> Result<String> {
    let bytes = value.as_bytes();
    let shape = bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
    let month = value.get(5..7).and_then(|m| m.parse::<u8>().ok());
    let day = value.get(8..10).and_then(|d| d.parse::<u8>().ok());
    if shape && matches!(month, Some(1..=12)) && matches!(day, Some(1..=31)) {
        Ok(value.to_owned())
    } else {
        Err(Error::new(
            ErrorCode::InvalidDate,
            format!("Invalid date {value:?}."),
        ))
    }
}

fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
