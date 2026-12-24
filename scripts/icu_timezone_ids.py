"""Writes php2rs_compatibility_tools::intl's data/icu_timezone_ids.txt from the recorded
answers (tests/data/timezone_locale.json): ICU's zone IDs
(IntlTimeZone::createEnumeration()), one per line, in ICU's order.

Usage: python scripts/icu_timezone_ids.py RECORDING OUT
"""

import json
import sys


def main() -> None:
    recording, out = sys.argv[1], sys.argv[2]
    with open(recording, encoding="utf-8") as f:
        data = json.load(f)
    lines = [f"# ICU {data['icu']} zone IDs, tz data {data['tz_data']} (scripts/record.sh intl-timezone-locale)"]
    lines.extend(data["time_zone_ids"])
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
