//! The print-once contract through a fake device.
#![expect(clippy::unwrap_used, reason = "test fixtures fail loudly")]

use std::cell::RefCell;
use std::rc::Rc;

use labelkit::{Device, Error, ErrorCode, Label, Model, Raster, Result, Status, models};
use labelkit_jobs::{Archive, HistoryQuery, JobId, Journal, PrintRequest, State};

#[derive(Default)]
struct Log {
    opened: u32,
    printed: u32,
}

struct Fake {
    media_width: u8,
    fail_print: bool,
    log: Rc<RefCell<Log>>,
}

impl Device for Fake {
    fn model(&self) -> &'static Model {
        models::find("pt-p700").unwrap()
    }

    fn serial(&self) -> &'static str {
        "SERIAL1"
    }

    fn status(&mut self) -> Result<Status> {
        let mut frame = vec![0; 32];
        frame[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
        frame[10] = self.media_width;
        let model = self.model();
        model.driver().decode_status(model, &frame)
    }

    fn print(&mut self, _label: &Label) -> Result<()> {
        self.log.borrow_mut().printed += 1;
        if self.fail_print {
            Err(Error::new(ErrorCode::ShortWrite, "unplugged"))
        } else {
            Ok(())
        }
    }
}

struct Bench {
    _dir: tempfile::TempDir,
    journal: Journal,
    log: Rc<RefCell<Log>>,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path().join("state")).unwrap();
        Self {
            _dir: dir,
            journal,
            log: Rc::default(),
        }
    }

    fn print(
        &self,
        id: &str,
        label: &Label,
        media_width: u8,
        fail_print: bool,
    ) -> Result<labelkit_jobs::Receipt> {
        let job_id = JobId::new(id).unwrap();
        let fonts = vec!["Roboto Mono".to_owned()];
        let request = PrintRequest {
            job_id: &job_id,
            label,
            serial: None,
            archive: Some(Archive {
                png: b"png-bytes",
                text: "Citric Acid",
                qr: None,
                svg: None,
                fonts: &fonts,
            }),
            reprint_of: None,
        };
        self.journal.print_once(request, || {
            self.log.borrow_mut().opened += 1;
            Ok(Fake {
                media_width,
                fail_print,
                log: Rc::clone(&self.log),
            })
        })
    }
}

fn label(media: &str, row: u32) -> Label {
    let model = models::find("pt-p700").unwrap();
    let mut raster = Raster::new(8, 128);
    raster.set(3, row, true);
    Label::new(model, model.media(media).unwrap(), raster).unwrap()
}

#[test]
fn completed_job_ids_never_print_again_and_never_open_the_device() {
    let bench = Bench::new();
    let label = label("12", 60);
    let first = bench.print("citric-1", &label, 12, false).unwrap();
    assert_eq!(first.state, State::Completed);
    assert!(!first.no_op);
    let again = bench.print("citric-1", &label, 12, false).unwrap();
    assert!(again.no_op);
    let log = bench.log.borrow();
    assert_eq!((log.opened, log.printed), (1, 1));
}

#[test]
fn uncertain_outcomes_block_retries() {
    let bench = Bench::new();
    let label = label("12", 60);
    let error = bench.print("lost", &label, 12, true).unwrap_err();
    assert_eq!(error.code, ErrorCode::CompletionUnknown);
    let receipt = bench
        .journal
        .receipt(&JobId::new("lost").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(receipt.state, State::Uncertain);
    let retry = bench.print("lost", &label, 12, false).unwrap_err();
    assert_eq!(retry.code, ErrorCode::JobUncertain);
    assert_eq!(bench.log.borrow().printed, 1);
}

#[test]
fn conflicting_content_and_wrong_media_are_refused_before_sending() {
    let bench = Bench::new();
    bench.print("one", &label("12", 60), 12, false).unwrap();
    let conflict = bench.print("one", &label("12", 61), 12, false).unwrap_err();
    assert_eq!(conflict.code, ErrorCode::JobConflict);
    let wrong = bench.print("two", &label("12", 60), 24, false).unwrap_err();
    assert_eq!(wrong.code, ErrorCode::WrongMedia);
    assert!(
        bench
            .journal
            .receipt(&JobId::new("two").unwrap())
            .unwrap()
            .is_none()
    );
    assert_eq!(bench.log.borrow().printed, 1);
}

#[test]
fn history_finds_and_reproduces_prints() {
    let bench = Bench::new();
    bench
        .print("citric-1", &label("12", 60), 12, false)
        .unwrap();
    let query = |text: &str| HistoryQuery {
        text: Some(text.to_owned()),
        ..HistoryQuery::default()
    };
    let found = bench.journal.history(&query("citric")).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].fonts, vec!["Roboto Mono"]);
    assert_eq!(bench.journal.history(&query("xanthan")).unwrap(), vec![]);
    let today = found[0].created_at[..10].to_owned();
    let dated = HistoryQuery {
        since: Some(today.clone()),
        until: Some(today),
        ..HistoryQuery::default()
    };
    assert_eq!(bench.journal.history(&dated).unwrap().len(), 1);
    let bad = HistoryQuery {
        since: Some("2026-13-01".into()),
        ..HistoryQuery::default()
    };
    assert_eq!(
        bench.journal.history(&bad).unwrap_err().code,
        ErrorCode::InvalidDate
    );
    let archived = bench
        .journal
        .archived(&JobId::new("citric-1").unwrap())
        .unwrap();
    assert_eq!(archived.png, b"png-bytes");
    let missing = bench
        .journal
        .archived(&JobId::new("nope").unwrap())
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::JobNotFound);
}

#[test]
fn a_held_lock_refuses_to_print() {
    let bench = Bench::new();
    let _held = bench.journal.lock().unwrap();
    let error = bench
        .print("busy", &label("12", 60), 12, false)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::PrinterLocked);
    assert_eq!(bench.log.borrow().opened, 0);
}
