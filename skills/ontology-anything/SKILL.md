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
- `--strategy`: extraction strategy, `grounded_v13` by default (see below).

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

The default strategy is `grounded_v13`. Rust parses tables (including qualified `<qualifier> <alias>`
headers like `office city` and `hq city`) and plain declarative sentences itself (preserving exact
Korean stems, conjunction clauses, and clause boundaries without greedy cross-comma capture).
Other prose gets two model passes: Pass 1 extracts, then Pass 2
gleans what was missed (`+E`, `+R`) and rejects wrong facts (`-E`, `-R`) in one
delta call. Every fact, Pass 2 additions included, must appear in the source, and
`closure_v5` adds the links the schema implies (containment, place of an event,
demonym and country). Facts the critic rejected show up in `held` as `low_agreement`.
A hygiene and mention-review pass, with no model call, merges name variants of one entity (`the U.S.`
and `United States` become one entity with both as aliases), keeps only the initial of
an anonymized person (`A 씨` -> `A`), and moves self-loops and pronoun-only entities of any
type to `held`. Korean titles and stacked place/org prefixes across scripts become aliases
copied from the text (`김` also answers to `김 선수`, `Air Force Institute of Technology` to `U.S. Air Force Institute of Technology`),
a leading title on a person's name gives the bare name (`Engineer Ingrid Holm` -> `Ingrid Holm`),
a possessive phrase gives the person it names (`박씨의 딸` -> `박`), and `전`/`현` before a title
is not part of the name. A short prose document then gets a relation-gleaning call that lists
missing relations; one with a person at either end is kept only when both names share a sentence,
`WITHIN` keeps a two-sentence window, and other cross-sentence links require both sentences to belong
to the same discourse component (shared entity chain or anaphoric continuation). For audio and video,
a non-person name the two speech hearings spell a few edits apart is kept (`ClaimDesk` / `claim task`).
Any disputed name they spell differently goes to a lightweight transcript-only third hearing: the spelling
it shares with a full-size model wins, and with no such majority the name stays in `held`. Next, a name
the text only writes inside a longer extracted name (`Canada` in `Liberal Party of
Canada`) is part of that name, not an entity of its own: it moves to `held` with its
relations, while a name written on its own is kept; multilingual boundary aliases (geographic descriptors,
possessive facilities, Korean address/regional/jurisdictional forms, parenthetical acronyms) are copied
verbatim, reflexive demonym `WITHIN` loops are dropped, and any relation whose endpoints do not co-occur
within three consecutive sentences moves to `held`. Finally, a Stage-4 adversarial evidence adjudicator
audits the post-glean prose graph: graph-degree-guarded `-E` pruning moves unanchored non-entity
`Organization` false positives (works, journals, events, TV shows, or lowercase descriptive phrases) to
`held`, while targeted `-R` adjudication prunes unsupported biographical relations, cross-sentence
`LOCATED_IN`/`WORKS_FOR` co-occurrence guesses, and distant `WITHIN` links before a final zero-UFR check.
On top of Stage-4, `grounded_v13` adds a Stage-5 cross-family decision stage: an independent adjudicator
(`openai/gpt-5.6-luna`) audits the graph and recovers missed `SUBSIDIARY_OF` and `EDUCATED_AT` relations,
while a confidence-routed calibrated logprob Decision Model (`openai/gpt-4o-mini` via `ModelProvider::decide()`)
scores disputed cross-sentence relations (`P(KEEP)`) before moving low-agreement links to `held`.

Older strategies (`grounded_v12`, `grounded_v11`, `grounded_v10`, `grounded_v9`, `grounded_v8`, `grounded_v7`, `grounded_v6`, `grounded_v5`, `grounded_v4`, `grounded_v3`, `grounded_v2`, `map_reduce_v1`) are
kept as baselines. Pick one with `--strategy grounded_v4`, or with
`"extraction_strategy": "grounded_v4"` in HTTP or gRPC request options.

## Read the result

- `property_graph`: `entities[]` (`id`, `type`, `properties`, `provenance`) and `relations[]` (`source_id`, `target_id`, `type`). Facts that failed verification are listed under `held` with a reason; report them instead of dropping them.
- `auto_ontology_mcp`: every top-level key is the argument of an auto-ontology-mcp tool (`entities` → `define_entity`, `records` → `add_records`, `concepts` → `save_concept`, `passages` → `save_passages`, `glossary` → `save_glossary`).

When you quote a fact to the user, cite its provenance so they can check the source.

## Setup

- Install: `cargo install --git https://github.com/gogoymh/ontology-anything`
- Model calls need `OPENROUTER_API_KEY`. Video needs `ffmpeg` on `PATH`.
- For many files or a long-running service, `ontology-anything serve` starts the HTTP (:8080) and gRPC (:50051) API.
