---
name: ontology-anything
description: Turn a document, table, image, audio clip or video into a verified ontology (typed entities and relations, each with provenance) using the `ontology-anything` CLI. Use when the user wants a knowledge graph, entities and relations, structured facts, or agent memory built from a file.
---

# ontology-anything

`ontology-anything extract` reads a file, folder or URL and prints an ontology as JSON.
Every entity and relation carries provenance (character offsets, PDF page, slide, sheet
and cell range, frame index or timestamp), and the engine keeps a fact only when it
finds the evidence in the source.

## Before you start

Run `ontology-anything doctor`. Fix every `✗` line. A `!` line only turns off part of
the engine (no API key means tables only, no `ffmpeg` means no video).

## Extract

```bash
ontology-anything extract notes.md                                # induce a schema
ontology-anything extract notes.md --schema schema.json           # hybrid: your schema plus suggestions
ontology-anything extract notes.md --schema schema.json -m strict # only your schema
ontology-anything extract table.csv --schema schema.json --offline  # no model, no network
ontology-anything extract meeting.mp4 -f auto_ontology_mcp --title "Weekly sync" -o sync.json
ontology-anything extract report.pdf                              # also DOCX, PPTX, XLSX, HWP, HWPX, EPUB, EML
ontology-anything extract inbox/ -o inbox.jsonl                   # every supported file in a folder
ontology-anything extract https://example.com/q4.xlsx --offline   # download, then extract
```

- Input: text, Markdown, CSV, TSV, JSON, JSONL, YAML, HTML, PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB, EML, PNG, JPEG, WebP, GIF, BMP, TIFF, WAV, MP3, OGG, MP4 and more, in UTF-8, UTF-16 or legacy encodings such as CP949. Use `-` to read stdin, and `--content-type` when the extension is missing.
- A folder prints JSON Lines: `{"file": ..., "ontology": ...}` per file, or `{"file": ..., "error": ...}`. It skips hidden files and unknown types.
- Document provenance adds `page`, `slide`, `sheet`, `cell_range`, `paragraph`, `chapter` or `section`. Quote it when you cite a fact.
- `-f, --format`: `property_graph` (default), `json_ld`, or `auto_ontology_mcp`.
- `-m, --mode`: `strict`, `hybrid` (default with `--schema`), `auto` (default without).
- `--offline`: Rust parses CSV, TSV, JSON, JSONL, YAML, TOML, XML, HTML and Markdown tables and XLSX sheets with zero model calls. Titles and paragraphs next to a table are skipped with a warning; a file with no table fails with an error that says so.
- `--model`: override the OpenRouter model, e.g. `google/gemini-2.5-flash`.
- `--strategy`: extraction strategy, `grounded_v14` by default (see below).

A schema file is JSON or YAML:

```json
{
  "entity_types": [
    { "name": "Person", "properties": { "name": { "type": "string", "required": true } }, "keys": ["name"] },
    { "name": "Project", "properties": { "name": { "type": "string", "required": true } }, "keys": ["name"] }
  ],
  "relation_types": [{ "name": "LEADS", "source": "Person", "target": "Project" }]
}
```

## How facts are found

The default strategy is `grounded_v14`. Rust parses tables (including qualified `<qualifier> <alias>`
headers like `office city` and `hq city`) and plain declarative sentences itself (preserving exact
Korean stems, conjunction clauses, and clause boundaries without greedy cross-comma capture).
For audio and video, a non-person name the two speech hearings spell a few edits apart is kept
(`ClaimDesk` / `claim task`), and any disputed name they spell differently goes to a lightweight
transcript-only third hearing: the spelling it shares with a full-size model wins, and with no such
majority the name stays in `held`. Residual prose enters a calibrated logprob Discourse Mode Router
(`ModelProvider::decide()`, `openai/gpt-4o-mini`, `logprobs=true`) that separates short single-paragraph
`Snippet` inputs (`$0` heuristic), flat sentence collections (`Independent`), and document-level
narratives (`Coherent`). Each mode runs mode-adaptive multi-family frontier extraction
(`google/gemini-3.8-flash` and `openai/gpt-5.6-luna`, adding `grounded_v13` on `Snippet`, plus
`anthropic/claude-haiku-5.5`, `grounded_v13`, and dual dedicated NER scanners
`anthropic/claude-sonnet-5.5` / `openai/gpt-5.4-mini` on `Coherent`), followed by a calibrated
closed-set 4-way Entity Classifier (`Person`/`Organization`/`Location`/`None`) and candidate-pair
relation classification with a calibrated Relation Verifier (`P(Y | text, R)`). On `Coherent`
documents, parallel multi-frontier union adjudicators (`anthropic/claude-opus-5.5`, `openai/gpt-5.4`,
`google/gemini-3.1-pro-preview`), unbiased Opus Direct NER, and strictly-additive Recall & Alias-Split
recovery resolve nested spans and rescue missed entities. Every fact must appear in its cited source,
discourse-aware `closure_v5` adds implied links, and facts failing agreement or verification move to
`held` (e.g. `low_agreement`, `evidence_not_found`). A zero-call hygiene and mention-review pass merges
name variants (`the U.S.` and `United States`), keeps anonymized initials (`A 씨` -> `A`), copies Korean
titles/possessives/stacked prefixes and leading person titles (`Engineer Ingrid Holm` -> `Ingrid Holm`)
as verbatim aliases, and moves self-loops, pronoun-only entities, and names that only appear inside a longer extracted name (`Canada` in `Liberal Party of Canada`) to `held`. Finally, `Coherent` documents
run a Stage-4R relation audit (`anthropic/claude-sonnet-5.5`), a post-4R multi-frontier entity scalpel,
bidirectional verbatim alias expansion, zero-call standalone geopolitical recall, reflexive demonym
`WITHIN` filtering, and a strict three consecutive sentences grounding gate for 0.000% unsupported facts.

Older strategies (`grounded_v13`, `grounded_v12`, `grounded_v11`, `grounded_v10`, `grounded_v9`, `grounded_v8`, `grounded_v7`, `grounded_v6`, `grounded_v5`, `grounded_v4`, `grounded_v3`, `grounded_v2`, `map_reduce_v1`) are
kept as baselines. Pick one with `--strategy grounded_v13`, or with
`"extraction_strategy": "grounded_v13"` in HTTP or gRPC request options.

## Read the result

- `property_graph`: `entities[]` (`id`, `type`, `properties`, `provenance`) and `relations[]` (`source_id`, `target_id`, `type`). Facts that failed verification are listed under `held` with a reason; report them instead of dropping them.
- `auto_ontology_mcp`: every top-level key is the argument of an auto-ontology-mcp tool (`entities` → `define_entity`, `records` → `add_records`, `concepts` → `save_concept`, `passages` → `save_passages`, `glossary` → `save_glossary`).

When you quote a fact to the user, cite its provenance so they can check the source.

## Setup

- Install: `cargo install --git https://github.com/gogoymh/ontology-anything`
- Model calls need `OPENROUTER_API_KEY`. Video needs `ffmpeg` on `PATH`.
- For many files or a long-running service, `ontology-anything serve` starts the HTTP (:8080) and gRPC (:50051) API.
