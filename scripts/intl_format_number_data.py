"""Write crates/php2rs-compatibility-tools/data/intl_format/number_formats.tsv, number_currencies.tsv and
currency_digits.tsv from the recorded answers in
crates/php2rs-compatibility-tools/tests/intl_format/data/number.json (scripts/record.sh intl-format-number).

number_formats.tsv: one line per locale ICU 78.3 ships, in ICU's order:
the locale, the patterns of NumberFormatter's DECIMAL, PERCENT, CURRENCY
and SCIENTIFIC styles, its 18 symbols (NumberFormatter's *_SYMBOL
constants, in their order) and its currency (the CURRENCY style's
CURRENCY_CODE: its region's, XXX for a locale without one),
tab-separated. A locale whose values are its
truncation parent's (fr_CA's parent is fr) has the locale alone: the
reader takes the parent's.

number_currencies.tsv: one line per locale, the locale then CODE=symbol
for each ISO 4217 code whose symbol in the locale is not the code itself,
or the locale alone where they are its truncation parent's.

number_currency_formats.tsv: one line per locale, the locale then
CODE=decimal=grouping for each currency with its own separators there,
or the locale alone where they are its truncation parent's.

currency_digits.tsv: CODE<tab>digits for each code ICU does not format
with 2 fraction digits.

Usage: python scripts/intl_format_number_data.py
"""
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = json.load(open(os.path.join(root, 'crates/php2rs-compatibility-tools/tests/intl_format/data/number.json'), encoding='utf-8'))


def parent_row(locale, rows):
    while '_' in locale:
        locale = locale.rsplit('_', 1)[0]
        if locale in rows:
            return rows[locale]
    return None


def write(name, order, rows, fields):
    lines = []
    for loc in order:
        row = rows[loc]
        if parent_row(loc, rows) == row:
            lines.append(loc)
        else:
            values = fields(row)
            assert all('\t' not in v and '\n' not in v for v in values), loc
            lines.append('\t'.join([loc] + values) if values else loc + '\t')
    with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format', name), 'w', encoding='utf-8', newline='') as f:
        f.write('\n'.join(lines) + '\n')
    print(name, len(lines), 'locales,', sum(1 for l in lines if '\t' in l), 'with their own values')


order = [l['locale'] for l in data['locales']]
formats = {l['locale']: l['patterns'] + l['symbols'] + [l['currency']] for l in data['locales']}
assert all(len(r) == 23 for r in formats.values())
write('number_formats.tsv', order, formats, lambda r: r)

currencies = {c['locale']: c['symbols'] or {} for c in data['currencies']}
for row in currencies.values():
    assert all(len(code) == 3 for code in row)
write('number_currencies.tsv', order, currencies, lambda r: [f'{k}={v}' for k, v in sorted(r.items())])

currency_formats = {f['locale']: f['formats'] or {} for f in data['formats']}
for row in currency_formats.values():
    assert all('=' not in d + g for d, g in row.values())
write('number_currency_formats.tsv', order, currency_formats, lambda r: [f'{k}={d}={g}' for k, (d, g) in sorted(r.items())])

lines = []
for code, (digits, increment, _) in sorted(data['digits'].items()):
    assert increment == 0, code
    if digits != 2:
        lines.append(f'{code}\t{digits}')
with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/currency_digits.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print('currency_digits.tsv', len(lines), 'codes')
