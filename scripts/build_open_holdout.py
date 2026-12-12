#!/usr/bin/env python3
"""Build the held-out split of the public benchmark into datasets/open-holdout.

The documents right after the committed test split, from the same four source files and
with the same mapping (the functions of scripts/build_open_bench.py):

  Re-DocRED  test_revised.json documents 60-119      (test = 0-59)
  KLUE-NER   klue-ner-v1.1_dev.tsv documents 70-109  (test = 0-39, dev = 40-69)
  CrossRE    documents 10-19 of each domain's test   (test = 0-9)
  RED-FM     documents 10-19 of each language's test (test = 0-9)

No strategy was developed or chosen on these documents. The build fails when any text is
also in datasets/open (test or dev).

  python3 scripts/build_open_holdout.py
  # record the default strategy once (OPENROUTER_API_KEY), then replay offline:
  target/release/ontology_bench --live --candidate grounded_v17 --budget-usd 2 \\
      --gold datasets/open-holdout/manifest.json --cassettes datasets/open-holdout/cassettes
  target/release/ontology_bench --accuracy --strategy grounded_v17 --no-latency \\
      --gold datasets/open-holdout/manifest.json --cassettes datasets/open-holdout/cassettes
"""
import json
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_open_bench as b  # noqa: E402

OUT = Path("datasets/open-holdout")
C = b.CACHE
b.OUT = OUT
for name, url in b.DOWNLOADS.items():
    dest = C / name
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        print("download", url, flush=True)
        urllib.request.urlretrieve(url, dest)


def after(docs, first):
    return [d for d in docs if int(d[0]["id"].rsplit("_", 1)[1]) >= first]


test = (
    after(b.redocred_docs(C / "test_revised.json", 2 * b.REDOCRED_TEST_N, "test"), b.REDOCRED_TEST_N)
    + b.klue_docs(C / "klue-ner-v1.1_dev.tsv", b.KLUE_TEST_DOCS + b.KLUE_DEV_DOCS, b.KLUE_TEST_DOCS, "test")
    + b.crossre_docs(C / "crossre_data", "test", b.CROSSRE_TEST_DOCS_PER_DOMAIN, b.CROSSRE_TEST_DOCS_PER_DOMAIN, "test")
    + after(b.redfm_docs(C / "redfm_data", "test", 2 * b.REDFM_TEST_DOCS_PER_LANG, "test"), b.REDFM_TEST_DOCS_PER_LANG)
)

committed = set()
for split in ("test", "dev"):
    for f in Path(f"datasets/open/{split}/files").glob("*.txt"):
        committed.add(f.read_text(encoding="utf-8"))
overlap = sum(1 for _, t in test if t in committed)
print("documents also in datasets/open:", overlap)
assert overlap == 0, "the held-out split must not share text with datasets/open"

OUT.mkdir(parents=True, exist_ok=True)
json.dump(b.SCHEMA, open(OUT / "schema.json", "w"), indent=1)
b.write_split("test", test)

m = json.load(open("datasets/open/manifest.json"))
notes = {
    "re-docred": "Documents 60-119 of test_revised.json: the 60 right after the committed test split (datasets/open/test).",
    "klue-ner": "klue-ner-v1.1_dev.tsv sentences, 5 per document: documents 70-109, after the test (0-39) and dev (40-69) documents of datasets/open.",
    "crossre": "Documents 10-19 of each domain's test file, after the 10 per domain in datasets/open/test.",
    "redfm": "Documents 10-19 of each language's test split, after the 10 per language in datasets/open/test.",
}
sources = []
for s in m["sources"]:
    s = dict(s)
    s["notes"] = notes[s["id"]] + " Same mapping as datasets/open (scripts/build_open_bench.py); no text is shared with datasets/open."
    sources.append(s)
manifest = {
    "dataset_name": "ontology-open-holdout",
    "version": "1.0.0",
    "schema": "schema.json",
    "splits": {"test": "test/gold.json"},
    "test_minimums": m["test_minimums"],
    "sources": sources,
}
with open(OUT / "manifest.json", "w") as f:
    json.dump(manifest, f, indent=1, ensure_ascii=False)
    f.write("\n")
print(f"wrote {len(test)} documents to {OUT}")
