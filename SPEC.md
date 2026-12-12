# labelkit

Label printers as a library: render artwork to the printer's exact raster, print it once per intent, and keep a history that can reproduce any label. One Rust core, a CLI for people and agents, thin Node and Python bindings, and a portable agent skill.

## Principle

labelkit owns only what must be exact and durable: the raster, the wire protocol, device status, print-once receipts and history. Design is not its job. Agents write SVG; people use the `text` shortcut. No templates, presets, recipe formats or style DSL in the core.

## First journeys

1. An agent asks for the canvas of a 12 mm tape, writes SVG, renders a preview, shows it, prints it with a job id, and reads back the receipt.
2. A person runs `labelkit text "Xanthan Gum" --tape 12` and `labelkit print`.
3. Weeks later someone finds "Citric Acid" in `labelkit history` and prints it again exactly.
4. A Rust program (the Paxia test station) links the crates and prints a serial + QR label after a passing test, with no CLI or Python involved.
5. Node and Python programs do the same through the bindings.

Out of scope for v1: network and Bluetooth transports (the transport interface allows them), Windows, firmware chaining or per-label automatic cuts, a GUI.

## Architecture

```mermaid
flowchart TB
  subgraph core["labelkit (sans-IO, no_std-friendly where cheap)"]
    REG["models: registry of printer models"]
    RAS["raster: 1-bit bitmap at head resolution"]
    PROTO["protocol: Driver trait; Brother P-touch raster impl"]
    ST["status: parsed device state"]
  end
  USB["labelkit-usb: Transport over nusb; discovery"]
  REN["labelkit-render: SVG via resvg, text, QR, preview PNG"]
  JOBS["labelkit-jobs: receipts, history, lock (SQLite)"]
  OPS["labelkit-ops: print, reprint, status, history (composition)"]
  CLI["labelkit-cli: binary `labelkit`"]
  NODE["labelkit-node: napi-rs"]
  PY["labelkit-python: PyO3 + maturin"]
  core --> USB & REN & JOBS
  USB & REN & JOBS --> OPS
  OPS --> CLI & NODE & PY
```

| Crate | Owns | Must not |
|---|---|---|
| `labelkit` | Model registry, media, raster, `Driver` (encode job bytes, decode status bytes), Brother P-touch raster protocol | Do I/O, sleep, read clocks, render fonts |
| `labelkit-usb` | `Transport` trait (write, read with timeout), USB impl on `nusb`, device discovery and serial selection | Know protocol bytes |
| `labelkit-render` | Canvas for a model and media, SVG to raster with explicit fonts, text and QR shortcuts, preview PNG | Touch devices |
| `labelkit-jobs` | Print-once receipts, history archive, inter-process lock | Render or talk to devices |
| `labelkit-ops` | The one API the CLI and bindings call: wires journal, USB printer and previews into print, reprint, status, job, history; re-exports the types they need | Own rules (those live below it) |
| `labelkit-cli` | Argument grammar, JSON envelope, human output, exit codes | Hold logic a binding would need; depend on anything but `labelkit-ops` |
| `labelkit-node`, `labelkit-python` | Thin wrappers over `labelkit-ops` | Add behavior; depend on anything but `labelkit-ops` |

`crates/labelkit-ops/tests/boundaries.rs` checks each crate's labelkit dependencies against this graph.

### Extension points

- **A new model in a known family** is one registry entry: USB ids, head pins, dpi, supported media and printable band per width, feature flags (packbits, precut, P700 init). Tests iterate the registry.
- **A new protocol family** implements `Driver`. Status, capabilities and media go through the same types, so the CLI and bindings need no change.
- **A new transport** (TCP 9100, Bluetooth) implements `Transport`.

`Printer` = model + driver + transport. Callers select a printer by discovery (exactly one match, or a serial).

## Behavior carried over from the Python helper

The helper in `paxia-label-printer` (Python, 1,494 lines, 907 lines of tests) is the behavioral specification for the PT-P700. Port its behavior, not its structure:

