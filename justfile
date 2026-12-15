# labelkit development recipes. `just --list` for an overview.

default:
    @just --list

# Install the pre-commit hook, check prerequisites, install binding dependencies
setup:
    @sh scripts/setup.sh

# Every required check, as hosted CI runs it
ci: lint deny test bindings
    python3 scripts/compatibility.py --check

# Regenerate the README compatibility matrix from the model registry
compatibility:
    python3 scripts/compatibility.py

# Format check, Clippy with warnings denied, file-length and suppression gate
lint:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    sh scripts/check-quality.sh

# Fast checks for the pre-commit hook
pre-commit:
    cargo fmt --all -- --check
    sh scripts/check-quality.sh
    cargo clippy --workspace --all-targets --locked -- -D warnings

# License, advisory, and source policy (GPL dependencies fail)
deny:
    cargo deny --locked check

# Rust tests, including doctests
test:
    cargo test --workspace --all-targets --locked
    cargo test --workspace --doc --locked

# Build the Node and Python bindings and run their smoke tests
bindings: node python

# Build the napi-rs addon and run its tests
node:
    cd crates/labelkit-node && npm run build && npm test

# Build the PyO3 module with maturin and run its tests
python:
    cd crates/labelkit-python && uv run --locked maturin develop --quiet && uv run --locked pytest -q

# Format the workspace
fmt:
    cargo fmt --all

# Opt-in hardware checks against a connected printer (status only, never prints)
hw:
    LABELKIT_HW=1 cargo test -p labelkit-usb --test hardware -- --nocapture

# Regenerate golden protocol sessions from the Python PT-P700 helper
golden helper:
    uv run --script scripts/golden-ptouch.py "{{helper}}" crates/labelkit/tests/golden
