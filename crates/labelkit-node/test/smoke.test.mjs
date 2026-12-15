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

test("page sequences validate offline without recording a job", () => {
  const first = labelkit.text("First", "12");
  const second = labelkit.loadPng(labelkit.text("Second", "12").png());
  const dryRun = { dryRun: true, noHistory: true };
  const chain = { ...dryRun, serial: "offline-serial", chain: "offline-chain" };

  const batch = labelkit.printPages([first, second], "offline-batch", dryRun);
  assert.equal(batch.job_id, "offline-batch");
  assert.equal(batch.dry_run, true);
  assert.equal(batch.printer_checked, false);
  assert.equal(batch.mode, "batch");
  assert.deepEqual(batch.pages.map((page) => page.digest), [first.info().digest, second.info().digest]);
  const step = labelkit.printPages([first], "offline-chain-1", chain);
  assert.equal(step.mode, "chain");
  assert.equal(step.chain, "offline-chain");
  const finish = labelkit.printPages([second], "offline-chain-2", { ...chain, finish: true });
  assert.equal(finish.mode, "finish");
  assert.equal(finish.chain, "offline-chain");

  assert.throws(() => labelkit.printPages([first], "bad-batch", dryRun), { code: "invalid_sequence" });
  assert.throws(() => labelkit.printPages([first, second], "bad-chain", chain), { code: "invalid_sequence" });
  assert.throws(() => labelkit.printPages([first], "no-serial", { ...dryRun, chain: "offline-chain" }), {
    code: "invalid_sequence",
  });
  assert.throws(() => labelkit.printPages([first, second], "no-chain", { ...dryRun, finish: true }), {
    code: "invalid_sequence",
  });
  assert.ok(!existsSync(join(temp, "state", "labelkit")), "dry runs write no state");
});

test("cut confirmation reports an invalid last job id", () => {
  assert.throws(() => labelkit.confirmCut("offline-chain", "!"), { code: "invalid_job_id" });
});

test("errors carry the labelkit code", () => {
  assert.throws(() => labelkit.canvas("13", 50), { code: "unknown_media" });
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 128"><text y="70">A</text></svg>';
  assert.throws(() => labelkit.renderSvg(svg, "24"), { code: "font_required" });
  assert.throws(() => labelkit.job("never-printed"), { code: "job_not_found" });
  assert.deepEqual(labelkit.history({ query: "nothing" }), []);
});

test('template expansion and archive lookup are offline', () => {
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}">{{ fit_text(name,0,printable.top,canvas.width,printable.height) }}</svg>';
  const preview = labelkit.renderTemplate(svg, '9', 50, {name: 'A&B'});
  assert.ok(preview.png().length > 100);
  assert.throws(() => labelkit.renderTemplate(svg, '9', 50, {}), {code: 'invalid_template'});
  assert.throws(() => labelkit.exportPng('absent-template-job'), /absent-template-job/);
});
