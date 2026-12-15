//! Brother P-touch raster protocol, as used by the PT-P700.
//!
//! The PT-P700 sequence and timings follow the hardware-confirmed Python helper:
//! invalidate and initialize, select PackBits, switch to raster mode, drain stale replies,
//! set auto-cut, send one raster line per column, then print with feed and cut (`0x1a`).

use crate::models::PageSetup;
use core::time::Duration;

use crate::{Driver, Error, ErrorCode, Label, Model, Result, Session, Status, StatusKind, Step};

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
        let features = label.model().features;
        let mut initialize = vec![0; 100];
        initialize.extend_from_slice(&[ESC, b'@']);
        let mut steps = vec![Step::Send(initialize)];
        if features.packbits && features.page_setup == PageSetup::Legacy {
            steps.push(Step::Send(vec![b'M', 0x02]));
        }
        if features.raster_mode_switch {
            steps.push(Step::Send(vec![ESC, b'i', b'a', 0x01]));
        }
        // Mode-change replies and stale completions must not answer this page.
        steps.push(DRAIN);
        let raster = label.raster();
        if features.page_setup == PageSetup::Explicit {
            // Brother §2: enable automatic status; validate tape width and give raster count.
            steps.push(Step::Send(vec![ESC, b'i', b'!', 0]));
            let mut info = vec![ESC, b'i', b'z', 0x84, 0, label.media().status_width, 0];
            info.extend_from_slice(&raster.width().to_le_bytes());
            info.extend_from_slice(&[0, 0]);
            steps.push(Step::Send(info));
        }
        // Bit 6 is auto-cut; bit 7 (mirror) stays clear.
        let cut = if features.auto_cut { 0x40 } else { 0 };
        steps.push(Step::Send(vec![ESC, b'i', b'M', cut]));
        if features.page_setup == PageSetup::Explicit {
            // Last page (no chaining), 2 mm margins at 180 dpi, then compression.
            let advanced = if features.auto_cut { 8 } else { 0x18 }; // bit 4: no cutting
            steps.push(Step::Send(vec![ESC, b'i', b'K', advanced]));
            steps.push(Step::Send(vec![ESC, b'i', b'd', 14, 0]));
            if features.packbits {
                steps.push(Step::Send(vec![b'M', 2]));
            }
        }
        steps.extend(
            (0..raster.width()).map(|x| Step::Send(line(&raster.column(x), features.packbits))),
        );
        steps.push(Step::Send(vec![0x1a]));
        steps.push(Step::AwaitCompletion {
            limit: Duration::from_secs(45),
        });
        Session { steps }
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
