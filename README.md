# labelkit

Label printers as a library. Agents or programs draw a label as SVG on an exact canvas; labelkit rasterizes it at head resolution, prints the exact pixels at most once per job id, and keeps a history that reproduces any label.

```mermaid
flowchart LR
  A["canvas --tape 12 --length-mm 40"] --> B["SVG on that viewBox"]
  B --> C["render: 1-bit preview PNG"]
  C --> D["print --job-id ID"]
  D --> E["receipt + history"]
  E --> F["reprint ID --job-id NEW"]
```

## Install

With Nix flakes, run once or install into your profile:

```sh
nix run github:barisgit/labelkit -- --json models
nix profile add github:barisgit/labelkit
```

The flake packages the pinned CLI release, not the current Rust checkout. It supports `aarch64-darwin`, `aarch64-linux` and `x86_64-linux`. For Home Manager use `inputs.labelkit.packages.${pkgs.stdenv.hostPlatform.system}.default` with `labelkit.url = "github:barisgit/labelkit"` in your flake inputs. Use `cargo run -p labelkit-cli -- --help` to test local source changes.

Download the binary for your machine from [GitHub Releases](https://github.com/barisgit/labelkit/releases/latest) and check it against `SHA256SUMS`. For example, on 64-bit Raspberry Pi OS:

```sh
mkdir -p "$HOME/.local/bin"
install -m 755 labelkit-aarch64-unknown-linux-gnu "$HOME/.local/bin/labelkit"
"$HOME/.local/bin/labelkit" --json models
```

The other builds are `labelkit-x86_64-unknown-linux-gnu` (Linux) and `labelkit-aarch64-apple-darwin` (Apple Silicon, unsigned). Put the install directory on `PATH`. To build from a checkout, use `cargo install --locked --path crates/labelkit-cli`. No printer is needed to render or dry-run a label.

## Printer compatibility

<!-- compatibility -->
| Model | USB | Bluetooth (Linux) |
| --- | --- | --- |
| Brother PT-P700 | tested | — |
| Brother PT-P710BT | untested | tested |
<!-- /compatibility -->

`tested` means a human confirmed a physical print. `untested` means implemented without that confirmation, even if status works. `broken` means known not to work. A dash means unsupported. Run `just compatibility` after changing the registry.

Auto-cut is enabled. Use cutter-safe tape such as standard laminated TZe. Do not load specialty stock that requires manual cutting; the printer’s width report cannot distinguish it.

USB discovery is the default. On Linux, use the Bluetooth Classic address from `bluetoothctl devices` in the same `serial` argument used by the CLI and bindings. The model determines the RFCOMM channel and printable bands. Replace the example address and use the same selector for status, print and reprint.

```sh
labelkit --serial bt:pt-p710bt:AA:BB:CC:DD:EE:FF status
labelkit text "Sample" --model pt-p710bt --tape 24 --output sample.png
labelkit --serial bt:pt-p710bt:AA:BB:CC:DD:EE:FF print sample.png --job-id sample-1 --dry-run
```

## CLI

```sh
labelkit canvas --tape 12 --length-mm 40            # viewBox and printable band
labelkit render label.svg --tape 12 --font Inter.ttf # preview PNG path
labelkit text "Xanthan Gum" --tape 12 --qr LOT-42    # text shortcut
labelkit print preview.png --job-id lot-42 --dry-run # validate offline
labelkit print preview.png --job-id lot-42           # print once
labelkit history xanthan --since 2026-01-01
labelkit reprint lot-42 --job-id lot-42-again
```

`--json` prints one envelope per command: `{"ok":true,"data":...}` or `{"ok":false,"error":{"code","message","hint"}}`. Exit codes: 2 usage, 3 input, 4 device, 5 uncertain outcome, 1 internal. Receipts and history live in `$XDG_STATE_HOME/labelkit/` and never leave the machine.

## Separate labels without repeated leader feed

Available since 0.2.0. Batch and chain cuts were physically verified on the PT-P710BT over Bluetooth. Run all print commands on the same host under one shared printer account (for example via SSH), with the same `XDG_STATE_HOME`. The journal defaults to `~/.local/state/labelkit` and is private to that account. Separate login accounts do not share chain locks or receipts by default. During a chain, older clients sharing it are blocked at receipt insertion, but cannot continue or finish it.

**Known list:** `labelkit batch a.png b.png --job-id pair-1` requests a cut between pages in one job. All previews must use the same model and tape. Page order matters. `reprint pair-1 --job-id pair-2` repeats the entire batch. If interrupted, inspect the output: some pages may already have printed. Never automatically resubmit a partial batch.

**Labels arriving one at a time:** choose a unique chain name and an explicit USB serial or Bluetooth selector. Chain mode requests that the printer release the previous label and hold the last one until you finish. Verify behavior on your printer before production use:

```sh
labelkit --serial SERIAL print a.png --chain bench-42 --job-id a-1
labelkit --serial SERIAL print b.png --chain bench-42 --job-id b-1
labelkit --serial SERIAL finish c.png --chain bench-42 --job-id c-1
```

If no more pages remain, manually feed and cut (on the powered PT-P710BT, press the power button twice quickly). Only then run `labelkit confirm-cut --chain bench-42 --last-job b-1` with the actual tail ID. This only releases the reservation; it never moves tape or clears an uncertain receipt. The reservation blocks other jobs in this journal, even after a process exits. Never change tape or printers mid-chain. Hardware minimum label lengths still apply.

## Library and bindings

Rust: depend on `labelkit-ops` (see `examples/test-station`). Node (`crates/labelkit-node`, napi-rs) and Python (`crates/labelkit-python`, PyO3) expose the same functions: `models`, `canvas`, `text`, `renderSvg`/`render_svg`, `loadPng`/`load_png`, `print`/`print_label`, `reprint`, `status`, `job`, `history`. For sequences, use `printPages`/`print_pages` with a list of previews, a job ID and optional `chain` and `finish` options. `confirmCut`/`confirm_cut` acknowledges a manual cut. Errors carry the same `code`.

Agents: `skills/labelkit/SKILL.md`.

## Development

`just setup`, then `just ci`. See `AGENTS.md` and `SPEC.md`.

## License

MIT OR Apache-2.0. Bundled Roboto Mono is under the SIL Open Font License (`crates/labelkit-render/fonts/RobotoMono-OFL.txt`).
