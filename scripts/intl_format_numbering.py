"""Write crates/php2rs-compatibility-tools/data/intl_format/numbering_systems.tsv and numbering_locales.tsv
from the recorded answers in
crates/php2rs-compatibility-tools/tests/intl_format/data/numbering.json (scripts/record.sh intl-format-numbering),
and take the values per locale and system ("own", which are large) out of
that file.

numbering_systems.tsv: one line per numbering system with ten digits: its
name and its digits.

numbering_locales.tsv: what `@numbers=<system>` changes in a locale's
number data besides the zero digit. First the changes, one per line that
starts with a tab: INDEX=value for each changed value (0 to 3 the patterns,
4 to 21 the symbols, 22 the approximately sign, as in number_formats.tsv),
numbered from 0 in their order (0 changes nothing). Then one line per
locale: the locale, the number of the change most systems make there, and
SYSTEM=number for each other system; a locale alone has its truncation
parent's.

Usage: python scripts/intl_format_numbering.py (once after each recording)
"""
import collections
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'crates/php2rs-compatibility-tools')
data = json.load(open(os.path.join(root, 'tests/intl_format/data/numbering.json'), encoding='utf-8'))
own = data.pop('own')


def write(name, lines):
    with open(os.path.join(root, name), 'w', encoding='utf-8', newline='') as f:
        f.write('\n'.join(lines) + '\n')
    print(name, len(lines), 'lines')


changes = {(): 0}
locales = {}
for locale, system, values in own:
    values = {int(k): v for k, v in (values.items() if isinstance(values, dict) else enumerate(values))}
    # The zero digit is the system's.
    if 8 in values:
        assert values.pop(8) == data['systems'][system][0], (locale, system)
    assert all('\t' not in v and '\n' not in v for v in values.values()), (locale, system)
    change = tuple(sorted(values.items()))
    locales.setdefault(locale, {})[system] = changes.setdefault(change, len(changes))

lines = ['\t' + '\t'.join(f'{k}={v}' for k, v in change) for change in changes]
rows = {}
for locale, systems in locales.items():
    most = collections.Counter(systems.values()).most_common(1)[0][0]
    rows[locale] = [str(most)] + [f'{s}={n}' for s, n in systems.items() if n != most]
for locale, row in rows.items():
    parent = locale
    while '_' in parent:
        parent = parent.rsplit('_', 1)[0]
        if parent in rows:
            break
    lines.append(locale if parent != locale and rows.get(parent) == row else '\t'.join([locale] + row))
write('data/intl_format/numbering_locales.tsv', lines)
write('data/intl_format/numbering_systems.tsv', [f'{name}\t{digits}' for name, digits in data['systems'].items()])
write('tests/intl_format/data/numbering.json', [json.dumps(data, ensure_ascii=False, separators=(',', ':'))])
