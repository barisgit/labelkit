// The packaged `labelkit` command: a launcher that runs the CLI binary for this machine.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const { bin } = createRequire(import.meta.url)('../package.json');
const target = {
  'darwin-arm64': 'aarch64-apple-darwin',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'linux-x64': 'x86_64-unknown-linux-gnu',
}[`${process.platform}-${process.arch}`];

let root;
let launcher;
before(() => {
  root = mkdtempSync(join(tmpdir(), 'labelkit command '));
  mkdirSync(join(root, 'package/bin'), { recursive: true });
  mkdirSync(join(root, 'global'));
  launcher = join(root, 'package', bin.labelkit);
  copyFileSync(fileURLToPath(new URL(`../${bin.labelkit}`, import.meta.url)), launcher);
  chmodSync(launcher, 0o755);
  // Package managers link commands, sometimes through a second, relative link.
  symlinkSync(join('..', 'package', bin.labelkit), join(root, 'global/direct'));
  symlinkSync('direct', join(root, 'global/labelkit'));
});
after(() => rmSync(root, { recursive: true, force: true }));

test('runs the binary for this machine with its arguments and exit code', { skip: !target }, () => {
  const binary = join(root, 'package/bin', `labelkit-${target}`);
  writeFileSync(binary, '#!/bin/sh\nprintf "%s\\n" "$@"\nexit 7\n');
  chmodSync(binary, 0o755);
  const run = spawnSync(join(root, 'global/labelkit'), ['text', 'LOT 42', ''], { encoding: 'utf8' });
  assert.equal(run.stderr, '');
  assert.equal(run.stdout, 'text\nLOT 42\n\n');
  assert.equal(run.status, 7);
});

test('names an unsupported machine', () => {
  const tools = join(root, 'tools');
  mkdirSync(tools);
  writeFileSync(join(tools, 'uname'), '#!/bin/sh\necho Plan9\n');
  chmodSync(join(tools, 'uname'), 0o755);
  const run = spawnSync(launcher, ['--version'],
    { encoding: 'utf8', env: { ...process.env, PATH: `${tools}:${process.env.PATH}` } });
  assert.equal(run.status, 1);
  assert.match(run.stderr, /unsupported Plan9/);
});
