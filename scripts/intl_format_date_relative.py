"""Write crates/php2rs-compatibility-tools/data/intl_format/date_relative.tsv from the recorded answers in
crates/php2rs-compatibility-tools/tests/intl_format/data/date_relative.json (scripts/record.sh
intl-format-date-relative).

One line per locale ICU 78.3 ships: the locale, how the date ({1}) and the
time ({0}) are joined for the date types RELATIVE_FULL, RELATIVE_LONG,
RELATIVE_MEDIUM and RELATIVE_SHORT, then the words for the days -3 to 3
(empty: none), tab-separated. A locale whose values are its truncation
parent's has the locale alone.

Usage: python scripts/intl_format_date_relative.py
"""
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'crates/php2rs-compatibility-tools')


def load(name):
    with open(os.path.join(root, 'tests/intl_format/data', name), encoding='utf-8') as f:
        return json.load(f)


# The 25 patterns of date type x time type (NONE, FULL, ... SHORT).
styles = {s['locale']: s['patterns'] for s in load('date.json')['styles']}
rows = {}
for locale, patterns, days, _ in load('date_relative.json')['locales']:
    joins = []
    for date in range(4):
        date_pattern, *with_time = patterns[date * 5:date * 5 + 5]
        assert date_pattern == styles[locale][(date + 1) * 5], locale
        joined = set()
        for time, pattern in enumerate(with_time):
            time_pattern = styles[locale][time + 1]
            assert pattern.count(date_pattern) == pattern.count(time_pattern) == 1, locale
            joined.add(pattern.replace(date_pattern, '{1}').replace(time_pattern, '{0}'))
        assert len(joined) == 1, locale
        joins += joined
    assert days[:2] == days[-2:] == [None, None], locale
    rows[locale] = joins + [word or '' for word in days[2:-2]]


def parent_row(locale):
    while '_' in locale:
        locale = locale.rsplit('_', 1)[0]
        if locale in rows:
            return rows[locale]
    return None


lines = [locale if parent_row(locale) == row else '\t'.join([locale] + row) for locale, row in rows.items()]
with open(os.path.join(root, 'data/intl_format/date_relative.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print(len(lines), 'locales,', sum('\t' in line for line in lines), 'with their own words')
