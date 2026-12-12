//! Parsed printer state, shared by every protocol family.

use serde::{Serialize, Serializer};

use crate::{Error, ErrorCode, Label, Result};

/// What a status frame reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    /// Reply to a status request.
    Reply,
    /// The printer finished a page.
    PrintingCompleted,
    /// The printer reports an error.
    ErrorOccurred,
    /// The printer left the interface mode.
    ExitInterface,
    /// The printer is turning off.
    TurnedOff,
    /// A notification such as a cover change.
    Notification,
    /// The printer changed phase (receiving, printing).
    PhaseChange,
    /// A status type this driver does not name.
    Other,
}

/// A decoded status frame. Unknown error bits are kept, never dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    /// Why the frame was sent.
    pub kind: StatusKind,
    /// The printer is printing rather than idle and receiving.
    pub printing: bool,
    /// Names of the documented error bits that are set.
    pub errors: Vec<&'static str>,
    /// Raw error bits; nonzero means not ready even when no name is known.
    pub error_bits: u16,
    /// Media width code the printer reports.
    pub media_width: u8,
    /// Media type the printer reports, when the driver names it.
    pub media_type: &'static str,
    /// Id of the loaded medium, when it matches one the model supports.
    pub media: Option<&'static str>,
    /// The raw frame.
    #[serde(serialize_with = "hex")]
    pub raw: Vec<u8>,
}

impl Status {
    /// Idle and free of every error bit, including unnamed ones.
    pub fn ready(&self) -> bool {
        self.error_bits == 0 && !self.printing
    }

    /// Require a ready printer loaded with the label's medium.
    pub fn require_ready(&self, label: &Label) -> Result<()> {
        if !self.ready() {
            let detail = if self.errors.is_empty() {
                String::new()
            } else {
                format!(" ({})", self.errors.join(", "))
            };
            return Err(Error::new(
                ErrorCode::NotReady,
                format!("Printer is busy or reports errors{detail}."),
            ));
        }
        if self.media != Some(label.media().id) {
            let loaded = self.media.map_or_else(
                || format!("media width code {}", self.media_width),
                |id| format!("media {id}"),
            );
            return Err(Error::new(
                ErrorCode::WrongMedia,
                format!("Loaded {loaded}; the label is for {}.", label.media().name),
            ));
        }
        Ok(())
    }
}

fn hex<S: Serializer>(raw: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    use std::fmt::Write as _;
    let text = raw.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    });
    serializer.serialize_str(&text)
}
