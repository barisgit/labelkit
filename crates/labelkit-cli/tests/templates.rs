//! Offline series: preserve order and identifiers, never send a job.
use assert_cmd::Command;
use labelkit_render::Preview;
use serde_json::Value;
use std::fs;

const TAG: &str = include_str!("../../../skills/labelkit/templates/tag.svg.j2");

#[test]
fn series_and_single_previews() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("tag.svg.j2"), TAG).unwrap();
    let run = |args: &[&str], ok: bool| {
        let result = Command::cargo_bin("labelkit")
            .unwrap()
            .current_dir(root)
            .env("XDG_STATE_HOME", root.join("state"))
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        let msg: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result.status.success(), ok, "{msg}");
        msg
    };
    let render = |input: &str, out: &str, ok| {
        run(
            &[
                "render",
                "tag.svg.j2",
                "--tape",
                "9",
                "--data",
                input,
                "--output",
                out,
            ],
            ok,
        )
    };
    fs::write(root.join("rows.csv"), "name\n001\n\"A,B\"\n").unwrap();
    fs::write(root.join("rows.json"), r#"[{"name":"001"},{"name":"A,B"}]"#).unwrap();
    for (input, dir) in [("rows.csv", "csv"), ("rows.json", "json")] {
        let r = render(input, dir, true);
        let paths = r["data"]["pages"].as_array().unwrap();
        assert_eq!(paths.len(), 2);
        for (page, text) in paths.iter().zip(["001", "A,B"]) {
            let png = fs::read(page.as_str().unwrap()).unwrap();
            assert_eq!(
                Preview::from_png(&png, None, None).unwrap().source.text,
                text
            );
        }
        assert_eq!(render(input, dir, false)["error"]["code"], "output_exists");
    }
    run(
        &[
            "batch",
            "csv/0001.png",
            "csv/0002.png",
            "--job-id",
            "offline",
            "--dry-run",
        ],
        true,
    );
    fs::write(root.join("bad.json"), r#"[{"name":"001"},{}]"#).unwrap();
    assert_eq!(
        render("bad.json", "bad", false)["error"]["code"],
        "invalid_template"
    );
    assert!(!root.join("bad").exists());
    run(
        &[
            "render",
            "tag.svg.j2",
            "--tape",
            "9",
            "--var",
            "name=A=B",
            "--output",
            "one.png",
        ],
        true,
    );
    assert!(root.join("one.png").is_file());
    assert!(!root.join("state").exists());
}

#[test]
fn ambiguous_fields_are_not_silently_overwritten() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("tag.svg.j2"), TAG).unwrap();
    for data in [
        r#"{"name":"bad","name":"second"}"#,
        r#"[{"name":"bad","name":"second"}]"#,
    ] {
        fs::write(root.join("input.json"), data).unwrap();
        Command::cargo_bin("labelkit")
            .unwrap()
            .current_dir(root)
            .args([
                "render",
                "tag.svg.j2",
                "--tape",
                "9",
                "--data",
                "input.json",
                "--output",
                "out",
            ])
            .assert()
            .code(3);
        assert!(!root.join("out").exists());
    }
}
