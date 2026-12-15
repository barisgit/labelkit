use super::*;

#[test]
fn reject_wrong_destination_and_unsupported_device_before_reserving() {
    struct Standalone;
    impl Device for Standalone {
        fn model(&self) -> &'static Model {
            models::default_model()
        }
        fn serial(&self) -> &'static str {
            "SERIAL1"
        }
        fn status(&mut self) -> Result<Status> {
            Bench::new().open(false).status()
        }
        fn print(&mut self, _: &Label) -> Result<()> {
            unreachable!()
        }
    }
    let bench = Bench::new();
    let a = label("12", 60);
    let id = JobId::new("preflight").unwrap();
    let request = page(&id, &a, "test");
    let wrong = PrintRequest {
        serial: Some("SERIAL2"),
        ..request
    };
    let result = bench
        .journal
        .print_pages(&[wrong, wrong], PrintMode::Batch, || Ok(bench.open(false)));
    assert_eq!(result.unwrap_err().code, ErrorCode::PrinterSelection);
    assert!(bench.journal.receipt(&id).unwrap().is_none());
    let result = bench
        .journal
        .print_pages(&[request], PrintMode::Chain("bench"), || Ok(Standalone));
    assert_eq!(result.unwrap_err().code, ErrorCode::InvalidSequence);
    assert!(bench.journal.receipt(&id).unwrap().is_none());
    bench.print("preflight", &a, 12, false).unwrap();
}
