# labelkit-print

Render a Brother P-touch label, inspect the exact PNG, then print that same raster over USB. No printer is needed to render or validate a label.

```sh
bun add labelkit-print
```

Without Bun, run `npm install labelkit-print`. For the `labelkit` command, run `bun add -g labelkit-print` or `npm install -g labelkit-print`.

```js
const { text, ManagedPrinter } = require('labelkit-print');

const label = text('SN 0001', '24', { qr: 'https://example.com/sn/0001' });
label.save('sn-0001.png'); // Creates a new file, never overwrites.

const printer = new ManagedPrinter({ dryRun: true });
const result = printer.print(label, 'sn-0001');
console.log(result.outcome.dry_run, label.info().digest);
```

For a physical print, load 24 mm tape and change the constructor to `new ManagedPrinter()`. Keep the job ID for retries; use a new ID only for a new print. Dry runs do not reserve IDs. `Printer` is stateless: every call is a new print.

Use `models()` to inspect supported printers and tape IDs. For custom artwork, `canvas('12', 50)` gives the geometry for 50 mm of content on 12 mm tape. Pass artwork to `renderSvg` or a trusted template to `renderTemplate`.

Node.js 20+ on Apple Silicon macOS or Linux x64/arm64 with glibc 2.28+. The native addons, the `labelkit` command and TypeScript declarations ship in one package. No postinstall download or Rust toolchain required.

[Printer compatibility, templates and receipts](https://github.com/barisgit/labelkit#readme) · [Source](https://github.com/barisgit/labelkit/tree/main/crates/labelkit-node)

Licensed under MIT or Apache-2.0, at your option. See `LICENSE-MIT`, `LICENSE-APACHE` and `NOTICES.txt` for license texts and third-party notices.
