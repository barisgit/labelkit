# ![labelkit — tape labels for USB-C and LOT 42 with a QR code](docs/artwork/labelkit.svg)

**Print the pixels you preview.** Turn text, QR codes or SVG into a 1-bit PNG at your Brother P-touch printer’s native resolution. Send that PNG without resizing it, retry by job ID, or recover the original pixels from local history.

[Install](#install) · [Printers](#printers) · [SVG templates](#svg-templates) · [Batches and chains](#batches-and-chains) · [Rust, Python and Node](#libraries) · [Agent skill](skills/labelkit/SKILL.md)

## Try it without a printer

Make the **LOT 42** label above for a PT-P700 with 24 mm tape:

```sh
labelkit text 'LOT 42' --tape 24 --qr LOT-42 --output lot.png
labelkit print lot.png --job-id lot-42 --dry-run
```

Open `lot.png`. It’s **320 × 128 dots** at 180 dpi. The dry run checks the file without contacting a printer, reserving the ID or writing history. Use a new output path on each render; labelkit won’t overwrite your work.

## Install

Linux builds require glibc 2.30 or newer. Download the binary for your machine and `SHA256SUMS` from [GitHub Releases · v0.3.0](https://github.com/barisgit/labelkit/releases/tag/v0.3.0). Verify the checksum before installing.

| Platform | Binary |
| --- | --- |
| macOS · Apple Silicon, unsigned | `labelkit-aarch64-apple-darwin` |
| Linux · x86-64 | `labelkit-x86_64-unknown-linux-gnu` |
| Linux · ARM64, including 64-bit Raspberry Pi OS | `labelkit-aarch64-unknown-linux-gnu` |

For example, on ARM64 Linux, from the download directory:

```sh
binary=labelkit-aarch64-unknown-linux-gnu
grep " $binary\$" SHA256SUMS | sha256sum --check - &&
  mkdir -p "$HOME/.local/bin" &&
  install -m 755 "$binary" "$HOME/.local/bin/labelkit"
export PATH="$HOME/.local/bin:$PATH"
labelkit --version
```

**From source**, run `cargo install --locked --path crates/labelkit-cli` at the repository root. To try the checkout without installing, use `cargo run --locked -p labelkit-cli -- --help`.

<details>
<summary>Nix flakes and Home Manager</summary>

The flake packages a pinned release binary, not the current checkout. Check its version before using v0.3.0 features. It supports `aarch64-darwin`, `aarch64-linux` and `x86_64-linux`.

```sh
nix run github:barisgit/labelkit -- --version
nix profile add github:barisgit/labelkit
```

For Home Manager, add `labelkit.url = "github:barisgit/labelkit";` to your flake inputs and `inputs.labelkit.packages.${pkgs.stdenv.hostPlatform.system}.default` to `home.packages`.

</details>

## Printers

<!-- compatibility -->
| Model | USB | Bluetooth (Linux) |
| --- | --- | --- |
| Brother PT-P700 | tested | — |
| Brother PT-P710BT | untested | tested |
<!-- /compatibility -->

`tested` means a person confirmed a physical print. `untested` means implemented but not print-confirmed, `broken` means known to fail, and a dash means unsupported.

USB discovery expects one matching printer. Use `--serial SERIAL` to choose one. `labelkit models` lists printable bands and tape widths. Offline rendering defaults to `pt-p700`; for the PT-P710BT, pass `--model pt-p710bt` because the bands differ.

<details>
<summary>PT-P710BT over Bluetooth Classic on Linux</summary>

Replace the address with the one from `bluetoothctl devices`. Use the same selector for status, print and reprint. The model selects the RFCOMM channel.

```sh
printer=bt:pt-p710bt:AA:BB:CC:DD:EE:FF
labelkit --serial "$printer" status
labelkit text 'USB-C' --model pt-p710bt --tape 12 --output cable.png
labelkit --serial "$printer" print cable.png --job-id cable-1 --dry-run
```

</details>

## Print and retry

**Auto-cut is on.** Use cutter-safe tape such as standard laminated TZe. The printer reports width, not whether the stock requires manual cutting.

Check the loaded tape with `labelkit status`. Once you’ve reviewed `lot.png` and want a physical copy, send it:

```sh
labelkit print lot.png --job-id lot-42
```

Keep one job ID per intended copy. The CLI and `ManagedPrinter` share a local SQLite journal.

| Situation | What to do |
| --- | --- |
| Lost the response | Retry the same job ID and pixels. A completed job returns `no_op: true`. |
| Changed the artwork | Changed pixels conflict with the old ID. Review the new preview before starting a new job. |
| Uncertain outcome (exit 5) | Stop. Check `labelkit job lot-42` and the physical output. Never change IDs just to bypass a blocked retry. |
| Want another copy | Use `labelkit reprint lot-42 --job-id lot-42-copy` to print the archived pixels. |

Search or recover artwork offline, even after the template or fonts change:

```sh
labelkit history LOT --since 2026-01-01
labelkit export lot-42 --page 1 --output archived.png
```

Pages start at 1. `--no-history` skips archiving, not the receipt. Keep all writers on one host under one account using the same `$XDG_STATE_HOME/labelkit/` (default `~/.local/state/labelkit/`). Separate journals don’t share locks or retry protection.

## SVG templates

Start with [tag.svg.j2](skills/labelkit/templates/tag.svg.j2). It measures the actual glyphs and fits one line inside the printable band. From the repository root:

```sh
tag=skills/labelkit/templates/tag.svg.j2
labelkit render "$tag" --tape 9 --length-mm 50 --var 'name=A&B' --output tag.png
printf 'name\nA-001\nA-002\n' > tags.csv
labelkit render "$tag" --tape 12 --data tags.csv --output previews
labelkit batch previews/*.png --job-id tags-01 --dry-run
```

The CSV produces `previews/0001.png` and `previews/0002.png` in row order. Inspect them before sending the batch. For trusted artwork that needs no preview, `print` also accepts an SVG or a single template row:

```sh
labelkit print "$tag" --var name=A01 --job-id tag-01 --tape 9 --dry-run
```

Live direct printing can detect model and tape. Specify `--model` and `--tape` to require an exact match. For approval workflows, always send the **reviewed PNG** rather than rendering again.

<details>
<summary>Draw your own SVG or write a data-driven template</summary>

```sh
labelkit canvas --tape 12 --length-mm 40
labelkit render label.svg --tape 12 --font Inter.ttf --output label.png
```

- **Geometry:** the PT-P700 example gives `viewBox="0 0 283 128"`. One unit is one printer dot. Keep all ink in the printable band, rows 26–101. Use self-contained SVGs. Plain SVG text needs explicit `--font` files; repeat the flag to add fonts.
- **Templates:** `.j2`, `--var`, `--data` or `--length-mm` selects template mode. Defaults: 50 mm content length and bundled Roboto Mono. Available geometry: `canvas.view_box`, `canvas.width`, `canvas.height`, `printable.top`, `printable.height`, `tape.mm`, `dpi`.
- **Text:** `{{ fit_text(name, x, y, width, height) }}` centers a string in the box using the first font. Format numbers explicitly. Ink under five dots high is rejected. Leave margins, avoid `!important` overrides and inspect glyphs at output size.
- **Data:** `--var key=value` supplies strings. `--data` accepts one JSON object. With `render`, a JSON array or header CSV creates a new directory only after all 1–1000 pages succeed (`data.pages` in JSON mode). CSV values stay strings, preserving leading zeroes. Duplicate keys or headers are errors. Common `--var` fields cannot override data or geometry.
- **Trust:** MiniJinja XML-escapes interpolated values and rejects undefined variables. There’s no filesystem loader, but this isn’t a sandbox. Use trusted templates only. Expanded SVGs undergo the same checks as raw artwork.

</details>

## Batches and chains

Save the repeated leader feed while keeping labels separate. Both modes were physically verified on the PT-P710BT over Bluetooth.

**Know the whole list?** `batch` takes two or more PNGs for the same model and tape, requests a cut between pages and records one ordered job. Reprinting repeats the whole batch. If interrupted, inspect the output: some pages may already have printed. Never automatically resubmit a partial batch.

**Getting one label at a time?** Start a named chain with an explicit USB serial or Bluetooth selector. Each step requests release of the previous label while holding the latest. `finish` prints the last real label, feeds and cuts. These commands **print**:

```sh
labelkit --serial SERIAL print a.png --chain bench-42 --job-id a-1
labelkit --serial SERIAL print b.png --chain bench-42 --job-id b-1
labelkit --serial SERIAL finish c.png --chain bench-42 --job-id c-1
```

Keep the same printer, tape and journal throughout. An open chain blocks unrelated jobs even after the process exits. Older clients sharing the journal cannot continue or finish it. Hardware minimum lengths still apply.

If you stop after `b-1`, **manually feed and cut first** (on a powered PT-P710BT, press the power button twice quickly). Then run `labelkit confirm-cut --chain bench-42 --last-job b-1` with the actual tail ID. It releases the reservation only; it never moves tape or clears an uncertain receipt.

## Libraries

Use **`ManagedPrinter`** for CLI-compatible job IDs, replay protection, history and chain locks. Choose **`Printer`** only when your application coordinates writers and handles unknown outcomes: every call can print, with no SQLite journal, lock or automatic retry. Don’t mix them on a shared device without external coordination.

Both connect lazily and accept prepared labels without rerendering. These examples validate the same LOT 42 label offline.

### Python · `labelkit-print`

```sh
python -m pip install labelkit-print==0.3.0
```

```python
import labelkit_print as lk

label = lk.text("LOT 42", "24", qr="LOT-42")
printer = lk.ManagedPrinter(dry_run=True)
result = printer.print(label, job_id="lot-42")
assert result.label.png() == label.png() and result.receipt is None
```

### Node.js · `labelkit-print`

```sh
npm install labelkit-print@0.3.0
```

```js
const { ManagedPrinter, text } = require('labelkit-print');

const label = text('LOT 42', '24', { qr: 'LOT-42' });
const printer = new ManagedPrinter({ dryRun: true });
const result = printer.print(label, 'lot-42');
console.log(result.label.info());
```

### Rust · `labelkit-ops`

```sh
cargo add labelkit-ops@0.3.0
```

```rust
use labelkit_ops::{Fonts, Label, ManagedPrinter, labelkit::{Result, models}, text};

fn main() -> Result<()> {
    let model = models::default_model();
    let preview = text(model, model.media("24")?, "LOT 42", Some("LOT-42"), &Fonts::bundled())?;
    let printer = ManagedPrinter::connect(None)?.dry_run(true);
    let result = printer.print(&Label::from(preview), "lot-42")?;
    assert!(result.receipt.is_none());
    Ok(())
}
```

See the [test station](examples/test-station) for a downstream Rust application. From a checkout, `just setup` prepares dependencies; `just node` and `just python` build and test the [Node](crates/labelkit-node) and [Python](crates/labelkit-python) bindings. The distribution name for both is `labelkit-print`, not `labelkit`.

<details>
<summary>Prepared artwork, results and automation</summary>

- In Rust, `Artwork::template(source, &fields)` accepts one JSON object. Use `printer.render(artwork)?` for current stock, then `printer.print(&label, job_id)?` on a managed printer or `printer.print(&label)?` on a stateless one.
- `result.labels` preserves print order. Rust’s `result.label()` returns `None` for multi-page batches. Use `.png()`, `.svg()` or `.save(...)` on demand. Imported PNGs retain their original bytes. A matching managed replay returns the archived artwork when available.
- Python and Node expose `models`, `canvas`, `text`, `render_svg` / `renderSvg`, `render_template` / `renderTemplate`, `load_png` / `loadPng`, `print_label` / `print`, `print_pages` / `printPages`, `confirm_cut` / `confirmCut`, `export_png` / `exportPng`, `status`, `job`, `history` and `reprint`. Errors share the same `code`.
- `labelkit --json …` emits one envelope: `{"ok":true,"data":…}` or `{"ok":false,"error":{"code":…, "message":…, "hint":…}}`. Exit codes: `1` internal, `2` usage, `3` input, `4` device, `5` uncertain outcome.

</details>

## Development

Run `just setup`, then `just ci`. Tests never print. After changing the printer registry, run `just compatibility` to regenerate the table. See the [specification](SPEC.md) and [contributor instructions](AGENTS.md).

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). Bundled Roboto Mono is licensed under the [SIL Open Font License](crates/labelkit-render/fonts/RobotoMono-OFL.txt).
