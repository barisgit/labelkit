//! Opt-in checks against a connected printer: `LABELKIT_HW=1 just hw`.
//!
//! Reads status only (sends `ESC i S`); never prints. Skipped unless `LABELKIT_HW=1`.

use labelkit::{Device as _, models};
use labelkit_usb::{Printer, discover};

fn enabled() -> bool {
    std::env::var("LABELKIT_HW").is_ok_and(|v| v == "1")
}

#[test]
fn connected_printer_reports_a_valid_status() {
    if !enabled() {
        return;
    }
    let found = discover().unwrap();
    println!("discovered: {found:?}");
    let model = models::find(found.first().expect("no supported printer on USB").model).unwrap();
    let serial = std::env::var("LABELKIT_SERIAL").ok();
    let mut printer = Printer::open(model, serial.as_deref()).unwrap();
    let status = printer.status().unwrap();
    println!("status: {status:?}");
    assert!(status.media.is_some() || !status.errors.is_empty());
}
