#!/usr/bin/env python3
"""Fails unless every line of OmCore's sources ran during `swift test`.

Usage: check-coverage.py <coverage.json>
The JSON file is the one `swift test --enable-code-coverage` writes; its path
is printed by `swift test --show-codecov-path`.
"""
import json
import sys

report = json.load(open(sys.argv[1]))
sources = [f for f in report["data"][0]["files"] if "/Sources/" in f["filename"]]
if not sources:
    sys.exit("no source files in the coverage report")

failed = False
for source in sources:
    lines = source["summary"]["lines"]
    print(f'{lines["covered"]:>5}/{lines["count"]:<5} {source["filename"]}')
    if lines["covered"] != lines["count"]:
        failed = True
        # Segments are [line, column, count, has_count, is_region_entry, ...].
        missed = sorted({s[0] for s in source["segments"] if s[3] and s[2] == 0})
        print(f"      lines not run: {missed}")

sys.exit("coverage is below 100%" if failed else 0)
