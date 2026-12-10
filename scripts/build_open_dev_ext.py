#!/usr/bin/env python3
"""Build an extended dev split for strategy development into .cache/open-dev-ext.

The committed dev split (datasets/open/dev, 34 docs) is too small to tell a real
improvement from noise. This script takes more documents from the *dev* source files of
the same four public benchmarks (never their test files, and for KLUE-NER only the
sentences after the 40 test documents), so prompt, rule and threshold work can be
measured on ~150 documents without ever looking at the test split.

  python3 scripts/build_open_dev_ext.py
  cargo run --release --bin ontology_bench -- --dev-report --strategy <name> \
      --gold .cache/open-dev-ext/manifest.json --cassettes .cache/open-dev-ext/cassettes
"""
import json
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_open_bench as b  # noqa: E402

b.CACHE = Path(".cache/open-bench")
b.OUT = Path(".cache/open-dev-ext")
for name, url in b.DOWNLOADS.items():
    if "test" in name:
        continue  # never fetch test files
    dest = b.CACHE / name
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        print("download", url)
        b.urllib.request.urlretrieve(url, dest)

C = b.CACHE
dev = (
    b.redocred_docs(C / "dev_revised.json", 40, "dev")
    + b.klue_docs(C / "klue-ner-v1.1_dev.tsv", b.KLUE_TEST_DOCS, 30, "dev")
    + b.crossre_docs(C / "crossre_data", "dev", 0, 8, "dev")
    + b.redfm_docs(C / "redfm_data", "dev", 8, "dev")
)
b.OUT.mkdir(parents=True, exist_ok=True)
json.dump(b.SCHEMA, open(b.OUT / "schema.json", "w"), indent=1)
b.write_split("dev", dev)
m = json.load(open("datasets/open/manifest.json"))
m["splits"] = {"dev": "dev/gold.json"}
json.dump(m, open(b.OUT / "manifest.json", "w"), indent=1)
# Seed the cassette folder with the committed responses so the original dev docs replay.
cas = b.OUT / "cassettes"
cas.mkdir(exist_ok=True)
for f in Path("datasets/open/cassettes").glob("*.json"):
    if not (cas / f.name).exists():
        shutil.copy(f, cas / f.name)
orig = {d["id"]: d for d in json.load(open("datasets/open/dev/gold.json"))["docs"]}
new = {d["id"]: d for d in json.load(open(b.OUT / "dev/gold.json"))["docs"]}
same = sum(1 for k in orig if k in new and new[k]["entities"] == orig[k]["entities"])
print(f"committed dev docs reproduced: {same} / {len(orig)}")
