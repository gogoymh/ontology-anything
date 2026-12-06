#!/usr/bin/env python3
"""Adds long self-authored prose documents to the gold test split.

The rule-of-three gate needs at least 3 / target UFR output facts on the test split,
more than the short documents give. Long business reports are the cheapest verified
facts: every sentence below is written
from our own templates over fictional name pools with a fixed seed per document, and
each gold fact is recorded from the same markup that produced the sentence, so the
answers are correct by construction.

The script is idempotent: it removes earlier `long_*` docs from datasets/gold/test and
appends the current set. Existing docs, files and cassettes are left untouched.

Usage: python3 scripts/build_gold_long.py [doc_count]
"""
import json
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_gold as bg  # noqa: E402

ROOT = bg.ROOT
SOURCE_ID = "self-authored-long-reports"
SOURCE = {
    "id": SOURCE_ID,
    "kind": "self-authored (seeded generator)",
    "license": "Apache-2.0",
    "commercial_use": True,
    "tool": "scripts/build_gold_long.py",
    "notes": "Long fictional company reports written from our own sentence templates over fictional name pools with fixed seeds.",
}

PROJECT_WORDS = bg.PROJECTS + [
    "Alder", "Basalt", "Cedar", "Delta", "Echo", "Fable", "Garnet", "Heron", "Indigo", "Juno", "Kelp", "Lynx", "Maple", "Nectar", "Onyx",
    "Pebble", "Quill", "Raven", "Sequoia", "Thistle", "Umbra", "Vesper", "Wharf", "Yarrow", "Zephyr", "Anchor", "Bramble", "Cinder", "Dune",
    "Ermine", "Flint", "Grove", "Hollow", "Isle", "Jetty", "Kindle", "Lumen", "Meadow", "Nimbus", "Oriole", "Pinnacle", "Quarry", "Rook",
]
SECTORS = ["logistics", "software", "health care", "energy", "retail analytics", "robotics", "payments", "media", "agritech", "mobility",
           "insurance", "biotech", "construction", "education", "security"]
FILLER = [
    "Revenue grew {n} percent over the previous year.",
    "The office added {n} desks during the spring.",
    "Customer satisfaction scores rose to {n} out of 100.",
    "The board met {n} times during the reporting period.",
    "Headcount is expected to reach {n} by the end of next year.",
    "Average support response time fell to {n} minutes.",
    "The team shipped {n} releases this quarter.",
    "Energy use per employee dropped by {n} percent.",
]


class Doc:
    def __init__(self, rng):
        self.rng = rng
        self.parts = []
        self.rels = []

    def say(self, s):
        self.parts.append(s)

    def rel(self, s, r, d):
        self.rels.append((s, r, d))


def unique_pool(rng, items, n):
    items = list(dict.fromkeys(items))
    rng.shuffle(items)
    return items[:n]


def section(doc, org, city, staff, projects, own_products, other_products, sector):
    rng = doc.rng
    O = f"[[{org}|O]]"
    L = f"[[{city}|L]]"
    intro = rng.choice([
        f"{O} is a {sector} company based in {L}.",
        f"Headquartered in {L}, {O} works in {sector}.",
        f"{O} runs its main office in {L} and focuses on {sector}.",
        f"{O}, a {sector} firm, is located in {L}.",
    ])
    doc.say(intro)
    doc.rel(org, "LOCATED_IN", city)
    for k, p in enumerate(own_products):
        doc.say(rng.choice([
            f"{O} develops [[{p}|D]], its main {sector} platform.",
            f"The flagship product of {O} is [[{p}|D]], which {O} builds in-house.",
        ]) if k == 0 else rng.choice([
            f"{O} also develops [[{p}|D]].",
            f"A second product, [[{p}|D]], is also developed by {O}.",
        ]))
        doc.rel(org, "DEVELOPS", p)
        if rng.random() < 0.5:
            doc.say(rng.choice(FILLER).format(n=rng.randint(3, 95)))
    people = list(staff)
    while people:
        if len(people) >= 2 and rng.random() < 0.35:
            a, b = people.pop(), people.pop()
            doc.say(rng.choice([
                f"{O} employs [[{a}|P]] and [[{b}|P]].",
                f"[[{a}|P]] and [[{b}|P]] both work for {O}.",
            ]))
            doc.rel(a, "WORKS_FOR", org)
            doc.rel(b, "WORKS_FOR", org)
        else:
            a = people.pop()
            role = rng.choice(bg.ROLES).lower()
            role = ("an " if role[0] in "aeiou" else "a ") + role
            doc.say(rng.choice([
                f"[[{a}|P]] works for {O} as {role}.",
                f"[[{a}|P]] joined {O} as {role} in {rng.randint(2012, 2025)}.",
                f"{O} hired [[{a}|P]] as {role}.",
            ]))
            doc.rel(a, "WORKS_FOR", org)
    for proj, lead, used in projects:
        J = f"[[{proj}|J]]"
        doc.say(rng.choice([
            f"[[{lead}|P]] leads {J}, a project of {O}.",
            f"{J} is part of {O} and is led by [[{lead}|P]].",
            f"At {O}, [[{lead}|P]] leads {J}.",
        ]))
        doc.rel(lead, "LEADS", proj)
        doc.rel(proj, "PART_OF", org)
        for u in used:
            doc.say(rng.choice([
                f"{J} uses [[{u}|D]].",
                f"{J} relies on [[{u}|D]] for its daily work.",
                f"The team behind {J} uses [[{u}|D]].",
            ]))
            doc.rel(proj, "USES", u)
        if rng.random() < 0.4:
            doc.say(rng.choice(FILLER).format(n=rng.randint(3, 95)))


