"""Write crates/php2rs-compatibility-tools/data/intl_format/date_patterns.tsv and date_gmt.tsv from the
recorded answers in crates/php2rs-compatibility-tools/tests/intl_format/data/date.json (scripts/record.sh
intl-date).

One line per locale ICU 78.3 ships, in ICU's order: the locale, then the
25 patterns of IntlDateFormatter's date type x time type (NONE, FULL,
LONG, MEDIUM, SHORT; GREGORIAN), tab-separated. A locale whose patterns
are its truncation parent's (fr_CA's parent is fr) has the locale alone:
the reader takes the parent's.

date_gmt.tsv: one line per locale, its zoneStrings gmtFormat and
hourFormat and its `z` for Europe/London in winter, or the locale alone where they are its truncation
parent's.

date_names.tsv: one line per locale, the names ICU4X has none for: the
flexible day periods (B, BBBB, BBBBB: each hour's, then noon's) and the
quarters (QQQ, QQQQ, QQQQQ, qqq, qqqq, qqqqq: Q1 to Q4), or the locale
alone where they are its truncation parent's.

Usage: python scripts/intl_format_date_patterns.py
"""
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = json.load(open(os.path.join(root, 'crates/php2rs-compatibility-tools/tests/intl_format/data/date.json'), encoding='utf-8'))
rows = {s['locale']: s['patterns'] for s in data['styles']}


def parent_row(locale, rows=rows):
    while '_' in locale:
        locale = locale.rsplit('_', 1)[0]
        if locale in rows:
            return rows[locale]
    return None


lines = []
for s in data['styles']:
    loc = s['locale']
    pats = s['patterns']
    assert all('\t' not in p and '\n' not in p for p in pats), loc
    if parent_row(loc) == pats:
        lines.append(loc)
    else:
        lines.append('\t'.join([loc] + pats))
out = os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/date_patterns.tsv')
os.makedirs(os.path.dirname(out), exist_ok=True)
with open(out, 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print(len(lines), 'locales,', sum(1 for l in lines if '\t' in l), 'with their own patterns')

gmt = {g['locale']: [g['gmt'], g['hour'], g['name']] for g in data['gmt']}
lines = []
for g in data['gmt']:
    loc = g['locale']
    row = gmt[loc]
    assert all(isinstance(v, str) and '\t' not in v and '\n' not in v for v in row), loc
    lines.append(loc if parent_row(loc, gmt) == row else '\t'.join([loc] + row))
with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/date_gmt.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print(len(lines), 'locales,', sum(1 for l in lines if '\t' in l), 'with their own GMT formats')

names = {n['locale']: n['names'] for n in data['names']}
lines = []
for n in data['names']:
    loc = n['locale']
    row = names[loc]
    assert len(row) == 99 and all(isinstance(v, str) and '\t' not in v and '\n' not in v for v in row), loc
    lines.append(loc if parent_row(loc, names) == row else '\t'.join([loc] + row))
with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/date_names.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print(len(lines), 'locales,', sum(1 for l in lines if '\t' in l), 'with their own names')
