//! The print-once contract through a fake device.
#![expect(clippy::unwrap_used, reason = "test fixtures fail loudly")]

use std::cell::RefCell;
use std::rc::Rc;

use labelkit::{Device, Error, ErrorCode, Label, Model, PrintMode, Raster, Result, Status, models};
use labelkit_jobs::{Archive, HistoryQuery, JobId, Journal, PrintRequest, State};

#[derive(Default)]
struct Log {
    opened: u32,
    printed: u32,
    pages: Vec<String>,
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

    fn supports_mode(&self, _mode: PrintMode<'_>) -> bool {
        true
    }
    fn print_pages(&mut self, pages: &[&Label], mode: PrintMode<'_>) -> Result<()> {
        assert!(!matches!(mode, PrintMode::Single));
        self.log
            .borrow_mut()
            .pages
            .extend(pages.iter().map(|p| p.digest()));
        self.print(pages[0])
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

    fn open(&self, fail_print: bool) -> Fake {
        self.log.borrow_mut().opened += 1;
        Fake {
            media_width: 12,
            fail_print,
            log: Rc::clone(&self.log),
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

fn page<'a>(job_id: &'a JobId, label: &'a Label, text: &'a str) -> PrintRequest<'a> {
    PrintRequest {
        job_id,
        label,
        serial: Some("SERIAL1"),
        reprint_of: None,
        archive: Some(Archive {
            png: text.as_bytes(),
            text,
            qr: None,
            svg: None,
            fonts: &[],
        }),
    }
}

#[test]
fn batch_is_one_ordered_intent_and_all_pages_are_searchable() {
    let bench = Bench::new();
    let id = JobId::new("batch").unwrap();
    let (a, b) = (label("12", 60), label("12", 61));
    let pages = [page(&id, &a, "first"), page(&id, &b, "second")];
    let print = |requests: &[PrintRequest<'_>]| {
        bench
            .journal
            .print_pages(requests, PrintMode::Batch, || Ok(bench.open(false)))
    };
    let receipt = print(&pages).unwrap();
    assert_eq!(receipt.state, State::Completed);
    assert!(print(&pages).unwrap().no_op);
    assert_eq!(
        print(&[pages[1], pages[0]]).unwrap_err().code,
        ErrorCode::JobConflict
    );
    assert_eq!(
        bench.print("batch", &a, 12, false).unwrap_err().code,
        ErrorCode::JobConflict
    );
    assert_eq!(bench.log.borrow().opened, 1);
    assert_eq!(bench.log.borrow().pages, [a.digest(), b.digest()]);
    let archive = bench.journal.archived_pages(&id).unwrap();
    assert_eq!(archive.len(), 2);
    assert_eq!(archive[0].png, b"first");
    assert_eq!(archive[1].png, b"second");
    assert_eq!(
        bench.journal.archived(&id).unwrap_err().code,
        ErrorCode::InvalidSequence
    );
    let query = HistoryQuery {
        text: Some("second".into()),
        ..HistoryQuery::default()
    };
    assert_eq!(bench.journal.history(&query).unwrap()[0].job_id, "batch");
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

#[test]
fn legacy_readers_never_see_partial_batches_and_can_still_write_single_jobs() {
    let bench = Bench::new();
    let dir = bench.journal.dir();
    let id = JobId::new("batch").unwrap();
    let a = label("12", 60);
    let pages = [page(&id, &a, "first"), page(&id, &a, "last")];
    bench
        .journal
        .print_pages(&pages, PrintMode::Batch, || Ok(bench.open(false)))
        .unwrap();
    bench.print("single", &a, 12, false).unwrap();
    let legacy = rusqlite::Connection::open(dir.join("labelkit.sqlite3")).unwrap();
    let visible: String = legacy
        .query_row("SELECT group_concat(job_id) FROM history", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(visible, "single");
    legacy.execute_batch("PRAGMA user_version = 1;").unwrap();
    legacy
        .execute(
            "INSERT INTO receipts (id, digest, serial, model, media, state)
        VALUES ('legacy', ?1, 'SERIAL1', 'pt-p700', '12', 'completed')",
            [a.digest()],
        )
        .unwrap();
    legacy
        .execute(
            "INSERT INTO history (job_id, text, qr, fonts, svg, png)
        VALUES ('legacy', 'old', NULL, '[]', NULL, ?1)",
            [b"old-png"],
        )
        .unwrap();
    let current = Journal::open(dir.to_owned()).unwrap();
    let old = JobId::new("legacy").unwrap();
    assert_eq!(current.archived(&old).unwrap().png, b"old-png");
    assert!(
        current
            .print_once(page(&old, &a, "old"), || Ok(bench.open(false)))
            .unwrap()
            .no_op
    );
    assert_eq!(current.archived_pages(&id).unwrap().len(), 2);
    assert_eq!(current.history(&HistoryQuery::default()).unwrap().len(), 3);
}

#[test]
fn chain_owns_the_journal_until_its_final_real_page() {
    let bench = Bench::new();
    let a = label("12", 60);
    let run = |id, mode| {
        let job = JobId::new(id).unwrap();
        let journal = Journal::open(bench.journal.dir().to_owned()).unwrap();
        journal.print_pages(&[page(&job, &a, id)], mode, || Ok(bench.open(false)))
    };
    let chain = PrintMode::Chain("lot-1");
    let finish = PrintMode::Finish("lot-1");
    assert_eq!(
        run("end", finish).unwrap_err().code,
        ErrorCode::ChainConflict
    );
    run("start", chain).unwrap();
    let legacy = rusqlite::Connection::open(bench.journal.dir().join("labelkit.sqlite3")).unwrap();
    assert!(legacy.execute("INSERT INTO receipts (id,digest,serial,model,media,state) VALUES ('old','hash','SERIAL1','pt-p700','12','uncertain')",[]).is_err());
    assert!(run("start", chain).unwrap().no_op);
    assert_eq!(
        run("start", finish).unwrap_err().code,
        ErrorCode::JobConflict
    );
    assert_eq!(
        run("start", PrintMode::Chain("other")).unwrap_err().code,
        ErrorCode::JobConflict
    );
    run("middle", chain).unwrap();
    let conflict = bench.print("single", &a, 12, false).unwrap_err();
    assert_eq!(conflict.code, ErrorCode::ChainConflict);
    assert!(conflict.message.contains("lot-1") && conflict.message.contains("middle"));
    assert_eq!(
        run("end", PrintMode::Finish("other")).unwrap_err().code,
        ErrorCode::ChainConflict
    );
    assert_eq!(bench.log.borrow().opened, 2);
    run("end", finish).unwrap();
    assert!(run("end", finish).unwrap().no_op);
    assert_eq!(bench.log.borrow().pages.len(), 3);
    bench.print("single", &a, 12, false).unwrap();
}

#[test]
fn uncertain_finish_blocks_continuation_until_exact_manual_confirmation() {
    let bench = Bench::new();
    let a = label("12", 60);
    let chain = JobId::new("lot-1").unwrap();
    let start = JobId::new("start").unwrap();
    let end = JobId::new("end").unwrap();
    let next = JobId::new("next").unwrap();
    let run = |id, mode, fail| {
        bench
            .journal
            .print_pages(&[page(id, &a, "page")], mode, || Ok(bench.open(fail)))
    };
    let hold = PrintMode::Chain(chain.as_str());
    let finish = PrintMode::Finish(chain.as_str());
    run(&start, hold, false).unwrap();
    assert_eq!(
        run(&end, finish, true).unwrap_err().code,
        ErrorCode::CompletionUnknown
    );
    assert_eq!(
        run(&end, finish, false).unwrap_err().code,
        ErrorCode::JobUncertain
    );
    assert_eq!(
        run(&next, hold, false).unwrap_err().code,
        ErrorCode::ChainConflict
    );
    assert_eq!(
        run(&next, finish, false).unwrap_err().code,
        ErrorCode::ChainConflict
    );
    let journal = Journal::open(bench.journal.dir().to_owned()).unwrap();
    for (name, tail) in [(&chain, &start), (&next, &end)] {
        let error = journal.confirm_cut(name, tail).unwrap_err();
        assert_eq!(error.code, ErrorCode::ChainConflict);
        assert!(error.message.contains("lot-1") && error.message.contains("end"));
    }
    let lock = journal.lock().unwrap();
    assert_eq!(
        journal.confirm_cut(&chain, &end).unwrap_err().code,
        ErrorCode::PrinterLocked
    );
    drop(lock);
    journal.confirm_cut(&chain, &end).unwrap();
    assert_eq!(
        journal.receipt(&end).unwrap().unwrap().state,
        State::Uncertain
    );
    assert_eq!(
        run(&end, finish, false).unwrap_err().code,
        ErrorCode::JobUncertain
    );
    assert_eq!(bench.log.borrow().opened, 2);
    bench.print("single", &a, 12, false).unwrap();
}

#[test]
fn invalid_or_incompatible_pages_never_reach_the_printer() {
    let bench = Bench::new();
    let (a, b) = (label("12", 60), label("24", 60));
    let first = JobId::new("one").unwrap();
    let next = JobId::new("two").unwrap();
    let p = page(&first, &a, "one");
    let run = |requests: &[PrintRequest<'_>], mode| {
        bench
            .journal
            .print_pages(requests, mode, || Ok(bench.open(false)))
    };
    for other in [
        PrintRequest { archive: None, ..p },
        PrintRequest { job_id: &next, ..p },
        PrintRequest { serial: None, ..p },
        PrintRequest { label: &b, ..p },
        PrintRequest {
            reprint_of: Some(&next),
            ..p
        },
    ] {
        assert_eq!(
            run(&[p, other], PrintMode::Batch).unwrap_err().code,
            ErrorCode::InvalidSequence
        );
    }
    let chain = PrintMode::Chain("lot");
    assert_eq!(
        run(&[], PrintMode::Batch).unwrap_err().code,
        ErrorCode::InvalidSequence
    );
    assert_eq!(
        run(&[p], PrintMode::Batch).unwrap_err().code,
        ErrorCode::InvalidSequence
    );
    assert_eq!(
        run(&[p], PrintMode::Chain("bad id")).unwrap_err().code,
        ErrorCode::InvalidJobId
    );
    assert_eq!(
        run(&[PrintRequest { serial: None, ..p }], chain)
            .unwrap_err()
            .code,
        ErrorCode::InvalidSequence
    );
    assert_eq!(bench.log.borrow().opened, 0);
    run(&[p], chain).unwrap();
    let q = page(&next, &a, "two");
    for other in [
        PrintRequest {
            serial: Some("wrong"),
            ..q
        },
        PrintRequest { label: &b, ..q },
    ] {
        assert_eq!(
            run(&[other], chain).unwrap_err().code,
            ErrorCode::ChainConflict
        );
    }
    assert_eq!(
        run(&[q, q], PrintMode::Batch).unwrap_err().code,
        ErrorCode::ChainConflict
    );
    assert_eq!(bench.log.borrow().opened, 1);
}

#[test]
fn failed_batch_keeps_every_page_and_blocks_whole_or_partial_replays() {
    let bench = Bench::new();
    let id = JobId::new("batch").unwrap();
    let a = label("12", 60);
    let pages = [
        page(&id, &a, "first"),
        page(&id, &a, "second"),
        page(&id, &a, "third"),
    ];
    let run = |pages: &[PrintRequest<'_>]| {
        bench
            .journal
            .print_pages(pages, PrintMode::Batch, || Ok(bench.open(true)))
    };
    assert_eq!(run(&pages).unwrap_err().code, ErrorCode::CompletionUnknown);
    assert_eq!(run(&pages).unwrap_err().code, ErrorCode::JobUncertain);
    assert_eq!(run(&pages[..2]).unwrap_err().code, ErrorCode::JobConflict);
    assert_eq!(bench.log.borrow().opened, 1);
    let archive = bench.journal.archived_pages(&id).unwrap();
    assert_eq!(archive.len(), 3);
    assert!(archive.iter().all(|p| p.entry.state == State::Uncertain));
}

#[test]
fn archive_failure_rolls_back_both_reservation_and_chain_before_sending() {
    let bench = Bench::new();
    let db = rusqlite::Connection::open(bench.journal.dir().join("labelkit.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_archive BEFORE INSERT ON history
        BEGIN SELECT RAISE(ABORT, 'archive failed'); END;",
    )
    .unwrap();
    let id = JobId::new("start").unwrap();
    let a = label("12", 60);
    let result =
        bench
            .journal
            .print_pages(&[page(&id, &a, "first")], PrintMode::Chain("lot"), || {
                Ok(bench.open(false))
            });
    assert_eq!(result.unwrap_err().code, ErrorCode::State);
    assert_eq!(bench.log.borrow().printed, 0);
    assert!(bench.journal.receipt(&id).unwrap().is_none());
    db.execute_batch("DROP TRIGGER fail_archive;").unwrap();
    bench.print("single", &a, 12, false).unwrap();
}

#[test]
fn finish_cannot_be_recorded_as_completed_without_releasing_ownership() {
    let bench = Bench::new();
    let a = label("12", 60);
    let start = JobId::new("start").unwrap();
    let end = JobId::new("end").unwrap();
    let run = |id, mode| {
        bench
            .journal
            .print_pages(&[page(id, &a, "label")], mode, || Ok(bench.open(false)))
    };
    run(&start, PrintMode::Chain("lot")).unwrap();
    let db = rusqlite::Connection::open(bench.journal.dir().join("labelkit.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_cut BEFORE DELETE ON active_chain
        BEGIN SELECT RAISE(ABORT, 'cut failed'); END;",
    )
    .unwrap();
    assert_eq!(
        run(&end, PrintMode::Finish("lot")).unwrap_err().code,
        ErrorCode::CompletionUnknown
    );
    assert_eq!(
        bench.journal.receipt(&end).unwrap().unwrap().state,
        State::Uncertain
    );
    let conflict = bench.print("single", &a, 12, false).unwrap_err();
    assert_eq!(conflict.code, ErrorCode::ChainConflict);
    assert!(conflict.message.contains("lot") && conflict.message.contains("end"));
    assert_eq!(bench.log.borrow().printed, 2);
}

#[path = "print_once/preflight.rs"]
mod preflight;
