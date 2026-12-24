"""Writes php2rs_compatibility_tools::date's data/abbreviations.tsv from the recorded zone
answers (tests/data/zones.json): one line per key of
DateTimeZone::listAbbreviations(), with the name new DateTimeZone($key)
gives, its UTC offset in seconds (DST included) and its DST flag.

Usage: python scripts/abbreviations_tsv.py RECORDING OUT
"""

import json
import sys


def main() -> None:
    recording, out = sys.argv[1], sys.argv[2]
    with open(recording, encoding="utf-8") as f:
        data = json.load(f)
    lines = [f"# PHP {data['version']} zone abbreviations (scripts/record.sh date-zones)"]
    for entry in data["abbreviations"]:
        if entry["text"] != entry["key"]:
            continue
        zone = entry["zone"]
        if zone.get("type") != 2:
            raise SystemExit(f"{entry['key']} is not a type 2 zone")
        winter, summer = zone["winter"], zone["summer"]
        if winter["offset"] != summer["offset"]:
            raise SystemExit(f"{entry['key']} has two offsets")
        dst = winter["format"].split(" ")[2]
        lines.append(f"{entry['key']}\t{zone['name']}\t{winter['offset']}\t{dst}")
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
