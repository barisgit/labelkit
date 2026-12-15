//! Brother P-touch raster protocol, as used by the PT-P700.
//!
//! The PT-P700 sequence and timings follow the hardware-confirmed Python helper:
//! invalidate and initialize, select PackBits, switch to raster mode, drain stale replies,
//! set auto-cut, send one raster line per column, then print with feed and cut (`0x1a`).

use crate::models::PageSetup;
use core::time::Duration;

use crate::{
    Driver, Error, ErrorCode, Label, Model, PrintMode, Result, Session, Status, StatusKind, Step,
    validate_pages,
};

/// The P-touch raster driver.
#[derive(Clone, Copy, Debug, Default)]
pub struct PtouchRaster;

const FRAME_LEN: usize = 32;
const FRAME_HEADER: [u8; 4] = [0x80, 0x20, 0x42, 0x30];
const ESC: u8 = 0x1b;
const DRAIN: Step = Step::Drain {
    quiet: Duration::from_secs(1),
    limit: Duration::from_secs(5),
};

/// Error bits named in Brother's raster command reference (byte 8 low, byte 9 high).
/// Other bits are kept in `error_bits` and still make the printer not ready.
const ERROR_BITS: [(u16, &str); 7] = [
    (0x0001, "no_media"),
    (0x0004, "cutter_jam"),
    (0x0008, "weak_batteries"),
    (0x0040, "high_voltage_adapter"),
    (0x0100, "replace_media"),
    (0x1000, "cover_open"),
    (0x2000, "overheating"),
];

impl Driver for PtouchRaster {
    fn frame_len(&self) -> usize {
        FRAME_LEN
    }

    fn status_session(&self, _model: &Model) -> Session {
        Session {
            steps: vec![
                DRAIN,
                Step::Send(vec![ESC, b'i', b'S']),
                Step::AwaitStatus {
                    limit: Duration::from_secs(5),
                },
            ],
        }
    }

    fn print_session(&self, label: &Label) -> Session {
        print_job(&[label], PrintMode::Single)
    }

    fn supports_mode(&self, model: &Model, mode: PrintMode<'_>) -> bool {
        mode == PrintMode::Single || model.features.auto_cut
    }

    fn print_pages_session(&self, labels: &[&Label], mode: PrintMode<'_>) -> Result<Session> {
        validate_pages(labels, mode)?;
        if !self.supports_mode(labels[0].model(), mode) {
            return Err(Error::new(
                ErrorCode::InvalidSequence,
                "Page sequences require an automatic cutter.",
            ));
        }
        Ok(print_job(labels, mode))
    }

    fn decode_status(&self, model: &'static Model, frame: &[u8]) -> Result<Status> {
        if frame.len() != FRAME_LEN || frame[..4] != FRAME_HEADER {
            return Err(Error::new(
                ErrorCode::InvalidStatus,
                format!(
                    "Printer returned an invalid {}-byte status frame.",
                    frame.len()
                ),
            ));
        }
        if model.status_code.is_some_and(|code| code != frame[4]) {
            return Err(Error::new(
                ErrorCode::ModelMismatch,
                format!(
                    "Status model byte {:#04x} does not match {}.",
                    frame[4], model.name
                ),
            ));
        }
        let error_bits = u16::from_le_bytes([frame[8], frame[9]]);
        Ok(Status {
            kind: kind(frame[18]),
            printing: frame[19] != 0,
            errors: ERROR_BITS
                .iter()
                .filter(|(bit, _)| error_bits & bit != 0)
                .map(|&(_, name)| name)
                .collect(),
            error_bits,
            media_width: frame[10],
            media_type: media_type(frame[11]),
            media: model.media_by_status_width(frame[10]).map(|m| m.id),
            raw: frame.to_vec(),
        })
    }
}

