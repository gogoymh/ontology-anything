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
  * CrossRE (GPL-3.0 annotations, Bassignana & Plank 2022; text from English Wikipedia,
    CC BY-SA): sentence-level entity + relation extraction across five domains
    (politics, natural science, music, literature, AI). Every named entity of a sentence
    is labelled (CrossNER), and every relation between them. The news domain is left out:
    its text is CoNLL-2003 Reuters, which may not be redistributed.
  * RED-FM (CC BY-SA 4.0, Huguet Cabot et al. 2023): human-filtered multilingual
    entity + relation extraction on Wikipedia across five non-English languages
    (German, Spanish, French, Italian, Chinese) with Wikidata relations.

Selection is deterministic and unfiltered: the first N documents of each source file
in file order. No document is picked or dropped by how well any strategy does on it.

Usage:
  python3 scripts/build_open_bench.py --download        # fetch every source into .cache/open-bench
  python3 scripts/build_open_bench.py --redocred-test test_revised.json \
      --redocred-dev dev_revised.json --klue-dev klue-ner-v1.1_dev.tsv --crossre-dir crossre_data
"""

import argparse
import json
import re
import shutil
import unicodedata
import urllib.request
from pathlib import Path

OUT = Path("datasets/open")
REDOCRED_TEST_N = 60
REDOCRED_DEV_N = 40
KLUE_SENTS_PER_DOC = 5
KLUE_TEST_DOCS = 40
KLUE_DEV_DOCS = 30
CROSSRE_DOMAINS = ["politics", "science", "music", "literature", "ai"]
CROSSRE_SENTS_PER_DOC = 5
CROSSRE_TEST_DOCS_PER_DOMAIN = 10
CROSSRE_DEV_DOCS_PER_DOMAIN = 8
REDFM_LANGS = ["de", "es", "fr", "it", "zh"]
REDFM_TEST_DOCS_PER_LANG = 10
REDFM_DEV_DOCS_PER_LANG = 8
CACHE = Path(".cache/open-bench")
DOWNLOADS = {
    "test_revised.json": "https://raw.githubusercontent.com/tonytan48/Re-DocRED/main/data/test_revised.json",
    "dev_revised.json": "https://raw.githubusercontent.com/tonytan48/Re-DocRED/main/data/dev_revised.json",
    "klue-ner-v1.1_dev.tsv": "https://raw.githubusercontent.com/KLUE-benchmark/KLUE/main/klue_benchmark/klue-ner-v1.1/klue-ner-v1.1_dev.tsv",
    **{f"crossre_data/{d}-{s}.json": f"https://raw.githubusercontent.com/mainlp/CrossRE/main/crossre_data/{d}-{s}.json" for d in CROSSRE_DOMAINS for s in ("dev", "test")},
    **{f"redfm_data/{s}.{lang}.jsonl": f"https://huggingface.co/datasets/Babelscape/REDFM/resolve/main/data/{s}.{lang}.jsonl" for lang in REDFM_LANGS for s in ("dev", "test")},
}

# CrossRE (fine-grained CrossNER) entity types that are schema types; the rest (misc,
# award, album, election, field, ...) have no schema type and are dropped.
CROSSRE_TYPE_MAP = {
    "person": "Person", "researcher": "Person", "scientist": "Person", "writer": "Person",
    "musicalartist": "Person", "politician": "Person",
    "organisation": "Organization", "university": "Organization", "band": "Organization",
    "politicalparty": "Organization",
    "location": "Location", "country": "Location",
}
# (CrossRE relation, head type, tail type) -> schema relation, head -> tail. Only labels whose
# guideline meaning is the schema relation; role/temporal/social/... between other types drop.
CROSSRE_REL_MAP = {
    ("physical", "Location", "Location"): "WITHIN",
    ("part-of", "Location", "Location"): "WITHIN",
    ("physical", "Organization", "Location"): "LOCATED_IN",
    ("role", "Person", "Organization"): "WORKS_FOR",
    ("part-of", "Person", "Organization"): "WORKS_FOR",
    ("part-of", "Organization", "Organization"): "SUBSIDIARY_OF",
}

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

REDFM_REL_MAP = {
    **REL_MAP,
    ("P276", "Location", "Location"): ("WITHIN", False),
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


def crossre_docs(data_dir, split_file, start, count, split):
    """Five consecutive sentences of each domain file per document, in file order."""
    docs = []
    for domain in CROSSRE_DOMAINS:
        sents = [json.loads(l) for l in open(Path(data_dir) / f"{domain}-{split_file}.json", encoding="utf-8") if l.strip()]
        for d in range(start, start + count):
            group = sents[d * CROSSRE_SENTS_PER_DOC:(d + 1) * CROSSRE_SENTS_PER_DOC]
            text, ents, rels, by_key, seen = "", [], [], {}, set()
            for x in group:
                base = len(text)
                line = detok(x["sentence"])
                spans = {}
                for a, b, label in x["ner"]:
                    ty = CROSSRE_TYPE_MAP.get(label)
                    name = detok(x["sentence"][a:b + 1])
                    pos = line.find(name)
                    if not ty or not name or pos < 0:
                        continue
                    spans[(a, b)] = (ty, name)
                    k = (ty, normalize(name))
                    if k not in by_key:
                        by_key[k] = name
                        ents.append({"type": ty, "name": name, "key": normalize(name), "aliases": [], "evidence": {"char_start": base + pos, "char_end": base + pos + len(name)}})
                for a1, b1, a2, b2, label, *_ in x["relations"]:
                    h, t = spans.get((a1, b1)), spans.get((a2, b2))
                    if not h or not t:
                        continue
                    ty = CROSSRE_REL_MAP.get((label, h[0], t[0]))
                    src, tgt = by_key[(h[0], normalize(h[1]))], by_key[(t[0], normalize(t[1]))]
                    if not ty or src == tgt or (ty, src, tgt) in seen:
                        continue
                    seen.add((ty, src, tgt))
                    rels.append({"type": ty, "source": src, "target": tgt, "evidence": {}})
                text += line + "\n"
            doc_id = f"{split}_crossre_{domain}_{d - start:03d}"
            docs.append(({"id": doc_id, "category": "crossre", "file": f"files/{doc_id}.txt", "content_type": "text/plain", "source": "crossre", "entities": ents, "relations": rels}, text))
    return docs


def redfm_docs(data_dir, split_file, count, split):
    """First `count` documents of each non-English RED-FM language file, in file order."""
    docs = []
    for lang in REDFM_LANGS:
        rows = [json.loads(l) for l in open(Path(data_dir) / f"{split_file}.{lang}.jsonl", encoding="utf-8") if l.strip()]
        for i, x in enumerate(rows[:count]):
            text = x["text"].rstrip("\n") + "\n"
            ents, by_uri, by_key = [], {}, {}
            for e in x["entities"]:
                ty = TYPE_MAP.get(e.get("type"))
                name = (e.get("surfaceform") or "").strip()
                if not ty or not name or name not in text:
                    continue
                uri = e.get("uri") or ""
                k = (ty, normalize(name))
                idx = by_uri.get((ty, uri)) if uri else None
                if idx is None:
                    idx = by_key.get(k)
                if idx is not None:
                    ent = ents[idx]
                    if name != ent["name"] and name not in ent["aliases"]:
                        ent["aliases"].append(name)
                    if uri:
                        by_uri[(ty, uri)] = idx
                    by_key[k] = idx
                    continue
                start = e.get("start")
                end = e.get("end")
                if not (isinstance(start, int) and isinstance(end, int) and 0 <= start < end <= len(text) and text[start:end] == name):
                    start = text.find(name)
                    end = start + len(name)
                idx = len(ents)
                ents.append({"type": ty, "name": name, "key": normalize(name), "aliases": [], "evidence": {"char_start": start, "char_end": end}})
                if uri:
                    by_uri[(ty, uri)] = idx
                by_key[k] = idx
            rels, seen = [], set()
            for r in x["relations"]:
                subj, obj = r["subject"], r["object"]
                st, ot = TYPE_MAP.get(subj.get("type")), TYPE_MAP.get(obj.get("type"))
                if not st or not ot:
                    continue
                pred_uri = r["predicate"]["uri"]
                mapped = REDFM_REL_MAP.get((pred_uri, st, ot))
                if not mapped:
                    continue
                s_idx = by_uri.get((st, subj.get("uri") or "")) if subj.get("uri") else None
                if s_idx is None:
                    s_idx = by_key.get((st, normalize(subj.get("surfaceform") or "")))
                o_idx = by_uri.get((ot, obj.get("uri") or "")) if obj.get("uri") else None
                if o_idx is None:
                    o_idx = by_key.get((ot, normalize(obj.get("surfaceform") or "")))
                if s_idx is None or o_idx is None:
                    continue
                ty, rev = mapped
                src, tgt = (ents[o_idx]["name"], ents[s_idx]["name"]) if rev else (ents[s_idx]["name"], ents[o_idx]["name"])
                if src == tgt or (ty, src, tgt) in seen:
                    continue
                seen.add((ty, src, tgt))
                rels.append({"type": ty, "source": src, "target": tgt, "evidence": {}})
            doc_id = f"{split}_redfm_{lang}_{i:03d}"
            docs.append(({"id": doc_id, "category": "redfm", "file": f"files/{doc_id}.txt", "content_type": "text/plain", "source": "redfm", "entities": ents, "relations": rels}, text))
    return docs


def download():
    for name, url in DOWNLOADS.items():
        dest = CACHE / name
        if dest.exists():
            continue
        dest.parent.mkdir(parents=True, exist_ok=True)
        print(f"download {url}")
        urllib.request.urlretrieve(url, dest)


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
    ap.add_argument("--download", action="store_true", help=f"fetch every source into {CACHE} and build from there")
    ap.add_argument("--redocred-test", default=str(CACHE / "test_revised.json"))
    ap.add_argument("--redocred-dev", default=str(CACHE / "dev_revised.json"))
    ap.add_argument("--klue-dev", default=str(CACHE / "klue-ner-v1.1_dev.tsv"), help="klue-ner-v1.1_dev.tsv (the public split KLUE scores on)")
    ap.add_argument("--crossre-dir", default=str(CACHE / "crossre_data"), help="CrossRE crossre_data/ folder")
    ap.add_argument("--redfm-dir", default=str(CACHE / "redfm_data"), help="RED-FM redfm_data/ folder")
    a = ap.parse_args()
    if a.download:
        download()
    OUT.mkdir(parents=True, exist_ok=True)
    json.dump(SCHEMA, open(OUT / "schema.json", "w"), indent=1)
    test = redocred_docs(a.redocred_test, REDOCRED_TEST_N, "test") + klue_docs(a.klue_dev, 0, KLUE_TEST_DOCS, "test") \
        + crossre_docs(a.crossre_dir, "test", 0, CROSSRE_TEST_DOCS_PER_DOMAIN, "test") \
        + redfm_docs(a.redfm_dir, "test", REDFM_TEST_DOCS_PER_LANG, "test")
    dev = redocred_docs(a.redocred_dev, REDOCRED_DEV_N, "dev") + klue_docs(a.klue_dev, KLUE_TEST_DOCS, KLUE_DEV_DOCS, "dev") \
        + crossre_docs(a.crossre_dir, "dev", 0, CROSSRE_DEV_DOCS_PER_DOMAIN, "dev") \
        + redfm_docs(a.redfm_dir, "dev", REDFM_DEV_DOCS_PER_LANG, "dev")
    write_split("test", test)
    write_split("dev", dev)
    manifest = {
        "dataset_name": "ontology-open",
        "version": "1.2.0",
        "schema": "schema.json",
        "splits": {"dev": "dev/gold.json", "test": "test/gold.json"},
        "test_minimums": {
            "redocred": REDOCRED_TEST_N,
            "klue_ner": KLUE_TEST_DOCS,
            "crossre": CROSSRE_TEST_DOCS_PER_DOMAIN * len(CROSSRE_DOMAINS),
            "redfm": REDFM_TEST_DOCS_PER_LANG * len(REDFM_LANGS),
        },
        "sources": [
            {"id": "re-docred", "kind": "public benchmark (human-annotated)", "license": "MIT (labels); text from English Wikipedia, CC BY-SA", "commercial_use": True, "tool": "https://github.com/tonytan48/Re-DocRED",
             "notes": f"First {REDOCRED_TEST_N} documents of test_revised.json (test) and first {REDOCRED_DEV_N} of dev_revised.json (dev). PER/ORG/LOC entities; Wikidata relations between them mapped to 9 schema relations by scripts/build_open_bench.py."},
            {"id": "klue-ner", "kind": "public benchmark (human-annotated)", "license": "CC BY-SA 4.0", "commercial_use": True, "tool": "https://github.com/KLUE-benchmark/KLUE",
             "notes": f"klue-ner-v1.1_dev.tsv sentences in file order, {KLUE_SENTS_PER_DOC} per document: documents 0-{KLUE_TEST_DOCS - 1} are test, the next {KLUE_DEV_DOCS} dev. PS/OG/LC tags mapped to Person/Organization/Location; entities only."},
            {"id": "crossre", "kind": "public benchmark (human-annotated)", "license": "GPL-3.0 (annotations, mainlp/CrossRE; CrossNER entity labels MIT); text from English Wikipedia, CC BY-SA", "commercial_use": True, "tool": "https://github.com/mainlp/CrossRE",
             "notes": f"Multi-domain English Wikipedia sentences ({', '.join(CROSSRE_DOMAINS)}; news left out as Reuters text). {CROSSRE_SENTS_PER_DOC} sentences per document in file order: the first {CROSSRE_TEST_DOCS_PER_DOMAIN} documents of each domain's test file are test, the first {CROSSRE_DEV_DOCS_PER_DOMAIN} of each dev file dev. Person/Organization/Location fine-grained types mapped; physical/part-of/role relations between them mapped to WITHIN, LOCATED_IN, WORKS_FOR, SUBSIDIARY_OF; other labels dropped."},
            {"id": "redfm", "kind": "public benchmark (human-filtered)", "license": "CC BY-SA 4.0", "commercial_use": True, "tool": "https://huggingface.co/datasets/Babelscape/REDFM",
             "notes": f"Multilingual Wikipedia paragraphs ({', '.join(REDFM_LANGS)}). First {REDFM_TEST_DOCS_PER_LANG} documents of each language's test split are test, first {REDFM_DEV_DOCS_PER_LANG} of each dev split dev. PER/ORG/LOC entities grouped by Wikidata URI; Wikidata relations between them mapped to the schema relations; other labels dropped."},
        ],
    }
    json.dump(manifest, open(OUT / "manifest.json", "w"), indent=1)


if __name__ == "__main__":
    main()
