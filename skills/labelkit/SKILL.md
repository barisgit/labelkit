---
name: labelkit
assets:
  - templates/tag.svg.j2
description: Design, preview, print, and reprint labels on supported label printers (Brother PT-P700 and PT-P710BT) with the labelkit CLI or its Rust, Node, and Python libraries. Use for label artwork on an exact canvas, text/QR labels, print-once job ids and retries, and finding or reprinting past labels.
---
# labelkit

Run `labelkit --help` and `labelkit <command> --help` for the current contract. Put `--json` (one envelope `{ok, data | error{code, message, hint}}`) and `--serial S` before the command. Every error carries a `hint`: follow it.

USB discovery is the default. For Linux Bluetooth, use `--serial bt:pt-p710bt:AA:BB:CC:DD:EE:FF` with the actual address for status, print and reprint. Pass `--model pt-p710bt` to canvas, text and render: printable bands differ by model. `models` shows verification per transport; only a human-confirmed print counts as `tested`.

## Design a label

1. `labelkit canvas --tape 12 --length-mm 40` gives the exact `view_box` (one unit = one printer dot, height = head pins) and the `printable` band. `labelkit models` lists tapes.
2. Write ordinary SVG on that root `viewBox`. Keep all ink inside the band; ink outside it is an error. The SVG must be self-contained: no external hrefs, data URLs, CSS imports, scripts, or entities.
3. `labelkit render label.svg --tape 12 --font FONT.ttf` (repeat `--font`; the first is the default family). Only fonts you pass load; `<text>` needs at least one. `-` reads SVG from stdin.
4. Shortcut for plain text: `labelkit text $'Line 1\nLine 2' --tape 12 [--qr PAYLOAD]` (auto-fit, bundled Roboto Mono unless `--font`).
5. Open `data.preview` (a 1-bit PNG) as an image and check glyphs, clipping, and QR quiet zones before printing. Show the full preview to the user when appearance matters.

If `render --help` lists `--var`, start from `templates/tag.svg.j2`: `labelkit render tag.svg.j2 --tape 9 --length-mm 50 --var name=A01`. Use `canvas.view_box` and `fit_text(value, x, y, width, height)` in printer dots inside `printable.top` and `printable.height`. Templates default to bundled Roboto Mono. For header CSV or a JSON array, use `--data rows.csv --output NEW_DIRECTORY`, inspect `data.pages` in order, then pass the approved PNGs to `batch`.

For QR in your own SVG, use a real encoder, integer module size of at least 3 dots on whole-dot coordinates, and a 4-module quiet zone inside the band. Decode the final PNG in software; a physical scan is still the real check.

For multiple labels, check `labelkit --help` first (v0.1.0 has no batch or chain). Use one SVG strip for manual separation. For separate cuts use `batch a.png b.png --job-id ID`: one ordered intent, one tape, one receipt. A partial batch may have printed; never resubmit automatically.

For unknown future labels use `--serial S print a.png --chain NAME --job-id A`, then the same serial and chain with fresh IDs for new labels. `finish last.png --chain NAME --job-id Z` prints the last real label with final feed and cut. Without another label, have the user manually feed and cut before `confirm-cut --chain NAME --last-job ID`. Keep one journal and upgraded clients; do not interrupt a colleague’s chain.

## Print

If `print --help` accepts artwork, a trusted, already approved SVG or `.svg.j2` can go straight to `print` with the same fonts and variables. Keep `--model` and `--tape` as constraints when stock matters. Otherwise render first and print the reviewed PNG. Never substitute freshly rendered pixels for a preview the user approved.

- Printing consumes tape: only print when the user's request covers it. A preview request is not a print request.
- `labelkit print preview.png --job-id ID --dry-run` validates offline. `labelkit print preview.png --job-id ID` prints the exact pixels, never resized.
- Choose the job id once per print intent and reuse it on every retry. A completed id returns `no_op: true` without printing. An uncertain id (`job_uncertain` or `completion_unknown`, exit 5) blocks retries: check `labelkit job ID` and ask the user whether the label came out. If it did, the job is done. If it did not and the user still wants the label, that is a new authorized intent with a new id; never pick a new id just to get around the block.
- `labelkit status` shows the loaded tape and errors. A tape mismatch is refused; ask the user to change tape rather than re-rendering for the wrong tape.

## History

`labelkit history [TEXT] [--since YYYY-MM-DD] [--until YYYY-MM-DD]` searches past prints (text, QR payload, job id). `labelkit export SOURCE-ID --page 1 --output archived.png` retrieves an exact preview without printing (pages start at 1). `labelkit reprint SOURCE-ID --job-id NEW-ID` prints the archived pixels again as a new intent; add `--dry-run` to check first. `--no-history` on `print` keeps a label out of history. History and receipts live in `$XDG_STATE_HOME/labelkit/`; do not edit or delete them.

## Libraries

Rust programs depend on `labelkit-ops`. Choose `ManagedPrinter` for shared access, chain coordination and retry protection. Stateless `Printer` has no lock or history; use only with application-owned coordination. Node and Python bindings expose the same calls (`text`, `renderSvg`/`render_svg`, `print`/`print_label`, `reprint`, `history`, ...) and raise errors with the same `code`.
