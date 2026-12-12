//! Crate boundaries as a check: each crate's normal dependencies on labelkit crates must
//! match the settled graph, so the CLI and the bindings cannot bypass `labelkit-ops`, and
//! every crate except the bindings forbids `unsafe` through the workspace lints.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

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
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen = BTreeSet::new();
    for entry in fs::read_dir(&crates).unwrap() {
        let dir = entry.unwrap().path();
        let manifest = dir.join("Cargo.toml");
        if !manifest.exists() {
            continue;
        }
        let name = dir.file_name().unwrap().to_str().unwrap().to_owned();
        let text = fs::read_to_string(&manifest).unwrap();
        let allowed = GRAPH
            .iter()
            .find(|(crate_name, _)| *crate_name == name)
            .unwrap_or_else(|| panic!("{name} is not in the boundary graph"))
            .1;
        let actual = labelkit_dependencies(&text);
        let expected: BTreeSet<_> = allowed.iter().map(|d| (*d).to_owned()).collect();
        assert_eq!(actual, expected, "{name}: labelkit dependencies");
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

/// Names of `labelkit*` entries in the `[dependencies]` table.
fn labelkit_dependencies(manifest: &str) -> BTreeSet<String> {
    let mut in_dependencies = false;
    let mut found = BTreeSet::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_dependencies = line == "[dependencies]";
            continue;
        }
        let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
        if in_dependencies && name.starts_with("labelkit") {
            found.insert(name.to_owned());
        }
    }
    found
}
