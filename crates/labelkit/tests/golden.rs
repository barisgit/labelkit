#![expect(clippy::unwrap_used, reason = "test fixtures fail loudly")]

//! Protocol bytes against golden sessions captured from the Python PT-P700 helper.
//!
//! Regenerate with `just golden HELPER_SCRIPTS_DIR`; the PNGs are the helper's own pixels.

use std::fs;
use std::path::PathBuf;

use labelkit::{Label, Raster, Session, Step, models};

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

/// Decode a 1-bit grayscale PNG (0 = black = ink) into a raster.
fn load_png(name: &str) -> Raster {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(golden(name)).unwrap(),
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!(info.bit_depth, png::BitDepth::One);
    let packed = buffer[..info.buffer_size()]
        .iter()
        .map(|byte| !byte)
        .collect();
    Raster::from_packed(info.width, info.height, packed).unwrap()
}

fn render(session: &Session) -> String {
    let mut out = String::new();
    for step in &session.steps {
        let line = match step {
            Step::Send(bytes) => format!("send {}", hex(bytes)),
            Step::Drain { .. } => "drain".to_owned(),
            Step::AwaitStatus { .. } => "await_status".to_owned(),
            Step::AwaitCompletion { .. } => "await_completion".to_owned(),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

#[test]
fn print_sessions_match_the_python_helper_byte_for_byte() {
    let model = models::find("pt-p700").unwrap();
    for (name, media) in [
        ("asymmetric-24", "24"),
        ("xanthan-12", "12"),
        ("lot-qr-24", "24"),
        ("rects-18", "18"),
    ] {
        let raster = load_png(&format!("{name}.png"));
        let label = Label::new(model, model.media(media).unwrap(), raster).unwrap();
        let expected = fs::read_to_string(golden(&format!("{name}.session"))).unwrap();
        let actual = render(&model.driver().print_session(&label));
        assert!(
            actual == expected,
            "{name}: session differs from the helper's"
        );
    }
}

#[test]
fn status_session_matches_the_python_helper() {
    let model = models::find("pt-p700").unwrap();
    let expected = fs::read_to_string(golden("status.session")).unwrap();
    assert_eq!(render(&model.driver().status_session(model)), expected);
}

#[test]
fn decodes_a_status_frame_captured_from_a_pt_p700() {
    let text = fs::read_to_string(golden("status-idle-12mm.hex")).unwrap();
    let frame: Vec<u8> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
    let model = models::find("pt-p700").unwrap();
    let status = model.driver().decode_status(model, &frame).unwrap();
    assert_eq!(status.kind, labelkit::StatusKind::Reply);
    assert_eq!(status.media, Some("12"));
    assert_eq!(status.media_type, "laminated");
    assert!(status.ready());
    assert_eq!(status.errors, Vec::<&str>::new());
}
