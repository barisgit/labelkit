use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use labelkit::{Raster, models};

use super::*;

/// Fake time: advances only when the runner sleeps or a read times out.
#[derive(Clone, Default)]
struct FakeClock(Arc<Mutex<Duration>>);

impl FakeClock {
    fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for FakeClock {
    fn elapsed(&self) -> Duration {
        *self.0.lock().unwrap()
    }

    fn sleep(&self, duration: Duration) {
        self.advance(duration);
    }
}

type Reply = Box<dyn FnMut(&[Vec<u8>], Duration) -> Option<Vec<u8>>>;

struct Fake {
    writes: Vec<Vec<u8>>,
    reply: Reply,
    clock: FakeClock,
}

impl Transport for Fake {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        self.writes.push(data.to_vec());
        Ok(())
    }

    fn read(&mut self, buffer: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        let now = self.clock.elapsed();
        match (self.reply)(&self.writes, now) {
            None => {
                self.clock.advance(timeout);
                Ok(None)
            }
            Some(frame) => {
                buffer[..frame.len()].copy_from_slice(&frame);
                Ok(Some(frame.len()))
            }
        }
    }
}

fn frame(kind: u8, width: u8, error: u8) -> Vec<u8> {
    let mut raw = vec![0; 32];
    raw[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
    raw[8] = error;
    raw[10] = width;
    raw[18] = kind;
    raw
}

fn printer(reply: Reply) -> (Printer<Fake>, FakeClock) {
    let clock = FakeClock::default();
    let fake = Fake {
        writes: Vec::new(),
        reply,
        clock: clock.clone(),
    };
    let model = models::find("pt-p700").unwrap();
    let printer = Printer::new(model, "S1".into(), fake).with_clock(clock.clone());
    (printer, clock)
}

fn label() -> Label {
    let model = models::find("pt-p700").unwrap();
    let mut raster = Raster::new(3, 128);
    raster.set(1, 64, true);
    Label::new(model, model.media("24").unwrap(), raster).unwrap()
}

#[test]
fn status_drains_a_stale_reply_before_requesting_a_fresh_one() {
    let mut queue = vec![Some(frame(0, 12, 0)), None, Some(frame(0, 24, 0))].into_iter();
    let (mut printer, _) = printer(Box::new(move |_, _| queue.next().flatten()));
    let status = printer.status().unwrap();
    assert_eq!(status.media, Some("24"));
    assert_eq!(printer.transport.writes, vec![b"\x1biS".to_vec()]);
}

#[test]
fn print_sends_exactly_the_driver_session_and_waits_for_completion() {
    let (mut printer, _) = printer(Box::new(|writes: &[Vec<u8>], _| {
        (writes.last().map(Vec::as_slice) == Some(b"\x1a")).then(|| frame(1, 24, 0))
    }));
    let label = label();
    printer.print(&label).unwrap();
    let sent: Vec<u8> = printer.transport.writes.concat();
    let expected = printer.model.driver().print_session(&label).wire();
    assert_eq!(sent, expected);
}

#[test]
fn each_batch_page_waits_for_completion_before_any_next_page_bytes() {
    let mut replies = [
        (b"\x0c", frame(6, 24, 0)),
        (b"\x0c", frame(1, 24, 0)),
        (b"\x0c", frame(6, 24, 0)),
        (b"\x1a", frame(6, 24, 0)),
        (b"\x1a", frame(1, 24, 0)),
    ]
    .into_iter();
    let read = Rc::new(Cell::new(0));
    let read_in_transport = Rc::clone(&read);
    let (mut printer, _) = printer(Box::new(move |writes, _| {
        let last = writes.last().unwrap().as_slice();
        if !matches!(last, b"\x0c" | b"\x1a") {
            return None;
        }
        let (expected, reply) = replies.next().unwrap();
        assert_eq!(last, expected);
        read_in_transport.set(read_in_transport.get() + 1);
        Some(reply)
    }));
    let page = label();
    printer
        .print_pages(&[&page, &page], PrintMode::Batch)
        .unwrap();
    assert_eq!(read.get(), 5);
}

#[test]
fn batch_stops_at_the_first_page_that_reports_an_error() {
    let (mut printer, _) = printer(Box::new(|writes, _| {
        (writes.last().map(Vec::as_slice) == Some(b"\x0c")).then(|| frame(2, 24, 0))
    }));
    let page = label();
    let error = printer
        .print_pages(&[&page, &page], PrintMode::Batch)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::PrinterError);
    assert_eq!(printer.transport.writes.last().unwrap(), b"\x0c");
    assert_eq!(
        printer
            .transport
            .writes
            .iter()
            .filter(|packet| packet.starts_with(b"G"))
            .count(),
        3
    );
}

#[test]
fn invalid_pages_are_rejected_before_usb_writes() {
    let (mut printer, _) = printer(Box::new(|_, _| unreachable!()));
    assert_eq!(
        printer.print_pages(&[], PrintMode::Batch).unwrap_err().code,
        ErrorCode::InvalidSequence
    );
    let cube = models::find("pt-p710bt").unwrap();
    let other = Label::new(cube, cube.media("24").unwrap(), label().raster().clone()).unwrap();
    assert_eq!(
        printer
            .print_pages(&[&other], PrintMode::Finish("chain"))
            .unwrap_err()
            .code,
        ErrorCode::ModelMismatch
    );
    assert_eq!(printer.transport.writes, [] as [Vec<u8>; 0]);
}

#[test]
fn a_stale_completion_cannot_hide_the_current_jobs_error() {
    let mut stale = vec![frame(1, 24, 0), Vec::new(), frame(1, 24, 0)].into_iter();
    let (mut printer, _) = printer(Box::new(move |writes: &[Vec<u8>], _| {
        if let Some(next) = stale.next() {
            return Some(next);
        }
        (writes.last().map(Vec::as_slice) == Some(b"\x1a")).then(|| frame(2, 24, 1))
    }));
    let error = printer.print(&label()).unwrap_err();
    assert_eq!(error.code, ErrorCode::PrinterError);
}

#[test]
fn empty_transfers_settle_after_a_quiet_second_without_busy_looping() {
    let delayed = Rc::new(Cell::new(false));
    let seen = Rc::clone(&delayed);
    let (mut printer, clock) = printer(Box::new(move |_, now| {
        if now >= Duration::from_millis(400) && !seen.get() {
            seen.set(true);
            return Some(frame(1, 24, 0));
        }
        Some(Vec::new())
    }));
    printer
        .drain(Duration::from_secs(1), Duration::from_secs(5))
        .unwrap();
    assert!(delayed.get());
    assert!(clock.elapsed() >= Duration::from_millis(1400));
    assert!(clock.elapsed() < Duration::from_secs(5));
}

#[test]
fn missing_completion_is_unknown_not_success() {
    let (mut printer, _) = printer(Box::new(|_, _| None));
    let error = printer.print(&label()).unwrap_err();
    assert_eq!(error.code, ErrorCode::CompletionUnknown);
}
