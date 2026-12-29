"""Write crates/php2rs-compatibility-tools/data/dom/charsets.tsv from the recorded answers in
crates/php2rs-compatibility-tools/tests/dom/data/charsets.json (scripts/record.sh dom-charsets).

One line per charset with one byte per character: its names (upper case,
comma-separated), a tab, and the characters of the bytes 0x80 to 0xFF (hex,
space-separated; "-": none; "5b4+e9.f2": put together with a byte 0xE9 or 0xF2
before it). The last two lines have only names: the
charsets iconv knows and this table does not have, and those ICU knows, as
ICU compares them (lower case, only letters and digits, no zeros in front of
a number).

Usage: python scripts/dom_charsets.py
"""
import json
import os
import re

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'crates/php2rs-compatibility-tools')
with open(os.path.join(root, 'tests/dom/data/charsets.json'), encoding='utf-8') as f:
    data = json.load(f)


def compared(name):
    """ICU's ucnv_compareNames()."""
    return re.sub(r'(?<![0-9])0+(?=[0-9])', '', re.sub(r'[^0-9A-Za-z]', '', name)).lower()


lines = []
for names, chars in data['tables'] + [[data['other'], None]]:
    assert not any(',' in name or '\t' in name for name in names)
    assert chars is None or len(chars.split(' ')) == 128
    lines.append(','.join(names) + ('' if chars is None else '\t' + chars))
lines.append(','.join(sorted({compared(name) for name in data['icu']})))
path = os.path.join(root, 'data/dom/charsets.tsv')
os.makedirs(os.path.dirname(path), exist_ok=True)
with open(path, 'w', encoding='utf-8', newline='\n') as f:
    f.write('\n'.join(lines) + '\n')
print(len(data['tables']), 'charsets written')
