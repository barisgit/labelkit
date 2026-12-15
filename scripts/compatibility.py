"""Render the README matrix from the same registry clients see."""
import json
from pathlib import Path
import subprocess
import sys

readme = Path('README.md')
source = readme.read_text()
start, end = '<!-- compatibility -->', '<!-- /compatibility -->'
before, rest = source.split(start)
_, after = rest.split(end)
models = json.loads(subprocess.check_output([
    'cargo', 'run', '--locked', '--quiet', '-p', 'labelkit-cli', '--', '--json', 'models'
]))['data']
columns = {'usb': 'USB', 'bluetooth': 'Bluetooth (Linux)'}
rows = [['Model', *columns.values()], ['---'] * (1 + len(columns))]
for model in models:
    transports = model['transports']
    if transports.keys() - columns.keys():
        raise ValueError('Add a heading for the new transport')
    rows.append([model['name'], *(transports.get(key, '—') for key in columns)])
table = ''.join('| ' + ' | '.join(row) + ' |\n' for row in rows)
updated = f'{before}{start}\n{table}{end}{after}'
if '--check' in sys.argv:
    if source != updated:
        sys.exit('Stale compatibility table: run just compatibility')
else:
    readme.write_text(updated)
