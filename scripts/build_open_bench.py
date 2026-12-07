#!/usr/bin/env python3
"""Build datasets/open: a gold split made from public, human-annotated benchmarks.

The self-authored gold set (datasets/gold) was written for this project. This one is
not: every document and every label comes from an established open benchmark, so the
scores it gives can be compared and reproduced by anyone.

Sources (downloaded once, then committed with attribution):
  * Re-DocRED (MIT, Tan et al. 2022): document-level entity + relation extraction on
    English Wikipedia abstracts. Revised DocRED labels with far fewer missing relations.
  * KLUE-NER v1.1 (CC BY-SA 4.0, Park et al. 2021): Korean named-entity recognition on
    news, Wikipedia and review sentences.

Selection is deterministic and unfiltered: the first N documents of each source file
in file order. No document is picked or dropped by how well any strategy does on it.

Usage:
  python3 scripts/build_open_bench.py --redocred-test test_revised.json \
      --redocred-dev dev_revised.json --klue-dev klue-ner-v1.1_dev.tsv
"""

import argparse
import json
import re
import shutil
import unicodedata
from pathlib import Path

OUT = Path("datasets/open")
REDOCRED_TEST_N = 60
REDOCRED_DEV_N = 8
KLUE_SENTS_PER_DOC = 5
KLUE_TEST_DOCS = 40
KLUE_DEV_DOCS = 6

TYPE_MAP = {"PER": "Person", "ORG": "Organization", "LOC": "Location"}
KLUE_TYPE_MAP = {"PS": "Person", "OG": "Organization", "LC": "Location"}

# (Wikidata property, head type, tail type) -> (relation, reversed)
REL_MAP = {
    ("P131", "Organization", "Location"): ("LOCATED_IN", False),
    ("P17", "Organization", "Location"): ("LOCATED_IN", False),
    ("P159", "Organization", "Location"): ("LOCATED_IN", False),
    ("P276", "Organization", "Location"): ("LOCATED_IN", False),
    ("P740", "Organization", "Location"): ("LOCATED_IN", False),
    ("P1001", "Organization", "Location"): ("LOCATED_IN", False),
    ("P131", "Location", "Location"): ("WITHIN", False),
    ("P17", "Location", "Location"): ("WITHIN", False),
    ("P30", "Location", "Location"): ("WITHIN", False),
    ("P706", "Location", "Location"): ("WITHIN", False),
    ("P361", "Location", "Location"): ("WITHIN", False),
    ("P150", "Location", "Location"): ("WITHIN", True),
    ("P527", "Location", "Location"): ("WITHIN", True),
    ("P27", "Person", "Location"): ("CITIZEN_OF", False),
    ("P19", "Person", "Location"): ("BORN_IN", False),
    ("P20", "Person", "Location"): ("DIED_IN", False),
    ("P108", "Person", "Organization"): ("WORKS_FOR", False),
    ("P463", "Person", "Organization"): ("WORKS_FOR", False),
    ("P54", "Person", "Organization"): ("WORKS_FOR", False),
    ("P102", "Person", "Organization"): ("WORKS_FOR", False),
    ("P361", "Person", "Organization"): ("WORKS_FOR", False),
    ("P527", "Organization", "Person"): ("WORKS_FOR", True),
    ("P69", "Person", "Organization"): ("EDUCATED_AT", False),
    ("P749", "Organization", "Organization"): ("SUBSIDIARY_OF", False),
    ("P127", "Organization", "Organization"): ("SUBSIDIARY_OF", False),
    ("P361", "Organization", "Organization"): ("SUBSIDIARY_OF", False),
    ("P355", "Organization", "Organization"): ("SUBSIDIARY_OF", True),
    ("P112", "Organization", "Person"): ("FOUNDED_BY", False),
}

