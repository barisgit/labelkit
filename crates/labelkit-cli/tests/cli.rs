//! The CLI contract: JSON envelopes, exit codes, and the offline journeys.
//!
//! No test here can reach a printer: prints are dry runs or replays of completed receipts,
//! which return before any device is opened.
#![expect(clippy::unwrap_used, reason = "test fixtures fail loudly")]

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use labelkit::{Device, Label, Model, PrintMode, Result, Status, models};
use labelkit_jobs::{Archive, JobId, Journal, PrintRequest};
use labelkit_render::Preview;
use serde_json::Value;

struct Env {
    _dir: tempfile::TempDir,
    /// Canonical, because the CLI reports canonical preview paths (`/private/var` on macOS).
    root: PathBuf,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        Self { _dir: dir, root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn state(&self) -> PathBuf {
        self.path("state/labelkit")
    }

    /// Run `labelkit --json ARGS`; return the exit code and the envelope.
    fn run(&self, args: &[&str]) -> (i32, Value) {
        let output = Command::cargo_bin("labelkit")
            .unwrap()
            .env("XDG_STATE_HOME", self.path("state"))
            .env("XDG_CACHE_HOME", self.path("cache"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<_> = stdout.lines().collect();
        assert_eq!(lines.len(), 1, "exactly one envelope line: {stdout}");
        (
            output.status.code().unwrap(),
            serde_json::from_str(lines[0]).unwrap(),
        )
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (code, envelope) = self.run(args);
        assert_eq!(code, 0, "{envelope}");
        assert_eq!(envelope["ok"], true);
        envelope["data"].clone()
    }

    fn fails(&self, args: &[&str], code: i32, error: &str) {
        let (actual, envelope) = self.run(args);
        assert_eq!(
            (actual, envelope["error"]["code"].as_str()),
            (code, Some(error)),
            "{envelope}"
        );
        assert_eq!(envelope["ok"], false);
        assert!(envelope["error"]["hint"].is_string());
    }
}

fn font() -> String {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../labelkit-render/fonts/RobotoMono.ttf");
    root.to_str().unwrap().to_owned()
}

/// A device that reports 12 mm tape and completes every print.
struct Bench;

impl Device for Bench {
    fn model(&self) -> &'static Model {
        models::default_model()
    }
    fn serial(&self) -> &'static str {
        "BENCH"
    }
    fn status(&mut self) -> Result<Status> {
        let mut frame = vec![0; 32];
        frame[..4].copy_from_slice(&[0x80, 0x20, 0x42, 0x30]);
        frame[10] = 12;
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

/// Print a preview PNG through the library onto the bench device, as an earlier session would.
fn print_on_bench(env: &Env, png: &Path, job_id: &str) {
    let bytes = std::fs::read(png).unwrap();
    let preview = Preview::from_png(&bytes, None, None).unwrap();
    let journal = Journal::open(env.state()).unwrap();
    let job_id = JobId::new(job_id).unwrap();
    let source = &preview.source;
    let request = PrintRequest {
        job_id: &job_id,
        label: &preview.label,
        serial: None,
        archive: Some(Archive {
            png: &bytes,
            text: &source.text,
            qr: source.qr.as_deref(),
            svg: source.svg.as_deref(),
            fonts: &source.fonts,
        }),
        reprint_of: None,
    };
    journal.print_once(request, || Ok(Bench)).unwrap();
}

#[test]
fn offline_queries_return_envelopes() {
    let env = Env::new();
    let models = env.ok(&["models"]);
    assert_eq!(models[0]["id"], "pt-p700");
    let canvas = env.ok(&["canvas", "--tape", "12", "--length-mm", "50"]);
    assert_eq!(canvas["view_box"], "0 0 354 128");
    assert_eq!(canvas["printable"]["top"], 26);
    assert!(!env.state().exists(), "offline commands never touch state");
}

#[test]
fn errors_map_to_registry_codes_and_exit_codes() {
    let env = Env::new();
    env.fails(&["print"], 2, "usage");
    env.fails(
        &["canvas", "--tape", "13", "--length-mm", "5"],
        3,
        "unknown_media",
    );
    env.fails(
        &["canvas", "--tape", "12", "--length-mm", "5", "--model", "x"],
        3,
        "unknown_model",
    );
    env.fails(&["job", "never"], 3, "job_not_found");
    env.fails(&["job", "bad id"], 3, "invalid_job_id");
}

#[test]
fn journey_1_svg_canvas_render_dry_run_and_receipt() {
    let env = Env::new();
    let canvas = env.ok(&["canvas", "--tape", "12", "--length-mm", "30"]);
    let width = canvas["pixels"][0].as_u64().unwrap();
    let svg = env.path("label.svg");
    std::fs::write(
        &svg,
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 128">
<rect x="4" y="30" width="{}" height="68" rx="6" fill="none" stroke="#000" stroke-width="3"/>
<text x="14" y="76" font-size="28">RACK 4</text></svg>"##,
            width - 8
        ),
    )
    .unwrap();
    let svg = svg.to_str().unwrap();
    env.fails(&["render", svg, "--tape", "12"], 3, "font_required");
    let png = env.path("label.png");
    let png = png.to_str().unwrap();
    let rendered = env.ok(&[
        "render",
        svg,
        "--tape",
        "12",
        "--font",
        &font(),
        "--output",
        png,
    ]);
    assert_eq!(rendered["preview"], png);
    assert_eq!(rendered["fonts"][0]["family"], "Roboto Mono");
    env.fails(
        &[
            "render",
            svg,
            "--tape",
            "12",
            "--font",
            &font(),
            "--output",
            png,
        ],
        3,
        "output_exists",
    );
    let dry = env.ok(&["print", png, "--job-id", "rack-4", "--dry-run"]);
    assert_eq!(
        (dry["dry_run"].clone(), dry["digest"].clone()),
        (Value::Bool(true), rendered["digest"].clone())
    );
    print_on_bench(&env, Path::new(png), "rack-4");
    let receipt = env.ok(&["job", "rack-4"]);
    assert_eq!(receipt["state"], "completed");
    // Retrying the same intent prints nothing and never opens USB.
    let retry = env.ok(&["print", png, "--job-id", "rack-4"]);
    assert_eq!(retry["no_op"], true);
}

#[test]
fn print_svg_matches_the_preview_and_replays_without_a_device() {
    let env = Env::new();
    let svg = env.path("rack.svg");
    std::fs::write(
        &svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 128">
        <text x="10" y="75" font-size="24">RACK 4</text></svg>"#,
    )
    .unwrap();
    let svg = svg.to_str().unwrap();
    let font = font();
    env.fails(
        &[
            "print",
            svg,
            "--font",
            &font,
            "--job-id",
            "rack",
            "--dry-run",
        ],
        3,
        "media_required",
    );
    let dry = env.ok(&[
        "print",
        svg,
        "--font",
        &font,
        "--job-id",
        "rack",
        "--dry-run",
        "--tape",
        "12",
    ]);
    assert_eq!(dry["printer_checked"], false);
    assert!(!env.state().exists());
    assert!(!env.path("cache").exists());
    let preview = env.ok(&["render", svg, "--font", &font, "--tape", "12"]);
    assert_eq!(dry["digest"], preview["digest"]);
    print_on_bench(
        &env,
        Path::new(preview["preview"].as_str().unwrap()),
        "rack",
    );
    let replay = env.ok(&["print", svg, "--font", &font, "--job-id", "rack"]);
    assert_eq!(replay["no_op"], true);
}

#[test]
fn print_template_accepts_one_object_and_chain_flags_but_not_a_series() {
    let env = Env::new();
    let template = env.path("tag.svg.j2");
    std::fs::write(
        &template,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}">
        {{ fit_text(name ~ suffix, 3, printable.top + 2, canvas.width - 6, printable.height - 4) }}
        </svg>"#,
    )
    .unwrap();
    let template = template.to_str().unwrap();
    let data = env.path("tag.json");
    let data = data.to_str().unwrap();
    std::fs::write(data, r#"{"name":"A"}"#).unwrap();
    let args = [
        "--serial",
        "bench",
        "print",
        template,
        "--job-id",
        "tag",
        "--dry-run",
        "--chain",
        "strip",
        "--model",
        "pt-p700",
        "--tape",
        "9",
        "--length-mm",
        "30",
        "--var",
        "suffix=01",
        "--data",
        data,
    ];
    let dry = env.ok(&args);
    assert_eq!(dry["mode"], "chain");
    assert_eq!(dry["chain"], "strip");
    assert_eq!(dry["pages"][0]["pixels"][0], 213);
    for bad in [r#"[{"name":"A"}]"#, r#"{"name":"A","suffix":"02"}"#, "null"] {
        std::fs::write(data, bad).unwrap();
        env.fails(&args, 3, "invalid_template");
    }
    assert!(!env.state().exists());
    assert!(!env.path("cache").exists());
}

#[test]
fn journey_2_text_shortcut_previews_and_validates() {
    let env = Env::new();
    let data = env.ok(&["text", "Xanthan Gum", "--tape", "12"]);
    let preview = data["preview"].as_str().unwrap();
    assert!(preview.starts_with(env.path("cache/labelkit/previews").to_str().unwrap()));
    assert_eq!(data["pixels"][1], 128);
    let dry = env.ok(&["print", preview, "--job-id", "xanthan-1", "--dry-run"]);
    assert_eq!(dry["media"], "12");
    env.fails(
        &[
            "print",
            preview,
            "--job-id",
            "xanthan-1",
            "--dry-run",
            "--tape",
            "9",
        ],
        3,
        "media_conflict",
    );
    assert!(!env.state().exists(), "dry runs write no receipts");
}

#[test]
fn journey_3_history_finds_and_reprints_exactly() {
    let env = Env::new();
    let png = env.path("citric.png");
    env.ok(&[
        "text",
        "Citric Acid",
        "--tape",
        "12",
        "--output",
        png.to_str().unwrap(),
    ]);
    print_on_bench(&env, &png, "citric-1");
    let other = env.path("salt.png");
    env.ok(&[
        "text",
        "Salt",
        "--tape",
        "12",
        "--output",
        other.to_str().unwrap(),
    ]);
    print_on_bench(&env, &other, "salt-1");
    let found = env.ok(&["history", "citric"]);
    let entries = found["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["job_id"], "citric-1");
    assert_eq!(entries[0]["text"], "Citric Acid");
    let original = env.ok(&["job", "citric-1"]);
    let reprint = env.ok(&["reprint", "citric-1", "--job-id", "citric-2", "--dry-run"]);
    assert_eq!(reprint["digest"], original["digest"]);
    assert_eq!(reprint["reprint_of"], "citric-1");
    env.fails(
        &["reprint", "nope", "--job-id", "x", "--dry-run"],
        3,
        "job_not_found",
    );
    env.fails(&["history", "--since", "March"], 3, "invalid_date");
}

#[test]
fn verification_is_per_transport_and_unsupported_entries_are_absent() {
    let models = Env::new().ok(&["models"]);
    assert_eq!(models[0]["transports"], serde_json::json!({"usb":"tested"}));
    let cube = models
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "pt-p710bt")
        .unwrap();
    assert_eq!(
        cube["transports"],
        serde_json::json!({"usb":"untested", "bluetooth":"tested"})
    );
}

#[test]
fn batch_and_chain_are_checked_before_opening_any_device() {
    let env = Env::new();
    let render = |text: &str, tape: &str| {
        env.ok(&["text", text, "--tape", tape])["preview"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let a = render("A", "12");
    let b = render("B", "12");
    let other = render("C", "9");
    let batch = env.ok(&["batch", &a, &b, "--job-id", "batch-1", "--dry-run"]);
    assert_eq!(batch["pages"].as_array().unwrap().len(), 2);
    assert_ne!(batch["pages"][0]["digest"], batch["pages"][1]["digest"]);
    env.fails(
        &["batch", &a, &other, "--job-id", "mixed", "--dry-run"],
        3,
        "invalid_sequence",
    );
    env.fails(
        &[
            "print",
            &a,
            "--chain",
            "bench",
            "--job-id",
            "a",
            "--dry-run",
        ],
        3,
        "invalid_sequence",
    );
    for (command, mode) in [("print", "chain"), ("finish", "finish")] {
        env.fails(
            &[
                "--serial",
                " ",
                command,
                &a,
                "--chain",
                "bench",
                "--job-id",
                "a",
                "--dry-run",
            ],
            3,
            "invalid_sequence",
        );
        let output = env.ok(&[
            "--serial",
            "demo",
            command,
            &a,
            "--chain",
            "bench",
            "--job-id",
            "a",
            "--dry-run",
        ]);
        assert_eq!(output["mode"], mode);
        assert_eq!(output["chain"], "bench");
    }
    assert!(!env.state().exists());
}

#[test]
fn a_batch_replays_or_reprints_all_pages_in_order() {
    let env = Env::new();
    let paths = ["ONE", "TWO"].map(|text| {
        env.ok(&["text", text, "--tape", "12"])["preview"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    let bytes = paths.each_ref().map(|p| std::fs::read(p).unwrap());
    let previews = bytes
        .each_ref()
        .map(|b| Preview::from_png(b, None, None).unwrap());
    let job = JobId::new("pair").unwrap();
    let requests = [0, 1].map(|i| PrintRequest {
        job_id: &job,
        label: &previews[i].label,
        serial: None,
        reprint_of: None,
        archive: Some(Archive {
            png: &bytes[i],
            text: &previews[i].source.text,
            qr: None,
            svg: None,
            fonts: &[],
        }),
    });
    Journal::open(env.state())
        .unwrap()
        .print_pages(&requests, PrintMode::Batch, || Ok(Bench))
        .unwrap();
    let replay = env.ok(&["batch", &paths[0], &paths[1], "--job-id", "pair"]);
    assert_eq!(replay["no_op"], true);
    let copy = env.ok(&["reprint", "pair", "--job-id", "copy", "--dry-run"]);
    assert_eq!(copy["mode"], "batch");
    assert_eq!(copy["reprint_of"], "pair");
    assert_eq!(copy["pages"], replay["pages"]);
    env.fails(
        &["batch", &paths[1], &paths[0], "--job-id", "pair"],
        3,
        "job_conflict",
    );
}
