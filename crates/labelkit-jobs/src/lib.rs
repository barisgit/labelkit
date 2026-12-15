//! Print-once receipts, a reproducible print history, and the inter-process printer lock.
//!
//! [`Journal`] owns the state directory (`$XDG_STATE_HOME/labelkit/`). Its
//! [`Journal::print_once`] drives any [`labelkit::Device`] through the print-once rules:
//! a completed job id is never printed again, an uncertain one blocks until resolved, and
//! intent is committed before the first byte reaches the printer. This crate never
//! renders and never opens a device itself; callers pass a function that opens one.

mod chain;
mod history;
mod job_id;
mod journal;
mod print;
mod receipt;

pub use history::{Archive, Archived, HistoryEntry, HistoryQuery};
pub use job_id::JobId;
pub use journal::{Journal, Lock};
pub use print::PrintRequest;
pub use receipt::{Receipt, State};