- Exact canvas: root `viewBox="0 0 W 128"`, one unit per dot, W 1-2000, printable band per tape width; ink outside the band is an error, not silently clipped.
- SVG is self-contained: no external hrefs, data URLs, CSS imports, scripts or entities; only fonts passed explicitly load; text requires at least one font.
- Print sends the exact 1-bit pixels, never resized; external PNGs must be single-frame 1-bit at head height.
- Print requires an idle, error-free device whose loaded tape matches the raster's media; tape mismatch is refused.
- Receipts: a stable `--job-id` per print intent. A completed id is not printed again; an uncertain id (interrupted, unknown outcome) blocks retries until resolved. Never clear receipts to force a retry.
- One process prints at a time (lock).
- QR: real encoder, integer module size of at least 3 dots, 4-module quiet zone inside the band.

Dropped, because agents do it in SVG: `compose` YAML recipes and text presets. `text` keeps auto-fit with an optional `--qr`.

## New: history

Every completed print archives what is needed to reproduce it: the exact raster PNG, the source SVG and font names when given, model, media, job id, time and outcome. `history` lists and searches by text and date; `reprint <job-id> --job-id <new-id>` prints the archived raster again as a new intent. History lives in the user's state directory (`$XDG_STATE_HOME/labelkit/`), can be disabled per print (`--no-history`), and never leaves the machine.

## CLI contract

`labelkit [--json] [--serial S] <command>`. Commands: `models`, `canvas`, `render` (SVG), `text`, `status`, `print`, `job`, `history`, `reprint`. With `--json` every command prints one envelope `{ok, data | error{code, message}}`; error codes come from one registry and map to fixed exit codes. Offline commands (`models`, `canvas`, `render`, `text`, `history`) never open USB. `print --dry-run` validates without a device.

## Engineering

- Rust edition 2024, stable toolchain pinned, workspace lints at the strictness of `kiq` (pedantic, deny warnings, no unreasoned allows, function length and complexity thresholds), `unsafe_code = "forbid"` outside the bindings.
- `cargo-deny` with a license allowlist (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, Unicode, OFL for fonts): GPL dependencies fail the build, because Paxia links this into shipped binaries.
- `just setup` installs the hook; `just ci` runs format, clippy, deny, tests, binding builds and tests; the pre-commit hook runs the fast part; GitHub Actions runs `just ci` on macOS and Linux.
- Tests at contracts: protocol bytes against golden captures from the Python helper for the same raster, status decoding of real status bytes, registry completeness, render canvas and band checks, receipts state machine, CLI JSON envelopes. Hardware tests are opt-in (`LABELKIT_HW=1`).
- License MIT OR Apache-2.0. Repository `barisgit/labelkit`, private until review passes, then public.

## References

`reference.json` lists each reference and what to read it for; clones go to `.reference/` (gitignored). GPL references are read for protocol facts only; no code is copied from them.

| Reference | For |
|---|---|
| Python helper (`~/.agents/skills/paxia-label-printer/scripts`) | Behavior, tests, golden bytes for PT-P700 |
| Brother raster command reference (PT-E550W/P750W/P710BT) | Protocol |
| `ptouch-print` (C, GPL) | Model table, P700 quirks; facts only |
| `ptouch-rs` (GPL-3.0), `rust-ptouch` (MPL-2.0) | Status parsing, model ids; facts only |
| `kiq` | Rust workspace DX, lints, quality baseline, resvg use |
| `rust-js-bindings` | napi-rs and PyO3 crate layout and tests |

## Skills

- `skills/labelkit/SKILL.md` in this repo: portable, public. How an agent uses the CLI: canvas, SVG rules, preview before print, job ids and retries, history.
- Personal layer (`barisgit/capabilities`, private): where the printer is attached, house style, fonts.
- Paxia layer (`Software_Paxia_Internal_Capabilities`): when labels are printed in Paxia processes, which printer; `paxia-label-printer` becomes this thin layer pointing at labelkit.
