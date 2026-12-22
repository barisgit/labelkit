# labelkit

Rust workspace for exact label printing. `SPEC.md` is the contract; read it before changing a crate boundary or the CLI.

## Commands

- `just setup` once (hook, tools, binding deps); `just ci` before handing work back.
- `just test`, `just lint`, `just node`, `just python` for the parts.
- `just golden PATH` regenerates protocol goldens from the original Python helper’s scripts directory. Normal tests use the checked-in fixtures.
- `just hw` runs status-only hardware checks (`LABELKIT_HW=1`); nothing in the suite prints.

## Layout

`crates/labelkit` (sans-IO core: models, raster, protocol, status, errors) -> `labelkit-usb`, `labelkit-render`, `labelkit-jobs` -> `labelkit-ops` (the only API above them) -> `labelkit-cli`, `labelkit-node`, `labelkit-python`. `crates/labelkit-ops/tests/boundaries.rs` enforces the graph. `examples/test-station` links the library as a downstream program would.

## Rules

- A new printer model is a registry entry in `crates/labelkit/src/models.rs`; a new protocol family implements `Driver`; a new transport implements `Transport`. None of these may need a CLI or binding change.
- Error codes come only from the registry in `crates/labelkit/src/error.rs`.
- Automated hardware tests are opt-in and status-only; the test suite never prints.
- GPL references (`ptouch-print`, `ptouch-rs`) are read for facts only; never copy code. `cargo deny` rejects GPL dependencies.
- Lints are never weakened; a suppression needs `#[expect(..., reason = "...")]`.

## Releases

1. Bump the version in `Cargo.toml` (package and workspace dependencies), `crates/labelkit-node/package.json`, `crates/labelkit-python/pyproject.toml` and `acf.yml`, refresh the lockfiles and the versions in `docs/guide.md`, and merge to `main`.
2. After CI passes, `release.yml` builds once, tags the commit, publishes to crates.io, npm and PyPI, then creates the GitHub release. An already released version does nothing.
3. Merge the pull request it opens for `flake.nix`. The flake installs the previous version until then, so pin Nix consumers to that merge, not the tag.
4. If a run fails part way, use "Re-run failed jobs" on that run. The tag reserves the version for that commit, so if the fix needs a new commit, bump the version.

The registries trust the file name `release.yml`. A new crate needs its own trusted publisher before CI can release it, which needs one manual `cargo publish` first. Do that under the last released version, never the next one: CI refuses a version that is already partly published.
