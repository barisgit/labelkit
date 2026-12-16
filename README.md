# ![labelkit — tape labels for USB-C and LOT 42 with a QR code](docs/artwork/labelkit.svg)

**Print the pixels you preview.** Make Brother P-touch labels from text, QR codes or SVG. Save a preview or print directly from the CLI, Python, Node.js or Rust.

[Download the CLI](https://github.com/barisgit/labelkit/releases/latest) · [Install with Nix or Cargo](docs/guide.md#install) · [Python](docs/guide.md#python) · [Node.js](docs/guide.md#nodejs) · [Rust](docs/guide.md#rust)

## Try it without a printer

Recreate the **LOT 42** label above for a PT-P700 with 24 mm tape:

```sh
labelkit text 'LOT 42' --tape 24 --qr LOT-42 --output lot.png
labelkit print lot.png --job-id lot-42 --dry-run
```

Open `lot.png` to inspect the exact 320 × 128 dots. The dry run checks the label without contacting a printer or reserving the job ID.

## Print it

Connect the PT-P700 by USB and load cutter-safe 24 mm tape. **Auto-cut is on.**

```sh
labelkit status
labelkit print lot.png --job-id lot-42
```

Lost the response? Retry with the **same job ID** and file. A completed job won’t print twice. If the result is `job_uncertain`, **stop**. That ID stays blocked. [Check the job and the physical output](docs/guide.md#print-and-retry).

## Printers

<!-- compatibility -->
| Model | USB | Bluetooth (Linux) |
| --- | --- | --- |
| Brother PT-P700 | tested | — |
| Brother PT-P710BT | untested | tested |
<!-- /compatibility -->

`tested` means someone confirmed a physical print. For the PT-P710BT, add `--model pt-p710bt` when rendering and follow the [Bluetooth setup](docs/guide.md#printers).

## More examples

- [Fit text to the tape with SVG templates](docs/guide.md#svg-templates)
- [Print a batch or add labels one at a time](docs/guide.md#batches-and-chains)
- [Find, export or reprint a past job](docs/guide.md#print-and-retry)

[Agent skill](skills/labelkit/SKILL.md) · [Contributing](AGENTS.md) · [Specification](SPEC.md) · [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) · [Font license](crates/labelkit-render/fonts/RobotoMono-OFL.txt)
