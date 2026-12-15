// Journey 5 (Node): render a serial + QR label, preview it, and validate the print offline.
import assert from "node:assert/strict";
import { mkdtempSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const temp = mkdtempSync(join(tmpdir(), "labelkit-node-"));
process.env.XDG_STATE_HOME = join(temp, "state");
process.env.XDG_CACHE_HOME = join(temp, "cache");
const labelkit = createRequire(import.meta.url)("../index.js");

test("models and canvas come from the registry", () => {
  assert.equal(labelkit.models()[0].id, "pt-p700");
  const cube = labelkit.models().find((model) => model.id === "pt-p710bt");
  assert.deepEqual(cube.transports, { usb: "untested", bluetooth: "tested" });
  const canvas = labelkit.canvas("12", 50);
  assert.deepEqual(canvas.pixels, [354, 128]);
  assert.equal(canvas.printable.top, 26);
});

test("serial + QR label renders, saves, and dry-runs", () => {
  const preview = labelkit.text("SN 0001", "24", { qr: "https://example.com/sn/0001" });
  const info = preview.info();
  assert.equal(info.media, "24");
  assert.equal(info.pixels[1], 128);
  assert.equal(preview.source().qr, "https://example.com/sn/0001");
  const path = preview.save(join(temp, "sn.png"));
  assert.ok(existsSync(path));
  const loaded = labelkit.loadPng(preview.png());
  assert.equal(loaded.info().digest, info.digest);
  const result = labelkit.print(loaded, "sn-0001", { dryRun: true });
  assert.equal(result.dry_run, true);
  assert.equal(result.digest, info.digest);
  assert.ok(!existsSync(join(temp, "state", "labelkit")), "dry runs write no state");
});

test("errors carry the labelkit code", () => {
  assert.throws(() => labelkit.canvas("13", 50), { code: "unknown_media" });
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 128"><text y="70">A</text></svg>';
  assert.throws(() => labelkit.renderSvg(svg, "24"), { code: "font_required" });
  assert.throws(() => labelkit.job("never-printed"), { code: "job_not_found" });
  assert.deepEqual(labelkit.history({ query: "nothing" }), []);
});