SCHEMA = {
    "entity_types": [
        {"name": "Person", "description": "A named real person", "properties": {"name": {"type": "string", "required": True}}, "keys": ["name"], "synonyms": ["singer", "actor", "player", "politician", "author"]},
        {"name": "Organization", "description": "A named company, institution, team, band, party or agency", "properties": {"name": {"type": "string", "required": True}}, "keys": ["name"], "synonyms": ["company", "university", "team", "band", "party", "agency"]},
        {"name": "Location", "description": "A named place: country, region, city, river, mountain or nationality of a place", "properties": {"name": {"type": "string", "required": True}}, "keys": ["name"], "synonyms": ["country", "city", "region", "state", "river"]},
    ],
    "relation_types": [
        {"name": "LOCATED_IN", "source": "Organization", "target": "Location", "description": "Organization is based, headquartered or located in Location"},
        {"name": "WITHIN", "source": "Location", "target": "Location", "description": "Location lies inside a larger Location (city in state, state in country)"},
        {"name": "CITIZEN_OF", "source": "Person", "target": "Location", "description": "Person is a citizen or national of the country Location"},
        {"name": "BORN_IN", "source": "Person", "target": "Location", "description": "Person was born in Location"},
        {"name": "DIED_IN", "source": "Person", "target": "Location", "description": "Person died in Location"},
        {"name": "WORKS_FOR", "source": "Person", "target": "Organization", "description": "Person works for, plays for or is a member of Organization"},
        {"name": "EDUCATED_AT", "source": "Person", "target": "Organization", "description": "Person studied at Organization"},
        {"name": "SUBSIDIARY_OF", "source": "Organization", "target": "Organization", "description": "Organization is owned by or part of a parent Organization"},
        {"name": "FOUNDED_BY", "source": "Organization", "target": "Person", "description": "Organization was founded by Person"},
    ],
    "constraints": [],
}

NO_SPACE_BEFORE = {",", ".", ";", ":", "!", "?", ")", "]", "}", "%", "'s", "n't", "'re", "'ve", "'ll", "'d", "'m", "'"}
NO_SPACE_AFTER = {"(", "[", "{", "$"}


def detok(tokens):
    """Joins PTB-style tokens into readable text."""
    out = ""
    quote_open = False
    prev = None
    for t in tokens:
        if t in ("``", "''"):
            t = '"'
        if t == '"':
            if quote_open:
                out += t
            else:
                out += ("" if not out or prev in NO_SPACE_AFTER else " ") + t
            quote_open = not quote_open
            prev = '"open' if quote_open else '"'
            continue
        space = bool(out) and t not in NO_SPACE_BEFORE and prev not in NO_SPACE_AFTER and prev != '"open' and not (prev == "-" and t != "-") and t != "-"
        if t == "-" and prev is not None:
            space = False
        out += (" " if space else "") + t
        prev = t
    return out


def normalize(s):
    s = unicodedata.normalize("NFKC", s).lower()
    return re.sub(r"\s+", " ", s).strip()


def redocred_docs(path, n, split):
    docs = []
    for i, x in enumerate(json.load(open(path, encoding="utf-8"))[:n]):
        text = "\n".join(detok(s) for s in x["sents"]) + "\n"
        ents, names, types = [], {}, {}
        for vi, mentions in enumerate(x["vertexSet"]):
            ty = TYPE_MAP.get(mentions[0]["type"])
            if not ty:
                continue
            surface = []
            for m in mentions:
                s = detok(x["sents"][m["sent_id"]][m["pos"][0]:m["pos"][1]])
                if s and s not in surface and s in text:
                    surface.append(s)
            if not surface:
                continue
            name = surface[0]
            start = text.find(name)
            ents.append({"type": ty, "name": name, "key": normalize(name), "aliases": surface[1:], "evidence": {"char_start": start, "char_end": start + len(name)}})
            names[vi], types[vi] = name, ty
        rels, seen = [], set()
        for l in x["labels"]:
            h, t = l["h"], l["t"]
            if h not in names or t not in names:
                continue
            mapped = REL_MAP.get((l["r"], types[h], types[t]))
            if not mapped:
                continue
            ty, rev = mapped
            src, tgt = (names[t], names[h]) if rev else (names[h], names[t])
            if (ty, src, tgt) in seen or src == tgt:
                continue
            seen.add((ty, src, tgt))
            rels.append({"type": ty, "source": src, "target": tgt, "evidence": {}})
        doc_id = f"{split}_redocred_{i:03d}"
        docs.append(({"id": doc_id, "category": "redocred", "file": f"files/{doc_id}.txt", "content_type": "text/plain", "source": "re-docred", "entities": ents, "relations": rels}, text))
    return docs


def klue_sentences(path):
    sents, cur = [], None
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("## klue-ner"):
            cur = []
            sents.append(cur)
        elif line.startswith("##") or not line:
            continue
        elif cur is not None and "\t" in line:
            ch, tag = line.rsplit("\t", 1)
            cur.append((ch, tag))
    return sents


