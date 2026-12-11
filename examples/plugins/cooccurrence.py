#!/usr/bin/env python3
"""A tiny bring-your-own extraction algorithm for ontology-anything.

Contract (protocol 1): read one JSON request on stdin, print one JSON graph on stdout.
Anything printed on stderr goes to the engine's log. Exit non-zero to fail the run.

This one needs no model: capitalized phrases become entities, and two of them in the
same sentence become a MENTIONED_WITH relation. Swap the body of `extract` for your own.

    ontology-anything extract notes.txt --strategy examples/plugins/cooccurrence.py
"""
import json
import re
import sys

NAME = re.compile(r"\b[A-Z][\w'-]*(?:\s+[A-Z][\w'-]*)*")
SENTENCE = re.compile(r"[^.!?\n]+[.!?]?")
SKIP = {"The", "A", "An", "This", "That", "It", "We", "They", "He", "She", "I", "In", "On"}


def extract(request):
    schema = request.get("schema") or {}
    entity_type = (schema.get("entity_types") or [{"name": "Thing"}])[0]["name"]
    entities, relations, ids = [], [], {}

    for chunk in request["chunks"]:
        text = chunk.get("text") or ""
        base = chunk["provenance"].get("char_start") or 0
        for sentence in SENTENCE.finditer(text):
            found = []
            for m in NAME.finditer(sentence.group()):
                name, offset = m.group(), m.start()
                first = name.split()[0]
                if first in SKIP:  # "The Core Team" -> "Core Team"
                    name, offset = name[len(first):].lstrip(), m.end() - len(name[len(first):].lstrip())
                if not name:
                    continue
                if name not in ids:
                    ids[name] = f"e{len(ids)}"
                    start = base + sentence.start() + offset
                    entities.append({
                        "id": ids[name],
                        "type": entity_type,
                        "properties": {"name": name},
                        "provenance": [{
                            "chunk_id": chunk["chunk_id"],
                            "char_start": start,
                            "char_end": start + len(name),
                            "evidence": name,
                        }],
                    })
                found.append(ids[name])
            for a, b in zip(found, found[1:]):
                if a != b:
                    relations.append({
                        "type": "MENTIONED_WITH",
                        "source_id": a,
                        "target_id": b,
                        "chunk_id": chunk["chunk_id"],
                        "evidence": sentence.group().strip(),
                    })

    print(f"cooccurrence: {len(entities)} entities, {len(relations)} relations", file=sys.stderr)
    return {"entities": entities, "relations": relations}


if __name__ == "__main__":
    json.dump(extract(json.load(sys.stdin)), sys.stdout)
