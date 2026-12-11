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
- `--model`: override the OpenRouter model, e.g. `google/gemini-2.5-flash`. Without it, `text_model` from the config is used.
- `--pin-models`: keep the benchmark backbone (`google/gemini-3-flash-preview` + `typesafe/jev-1.14`) for reproducible runs; ignores `--model`.
- `--strategy`: extraction strategy, `grounded_v17` by default (see below). Also takes the path to your own algorithm script (`--strategy ./my_algo.py`); `ontology-anything strategies` lists every name.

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

Any domain works. Properties can carry `type`, `required`, `description` and `enum_values`;
relations can carry `properties` and `cardinality` (`one_to_one`, `one_to_many`, `many_to_one`,
`many_to_many`); `constraints` take `unique`, `required`, `enum`, `range`, `pattern`,
`cardinality`, `irreflexive` and `relation_count`. Unless the schema is exactly the benchmark one
(`Person`/`Organization`/`Location` and its nine relations), extraction is schema-driven: the prompt
comes from your schema, values are coerced to the declared types, and facts that still break it are
listed under `held` as `schema_violation`.

## How facts are found

The default strategy is `grounded_v17`. On the benchmark schema, or with `--pin-models`, it keeps the exact same fixed model backbone as `grounded_v14`, `grounded_v15`, and `grounded_v16` —
`google/gemini-3-flash-preview` for all generative LLM/VLM extraction and TypeSafe
`Jev` (`typesafe/jev-1.14`, via OpenRouter's Decisions API `ModelProvider::decide_structured()` supporting `Choice`, `Noul`, and ordinal `Score`)
for all System One classification/verification decisions.
Rust parses tables (including qualified `<qualifier> <alias>` headers like `office city` and
`hq city`) and plain declarative sentences itself (preserving exact Korean stems, conjunction
clauses, and clause boundaries without greedy cross-comma capture). For audio and video, a non-person
name the two speech hearings spell a few edits apart is kept (`ClaimDesk` / `claim task`), and any
disputed name they spell differently goes to a lightweight transcript-only third hearing: the spelling
it shares with a full-size hearing wins, and with no such majority the name stays in `held`. Residual prose first runs a Jev Discourse Mode Router (`Snippet` zero-call single-line heuristic up to 1,600 chars vs. Jev
`choice` for `Independent` sentence collections and `Coherent` narratives) *before* extraction,
then runs mode-adaptive `google/gemini-3-flash-preview` extraction and Recall Refinement
(two-pass extraction + `closure_v5` + Stage-4 adjudication + 3-View Coherent Consensus + deterministic 3-sentence geographic/nationality closure and pair verifier on
`Coherent`; Korean title/case-particle/parenthetical normalization + Native Korean Few-Shot CoT + Sentence-Local Jev `Choice` Country→Organization reclassification on Hangul `Independent` collections; Dual-View Few-Shot CoT + Entity-First 2-Stage Contrastive relation extraction with Sentence-Local Jev fusion on non-Hangul `Independent` collections with zero cross-sentence links; Translate-and-Align English Gloss + zero-call multilingual hygiene + English-glossed Jev `Score` fusion on `Snippet`), a batched Jev Entity Classifier
(`choice` over schema types + `None` with nested-subspan guards), a batched Jev Relation Verifier
(`noul` probabilities with mode- and type-calibrated thresholds), zero-call graph hygiene
and mention review (merging name variants like `the U.S.` and `United States`, keeping anonymized
initials `A 씨` -> `A`, copying Korean titles/possessives/stacked prefixes and leading person titles
like `Engineer Ingrid Holm` -> `Ingrid Holm` as verbatim aliases, and moving self-loops,
pronoun-only entities, and names that only appear inside a longer extracted name such as `Canada` in
`Liberal Party of Canada` to `held`), and a strict three consecutive sentences grounding gate —
holding unsupported or low-agreement facts (`low_agreement`, `evidence_not_found`) for 0.000%
unsupported facts.

Older strategies (`grounded_v16`, `grounded_v15`, `grounded_v14`, `grounded_v13`, `grounded_v12`, `grounded_v11`, `grounded_v10`, `grounded_v9`, `grounded_v8`, `grounded_v7`, `grounded_v6`, `grounded_v5`, `grounded_v4`, `grounded_v3`, `grounded_v2`, `map_reduce_v1`) are
kept as baselines. Pick one with `--strategy grounded_v16`, or with
`"extraction_strategy": "grounded_v16"` in HTTP or gRPC request options.

## Read the result

- `property_graph`: `entities[]` (`id`, `type`, `properties`, `provenance`) and `relations[]` (`source_id`, `target_id`, `type`). Facts that failed verification are listed under `held` with a reason; report them instead of dropping them.
- `auto_ontology_mcp`: every top-level key is the argument of an auto-ontology-mcp tool (`entities` → `define_entity`, `records` → `add_records`, `concepts` → `save_concept`, `passages` → `save_passages`, `glossary` → `save_glossary`).

When you quote a fact to the user, cite its provenance so they can check the source.

## Setup

- Install: `cargo install --git https://github.com/gogoymh/ontology-anything`
- Model calls need `OPENROUTER_API_KEY`. Video needs `ffmpeg` on `PATH`.
- For many files or a long-running service, `ontology-anything serve` starts the HTTP (:8080) and gRPC (:50051) API.
