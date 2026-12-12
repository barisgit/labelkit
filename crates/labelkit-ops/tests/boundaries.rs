//! Crate boundaries as a check: each crate's normal dependencies on labelkit crates must
//! match the settled graph, so the CLI and the bindings cannot bypass `labelkit-ops`, and
//! every crate except the bindings forbids `unsafe` through the workspace lints.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// Allowed labelkit dependencies per crate. A new crate must be added here deliberately.
const GRAPH: &[(&str, &[&str])] = &[
    ("labelkit", &[]),
    ("labelkit-usb", &["labelkit"]),
    ("labelkit-render", &["labelkit"]),
    ("labelkit-jobs", &["labelkit"]),
    (
        "labelkit-ops",
        &[
            "labelkit",
            "labelkit-jobs",
            "labelkit-render",
            "labelkit-usb",
        ],
    ),
    ("labelkit-cli", &["labelkit-ops"]),
    ("labelkit-node", &["labelkit-ops"]),
    ("labelkit-python", &["labelkit-ops"]),
];

/// Crates that wrap FFI and therefore keep their own lint table.
const BINDINGS: &[&str] = &["labelkit-node", "labelkit-python"];

#[test]
fn crates_depend_only_along_the_settled_graph() {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut seen = BTreeSet::new();
    for package in metadata["packages"].as_array().unwrap() {
        let manifest = Path::new(package["manifest_path"].as_str().unwrap());
        if !manifest.starts_with(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()) {
            continue; // examples are downstream programs, not crates in the graph
        }
        let name = package["name"].as_str().unwrap().to_owned();
        let allowed = GRAPH
            .iter()
            .find(|(crate_name, _)| *crate_name == name)
            .unwrap_or_else(|| panic!("{name} is not in the boundary graph"))
            .1;
        let expected: BTreeSet<_> = allowed.iter().map(|d| (*d).to_owned()).collect();
        assert_eq!(
            labelkit_dependencies(package),
            expected,
            "{name}: labelkit dependencies"
        );
        let text = fs::read_to_string(manifest).unwrap();
        let workspace_lints = text.contains("[lints]\nworkspace = true");
        assert_eq!(
            workspace_lints,
            !BINDINGS.contains(&name.as_str()),
            "{name}: [lints] workspace = true exactly for non-binding crates"
        );
        seen.insert(name);
    }
    assert_eq!(seen.len(), GRAPH.len(), "a crate in the graph is missing");
}

#[test]
fn bindings_keep_every_workspace_lint_but_forbid_unsafe() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let root = fs::read_to_string(crates.join("../Cargo.toml")).unwrap();
    let start = root.find("[workspace.lints.rust]").unwrap();
    let end = root.find("[profile.release]").unwrap();
    let lints: Vec<_> = root[start..end]
        .lines()
        .filter(|line| line.contains(" = ") && !line.starts_with("unsafe_code"))
        .collect();
    for binding in BINDINGS {
        let manifest = fs::read_to_string(crates.join(binding).join("Cargo.toml")).unwrap();
        for lint in &lints {
            assert!(
                manifest.lines().any(|line| line == *lint),
                "{binding} lacks `{lint}`"
            );
        }
    }
}

/// Packages named `labelkit*` among the normal (non-dev, non-build) dependencies, for any
/// target and under any rename.
fn labelkit_dependencies(package: &Value) -> BTreeSet<String> {
    package["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|dependency| dependency["kind"].is_null())
        .filter_map(|dependency| dependency["name"].as_str())
        .filter(|name| name.starts_with("labelkit"))
        .map(str::to_owned)
        .collect()
}
