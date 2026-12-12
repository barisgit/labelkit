//! The byte pipe to a printer.

use std::time::Duration;

use labelkit::Result;

/// A bidirectional byte pipe to one printer. USB today; TCP or Bluetooth implement the
/// same two calls.
pub trait Transport {
    /// Write all of `data` or fail; a partial write is an error and is never retried.
    fn write(&mut self, data: &[u8]) -> Result<()>;

    /// Read one reply into `buffer`. `Ok(None)` means nothing arrived within `timeout`;
    /// `Ok(Some(0))` is an empty transfer, which some printers send instead of waiting.
    fn read(&mut self, buffer: &mut [u8], timeout: Duration) -> Result<Option<usize>>;
}
