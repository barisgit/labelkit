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

Supported: Brother PT-P700 (3.5-24 mm TZe). New models are registry entries; new protocol families implement one trait.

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
