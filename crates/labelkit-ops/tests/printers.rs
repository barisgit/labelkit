//! Public downstream journeys, never open a transport.
use labelkit_ops::{
    Artwork, Fonts, Label, ManagedPrinter, Printer,
    labelkit::{ErrorCode, PrintMode, models},
};
use serde_json::json;

#[test]
fn prepared_inputs_need_no_intermediate_file() {
    let model = models::default_model();
    let media = model.media("9").unwrap();
    let vars = json!({"name":"station-01"});
    let source = include_str!("../../../skills/labelkit/templates/tag.svg.j2");
    let artwork = Artwork::Template {
        source,
        variables: &vars,
        length_mm: 50.,
        fonts: Fonts::bundled(),
    };
    let printer = ManagedPrinter::connect(None).unwrap().dry_run(true);
    let label = printer
        .render_for(artwork, "offline", Some(model.id), Some(media.id))
        .unwrap();
    assert!(label.svg().unwrap().contains("station-01"));
    let loaded = Label::from_png(label.png(), None, None).unwrap();
    let direct = Printer::connect(None).unwrap();
    assert_eq!(
        direct.render(Artwork::Ready(&loaded)).unwrap().png(),
        label.png()
    );
    let result = printer.print(Artwork::Ready(&label), "offline").unwrap();
    assert!(result.receipt.is_none());
    assert_eq!(result.label().unwrap().png(), label.png());
    let pair = printer
        .print_pages(&[label.clone(), loaded], PrintMode::Batch, "pair")
        .unwrap();
    assert_eq!(pair.labels.len(), 2);
    assert!(pair.label().is_none());
    assert_eq!(
        printer
            .print_pages(&[label], PrintMode::Batch, "short")
            .unwrap_err()
            .code,
        ErrorCode::InvalidSequence
    );
}

#[test]
fn managed_replay_returns_archived_source_without_a_device() {
    use labelkit_jobs::{Archive, JobId, Journal, PrintRequest};
    use labelkit_ops::labelkit::{Device, Model, Result, Status};
    struct Fake;
    impl Device for Fake {
        fn model(&self) -> &'static Model {
            models::default_model()
        }
        fn serial(&self) -> &'static str {
            "STATION"
        }
        fn status(&mut self) -> Result<Status> {
            let mut frame = [0; 32];
            frame[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
            frame[10] = 9;
            self.model().driver().decode_status(self.model(), &frame)
        }
        fn print(&mut self, _: &labelkit::Label) -> Result<()> {
            Ok(())
        }
    }
    // Isolate XDG without mutating process-global environment in a concurrent test run.
    if std::env::var_os("LABELKIT_REPLAY_CHILD").is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "managed_replay_returns_archived_source_without_a_device",
            ])
            .env("LABELKIT_REPLAY_CHILD", "1")
            .env("XDG_STATE_HOME", tmp.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let source = include_str!("../../../skills/labelkit/templates/tag.svg.j2");
    let vars = json!({"name":"station-01"});
    let original = Artwork::template(source, &vars)
        .render(Fake.model(), Fake.model().media("9").unwrap())
        .unwrap();
    let id = JobId::new("saved-1").unwrap();
    let data = &original.preview().source;
    Journal::open_default()
        .unwrap()
        .print_once(
            PrintRequest {
                job_id: &id,
                label: &original.preview().label,
                serial: Some("STATION"),
                archive: Some(Archive {
                    png: original.png(),
                    text: &data.text,
                    qr: None,
                    svg: data.svg.as_deref(),
                    fonts: &data.fonts,
                }),
                reprint_of: None,
            },
            || Ok(Fake),
        )
        .unwrap();
    let printer = ManagedPrinter::connect(Some("STATION")).unwrap();
    let modified = source.replace("</svg>", "<title>New metadata</title></svg>");
    let repeated = printer
        .print(Artwork::template(&modified, &vars), id.as_str())
        .unwrap();
    assert!(repeated.receipt.as_ref().unwrap().no_op);
    assert_eq!(repeated.label().unwrap().png(), original.png());
    let changed = json!({"name":"different"});
    assert_eq!(
        printer
            .print(Artwork::template(source, &changed), id.as_str())
            .unwrap_err()
            .code,
        ErrorCode::JobConflict
    );
}