def long_doc(i, rng):
    n_sections = rng.randint(8, 22)
    orgs = bg.orgs(rng, n_sections)
    prods = unique_pool(rng, [f"{a}{b}" for a in bg.PRODUCTS for b in bg.PRODUCT_B], n_sections * 2)
    ppl = bg.people(rng, n_sections * 6)
    projs = [f"Project {w}" for w in unique_pool(rng, PROJECT_WORDS, n_sections * 2)]
    doc = Doc(rng)
    markdown = i % 3 == 0
    title = rng.choice(["Regional partner report", "Annual ecosystem review", "Vendor landscape notes", "Portfolio update", "Industry briefing"])
    doc.parts.append(f"# {title} {2020 + i % 6}" if markdown else f"{title} {2020 + i % 6}")
    developed = []
    sections_text = []
    for s in range(n_sections):
        org = orgs[s]
        city = rng.choice(bg.CITIES)
        n_prod = 1 if rng.random() < 0.6 else 2
        own = [prods.pop() for _ in range(n_prod)]
        staff = [ppl.pop() for _ in range(rng.randint(2, 5))]
        projects = []
        for _ in range(rng.randint(1, 2)):
            if not projs:
                break
            lead = staff[rng.randrange(len(staff))]
            pool = own + developed
            used = unique_pool(rng, pool, 1 if rng.random() < 0.7 else 2)
            projects.append((projs.pop(), lead, used))
        start = len(doc.parts)
        section(doc, org, city, staff, projects, own, developed, rng.choice(SECTORS))
        developed.extend(own)
        body = " ".join(doc.parts[start:])
        del doc.parts[start:]
        sections_text.append(f"## {org}\n\n{body}" if markdown else body)
    src = doc.parts[0] + "\n\n" + "\n\n".join(sections_text) + "\n"
    rec, text = bg.text_doc(i, "test", "en", src, doc.rels)
    ext = "md" if markdown else "txt"
    rec["id"] = f"long_text_{i:02d}"
    rec["file"] = f"files/long_text_{i:02d}.{ext}"
    rec["content_type"] = "text/markdown" if markdown else "text/plain"
    rec["source"] = SOURCE_ID
    # Relations are deduplicated: a fact stated twice is one gold fact.
    seen = set()
    rels = []
    for r in rec["relations"]:
        k = (r["type"], r["source"], r["target"])
        if k not in seen:
            seen.add(k)
            rels.append(r)
    rec["relations"] = rels
    return rec, text


DEFAULT_COUNT = 35


def main(count=None):
    if count is None:
        count = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else DEFAULT_COUNT
    gold_path = os.path.join(ROOT, "test", "gold.json")
    with open(gold_path, encoding="utf-8") as fh:
        gold = json.load(fh)
    for d in gold["docs"]:
        if d["id"].startswith("long_text_"):
            p = os.path.join(ROOT, "test", d["file"])
            if os.path.exists(p):
                os.remove(p)
    gold["docs"] = [d for d in gold["docs"] if not d["id"].startswith("long_text_")]
    facts = 0
    for i in range(1, count + 1):
        rec, text = long_doc(i, random.Random(f"long_text_{i:02d}-20261206"))
        with open(os.path.join(ROOT, "test", rec["file"]), "w", encoding="utf-8") as fh:
            fh.write(text)
        gold["docs"].append(rec)
        facts += len(rec["entities"]) + len(rec["relations"])
    with open(gold_path, "w", encoding="utf-8") as fh:
        json.dump(gold, fh, ensure_ascii=False, indent=1)
        fh.write("\n")

    manifest_path = os.path.join(ROOT, "manifest.json")
    with open(manifest_path, encoding="utf-8") as fh:
        manifest = json.load(fh)
    manifest["sources"] = [s for s in manifest["sources"] if s["id"] != SOURCE_ID] + [SOURCE]
    with open(manifest_path, "w", encoding="utf-8") as fh:
        json.dump(manifest, fh, ensure_ascii=False, indent=1)
        fh.write("\n")
    print(f"test: {count} long reports, {facts} gold facts, {len(gold['docs'])} docs in total")


if __name__ == "__main__":
    main()
