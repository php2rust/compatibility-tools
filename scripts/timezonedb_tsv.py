"""Writes php2rs_compatibility_tools::date's data/timezonedb.tsv from the recorded
listIdentifiers() answers (tests/data/list_identifiers.json): one line per
identifier of PHP's timezone index, in PHP's order, with "1" when
listIdentifiers(ALL) lists it, the country PER_COUNTRY lists it under, and
what getLocation() answers: country_code, latitude, longitude and comments
(four empty columns for false).

Usage: python scripts/timezonedb_tsv.py RECORDING OUT
"""

import json
import sys


def main() -> None:
    recording, out = sys.argv[1], sys.argv[2]
    with open(recording, encoding="utf-8") as f:
        data = json.load(f)
    canonical = next(g["ids"] for g in data["groups"] if g["group"] == 2047)
    canonical = set(canonical)
    country = {}
    for code, ids in data["countries"].items():
        for identifier in ids:
            if identifier in country:
                raise SystemExit(f"{identifier} is listed under two countries")
            country[identifier] = code
    lines = [f"# PHP {data['version']} timezone index (scripts/record.sh date-list-identifiers)"]
    for identifier in data["all_with_bc"]:
        flag = "1" if identifier in canonical else "0"
        location = data["locations"][identifier]
        if location is False:
            columns = ["", "", "", ""]
        else:
            columns = [location["country_code"], repr(float(location["latitude"])), repr(float(location["longitude"])), location["comments"]]
        if any("\t" in c or "\n" in c for c in columns):
            raise SystemExit(f"{identifier}: a tab or newline in its location")
        lines.append("\t".join([identifier, flag, country.get(identifier, ""), *columns]))
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
