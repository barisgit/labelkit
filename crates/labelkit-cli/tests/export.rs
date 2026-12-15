//! Offline exports must preserve even the original PNG encoding.
#![expect(clippy::unwrap_used, reason = "test fixtures fail loudly")]

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use labelkit::{Device, Label, Model, PrintMode, Result, Status, models};
use labelkit_jobs::{Archive, JobId, Journal, PrintRequest};
use labelkit_render::Preview;
use serde_json::Value;

const FIRST: &[u8] = include_bytes!("../../labelkit/tests/golden/asymmetric-24.png");
const SECOND: &[u8] = include_bytes!("../../labelkit/tests/golden/lot-qr-24.png");

struct Bench;

impl Device for Bench {
    fn model(&self) -> &'static Model {
        models::default_model()
    }
    fn serial(&self) -> &'static str {
        "BENCH"
    }
    fn status(&mut self) -> Result<Status> {
        let mut frame = [0; 32];
        frame[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
        frame[10] = 24;
        self.model().driver().decode_status(self.model(), &frame)
    }
    fn supports_mode(&self, _mode: PrintMode<'_>) -> bool {
        true
    }
    fn print_pages(&mut self, labels: &[&Label], mode: PrintMode<'_>) -> Result<()> {
        labelkit::validate_pages(labels, mode)
    }
    fn print(&mut self, _label: &Label) -> Result<()> {
        Ok(())
    }
}

fn archive(root: &Path) {
    seed(root, FIRST);
}

fn seed(root: &Path, first_png: &[u8]) {
    let journal = Journal::open(root.join("labelkit")).unwrap();
    let pages =
        [FIRST, SECOND].map(|png| Preview::from_png(png, Some("pt-p700"), Some("24")).unwrap());
    for (name, mode, count) in [("one", PrintMode::Single, 1), ("pair", PrintMode::Batch, 2)] {
        let job = JobId::new(name).unwrap();
        let requests = [0, 1].map(|i| PrintRequest {
            job_id: &job,
            label: &pages[i].label,
            serial: None,
            reprint_of: None,
            archive: Some(Archive {
                png: [first_png, SECOND][i],
                text: "",
                qr: None,
                svg: None,
                fonts: &[],
            }),
        });
        journal
            .print_pages(&requests[..count], mode, || Ok(Bench))
            .unwrap();
    }
}

fn export(root: &Path, job: &str, output: &str) -> Command {
    let mut cmd = Command::cargo_bin("labelkit").unwrap();
    cmd.current_dir(root)
        .env("XDG_STATE_HOME", root)
        .args(["export", job, "--output", output]);
    cmd
}

#[test]
fn exact_single_and_batch_pages() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    archive(root);
    let single = export(root, "one", "one.png").assert().success();
    assert!(String::from_utf8_lossy(&single.get_output().stdout).contains("page: 1"));
    assert_eq!(fs::read(root.join("one.png")).unwrap(), FIRST);
    let batch = export(root, "pair", "two.png")
        .args(["--json", "--page", "2"])
        .assert()
        .success();
    let result: Value = serde_json::from_slice(&batch.get_output().stdout).unwrap();
    assert_eq!(result["ok"], true);
    assert_eq!(result["data"]["job_id"], "pair");
    assert_eq!(result["data"]["page"], 2);
    assert_eq!(
        fs::read(result["data"]["preview"].as_str().unwrap()).unwrap(),
        SECOND
    );
}

#[test]
fn rejected_exports_never_create_or_replace_output() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    archive(root);
    for (job, page, exit, code) in [
        ("pair", "0", 2, "usage"),
        ("pair", "3", 3, "invalid_sequence"),
        ("one", "2", 3, "invalid_sequence"),
        ("missing", "1", 3, "job_not_found"),
        ("pair", "1", 3, "output_exists"),
    ] {
        let path = root.join("out.png");
        if code == "output_exists" {
            fs::write(&path, b"preserve").unwrap();
        }
        let failure = export(root, job, "out.png")
            .args(["--json", "--page", page])
            .assert()
            .code(exit);
        let result: Value = serde_json::from_slice(&failure.get_output().stdout).unwrap();
        assert_eq!(result["error"]["code"], code);
        if code == "output_exists" {
            assert_eq!(fs::read(path).unwrap(), b"preserve");
        } else {
            assert!(!path.exists());
        }
    }
}

#[test]
fn untagged_png_replays_using_receipt_geometry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    archive(root);
    fs::write(root.join("old.png"), FIRST).unwrap();
    let replay = Command::cargo_bin("labelkit")
        .unwrap()
        .current_dir(root)
        .env("XDG_STATE_HOME", root)
        .args(["--json", "print", "old.png", "--job-id", "one"])
        .assert()
        .success();
    let result: Value = serde_json::from_slice(&replay.get_output().stdout).unwrap();
    assert_eq!(result["data"]["no_op"], true);
}

#[test]
fn replay_cannot_return_substituted_pixels_from_an_archive() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    seed(root, SECOND);
    fs::write(root.join("old.png"), FIRST).unwrap();
    let replay = Command::cargo_bin("labelkit")
        .unwrap()
        .current_dir(root)
        .env("XDG_STATE_HOME", root)
        .args(["--json", "print", "old.png", "--job-id", "one"])
        .assert()
        .failure();
    let result: Value = serde_json::from_slice(&replay.get_output().stdout).unwrap();
    assert_eq!(result["error"]["code"], "state_failed");
}
