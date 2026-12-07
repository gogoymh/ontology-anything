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

## Read the result

- `property_graph`: `entities[]` (`id`, `type`, `properties`, `provenance`) and `relations[]` (`source_id`, `target_id`, `type`). Facts that failed verification are listed under `held` with a reason; report them instead of dropping them.
- `auto_ontology_mcp`: every top-level key is the argument of an auto-ontology-mcp tool (`entities` → `define_entity`, `records` → `add_records`, `concepts` → `save_concept`, `passages` → `save_passages`, `glossary` → `save_glossary`).

When you quote a fact to the user, cite its provenance so they can check the source.

## Setup

- Install: `cargo install --git https://github.com/gogoymh/ontology-anything`
- Model calls need `OPENROUTER_API_KEY`. Video needs `ffmpeg` on `PATH`.
- For many files or a long-running service, `ontology-anything serve` starts the HTTP (:8080) and gRPC (:50051) API.
