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

## Library and bindings

Rust: depend on `labelkit-ops` (see `examples/test-station`). Node (`crates/labelkit-node`, napi-rs) and Python (`crates/labelkit-python`, PyO3) expose the same functions: `models`, `canvas`, `text`, `renderSvg`/`render_svg`, `loadPng`/`load_png`, `print`/`print_label`, `reprint`, `status`, `job`, `history`. Errors carry the same `code`.

Agents: `skills/labelkit/SKILL.md`.

## Development

`just setup`, then `just ci`. See `AGENTS.md` and `SPEC.md`.

## License

MIT OR Apache-2.0. Bundled Roboto Mono is under the SIL Open Font License (`crates/labelkit-render/fonts/RobotoMono-OFL.txt`).
