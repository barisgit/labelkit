//! Sans-IO protocol drivers: sessions to execute and status frames to decode.

pub mod brother;

use core::time::Duration;

use crate::{Error, ErrorCode, Label, Model, PrintMode, Result, Status, validate_pages};

/// A protocol family's encoder and decoder. Implementations do no I/O.
pub trait Driver: Send + Sync {
    /// Length of one status frame in bytes.
    fn frame_len(&self) -> usize;
    /// The session that requests one fresh status reply.
    fn status_session(&self, model: &Model) -> Session;
    /// The session that prints one label and awaits its completion.
    fn print_session(&self, label: &Label) -> Session;
    /// Whether this driver supports the mode on the given model.
    fn supports_mode(&self, _model: &Model, mode: PrintMode<'_>) -> bool {
        mode == PrintMode::Single
    }
    /// The session for an ordered print intent, awaiting completion of each page.
    fn print_pages_session(&self, labels: &[&Label], mode: PrintMode<'_>) -> Result<Session> {
        validate_pages(labels, mode)?;
        if mode == PrintMode::Single {
            return Ok(self.print_session(labels[0]));
        }
        Err(Error::new(
            ErrorCode::InvalidSequence,
            "This protocol does not support page sequences.",
        ))
    }
    /// Decode one status frame for `model`.
    fn decode_status(&self, model: &'static Model, frame: &[u8]) -> Result<Status>;
}

/// An ordered script a runner executes against a transport.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    /// Steps in order.
    pub steps: Vec<Step>,
}

/// One step of a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Write these bytes; a short write is an error, never retried.
    Send(Vec<u8>),
    /// Read and discard replies until none arrive for `quiet`, failing after `limit`.
    Drain {
        /// Required silence.
        quiet: Duration,
        /// Upper bound for the whole drain.
        limit: Duration,
    },
    /// Read frames until a status reply arrives, failing after `limit`.
    AwaitStatus {
        /// Upper bound.
        limit: Duration,
    },
    /// Read frames until the printer reports page completion; an error frame fails the print.
    AwaitCompletion {
        /// Require a subsequent receive-ready phase before sending another page.
        wait_ready: bool,
        /// Upper bound; exceeding it leaves the outcome unknown.
        limit: Duration,
    },
}

impl Session {
    /// Every byte the session sends, concatenated in order.
    pub fn wire(&self) -> Vec<u8> {
        self.steps
            .iter()
            .filter_map(|step| match step {
                Step::Send(bytes) => Some(bytes.as_slice()),
                _ => None,
            })
            .flatten()
            .copied()
            .collect()
    }
}
