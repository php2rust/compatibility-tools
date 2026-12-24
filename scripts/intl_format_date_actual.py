"""Write crates/php2rs-compatibility-tools/data/intl_format/date_actual.tsv from the recorded answers in
crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json (scripts/record.sh intl-format-getters).

One line per locale ICU 78.3 ships whose IntlDateFormatter::getLocale()
(the actual locale, the one ICU found the date patterns in) is not the
locale itself: the locale, a tab, the actual locale. getLocale() is the
same for every date and time type but NONE/NONE (`root`).

Usage: python scripts/intl_format_date_actual.py
"""
import json
import os

root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = json.load(open(os.path.join(root, 'crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json'), encoding='utf-8'))
lines = [f"{r['locale']}\t{r['keyword_locale']}\n" for r in data['gregorian_keyword'] if r['keyword_locale'] != r['locale']]
with open(os.path.join(root, 'crates/php2rs-compatibility-tools/data/intl_format/date_actual.tsv'), 'w', encoding='utf-8', newline='') as f:
    f.writelines(lines)
print(len(lines), 'locales')
