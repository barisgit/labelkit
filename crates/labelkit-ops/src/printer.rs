//! Application-owned printing and journal-managed printing share immutable labels.
use crate::{Artwork, DeviceStatus, Label, PrintOptions, Printed, Receipt, SequenceOutcome, State};
use labelkit::{Device, Error, ErrorCode, PrintMode, Result, models};
use labelkit_jobs::{JobId, Journal};
use labelkit_usb::Target;
use std::sync::{Arc, OnceLock};

/// The exact ordered pages and, for managed sends, the durable receipt.
#[derive(Clone, Debug)]
pub struct PrintResult {
    /// Original archived pages on an archived replay, otherwise validated input.
    pub labels: Vec<Label>,
    /// No receipt for stateless sends or offline validation.
    pub receipt: Option<Receipt>,
    /// Managed wire response for the CLI and legacy bindings.
    pub outcome: Option<Printed>,
}
impl PrintResult {
    /// One page, never a silently truncated batch.
    pub fn label(&self) -> Option<&Label> {
        match self.labels.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }
}

/// A lazy printer selector with **no** storage, locking or retry protection.
/// The application must coordinate all writers and reconcile uncertain outcomes.
#[derive(Clone, Debug)]
pub struct Printer {
    serial: Option<String>,
}

impl Printer {
    /// Remember a destination. Only live operations discover or open hardware.
    pub fn connect(serial: Option<&str>) -> Result<Self> {
        if let Some(s) = serial {
            if s.trim().is_empty() {
                return Err(Error::new(
                    ErrorCode::InvalidSequence,
                    "Printer serial cannot be blank.",
                ));
            }
            if s.starts_with("bt:") {
                Target::select(Some(s))?;
            }
        }
        Ok(Self {
            serial: serial.map(str::to_owned),
        })
    }
    /// Read printer geometry without opening any local storage.
    pub fn status(&self) -> Result<DeviceStatus> {
        let mut device = Target::select(self.serial.as_deref())?.open()?;
        read_status(&mut device)
    }
    /// Prepare an input using the loaded tape when it lacks geometry.
    pub fn render(&self, art: Artwork<'_>) -> Result<Label> {
        prepare(art, None, None, || geometry(&self.status()?))
    }
    /// Render as needed and send once. Never touches the journal or creates a PNG file.
    pub fn print<'a>(&self, art: impl Into<Artwork<'a>>) -> Result<PrintResult> {
        let mut device = Target::select(self.serial.as_deref())?.open()?;
        let page = prepare(art.into(), None, None, || {
            geometry(&read_status(&mut device)?)
        })?;
        direct(&[page], PrintMode::Single, self.serial.as_deref(), || {
            Ok(device)
        })
    }
    /// Send an ordered batch or a standalone label. Named chains require coordination.
    pub fn print_pages(&self, pages: &[Label], mode: PrintMode<'_>) -> Result<PrintResult> {
        direct(pages, mode, self.serial.as_deref(), || {
            Target::select(self.serial.as_deref())?.open()
        })
    }
}

pub(crate) fn read_status(device: &mut impl Device) -> Result<DeviceStatus> {
    let status = device.status()?;
    Ok(DeviceStatus {
        model: device.model().id,
        serial: device.serial().to_owned(),
        ready: status.ready(),
        status,
    })
}

fn direct<D: Device>(
    pages: &[Label],
    mode: PrintMode<'_>,
    serial: Option<&str>,
    open: impl FnOnce() -> Result<D>,
) -> Result<PrintResult> {
    if matches!(mode, PrintMode::Chain(_) | PrintMode::Finish(_)) {
        return Err(Error::new(
            ErrorCode::InvalidSequence,
            "Named chains require ManagedPrinter.",
        ));
    }
    let labels: Vec<_> = pages.iter().map(|p| &p.preview().label).collect();
    labelkit::validate_pages(&labels, mode)?;
    let mut device = open()?;
    labelkit::preflight(&mut device, labels[0], mode, serial)?;
    device.print_pages(&labels, mode).map_err(|e| {
        Error::new(
            ErrorCode::CompletionUnknown,
            format!("Could not confirm printing ({e}). Check the physical result before retrying."),
        )
    })?;
    Ok(PrintResult {
        labels: pages.to_vec(),
        receipt: None,
        outcome: None,
    })
}

fn geometry(status: &DeviceStatus) -> Result<(String, String)> {
    let tape = status
        .status
        .media
        .ok_or_else(|| Error::new(ErrorCode::MediaRequired, "Cannot determine loaded tape."))?;
    Ok((status.model.into(), tape.into()))
}