def klue_docs(path, start, count, split):
    sents = klue_sentences(path)
    docs = []
    for d in range(count):
        group = sents[(start + d) * KLUE_SENTS_PER_DOC:(start + d + 1) * KLUE_SENTS_PER_DOC]
        text, spans = "", []
        for chars in group:
            base = len(text)
            cur = None
            for j, (ch, tag) in enumerate(chars):
                if tag.startswith("B-"):
                    cur = [tag[2:], base + j, base + j + 1]
                    spans.append(cur)
                elif tag.startswith("I-") and cur and cur[0] == tag[2:]:
                    cur[2] = base + j + 1
                else:
                    cur = None
            text += "".join(c for c, _ in chars) + "\n"
        ents, by_key = [], {}
        for label, a, b in spans:
            ty = KLUE_TYPE_MAP.get(label)
            name = text[a:b].strip()
            if not ty or not name:
                continue
            k = (ty, normalize(name))
            if k in by_key:
                continue
            by_key[k] = True
            ents.append({"type": ty, "name": name, "key": normalize(name), "aliases": [], "evidence": {"char_start": a, "char_end": b}})
        doc_id = f"{split}_klue_ner_{d:03d}"
        docs.append(({"id": doc_id, "category": "klue_ner", "file": f"files/{doc_id}.txt", "content_type": "text/plain", "source": "klue-ner", "entities": ents, "relations": []}, text))
    return docs


def write_split(split, docs):
    d = OUT / split
    if d.exists():
        shutil.rmtree(d)
    (d / "files").mkdir(parents=True)
    for g, text in docs:
        (d / g["file"]).write_text(text, encoding="utf-8")
    json.dump({"split": split, "docs": [g for g, _ in docs]}, open(d / "gold.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    ents = sum(len(g["entities"]) for g, _ in docs)
    rels = sum(len(g["relations"]) for g, _ in docs)
    print(f"{split}: {len(docs)} docs, {ents} entities, {rels} relations")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--redocred-test", required=True)
    ap.add_argument("--redocred-dev", required=True)
    ap.add_argument("--klue-dev", required=True, help="klue-ner-v1.1_dev.tsv (the public split KLUE scores on)")
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    json.dump(SCHEMA, open(OUT / "schema.json", "w"), indent=1)
    test = redocred_docs(a.redocred_test, REDOCRED_TEST_N, "test") + klue_docs(a.klue_dev, 0, KLUE_TEST_DOCS, "test")
    dev = redocred_docs(a.redocred_dev, REDOCRED_DEV_N, "dev") + klue_docs(a.klue_dev, KLUE_TEST_DOCS, KLUE_DEV_DOCS, "dev")
    write_split("test", test)
    write_split("dev", dev)
    manifest = {
        "dataset_name": "ontology-open",
        "version": "1.0.0",
        "schema": "schema.json",
        "splits": {"dev": "dev/gold.json", "test": "test/gold.json"},
        "test_minimums": {"redocred": REDOCRED_TEST_N, "klue_ner": KLUE_TEST_DOCS},
        "sources": [
            {"id": "re-docred", "kind": "public benchmark (human-annotated)", "license": "MIT (labels); text from English Wikipedia, CC BY-SA", "commercial_use": True, "tool": "https://github.com/tonytan48/Re-DocRED",
             "notes": f"First {REDOCRED_TEST_N} documents of test_revised.json (test) and first {REDOCRED_DEV_N} of dev_revised.json (dev). PER/ORG/LOC entities; Wikidata relations between them mapped to 9 schema relations by scripts/build_open_bench.py."},
            {"id": "klue-ner", "kind": "public benchmark (human-annotated)", "license": "CC BY-SA 4.0", "commercial_use": True, "tool": "https://github.com/KLUE-benchmark/KLUE",
             "notes": f"klue-ner-v1.1_dev.tsv sentences in file order, {KLUE_SENTS_PER_DOC} per document: documents 0-{KLUE_TEST_DOCS - 1} are test, the next {KLUE_DEV_DOCS} dev. PS/OG/LC tags mapped to Person/Organization/Location; entities only."},
        ],
    }
    json.dump(manifest, open(OUT / "manifest.json", "w"), indent=1)


if __name__ == "__main__":
    main()
