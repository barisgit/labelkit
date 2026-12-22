"""Build CLI binaries, Python packages, notices and Nix pins on Apple Silicon. No uploads."""
import base64
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
VERSION = tomllib.loads(Path('Cargo.toml').read_text())['workspace']['package']['version']
DIST = ROOT / 'target' / f'v{VERSION}'
TARGETS = ['aarch64-apple-darwin', 'aarch64-unknown-linux-gnu', 'x86_64-unknown-linux-gnu']
ENV = dict(os.environ, CARGO_PROFILE_RELEASE_STRIP='symbols',
           RUSTFLAGS=f'--remap-path-prefix={Path.home()}=/build')


def build():
    for target in TARGETS:
        # The wheels carry this binary and promise glibc 2.17 (manylinux2014).
        command, abi = ('build', '') if target.endswith('darwin') else ('zigbuild', '.2.17')
        subprocess.run(['cargo', command, '--locked', '--release', '-q', '-p', 'labelkit-cli',
                        '--target', target + abi], env=ENV, check=True)
        content = (ROOT / 'target' / target / 'release/labelkit').read_bytes()
        if os.fsencode(Path.home()) + b'/' in content:
            raise ValueError(f'Local home path in {target}')
        binary = DIST / f'labelkit-{target}'
        binary.write_bytes(content)
        binary.chmod(0o755)


def notices():
    # cargo-about reads the licenses of every platform's crates, not only the built ones.
    subprocess.run(['cargo', 'fetch', '--locked'], check=True)
    report = ROOT / 'target' / 'third-party.txt'
    subprocess.run(['cargo-about', 'generate', '--locked', '--offline', '-c', 'scripts/about.toml',
                    '-o', report, 'scripts/about.hbs'], check=True)
    licenses = [Path('LICENSE-MIT'), Path('LICENSE-APACHE'),
                Path('crates/labelkit-render/fonts/RobotoMono-OFL.txt'), report]
    content = '\n\n'.join(path.read_text() for path in licenses)
    for dep in ['napi', 'pyo3', 'minijinja']:
        if f'\n{dep} ' not in content:
            raise ValueError(f'Missing license for {dep}')
    (DIST / 'NOTICES.txt').write_text(content)
    Path('crates/labelkit-python/NOTICES.txt').write_text(content)


def python_packages():
    manifest = ['-m', 'crates/labelkit-python/Cargo.toml', '-o', DIST / 'python']
    # maturin installs everything in this folder's scripts/ as commands.
    data = Path('crates/labelkit-python/labelkit_print._labelkit.data')
    (data / 'scripts').mkdir(parents=True, exist_ok=True)
    for target in TARGETS:
        shutil.copy2(DIST / f'labelkit-{target}', data / 'scripts/labelkit')
        linux = [] if target.endswith('darwin') else ['--zig', '--compatibility', 'manylinux2014']
        subprocess.run(['maturin', 'build', '--release', '--locked', '--target', target,
                        *linux, *manifest], env=ENV, check=True)
    shutil.rmtree(data)
    subprocess.run(['maturin', 'sdist', *manifest], check=True)
    [wheel] = (DIST / 'python').glob(f'*-{VERSION}-*macosx*.whl')
    shown = subprocess.check_output(['uv', 'run', '--isolated', '--no-project', '--with', wheel,
                                     'labelkit', '--version'], text=True)
    if shown != f'labelkit {VERSION}\n':
        raise ValueError(f'The wheel runs {shown!r}')


def checksums():
    path = ROOT / 'flake.nix'
    flake = re.sub(r'version = "[\d.]+";', f'version = "{VERSION}";', path.read_text(), count=1)
    lines = []
    for name in [f'labelkit-{t}' for t in TARGETS] + ['NOTICES.txt']:
        digest = hashlib.sha256((DIST / name).read_bytes())
        lines.append(f'{digest.hexdigest()}  {name}\n')
        sri = 'sha256-' + base64.b64encode(digest.digest()).decode()
        marker = r'/NOTICES\.txt' if name == 'NOTICES.txt' else 'target = "' + name[9:]
        pattern = '(' + marker + r'";\s+hash = ")[^"]+'
        flake, n = re.subn(pattern, lambda m: m[1] + sri, flake)
        if n != 1:
            raise ValueError(f'Missing or duplicate Nix entry for {name}')
    path.write_text(flake)
    (DIST / 'SHA256SUMS').write_text(''.join(lines))


if __name__ == '__main__':
    DIST.mkdir(parents=True, exist_ok=True)
    notices()
    build()
    python_packages()
    checksums()