fn prepare(
    art: Artwork<'_>,
    model: Option<&str>,
    tape: Option<&str>,
    detect: impl FnOnce() -> Result<(String, String)>,
) -> Result<Label> {
    match &art {
        Artwork::Ready(label) => {
            let pixels = &label.preview().label;
            return art.render(
                models::find(model.unwrap_or(pixels.model().id))?,
                pixels.model().media(tape.unwrap_or(pixels.media().id))?,
            );
        }
        Artwork::Png(bytes) => {
            return Label::from_png_with(bytes, model, tape, || detect().map(Some));
        }
        _ => (),
    }
    let (id, stock) = detect()?;
    if model.is_some_and(|s| s != id) {
        return Err(Error::new(
            ErrorCode::ModelMismatch,
            "Requested model differs from destination.",
        ));
    }
    if tape.is_some_and(|s| s != stock) {
        return Err(Error::new(
            ErrorCode::WrongMedia,
            "Requested tape differs from destination.",
        ));
    }
    let model = models::find(&id)?;
    art.render(model, model.media(&stock)?)
}

/// Printer with a shared default SQLite journal, lock, receipt replay and optional history.
#[derive(Clone, Debug)]
pub struct ManagedPrinter {
    printer: Printer,
    detected: Arc<OnceLock<String>>,
    dry_run: bool,
    no_history: bool,
}

impl ManagedPrinter {
    /// Lazy selector: a completed replay never requires a live connection.
    pub fn connect(serial: Option<&str>) -> Result<Self> {
        Ok(Self {
            printer: Printer::connect(serial)?,
            detected: Arc::default(),
            dry_run: false,
            no_history: false,
        })
    }
    /// Validate sends without opening the printer or writing a journal.
    #[must_use]
    pub fn dry_run(mut self, value: bool) -> Self {
        self.dry_run = value;
        self
    }
    /// Skip archiving new artwork, not durable receipts.
    #[must_use]
    pub fn no_history(mut self, value: bool) -> Self {
        self.no_history = value;
        self
    }
    /// Read printer status under the journal lock.
    pub fn status(&self) -> Result<DeviceStatus> {
        crate::status(self.selector())
    }
    /// Render using current stock under the managed selector.
    pub fn render(&self, art: Artwork<'_>) -> Result<Label> {
        self.prepare(art, None, None, None)
    }
    /// For direct sends, use existing receipt geometry first; the journal still compares the full digest.
    pub fn render_for(
        &self,
        art: Artwork<'_>,
        job_id: &str,
        model: Option<&str>,
        tape: Option<&str>,
    ) -> Result<Label> {
        let id = JobId::new(job_id)?;
        self.prepare(art, Some(&id), model, tape)
    }
    fn prepare(
        &self,
        art: Artwork<'_>,
        id: Option<&JobId>,
        model: Option<&str>,
        tape: Option<&str>,
    ) -> Result<Label> {
        if self.dry_run
            && let Artwork::Png(bytes) = art
        {
            return Label::from_png(bytes, model, tape);
        }
        prepare(art, model, tape, || self.detect(id, model, tape))
    }
    fn selector(&self) -> Option<&str> {
        self.printer
            .serial
            .as_deref()
            .or_else(|| self.detected.get().map(String::as_str))
    }
    fn pin(&self, serial: &str) -> Result<()> {
        if self.printer.serial.is_none() && (serial.trim().is_empty() || serial.starts_with("bt:"))
        {
            return Err(Error::new(
                ErrorCode::PrinterSelection,
                "Cannot safely reopen this USB printer by serial. Render offline before printing.",
            ));
        }
        if self
            .printer
            .serial
            .as_deref()
            .unwrap_or_else(|| self.detected.get_or_init(|| serial.to_owned()))
            != serial
        {
            return Err(Error::new(
                ErrorCode::PrinterSelection,
                "Detected printer changed during preparation.",
            ));
        }
        Ok(())
    }
    fn detect(
        &self,
        id: Option<&JobId>,
        model: Option<&str>,
        tape: Option<&str>,
    ) -> Result<(String, String)> {
        if self.dry_run {
            let tape = tape.ok_or_else(|| {
                Error::new(ErrorCode::MediaRequired, "Offline rendering needs --tape.")
            })?;
            return Ok((
                model.unwrap_or(models::default_model().id).into(),
                tape.into(),
            ));
        }
        if let Some(id) = id
            && let Some(r) = Journal::open_default()?.receipt(id)?
        {
            if r.state != State::Completed {
                return Err(Error::new(
                    ErrorCode::JobUncertain,
                    format!("Job {id} may have printed."),
                ));
            }
            return Ok((r.model, r.media));
        }
        let status = self.status()?;
        self.pin(&status.serial)?;
        geometry(&status)
    }
    /// Send one prepared or directly rendered label at most once per intent.
    pub fn print<'a>(&self, art: impl Into<Artwork<'a>>, job_id: &str) -> Result<PrintResult> {
        let label = self.render_for(art.into(), job_id, None, None)?;
        self.print_pages(&[label], PrintMode::Single, job_id)
    }
    /// One durable intent for all prepared pages, or one named chain step.
    pub fn print_pages(
        &self,
        pages: &[Label],
        mode: PrintMode<'_>,
        job_id: &str,
    ) -> Result<PrintResult> {
        if matches!(mode, PrintMode::Chain(_) | PrintMode::Finish(_))
            && self.printer.serial.is_none()
        {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                "A chain requires an explicit serial.",
            ));
        }
        let outcome = crate::send(pages, mode, &self.options(job_id), None)?;
        managed_result(pages, outcome)
    }
    fn options<'a>(&'a self, job_id: &'a str) -> PrintOptions<'a> {
        PrintOptions {
            serial: self.selector(),
            job_id,
            dry_run: self.dry_run,
            no_history: self.no_history,
        }
    }
    /// Reprint completed archived pixels under a fresh intent.
    pub fn reprint(&self, source: &str, job_id: &str) -> Result<PrintResult> {
        let source = JobId::new(source)?;
        let pages = crate::archived_labels(&source)?;
        let mode = if pages.len() > 1 {
            PrintMode::Batch
        } else {
            PrintMode::Single
        };
        managed_result(
            &pages,
            crate::send(&pages, mode, &self.options(job_id), Some(&source))?,
        )
    }
    /// Search this journal's archived labels.
    pub fn history(&self, query: &crate::HistoryQuery) -> Result<Vec<crate::HistoryEntry>> {
        crate::history(query)
    }
    /// Look up a durable receipt.
    pub fn job(&self, id: &str) -> Result<Receipt> {
        crate::job(id)
    }
}

