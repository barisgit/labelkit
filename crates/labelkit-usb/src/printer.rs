//! A connected printer: model, driver, and transport, running driver sessions.

use std::thread;
use std::time::{Duration, Instant};

use labelkit::{
    Device, Error, ErrorCode, Label, Model, PrintMode, Result, Session, Status, StatusKind, Step,
};

use crate::Transport;

const READ_TIMEOUT: Duration = Duration::from_secs(1);
const EMPTY_READ_BACKOFF: Duration = Duration::from_millis(20);

/// A printer reachable through `T`.
pub struct Printer<T> {
    model: &'static Model,
    serial: String,
    transport: T,
    clock: Box<dyn Clock + Send>,
}

/// Time source for session deadlines; replaced in tests.
pub(crate) trait Clock {
    fn elapsed(&self) -> Duration;
    fn sleep(&self, duration: Duration);
}

struct SystemClock(Instant);

impl Clock for SystemClock {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

impl<T: Transport> Printer<T> {
    /// A printer of `model` with `serial`, reached through `transport`.
    pub fn new(model: &'static Model, serial: String, transport: T) -> Self {
        Self {
            model,
            serial,
            transport,
            clock: Box::new(SystemClock(Instant::now())),
        }
    }

    pub(crate) fn boxed(self) -> Printer<Box<dyn Transport>>
    where
        T: 'static,
    {
        Printer {
            model: self.model,
            serial: self.serial,
            transport: Box::new(self.transport),
            clock: self.clock,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: impl Clock + Send + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    /// Execute a driver session; returns the status an `AwaitStatus` step received.
    fn run(&mut self, session: &Session) -> Result<Option<Status>> {
        let mut status = None;
        for step in &session.steps {
            match *step {
                Step::Send(ref bytes) => self.transport.write(bytes)?,
                Step::Drain { quiet, limit } => self.drain(quiet, limit)?,
                Step::AwaitStatus { limit } => status = Some(self.await_status(limit)?),
                Step::AwaitCompletion { limit, wait_ready } => {
                    self.await_completion(limit, wait_ready)?;
                }
            }
        }
        Ok(status)
    }

    /// Discard replies until `quiet` passes without data. An empty transfer is not
    /// silence: some printers return them immediately instead of timing out.
    fn drain(&mut self, quiet: Duration, limit: Duration) -> Result<()> {
        let start = self.clock.elapsed();
        let mut quiet_since = start;
        while self.since(start) < limit {
            match self.next_frame()? {
                Frame::Timeout => return Ok(()),
                Frame::Status(_) => quiet_since = self.clock.elapsed(),
                Frame::Empty if self.since(quiet_since) >= quiet => return Ok(()),
                Frame::Empty => {}
            }
        }
        Err(Error::new(
            ErrorCode::UsbNotQuiet,
            format!(
                "Printer replies did not settle within {} s.",
                limit.as_secs()
            ),
        ))
    }

    fn await_status(&mut self, limit: Duration) -> Result<Status> {
        let start = self.clock.elapsed();
        while self.since(start) < limit {
            if let Frame::Status(status) = self.next_frame()?
                && status.kind == StatusKind::Reply
            {
                return Ok(status);
            }
        }
        Err(Error::new(
            ErrorCode::StatusTimeout,
            format!("No status reply within {} s.", limit.as_secs()),
        ))
    }

    fn await_completion(&mut self, limit: Duration, wait_ready: bool) -> Result<()> {
        let mut completed = false;
        let start = self.clock.elapsed();
        while self.since(start) < limit {
            let Frame::Status(status) = self.next_frame()? else {
                continue;
            };
            if status.error_bits != 0 || status.kind == StatusKind::ErrorOccurred {
                return Err(Error::new(
                    ErrorCode::PrinterError,
                    format!(
                        "Printer reported an error: {:04x} {:?}.",
                        status.error_bits, status.errors
                    ),
                ));
            }
            if status.kind == StatusKind::PrintingCompleted {
                completed = true;
            }
            if completed
                && (!wait_ready || (status.kind == StatusKind::PhaseChange && !status.printing))
            {
                return Ok(());
            }
        }
        Err(Error::new(
            ErrorCode::CompletionUnknown,
            "No print completion or required receive-ready transition received.",
        ))
    }

    fn since(&self, start: Duration) -> Duration {
        self.clock.elapsed().saturating_sub(start)
    }

    fn next_frame(&mut self) -> Result<Frame> {
        let driver = self.model.driver();
        let mut buffer = vec![0; driver.frame_len()];
        match self.transport.read(&mut buffer, READ_TIMEOUT)? {
            None => Ok(Frame::Timeout),
            Some(0) => {
                self.clock.sleep(EMPTY_READ_BACKOFF);
                Ok(Frame::Empty)
            }
            Some(n) => Ok(Frame::Status(
                driver.decode_status(self.model, &buffer[..n.min(buffer.len())])?,
            )),
        }
    }
}

enum Frame {
    Timeout,
    Empty,
    Status(Status),
}

impl<T: Transport> Device for Printer<T> {
    fn model(&self) -> &'static Model {
        self.model
    }

    fn serial(&self) -> &str {
        &self.serial
    }

    fn status(&mut self) -> Result<Status> {
        let session = self.model.driver().status_session(self.model);
        self.run(&session)?
            .ok_or_else(|| Error::new(ErrorCode::Internal, "Status session returned no status."))
    }

    fn print(&mut self, label: &Label) -> Result<()> {
        self.print_pages(&[label], PrintMode::Single)
    }

    fn supports_mode(&self, mode: PrintMode<'_>) -> bool {
        self.model.driver().supports_mode(self.model, mode)
    }

    fn print_pages(&mut self, labels: &[&Label], mode: PrintMode<'_>) -> Result<()> {
        if let Some(label) = labels.first()
            && label.model() != self.model
        {
            return Err(Error::new(
                ErrorCode::ModelMismatch,
                format!(
                    "These pages are for {}, not the connected {}.",
                    label.model().name,
                    self.model.name
                ),
            ));
        }
        let session = self.model.driver().print_pages_session(labels, mode)?;
        self.run(&session).map(drop)
    }
}

#[cfg(test)]
mod tests;
