#!/usr/bin/env python3
"""Extraction strategy (protocol 1) that asks a model through the Claude CLI.

    ontology-anything extract notes.txt -s schema.yaml -m strict \
      --strategy examples/plugins/claude_cli.py

The engine around it still checks every quote against the source and every fact
against a strict schema. The model sees the whole schema but is told to report what the
document says and never to bend a fact to fit the schema. A relation type whose ends are
`*` (the direction check's second read) is shown by name and description only.

Environment:
  OA_CLAUDE_MODEL    model alias passed to `claude --model` (default: haiku)
  OA_CASSETTE_DIR    folder of recorded replies, one JSON file per prompt
  OA_CASSETTE_MODE   `replay` (only recorded replies; a missing one is an error) or
                     `record` (recorded replies, else ask the model and save the reply)
Without OA_CASSETTE_DIR every chunk is sent to the model.
"""
import hashlib
import json
import os
import re
import subprocess
import sys

MODEL = os.environ.get("OA_CLAUDE_MODEL", "haiku")
CASSETTES = os.environ.get("OA_CASSETTE_DIR")
MODE = os.environ.get("OA_CASSETTE_MODE", "record")
SYSTEM = "You extract facts from a document into JSON. You output one JSON object and nothing else."


def describe(schema):
    lines = ["Entity types:"]
    for t in schema.get("entity_types", []):
        props = []
        for pn, pv in (t.get("properties") or {}).items():
            ev = (pv or {}).get("enum_values")
            props.append(pn + (" (one of: " + ", ".join(ev) + ")" if ev else ""))
        lines.append(f"- {t['name']}: {t.get('description') or ''} Properties: {', '.join(props) or 'name'}")
    lines.append("Relation types:")
    for r in schema.get("relation_types", []):
        ends = (r.get("source"), r.get("target"))
        shown = "" if "*" in ends or None in ends else f" ({ends[0]} -> {ends[1]})"
        lines.append(f"- {r['name']}{shown}: {r.get('description') or ''}")
    return "\n".join(lines)


def call_model(prompt):
    last = ""
    for _ in range(3):
        p = subprocess.run(
            ["claude", "-p", "--model", MODEL, "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
             "--system-prompt", SYSTEM, "--tools", ""],
            input=prompt, capture_output=True, text=True, timeout=300)
        last = p.stdout[-300:] + p.stderr[-300:]
        m = re.search(r"\{.*\}", p.stdout, re.S)
        if m:
            try:
                return json.loads(m.group(0))
            except json.JSONDecodeError:
                pass
    raise SystemExit("model reply was not JSON: " + last)


def ask(prompt):
    if not CASSETTES:
        return call_model(prompt)
    key = hashlib.sha256(f"{MODEL}\0{SYSTEM}\0{prompt}".encode()).hexdigest()
    path = os.path.join(CASSETTES, key[:2], key + ".json")
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            return json.load(f)["reply"]
    if MODE == "replay":
        raise SystemExit(f"cassette miss {key}: record it with OA_CASSETTE_MODE=record")
    reply = call_model(prompt)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"model": MODEL, "reply": reply}, f, ensure_ascii=False, separators=(",", ":"))
    return reply


def prompt_for(schema, text):
    return f"""A user wrote this schema. It may contain mistakes.

{describe(schema)}

Document:
\"\"\"
{text}
\"\"\"

List every entity of these types that the document names, and every relation of these relation types that the document states.
Rules:
- Report what the document says. Give each entity the type it really has. The meaning and direction of a relation follow its description. If a relation the document states does not fit the source and target types written in the schema, report it anyway as the document states it. Never change a type or a direction to make a fact fit the schema.
- name: the full name as written in the document, without titles such as Dr. or Mr.
- evidence: a short quote copied character for character from the document that states the fact (for an entity, the name as written).
- Fill a property only when the document gives its value.

Output exactly this JSON shape:
{{"entities": [{{"id": "e1", "type": "...", "name": "...", "properties": {{}}, "evidence": "..."}}], "relations": [{{"type": "...", "source_id": "e1", "target_id": "e2", "evidence": "..."}}]}}"""


def main():
    req = json.load(sys.stdin)
    schema = req.get("schema") or {}
    entities, relations, calls = [], [], 0
    for ch in req.get("chunks", []):
        text = ch.get("text") or ""
        if not text.strip():
            continue
        out = ask(prompt_for(schema, text))
        calls += 1
        cid = ch.get("chunk_id", 0)
        ids = {}
        for e in out.get("entities", []):
            if not e.get("name") or not e.get("type"):
                continue
            nid = f"c{cid}_{e.get('id', len(entities))}"
            ids[e.get("id")] = nid
            props = {k: v for k, v in (e.get("properties") or {}).items() if v not in (None, "", [])}
            props["name"] = e["name"]
            entities.append({"id": nid, "type": e["type"], "properties": props,
                             "provenance": [{"chunk_id": cid, "evidence": e.get("evidence") or e["name"]}]})
        for r in out.get("relations", []):
            s, t = ids.get(r.get("source_id")), ids.get(r.get("target_id"))
            if s and t and r.get("type"):
                relations.append({"type": r["type"], "source_id": s, "target_id": t, "chunk_id": cid,
                                  "evidence": r.get("evidence") or ""})
    json.dump({"entities": entities, "relations": relations,
               "meta": {"model_used": "claude-cli/" + MODEL, "ai_calls": calls}}, sys.stdout)


if __name__ == "__main__":
    main()
