"""Decide whether the current version needs releasing. Reads only.

The GitHub release is published last, so it marks a finished version. A version that is
on a registry without one belongs to an unfinished run: only that run's own "Re-run failed
jobs" may complete it, because a new run cannot prove which commit the registry holds.
Needs GITHUB_REPOSITORY, RELEASE_SHA and GH_TOKEN; writes to GITHUB_OUTPUT when set.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.request

REPO = os.environ['GITHUB_REPOSITORY']


def version():
    """Return the shared version, or stop if any manifest disagrees."""
    python = tomllib.loads(Path('crates/labelkit-python/pyproject.toml').read_text())
    found = {
        'Cargo.toml': tomllib.loads(Path('Cargo.toml').read_text())['workspace']['package']['version'],
        'package.json': json.loads(Path('crates/labelkit-node/package.json').read_text())['version'],
        'pyproject.toml': python['project']['version'],
        'acf.yml': re.search(r'^version: (.+)$', Path('acf.yml').read_text(), re.M)[1],
    }
    if len(set(found.values())) != 1:
        sys.exit(f'::error::Versions differ: {found}')
    # The registries spell and tag pre-releases differently, so one would publish only partly.
    if not re.fullmatch(r'\d+\.\d+\.\d+', found['Cargo.toml']):
        sys.exit(f"::error::Only X.Y.Z versions are released, not {found['Cargo.toml']}")
    return found['Cargo.toml']


def crates():
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--no-deps', '--format-version', '1']))
    return [package['name'] for package in metadata['packages'] if package['publish'] is None]


def exists(url):
    request = urllib.request.Request(url, headers={'User-Agent': f'{REPO} release'})
    try:
        with urllib.request.urlopen(request, timeout=30):
            return True
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return False
        raise


def github(path, query):
    return subprocess.check_output(
        ['gh', 'api', '--paginate', f'repos/{REPO}/{path}', '--jq', query], text=True).split()


def needs_release(number):
    tag = f'v{number}'
    # Drafts are unfinished, so only a published release counts.
    if tag in github('releases', '.[] | select(.draft | not) | .tag_name'):
        return False
    pages = {
        'npm': f'https://registry.npmjs.org/labelkit-print/{number}',
        'PyPI': f'https://pypi.org/pypi/labelkit-print/{number}/json',
        **{name: f'https://crates.io/api/v1/crates/{name}/{number}' for name in crates()},
    }
    published = [name for name, url in pages.items() if exists(url)]
    if published:
        sys.exit(f'::error::{tag} is on {", ".join(published)} but has no GitHub release. '
                 "Use 'Re-run failed jobs' on the Release run that published it.")
    if f'refs/tags/{tag}' in github(f'git/matching-refs/tags/{tag}', '.[].ref'):
        [commit] = github(f'commits/refs/tags/{tag}', '.sha')
        if commit != os.environ['RELEASE_SHA']:
            sys.exit(f'::error::Tag {tag} is at {commit}, another commit; bump the version.')
    return True


if __name__ == '__main__':
    number = version()
    result = f'version={number}\nneeded={str(needs_release(number)).lower()}\n'
    print(result, end='')
    if output := os.environ.get('GITHUB_OUTPUT'):
        with open(output, 'a') as file:
            file.write(result)