/// One initialization and drain per intent; do not purge between batch pages.
fn print_job(labels: &[&Label], mode: PrintMode<'_>) -> Session {
    let features = labels[0].model().features;
    let mut initialize = vec![0; 100];
    initialize.extend_from_slice(&[ESC, b'@']);
    let mut steps = vec![Step::Send(initialize)];
    if features.packbits && features.page_setup == PageSetup::Legacy {
        steps.push(Step::Send(vec![b'M', 0x02]));
    }
    if features.raster_mode_switch {
        steps.push(Step::Send(vec![ESC, b'i', b'a', 0x01]));
    }
    // Mode-change replies and stale completions must not answer the first page.
    steps.push(DRAIN);
    for (index, label) in labels.iter().enumerate() {
        append_page(
            &mut steps,
            label,
            mode,
            index == 0,
            index + 1 == labels.len(),
        );
    }
    Session { steps }
}

fn append_page(steps: &mut Vec<Step>, label: &Label, mode: PrintMode<'_>, first: bool, last: bool) {
    let features = label.model().features;
    let raster = label.raster();
    let explicit = features.page_setup == PageSetup::Explicit;
    if explicit {
        // Brother §2: enable automatic status.
        steps.push(Step::Send(vec![ESC, b'i', b'!', 0]));
    }
    if explicit || mode == PrintMode::Batch {
        // Validate width and describe the raster count and first/continuation page.
        let mut info = vec![ESC, b'i', b'z', 0x84, 0, label.media().status_width, 0];
        info.extend_from_slice(&raster.width().to_le_bytes());
        info.extend_from_slice(&[u8::from(!first), 0]);
        steps.push(Step::Send(info));
    }
    // Auto-cut on every page, including chained jobs. Neither PT-P700 nor
    // PT-P710BT documents a separate cut interval command for its raster protocol.
    let cut = if features.auto_cut { 0x40 } else { 0 };
    steps.push(Step::Send(vec![ESC, b'i', b'M', cut]));
    if explicit || mode != PrintMode::Single {
        // Chaining suppresses the final feed/cut, not auto-cut at a page boundary.
        let no_chain = if matches!(mode, PrintMode::Chain(_)) {
            0
        } else {
            8
        };
        let no_cut = if features.auto_cut { 0 } else { 0x10 };
        steps.push(Step::Send(vec![ESC, b'i', b'K', no_chain | no_cut]));
    }
    if explicit {
        steps.push(Step::Send(vec![ESC, b'i', b'd', 14, 0]));
        if features.packbits {
            steps.push(Step::Send(vec![b'M', 2]));
        }
    }
    steps.extend(
        (0..raster.width()).map(|x| Step::Send(line(&raster.column(x), features.packbits))),
    );
    // FF continues this job; SUB ends it. The advanced mode decides whether
    // that final page is fed out or remains in the printer for the next job.
    steps.push(Step::Send(vec![if last { 0x1a } else { 0x0c }]));
    steps.push(Step::AwaitCompletion {
        wait_ready: !last,
        limit: Duration::from_secs(45),
    });
}

/// One raster line: a PackBits literal run behind `G`, or plain bytes behind `g`.
fn line(column: &[u8], packbits: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(column.len() + 4);
    if packbits {
        // A single literal run (header n - 1) is valid PackBits and is what the
        // hardware-confirmed helper sends; it keeps the wire order trivially auditable.
        push_len(&mut out, b'G', column.len() + 1);
        out.push(u8::try_from(column.len() - 1).unwrap_or(u8::MAX));
    } else {
        push_len(&mut out, b'g', column.len());
    }
    out.extend_from_slice(column);
    out
}

fn push_len(out: &mut Vec<u8>, command: u8, len: usize) {
    let len = u16::try_from(len).unwrap_or(u16::MAX);
    out.push(command);
    out.extend_from_slice(&len.to_le_bytes());
}

fn kind(code: u8) -> StatusKind {
    match code {
        0x00 => StatusKind::Reply,
        0x01 => StatusKind::PrintingCompleted,
        0x02 => StatusKind::ErrorOccurred,
        0x03 => StatusKind::ExitInterface,
        0x04 => StatusKind::TurnedOff,
        0x05 => StatusKind::Notification,
        0x06 => StatusKind::PhaseChange,
        _ => StatusKind::Other,
    }
}

