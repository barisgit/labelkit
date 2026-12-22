// Run with npm run pack:release on Apple Silicon after generating the workspace notices.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';

assert.equal(`${process.platform}-${process.arch}`, 'darwin-arm64');
const require = createRequire(import.meta.url);
const { name, version, description, license, repository, engines, main, types, bin } = require('./package.json');
const target = resolve('../../target');
const release = join(target, `v${version}`);
const stage = mkdtempSync(join(release, 'npm-'));
const env = {
  ...process.env,
  CARGO_TARGET_DIR: target,
  CARGO_PROFILE_RELEASE_STRIP: 'symbols',
  RUSTFLAGS: `--remap-path-prefix=${homedir()}=/build`,
};

try {
  const notices = readFileSync(join(release, 'NOTICES.txt'), 'utf8');
  assert.match(notices, /^napi /m, 'Run scripts/release.py for current binding notices');
  writeFileSync(join(stage, 'NOTICES.txt'), notices);
  for (const file of ['LICENSE-MIT', 'LICENSE-APACHE']) {
    copyFileSync(`../../${file}`, join(stage, file));
  }
  copyFileSync('README.md', join(stage, 'README.md'));
  mkdirSync(join(stage, 'bin'));
  copyFileSync(bin.labelkit, join(stage, bin.labelkit));
  const binaries = ['aarch64-apple-darwin', 'aarch64-unknown-linux-gnu', 'x86_64-unknown-linux-gnu']
    .map(triple => `labelkit-${triple}`);
  for (const file of binaries) copyFileSync(join(release, file), join(stage, 'bin', file));
  execFileSync('cargo', ['zigbuild', '--locked', '--release', '-p', 'labelkit-node',
    '--target', 'aarch64-unknown-linux-gnu.2.28', '--target', 'x86_64-unknown-linux-gnu.2.28'],
    { env, stdio: 'inherit' });
  for (const [rust, node] of [['aarch64', 'arm64'], ['x86_64', 'x64']]) {
    copyFileSync(join(target, `${rust}-unknown-linux-gnu/release/liblabelkit_node.so`),
      join(stage, `labelkit.linux-${node}-gnu.node`));
  }
  execFileSync('napi', ['build', '--platform', '--no-js', '--release', '--output-dir', stage, '--', '--locked'],
    { env, stdio: 'inherit' });

  // ld embeds the absolute build path in LC_ID_DYLIB despite rustc path remapping.
  const darwin = join(stage, 'labelkit.darwin-arm64.node');
  execFileSync('install_name_tool', ['-id', '@rpath/labelkit.darwin-arm64.node', darwin]);
  execFileSync('codesign', ['--force', '--sign', '-', darwin]);

  // Static assignments let Node expose named ESM imports from the CommonJS entry point.
  const binding = require(darwin);
  const exports = Object.keys(binding).sort().map(key => `exports.${key} = binding.${key};`);
  writeFileSync(join(stage, main), readFileSync('loader.cjs', 'utf8') + exports.join('\n') + '\n');
  const files = [main, types, 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICES.txt',
    'labelkit.darwin-arm64.node', 'labelkit.linux-arm64-gnu.node', 'labelkit.linux-x64-gnu.node',
    bin.labelkit, ...binaries.map(file => `bin/${file}`)];
  const manifest = { name, version, description, license, repository, engines, main, types, bin, files };
  writeFileSync(join(stage, 'package.json'), JSON.stringify(manifest, null, 2) + '\n');
  const [pack] = JSON.parse(execFileSync('npm', ['pack', '--json', '--ignore-scripts', '--pack-destination', release],
    { cwd: stage, encoding: 'utf8' }));
  assert.deepEqual(pack.files.map(file => file.path).sort(), [...files, 'README.md', 'package.json'].sort());

  const archive = join(release, pack.filename);
  execFileSync('npm', ['install', '--offline', '--ignore-scripts', '--no-audit', '--no-fund', '--prefix',
    join(stage, 'consumer'), archive], { stdio: 'inherit' });
  assert.equal(execFileSync(join(stage, 'consumer/node_modules/.bin/labelkit'), ['--version'], { encoding: 'utf8' }),
    `labelkit ${version}\n`);
  const kit = createRequire(join(stage, 'consumer/index.js'))(name);
  const label = kit.text('SN 0001', '24', { qr: 'https://example.com/sn/0001' });
  const printer = new kit.ManagedPrinter({ dryRun: true });
  const result = printer.print(kit.loadPng(label.png()), 'sn-0001');
  assert.equal(result.outcome.dry_run, true);
  assert.equal(result.label.info().digest, label.info().digest);
  console.log(archive, pack.integrity);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
