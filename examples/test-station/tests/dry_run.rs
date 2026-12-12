//! Journey 4 offline: the station renders and validates a serial + QR label without a printer.

use std::process::Command;

#[test]
fn dry_run_validates_without_a_printer() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_test-station"))
        .args(["SN-0001", "--dry-run"])
        .env("XDG_STATE_HOME", dir.path().join("state"))
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.starts_with("dry run: SN-0001 on 24 mm"), "{stdout}");
    assert!(
        !dir.path().join("state").exists(),
        "dry runs write no state"
    );
}
