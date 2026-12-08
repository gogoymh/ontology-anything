#!/usr/bin/env python3
"""Fails when the README open-benchmark table drifts from docs/open-benchmark.json.

Each strategy row must show, in order: Re-DocRED entity F1, Re-DocRED relation F1,
KLUE-NER entity F1, CrossRE entity F1, CrossRE relation F1, RED-FM entity F1,
RED-FM relation F1 (three decimals), as `ontology_bench --compare --write` stored them.
"""

import json
import re
import sys

report = json.load(open("docs/open-benchmark.json", encoding="utf-8"))
readme = open("README.md", encoding="utf-8").read()
section = readme.split("### Public Benchmarks", 1)
if len(section) < 2:
    sys.exit("README has no '### Public Benchmarks' section")
section = section[1].split("\n### ", 1)[0]

problems = []
for row in report["rows"]:
    s = row["strategy"]
    line = next((l for l in section.splitlines() if l.startswith("|") and f"`{s}`" in l), None)
    if line is None:
        problems.append(f"no README row for {s}")
        continue
    doc = row["by_category"]["redocred"]
    ko = row["by_category"]["klue_ner"]
    cross = row["by_category"]["crossre"]
    redfm = row["by_category"]["redfm"]
    want = [
        doc["entities"]["f1"], doc["relations"]["f1"],
        ko["entities"]["f1"],
        cross["entities"]["f1"], cross["relations"]["f1"],
        redfm["entities"]["f1"], redfm["relations"]["f1"],
    ]
    got = [float(x) for x in re.findall(r"\b[01]\.\d{3}\b", line)][:7]
    want = [float(f"{w:.3f}") for w in want]
    if got != want:
        problems.append(f"{s}: README shows {got}, docs/open-benchmark.json has {want}")

if problems:
    sys.exit("\n".join(problems))
print("README public benchmark table matches docs/open-benchmark.json")
