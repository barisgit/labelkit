# ![labelkit — tape labels for USB-C and LOT 42 with a QR code](docs/artwork/labelkit.svg)

**Print the pixels you preview.** Make Brother P-touch labels from text, QR codes or SVG. Save a preview or print directly from the CLI, Python, Node.js or Rust.

[Install the CLI](docs/guide.md#install) · [Python](docs/guide.md#python) · [Node.js](docs/guide.md#nodejs) · [Rust](docs/guide.md#rust)

## Printers

<!-- compatibility -->
| Model | USB | Bluetooth (Linux) |
| --- | --- | --- |
| Brother PT-P700 | tested | — |
| Brother PT-P710BT | untested | tested |
<!-- /compatibility -->

`tested` means someone confirmed a physical print. Run `labelkit models` to see tape widths and printable areas.

## Try it without a printer

Install the command with `uv tool install labelkit-print` or `bun add -g labelkit-print`.

Recreate **LOT 42** on 24 mm tape. Pick your model first: even on the same tape, the two printers can have different printable areas.

```sh
model=pt-p710bt  # or pt-p700
labelkit text 'LOT 42' --model "$model" --tape 24 --qr LOT-42 --output lot.png
labelkit print lot.png --job-id lot-42 --dry-run
```

Open `lot.png` to inspect the exact 320 × 128 dots. The dry run checks the label without contacting a printer or reserving the job ID.

## Print it

Load cutter-safe 24 mm tape. **Auto-cut is on.** Choose one connection below and check the reported tape before running the print command.

**PT-P710BT · Bluetooth on Linux** — replace the example address with yours from `bluetoothctl devices` ([setup](docs/guide.md#printers)).

```sh
printer=bt:pt-p710bt:AA:BB:CC:DD:EE:FF
labelkit --serial "$printer" status
labelkit --serial "$printer" print lot.png --job-id lot-42
```

**PT-P700 · USB** — connect one printer and use the preview rendered with `model=pt-p700`.

```sh
labelkit status
labelkit print lot.png --job-id lot-42
```

Lost the response? Retry with the **same job ID** and file. A completed job won’t print twice. If the result is `job_uncertain`, **stop**. That ID stays blocked. [Check the job and the physical output](docs/guide.md#print-and-retry).

## More examples

- [Fit text to the tape with SVG templates](docs/guide.md#svg-templates)
- [Print a batch or add labels one at a time](docs/guide.md#batches-and-chains)
- [Find, export or reprint a past job](docs/guide.md#print-and-retry)

[Agent skill](skills/labelkit/SKILL.md) · [Contributing](AGENTS.md) · [Specification](SPEC.md) · [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) · [Font license](crates/labelkit-render/fonts/RobotoMono-OFL.txt)
