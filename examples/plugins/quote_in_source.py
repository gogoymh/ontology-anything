#!/usr/bin/env python3
"""An evidence verifier for ontology-anything (verifier protocol 1).

Keeps a fact when every word of its quote appears in the source, in any order and
case. Rejected facts land in `held` with the reason printed here.

    ontology-anything extract notes.txt --verifier examples/plugins/quote_in_source.py
"""
import json
import re
import sys

WORD = re.compile(r"\w+", re.UNICODE)

req = json.load(sys.stdin)
source = " ".join(c["text"] for c in req["source"]["chunks"]).lower()
words = set(WORD.findall(source))

verdicts = []
for claim in req["claims"]:
    quote = claim.get("evidence") or claim["name"]
    missing = [w for w in WORD.findall(quote.lower()) if w not in words]
    verdicts.append(
        {
            "id": claim["id"],
            "accept": not missing,
            "reason": f"not in the source: {', '.join(missing[:5])}" if missing else None,
        }
    )
print(json.dumps({"verdicts": verdicts}))
