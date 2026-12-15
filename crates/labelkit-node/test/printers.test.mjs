import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

const temp = mkdtempSync(join(tmpdir(), "labelkit-printers-"));
after(() => rmSync(temp, { recursive: true, force: true }));
process.env.XDG_STATE_HOME = join(temp, "state");
process.env.XDG_CACHE_HOME = join(temp, "cache");
const kit = createRequire(import.meta.url)("../index.js");
const template = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}">{{ fit_text(name,0,printable.top,canvas.width,printable.height) }}</svg>';
const artwork = { template, variables: { name: "A&B" }, lengthMm: 50 };
const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 354 128"><rect x="20" y="60" width="40" height="8"/></svg>';

test("lazy printers and managed dry runs need neither a device nor SQLite", () => {
  const printer = new kit.Printer("offline");
  assert.equal(typeof printer.print, "function");
  assert.equal(printer.history, undefined);
  const managed = new kit.ManagedPrinter({ dryRun: true, serial: "offline" });
  const result = managed.print(artwork, "template", { tape: "12" });
  assert.ok(result instanceof kit.PrintResult);
  assert.ok(result.label instanceof kit.Preview);
  assert.equal(result.receipt, null);
  assert.equal(result.outcome.dry_run, true);
  assert.equal(result.labels.length, 1);
  assert.match(result.label.svg(), /A&amp;B/);
  assert.deepEqual(result.label.png(), kit.renderTemplate(template, "12", 50, artwork.variables).png());
  const prepared = managed.print(result.label, "prepared").label;
  assert.equal(prepared.svg(), result.label.svg());
  assert.deepEqual(printer.render(prepared).png(), prepared.png());
  assert.deepEqual(printer.render(prepared.png()).png(), prepared.png());
  assert.throws(() => managed.print(prepared, "wrong-tape", { tape: "9" }), { code: "media_conflict" });
  const raw = managed.print(svg, "svg", { tape: "12" }).label;
  assert.equal(raw.svg(), svg);
  const loaded = managed.print(raw.png(), "png").label;
  assert.deepEqual(readFileSync(loaded.save(join(temp, "saved.png"))), raw.png());
  const batch = managed.printPages([prepared, loaded], "batch");
  assert.equal(batch.label, null);
  assert.deepEqual(batch.labels.map(p => p.info().digest), [prepared.info().digest, raw.info().digest]);
  assert.equal(batch.outcome.mode, "batch");
  assert.equal(managed.printPages([prepared], "tail", { chain: "strip", finish: true }).outcome.mode, "finish");
  assert.throws(() => managed.print(artwork, "no-tape"), /tape/i);
  assert.throws(() => managed.print(prepared, "!"), { code: "invalid_job_id" });
  assert.ok(!existsSync(join(temp, "state", "labelkit")));
});

test("managed journal methods share the existing job API", () => {
  const managed = new kit.ManagedPrinter({ dryRun: true });
  assert.deepEqual(managed.history(), []);
  assert.throws(() => managed.job("absent"), { code: "job_not_found" });
  assert.throws(() => managed.reprint("absent", "retry"), /absent/);
});