fn media_type(code: u8) -> &'static str {
    match code {
        0x00 => "none",
        0x01 => "laminated",
        0x03 => "non_laminated",
        0x11 => "heat_shrink",
        0xff => "incompatible",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Raster, models};

    fn frame(kind: u8, width: u8, error: u8) -> Vec<u8> {
        let mut raw = vec![0; 32];
        raw[..4].copy_from_slice(&FRAME_HEADER);
        raw[8] = error;
        raw[10] = width;
        raw[18] = kind;
        raw
    }

    fn page(model_id: &str, width: u32) -> Label {
        let model = models::find(model_id).unwrap();
        let mut raster = Raster::new(width, 128);
        raster.set(width - 1, 0, true);
        Label::new(model, model.media("24").unwrap(), raster).unwrap()
    }

    #[test]
    fn explicit_batch_sets_up_each_page_and_only_feeds_at_the_end() {
        let first = page("pt-p710bt", 1);
        let second = page("pt-p710bt", 2);
        let session = PtouchRaster
            .print_pages_session(&[&first, &second], PrintMode::Batch)
            .unwrap();
        let mut init = vec![0; 100];
        init.extend_from_slice(b"\x1b@");
        let mut ink = b"G\x11\0\x0f\x80".to_vec();
        ink.extend([0; 15]);
        let mut blank = b"G\x11\0\x0f".to_vec();
        blank.extend([0; 16]);
        let send = |b: &[u8]| Step::Send(b.to_vec());
        let completed = Step::AwaitCompletion {
            wait_ready: false,
            limit: Duration::from_secs(45),
        };
        assert_eq!(
            session.steps,
            [
                Step::Send(init),
                send(b"\x1bia\x01"),
                DRAIN,
                send(b"\x1bi!\0"),
                send(b"\x1biz\x84\0\x18\0\x01\0\0\0\0\0"),
                send(b"\x1biM\x40"),
                send(b"\x1biK\x08"),
                send(b"\x1bid\x0e\0"),
                send(b"M\x02"),
                Step::Send(ink.clone()),
                send(b"\x0c"),
                Step::AwaitCompletion {
                    wait_ready: true,
                    limit: Duration::from_secs(45)
                },
                send(b"\x1bi!\0"),
                send(b"\x1biz\x84\0\x18\0\x02\0\0\0\x01\0"),
                send(b"\x1biM\x40"),
                send(b"\x1biK\x08"),
                send(b"\x1bid\x0e\0"),
                send(b"M\x02"),
                Step::Send(blank),
                Step::Send(ink),
                send(b"\x1a"),
                completed,
            ]
        );
    }

    #[test]
    fn legacy_batch_enables_auto_cut_for_each_label_without_changing_legacy_setup() {
        let page = page("pt-p700", 1);
        let session = PtouchRaster
            .print_pages_session(&[&page, &page], PrintMode::Batch)
            .unwrap();
        let controls: Vec<_> = session
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Send(bytes) if !matches!(bytes[0], 0 | b'G') => Some(bytes.as_slice()),
                _ => None,
            })
            .collect();
        assert_eq!(
            controls,
            [
                b"M\x02".as_slice(),
                b"\x1bia\x01",
                b"\x1biz\x84\0\x18\0\x01\0\0\0\0\0",
                b"\x1biM\x40",
                b"\x1biK\x08",
                b"\x0c",
                b"\x1biz\x84\0\x18\0\x01\0\0\0\x01\0",
                b"\x1biM\x40",
                b"\x1biK\x08",
                b"\x1a",
            ]
        );
    }

    #[test]
    fn a_chain_page_changes_only_the_no_chain_bit_on_explicit_models() {
        let last = page("pt-p710bt", 1);
        let finish = PtouchRaster
            .print_pages_session(&[&last], PrintMode::Finish("chain"))
            .unwrap();
        assert_eq!(finish, PtouchRaster.print_session(&last));
        let mut expected = finish;
        let k = expected
            .steps
            .iter_mut()
            .find(|step| **step == Step::Send(b"\x1biK\x08".to_vec()))
            .unwrap();
        *k = Step::Send(b"\x1biK\0".to_vec());
        assert_eq!(
            PtouchRaster
                .print_pages_session(&[&last], PrintMode::Chain("chain"))
                .unwrap(),
            expected
        );
    }

    #[test]
    fn legacy_finish_restores_the_final_feed_without_disabling_auto_cut() {
        let last = page("pt-p700", 1);
        for (mode, advanced) in [
            (PrintMode::Chain("chain"), 0),
            (PrintMode::Finish("chain"), 8),
        ] {
            let session = PtouchRaster.print_pages_session(&[&last], mode).unwrap();
            assert!(session.steps.windows(2).any(|pair| {
                pair == [
                    Step::Send(b"\x1biM\x40".to_vec()),
                    Step::Send(vec![ESC, b'i', b'K', advanced]),
                ]
            }));
            assert!(matches!(
                &session.steps[session.steps.len() - 2..],
                [Step::Send(bytes), Step::AwaitCompletion { .. }] if bytes == b"\x1a"
            ));
        }
    }

    #[test]
    fn asymmetric_raster_matches_ptouch_print_wire_order() {
        // Image top is byte 0 bit 7; bottom is byte 15 bit 0. Both axes matter.
        let model = models::find("pt-p700").unwrap();
        let mut raster = Raster::new(2, 128);
        for row in [0, 1, 2, 3, 40] {
            raster.set(0, row, true);
        }
        for row in [100, 127] {
            raster.set(1, row, true);
        }
        let label = Label::new(model, model.media("24").unwrap(), raster).unwrap();
        let session = PtouchRaster.print_session(&label);
        let lines: Vec<_> = session
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Send(bytes) if bytes[0] == b'G' => Some(bytes.clone()),
                _ => None,
            })
            .collect();
        let mut first = b"G\x11\x00\x0f\xf0".to_vec();
        first.extend([0; 4]);
        first.push(0x80);
        first.extend([0; 10]);
        let mut second = b"G\x11\x00\x0f".to_vec();
        second.extend([0; 12]);
        second.extend([0x08, 0, 0, 1]);
        assert_eq!(lines, vec![first, second]);
    }

    #[test]
    fn cube_status_and_page_match_the_device_and_brother_reference() {
        let model = models::find("pt-p710bt").unwrap();
        let mut raw = [
            0x80, 0x20, 0x42, 0x30, 0x76, 0x30, 0, 0, 0, 0, 24, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 1, 8, 0, 0, 0, 0, 0, 0,
        ];
        let status = PtouchRaster.decode_status(model, &raw).unwrap();
        assert!(status.ready());
        assert_eq!(status.media, Some("24"));
        raw[4] = 0;
        assert_eq!(
            PtouchRaster.decode_status(model, &raw).unwrap_err().code,
            ErrorCode::ModelMismatch
        );
        let mut raster = Raster::new(682, 128);
        raster.set(0, 0, true);
        let label = Label::new(model, model.media("24").unwrap(), raster).unwrap();
        let session = PtouchRaster.print_session(&label);
        for command in [b"\x1biM\x40", b"\x1biK\x08"] {
            assert!(session.steps.contains(&Step::Send(command.to_vec())));
        }
        assert!(session.steps.iter().any(
            |s| matches!(s, Step::Send(bytes) if bytes==b"\x1biz\x84\0\x18\0\xaa\x02\0\0\0\0")
        ));
        assert_eq!(
            model.media("12").unwrap().band,
            crate::Band {
                top: 29,
                height: 70
            }
        );
    }

    #[test]
    fn decodes_media_errors_and_readiness() {
        let model = models::find("pt-p700").unwrap();
        let status = PtouchRaster.decode_status(model, &frame(0, 24, 0)).unwrap();
        assert_eq!(status.kind, StatusKind::Reply);
        assert_eq!(status.media, Some("24"));
        assert!(status.ready());
        let status = PtouchRaster.decode_status(model, &frame(2, 12, 1)).unwrap();
        assert_eq!(status.kind, StatusKind::ErrorOccurred);
        assert_eq!(status.errors, vec!["no_media"]);
        assert!(!status.ready());
        let error = PtouchRaster.decode_status(model, &[]).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidStatus);
    }
}
