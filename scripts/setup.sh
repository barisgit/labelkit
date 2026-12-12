#!/bin/sh
# Idempotent bootstrap: hook, prerequisites, binding dependencies.
set -eu

hooks_path=$(git config --get core.hooksPath || :)
if [ -n "$hooks_path" ] && [ "$hooks_path" != .githooks ]; then
    printf 'core.hooksPath is %s; reconcile it before rerunning just setup.\n' "$hooks_path" >&2
    exit 1
fi
git config --local core.hooksPath .githooks

missing=0
require() {
    if ! command -v "$1" >/dev/null 2>&1; then
        printf 'Missing %s. %s\n' "$1" "$2" >&2
        missing=1
    fi
}
require cargo 'Install Rust with rustup (https://rustup.rs/).'
require node 'Install Node.js 20 or later.'
require npm 'Install Node.js 20 or later.'
require uv 'Install uv (https://docs.astral.sh/uv/).'
if [ "$missing" -ne 0 ]; then
    printf 'Install the missing tools and rerun just setup.\n' >&2
    exit 1
fi

if ! command -v cargo-deny >/dev/null 2>&1; then
    printf 'Installing cargo-deny...\n'
    cargo install cargo-deny --locked
fi
rustup show active-toolchain >/dev/null
(cd crates/labelkit-node && npm ci --no-audit --no-fund)
(cd crates/labelkit-python && uv sync --locked --quiet)
printf 'Setup done. Run just ci for the full check.\n'