fn managed_result(pages: &[Label], outcome: Printed) -> Result<PrintResult> {
    let receipt = match &outcome {
        Printed::Receipt { receipt, .. }
        | Printed::Sequence {
            outcome: SequenceOutcome::Sent { receipt, .. },
            ..
        } => Some(receipt.clone()),
        _ => None,
    };
    let labels = if let Some(r) = receipt.as_ref().filter(|r| r.no_op) {
        match crate::archived_labels(&JobId::new(&r.job_id)?) {
            Err(e) if e.code == ErrorCode::JobNotFound => pages.to_vec(),
            Ok(saved)
                if !saved
                    .iter()
                    .map(|p| &p.preview().label)
                    .eq(pages.iter().map(|p| &p.preview().label)) =>
            {
                return Err(Error::new(
                    ErrorCode::State,
                    "Archived pages differ from the completed print. Do not retry.",
                ));
            }
            other => other?,
        }
    } else {
        pages.to_vec()
    };
    Ok(PrintResult {
        labels,
        receipt,
        outcome: Some(outcome),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use labelkit::{Model, Status};
    use std::cell::Cell;

    struct DeviceStub<'a> {
        calls: &'a Cell<u32>,
        fail: bool,
    }
    impl Device for DeviceStub<'_> {
        fn model(&self) -> &'static Model {
            models::default_model()
        }
        fn serial(&self) -> &'static str {
            "TEST"
        }
        fn status(&mut self) -> Result<Status> {
            let mut frame = [0; 32];
            frame[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
            frame[10] = 12;
            self.model().driver().decode_status(self.model(), &frame)
        }
        fn print(&mut self, _: &labelkit::Label) -> Result<()> {
            self.calls.set(self.calls.get() + 1);
            if self.fail {
                Err(Error::new(ErrorCode::Io, "lost completion"))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn detected_usb_identity_is_required_for_subsequent_opens() {
        let managed = ManagedPrinter::connect(None).unwrap();
        let clone = managed.clone();
        assert_eq!(
            managed.pin("").unwrap_err().code,
            ErrorCode::PrinterSelection
        );
        managed.pin("TEST").unwrap();
        assert_eq!(clone.options("id").serial, Some("TEST"));
        assert_eq!(
            clone.pin("REPLACEMENT").unwrap_err().code,
            ErrorCode::PrinterSelection
        );
        assert_eq!(managed.options("id").serial, Some("TEST"));
        assert_eq!(
            managed
                .print_pages(&[], PrintMode::Chain("busy"), "job")
                .unwrap_err()
                .code,
            ErrorCode::InvalidSequence
        );
    }

    #[test]
    fn direct_sends_once_and_never_issues_a_receipt() {
        let calls = Cell::new(0);
        let model = models::default_model();
        let pages = [Label::from(
            crate::text(
                model,
                model.media("12").unwrap(),
                "TEST",
                None,
                &crate::Fonts::bundled(),
            )
            .unwrap(),
        )];
        let send = |serial, fail| {
            direct(&pages, PrintMode::Single, Some(serial), || {
                Ok(DeviceStub {
                    calls: &calls,
                    fail,
                })
            })
        };
        assert_eq!(
            send("other", false).unwrap_err().code,
            ErrorCode::PrinterSelection
        );
        assert_eq!(calls.get(), 0);
        let out = send("TEST", false).unwrap();
        assert!(out.receipt.is_none() && out.outcome.is_none());
        assert_eq!(out.label().unwrap().preview(), pages[0].preview());
        assert_eq!(calls.get(), 1);
        assert_eq!(
            send("TEST", true).unwrap_err().code,
            ErrorCode::CompletionUnknown
        );
        assert_eq!(calls.get(), 2);
    }
}
