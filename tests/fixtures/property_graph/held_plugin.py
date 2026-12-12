#!/usr/bin/env python3
"""Offline stand-in for a model that bends facts to the schema (protocol 1).

It reads `held.txt`: Elliot Marsh (Patient) takes ticagrelor (Medication), and Ana Ruiz
prescribed it. A relation is written in the direction the schema shows when the schema
gives its ends, as a model told the schema does, and as the document states it when the
ends are hidden (`*`). It also names the prescriber a Patient, which a strict schema holds.
"""
import json
import sys

req = json.load(sys.stdin)
rels = {r["name"]: r for r in (req.get("schema") or {}).get("relation_types", [])}
text = req["chunks"][0]["text"]


def ent(i, ty, name):
    return {"id": i, "type": ty, "properties": {"name": name}, "chunk_id": 0, "evidence": name}


def rel(ty, s, t, quote):
    r = rels.get(ty, {})
    if r.get("source") not in (None, "*"):
        types = {"p": "Patient", "m": "Medication", "d": "Patient"}
        if types[s] != r["source"] and types[t] == r["source"]:
            s, t = t, s
    return {"type": ty, "source_id": s, "target_id": t, "chunk_id": 0, "evidence": quote}


out = {
    "entities": [
        ent("p", "Patient", "Elliot Marsh"),
        ent("m", "Medication", "ticagrelor"),
        ent("d", "Patient", "Ana Ruiz"),
    ],
    "relations": [
        rel("TAKES", "p", "m", "Elliot Marsh takes ticagrelor"),
        rel("PRESCRIBED", "d", "m", "Ana Ruiz prescribed it"),
    ],
    "meta": {"model_used": "fixture", "ai_calls": 1},
}
assert all(e["evidence"] in text for e in out["entities"])
json.dump(out, sys.stdout)
