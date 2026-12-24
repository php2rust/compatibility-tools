"""Write crates/php2rs-compatibility-tools/data/intl_format/number_approximately.tsv from the recorded answers
in crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json (scripts/record.sh intl-format-getters,
"approximately"): one line per locale ICU 78.3 ships whose approximately
sign (what "~" in an affix formats to) is not "~", the locale then the
sign, tab-separated.

Usage: python scripts/intl_format_approximately.py
"""
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = json.load(open(os.path.join(root, 'crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json'), encoding='utf-8'))
lines = []
for row in data['approximately']:
    # "a", the sign, the digit one.
    assert row['literal'] == row['pattern'] and row['literal'].startswith('a'), row
    sign = row['literal'][1:-1]
    assert sign and '\t' not in sign, row
    if sign != '~':
        lines.append(row['locale'] + '\t' + sign)
with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/number_approximately.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.write('\n'.join(lines) + '\n')
print('number_approximately.tsv', len(lines), 'locales')
