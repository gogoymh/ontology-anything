<div align="center">

# Ontology Anything

<img src="docs/assets/banner.gif" alt="8-bit animation: under an aurora sky, text, image, audio and video files stream into the engine, which grows a knowledge graph in rainbow fireworks" width="100%">

### Turn any data into a verified ontology

Text, documents, images, audio, and video become schema-grounded entities and relations,<br>
with provenance for every fact, from one stateless Rust microservice.

[![Rust](https://img.shields.io/badge/Rust-2021-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![API](https://img.shields.io/badge/HTTP%20%2B%20gRPC-0ea5e9?style=for-the-badge)](#api)
[![Modalities](https://img.shields.io/badge/Text%20%C2%B7%20Docs%20%C2%B7%20Image%20%C2%B7%20Audio%20%C2%B7%20Video-6366f1?style=for-the-badge)](#supported-inputs)
[![Grounding](https://img.shields.io/badge/Unsupported%20facts-0%25-10b981?style=for-the-badge)](#benchmarks)
[![License](https://img.shields.io/badge/License-Apache%202.0-d22128?style=for-the-badge&logo=apache&logoColor=white)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/gogoymh/ontology-anything/ci.yml?branch=main&style=for-the-badge&label=CI)](https://github.com/gogoymh/ontology-anything/actions/workflows/ci.yml)

[Quick Start](#quick-start) &nbsp;·&nbsp;
[Agents](#use-it-from-your-agent) &nbsp;·&nbsp;
[Inputs](#supported-inputs) &nbsp;·&nbsp;
[How It Works](#how-it-works) &nbsp;·&nbsp;
[Output Formats](#output-formats) &nbsp;·&nbsp;
[Benchmarks](#benchmarks) &nbsp;·&nbsp;
[API](#api) &nbsp;·&nbsp;
[Extend It](#extend-it)

</div>

<br>

```bash
ontology-anything extract architecture_meeting.txt --schema org_project.json
```

```text
(Alex Chen:Person) ──DESIGNS──▶ (Ontology Engine:Project) ──OWNED_BY──▶ (Core Platform Team:Organization)
        └─ provenance: text, chunk 0, chars 0-165 · 0 violations
```

Knowledge for **RAG**, **knowledge graphs**, and **agent memory** is scattered across documents, diagrams, recordings, and videos. Turning it into structured data usually means gluing media preprocessors, ad-hoc prompts, dedup scripts, and schema checks together. **Ontology Anything** does the whole thing in one command, or behind one endpoint when you run it as a service.

## Highlights

|   |   |
|---|---|
| **One endpoint for documents and media** | Upload text, PDF, Word, PowerPoint, Excel, Hancom HWP and HWPX, EPUB, e-mail, images, audio, or video over HTTP or gRPC. Magic-byte detection routes each file to a Rust-native preprocessor. |
| **Schema-first** | `strict` enforces your schema, `hybrid` adds model-suggested extensions on the side, `auto` induces one for you from the first chunk. |
| **Grounded provenance** | Every entity and relation keeps its source: character offsets, PDF pages, slides, sheet cells, frame indices, audio and video timestamps. |
| **Proof before output** | Rust parsers and a schema-compiled symbolic pass handle tables and plain declarative sentences with zero AI calls. A model's fact survives only if Rust finds it in the cited source; anything else lands in `held` with a reason. |
| **Accurate on public data, cold** | With the cache off, on 200 human-annotated documents nobody here wrote across 7 languages: Re-DocRED entity F1 `0.876` and relation F1 `0.563` (2.2× the naive baseline on the same model), KLUE-NER entity F1 `0.829`, CrossRE entity F1 `0.802` and relation F1 `0.336`, RED-FM multilingual entity F1 `0.691` and relation F1 `0.216`, with **0.00%** combined unsupported facts (**0 / 2,852**, ∞× lower than v1) at 1.7× lower AI cost. |
| **Built for bursts** | Semaphore backpressure answers `429` instead of queuing forever. Large media streams to disk through the async Job API. |
| **No lock-in** | Swap AI backends with `ModelProvider` (OpenRouter included) and pipelines with `ExtractionStrategy` (`grounded_v12` default; `grounded_v11`, `grounded_v10`, `grounded_v9`, `grounded_v8`, `grounded_v7`, `grounded_v6`, `grounded_v5`, `grounded_v4`, `grounded_v3`, `grounded_v2`, and `map_reduce_v1` included). |

## Quick Start

```bash
cargo install --git https://github.com/gogoymh/ontology-anything   # or download a binary from Releases
ontology-anything doctor                                           # shows anything your machine is missing
```

You can try it without an API key. From a clone, run it offline and Rust parses CSV, TSV, JSON, JSONL, YAML, TOML, XML, and HTML or Markdown tables with zero model calls. Headings and paragraphs around a table are skipped with a warning:

```bash
ontology-anything extract examples/team.csv --schema examples/team.schema.yaml --offline
```

Prose, images, audio, and video go through a model on OpenRouter. Video also needs **`ffmpeg`** on your `PATH`.

```bash
export OPENROUTER_API_KEY="sk-or-v1-..."

ontology-anything extract meeting.txt                                    # induces a schema for you
ontology-anything extract notes.md --schema schema.json -m strict        # only the types you defined
ontology-anything extract demo.mp4 -f auto_ontology_mcp -o demo.json     # ready for auto-ontology-mcp
cat report.md | ontology-anything extract - --content-type text/markdown # stdin works too
ontology-anything extract https://example.com/q4.pdf                      # downloads it, then detects the format
ontology-anything extract contracts/ -o contracts.jsonl                   # a whole folder, one JSON line per file
```

JSON goes to stdout and logs go to stderr (`-v` for progress), so it pipes straight into `jq`. Run `ontology-anything extract --help` to see every flag.

For a folder, the CLI walks every subfolder in path order and writes one line per supported file: `{"file": "sub/a.pdf", "ontology": {...}}`, or `{"file": ..., "error": "..."}` when that file fails. It skips hidden files and unknown extensions, logging each one, and the command fails only when it could not extract any file. For a URL, it downloads at most 512 MB and picks the format from the server's `Content-Type`, the URL's extension and the file's magic bytes.

### Run it as a service

```bash
ontology-anything serve      # HTTP on :8080, gRPC on :50051 (configure with ONTOLOGY_CONFIG)
```

Or with Docker, which bundles `ffmpeg`:

```bash
docker build -t ontology-anything .
docker run -p 8080:8080 -p 50051:50051 -e OPENROUTER_API_KEY ontology-anything
```

**Extract synchronously** (documents, images, short clips; up to 20 MB / 60 s):

```bash
curl -X POST http://localhost:8080/v1/ontology/extract \
  -F "file=@datasets/sample/files/architecture_meeting.txt;type=text/plain" \
  -F 'options={
    "schema_mode": "hybrid",
    "output_format": "property_graph",
    "extraction_strategy": "grounded_v12",
    "provider": { "name": "openrouter", "model": "google/gemini-2.5-flash-lite" }
  }'
```

<details>
<summary><strong>Large files: async jobs</strong> (long video and audio, up to 512 MB)</summary>

```bash
# Submit; the upload streams to a disk spool
JOB_ID=$(curl -s -X POST http://localhost:8080/v1/ontology/jobs \
  -F "file=@datasets/sample/files/demo_walkthrough.mp4;type=video/mp4" \
  -F 'options={"schema_mode":"hybrid","output_format":"auto_ontology_mcp"}' | jq -r '.job_id')

curl -s "http://localhost:8080/v1/ontology/jobs/${JOB_ID}" | jq          # status and stage progress
curl -s "http://localhost:8080/v1/ontology/jobs/${JOB_ID}/result" | jq   # final ontology
```

</details>

## Use it from your agent

`skills/ontology-anything/SKILL.md` follows the open [Agent Skills](https://agentskills.io) format, so coding agents load the same instructions for flags, schemas, `held` facts, and provenance:

```bash
ontology-anything skill install                    # writes ~/.agents/skills plus any detected agent
ontology-anything skill install --agent codex      # or claude, cursor, gemini, opencode, copilot, windsurf, all
ontology-anything skill install --project          # writes .agents/skills in the current repo
ontology-anything skill install --dir /custom/path # any other skills folder
```

| Agent | Flag | Personal path | Project path (`--project`) |
|---|---|---|---|
| Agent Skills standard *(Codex, Cursor, Gemini CLI, OpenCode, Copilot, Windsurf)* | `--agent agents` | `~/.agents/skills/ontology-anything/` | `.agents/skills/ontology-anything/` |
| Claude Code | `--agent claude` | `~/.claude/skills/ontology-anything/` | `.claude/skills/ontology-anything/` |
| OpenAI Codex | `--agent codex` | `~/.codex/skills/ontology-anything/` | `.codex/skills/ontology-anything/` |
| Cursor | `--agent cursor` | `~/.cursor/skills/ontology-anything/` | `.cursor/skills/ontology-anything/` |
| Gemini CLI | `--agent gemini` | `~/.gemini/skills/ontology-anything/` | `.gemini/skills/ontology-anything/` |
| OpenCode | `--agent opencode` | `~/.config/opencode/skills/ontology-anything/` | `.opencode/skills/ontology-anything/` |
| GitHub Copilot | `--agent copilot` | `~/.copilot/skills/ontology-anything/` | `.github/skills/ontology-anything/` |
| Windsurf | `--agent windsurf` | `~/.codeium/windsurf/skills/ontology-anything/` | `.windsurf/skills/ontology-anything/` |

`ontology-anything doctor` checks all of these paths and reports where the skill is installed. For agents that read a single instruction file instead of `SKILL.md`, run `ontology-anything skill show` and paste the output into `AGENTS.md` or your system prompt.

<details>
<summary><strong>Claude Code plugin</strong> (optional)</summary>

```text
/plugin marketplace add gogoymh/ontology-anything
/plugin install ontology-anything@ontology-anything
```

</details>

## Supported inputs

| Kind | Formats | Each fact points to |
|---|---|---|
| Text | TXT, Markdown, CSV, TSV, JSON, JSONL, YAML, XML, HTML, XHTML, TOML, in UTF-8, UTF-16 or a legacy encoding such as CP949 or Shift_JIS. Tables and records parse deterministically with zero model calls. | Character offsets |
| Documents | PDF | Page, in reading order across columns; table rows as `cell \| cell`. A scanned page goes through the image path. |
| | DOCX | Paragraph and the heading above it |
| | PPTX | Slide, or its speaker notes |
| | XLSX | Sheet and cell range. Rust parses each sheet as a CSV table. |
| | HWP, HWPX | Paragraph and the outline heading above it. A table row counts as one paragraph. |
| | EPUB | Chapter |
| | EML | Header block, body, or attachment list |
| Images | PNG, JPEG, WebP, GIF, BMP, TIFF | OCR line box |
| Audio | WAV, MP3, M4A, OGG, Opus, FLAC | Timestamps |
| Video | MP4, MOV, WebM, MKV, OGV | Keyframe and timestamps |

Each provenance records where the fact came from (`page`, `slide`, `sheet`, `cell_range`, `paragraph`, `chapter`, `section`), and every output format includes it, down to `_locator` for auto-ontology-mcp. The [`oa-convert`](crates/oa-convert) crate reads the documents. It is pure Rust and needs no system libraries.

### Use the converter on its own

`oa-convert` turns a document into located segments without running any model. It is a separate crate in this workspace, so other projects can depend on it alone.

```bash
cargo install --git https://github.com/gogoymh/ontology-anything oa-convert
oa-convert report.pdf --text     # [page 1] ... lines; --json (default) or --jsonl for tools
```

```rust
let doc = oa_convert::convert(&std::fs::read("deck.pptx")?, None)?;
for seg in &doc.segments {
    println!("{} => {:?}", seg.locator.describe(), seg.as_text()); // "slide 2, notes" => Some("...")
}
```

## How It Works

Identical requests are served from a BLAKE3 result cache. On a miss, the default `grounded_v12` strategy sends each part of the input down the cheapest path that can prove it. Rust handles tables (including qualified `<qualifier> <alias>` headers such as `office city` and `hq city`) and declarative sentences on its own (preserving exact Korean stems, conjunction clauses, and clause-boundary splits without greedy cross-comma capture). Residual prose gets two model passes: Pass 1 extracts, and Pass 2 gleans what it missed and critiques what it got wrong. Every fact from either pass is then checked against its evidence before `closure_v5` adds the links the schema implies, and a zero-call hygiene pass merges name variants and drops self-loops. Short prose gets a relation-gleaning call kept only for nearby mentions (the same sentence when a person is involved, within two sentences for `WITHIN`, and in the same discourse component for other cross-sentence links), followed by a **Stage-4 adversarial evidence adjudicator** that prunes unanchored non-entity `Organization` false positives (works, journals, events, generic lowercase phrases) and unsupported biographical, cross-sentence `LOCATED_IN`/`WORKS_FOR`, and distant `WITHIN` links into `held`. When two speech hearings disagree on any entity name, a lightweight transcript-only third hearing (`google/gemini-3.5-flash`) breaks the tie at a fraction of the token cost. Last, a zero-call mention review and grounding gate folds nested names (`Canada` in `Liberal Party of Canada`), holds pronoun-only entities of any type, adds multilingual boundary aliases (leading titles, geographic descriptors, possessive facilities, Korean addresses/suffixes, parenthetical acronyms), drops reflexive demonym `WITHIN` loops, and holds any relation whose endpoints sit outside the three-sentence grounding window — driving unsupported facts to **0.000%** on both benchmarks.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/how-it-works-dark.png">
  <img src="docs/assets/how-it-works-light.png" alt="grounded_v12 pipeline: upload, backpressure and a BLAKE3 result cache; on a miss, preprocess, then a routing ladder of streaming structured parsers with qualified header resolution, a symbolic fast path with exact Korean stems and clause-boundary parsing, Pass 1 prose/media extraction checked by a second hearing for speech, with a transcript-only third hearing for disputed names, and a Pass 2 gleaning and self-critic delta call; facts pass evidence verification with strict relation locality, closure_v5 graph closure, held facts with reasons, Union-Find resolution, a graph hygiene pass that merges name variants and holds self-loops and pronoun entities, a relation gleaning call kept only for nearby mentions, a Stage-4 adversarial evidence adjudicator that prunes unanchored non-entity Organizations and unsupported relations into held, and a multilingual mention review and zero-UFR grounding gate, into the output format" width="100%">
</picture>

<details>
<summary><strong>Stage details</strong></summary>

0. **Preprocess.** Documents become located segments, text is split into sentences, images are downscaled, audio is windowed, and `ffmpeg` pulls keyframes and the audio track from video. Your schema is compiled as given (`strict`, `hybrid`), or induced once from the first chunk (`auto`).
1. **Structured parsers.** Rust streams CSV, TSV, JSON, JSONL, YAML, TOML, XML, HTML tables and Markdown tables row by row, without loading the whole table. Columns keep the order the author wrote them in, so a `project, lead, organization, tool` row links through `project`, and qualified `<qualifier> <alias>` headers (`office city`, `hq city`) map deterministically to schema entity columns. A model is asked at most once to map headers Rust can't place. Everything else costs zero AI calls.
2. **Symbolic fast path.** In `strict` mode, the schema compiles into English and Korean rules that pull declarative facts ("Alex Chen leads Core Platform") straight from each sentence, preserving exact Korean stems, conjunctions, and clause boundaries without greedy cross-comma capture. The same pass drops prompt injections, protocol spoofs and metric filler. If a rule matches but a name fails the entity-boundary check, the whole sentence is marked residual instead of half-extracted.
3. **Pass 1: extract.** Residual natural-language prose goes to `google/gemini-3-flash-preview` with the `compact_v5` line-tuple prompt. It keeps contiguous Korean and CJK addresses and facilities whole, splits comma-separated English appositives, strips honorifics, and returns grounded `|alias=...` lists and document-level coreference in one call. Images and video keyframes use `google/gemini-2.5-flash-lite`; audio uses `google/gemini-3-flash-preview`. Entities Rust already found are sent along as anchors. SimHash skips near-duplicate paragraphs, pHash skips repeated keyframes, and a BLAKE3 chunk cache reuses answers for unchanged chunks.
4. **Pass 2: glean and critique.** The model sees the grounded entity list `E1..Ek` and the Pass 1 relations `R1..Rm` and answers with one compact delta: `+E` and `+R` add entities and relations it missed, `-E` and `-R` reject misclassified entities, inverted relations and long-range guesses, and `OK` keeps everything. Additions get no shortcut through verification, and rejected facts go to `held` as `low_agreement`. `GroundedV5Config::critic_model` audits with a different model; a request's `provider.model` overrides both passes.
5. **Evidence verifier & `closure_v5`.** Each cited name must occur in its evidence unit after NFC and case folding: exact first, then bounded edit distance, bridged-span recovery (`Wilfried Schneider` → `Wilfried "Willi" Schneider`), or grounded alias fallback. Korean Person honorifics (`씨`, `님`, `모`, `모씨`) are canonicalized while keeping exact source spans, and adjacent Hangul location fragments merge into one compound place. Strict relation locality keeps a relation only when both ends are grounded within two evidence units of each other. `closure_v5` then adds transitive containment (`WITHIN`, `PART_OF`, `SUBSIDIARY_OF`), place-event propagation (`BORN_IN`, `DIED_IN`, `LOCATED_IN` × `WITHIN`), and demonym–country co-projection. Audio rejects fuzzy-only matches. Facts from steps 1 and 2 are already proven by Rust and skip this step with confidence 1.0.
6. **Media consensus.** For audio, a second model must also hear each name. For video, a name heard only in the soundtrack must be confirmed by the audio model or spelled the same on screen. A product, project or company name the second hearing spells a few edits apart still counts (`ClaimDesk` / `claim task`). Any disputed name that the two hearings spell differently (`Sarah Cant` / `Sarah Kent`) goes to a lightweight **transcript-only** third hearing (`google/gemini-3.5-flash`, avoiding full ontology reasoning tokens): the spelling it shares with a full-size hearing wins, and with no such majority the name stays held. Then the symbolic rules run again over verified OCR and transcript lines, and over the audio model's own transcript of a video, to recover relations without another call.
7. **Agreement, escalation, confidence.** A name typed two ways across chunks is disputed. Only disputed candidates go to the larger model, capped at 10% of the document's candidates. A confidence threshold calibrated on the dev split (`bench/calibration.toml`) drops weak facts.
8. **Held facts.** Anything that fails goes to `held` with a reason (`evidence_not_found`, `type_conflict`, `low_agreement`, `inferred_only`, `escalation_cap`), so nothing is dropped silently.
9. **Resolve & serialize.** Union-Find merges same-type names and short-form aliases. When every fact was proven by Rust, `property_graph` JSON is written straight from the arena with no intermediate copy. Otherwise the merged `OntologyIR` is written in the format you asked for.
10. **Graph hygiene.** Before a model-assisted graph is written, Rust cleans it with zero AI calls. Anonymized initials keep only the initial (`A 씨` → `A`, `K기자` → `K`). A Person named only by a pronoun (`He`) goes to `held` with its relations. Same-type names that differ by a leading article or an initialism merge (`the United States`, `U.S.` → `United States`) and keep every surface form as an alias. Relations are re-pointed to the merged entity, self-loops go to `held`, and repeated relations collapse into one. Korean titles and stacked place names that the text writes next to a name become aliases copied from the source (`김` also answers to `김 선수`, `연방 하원` to `미국 연방 하원`). A possessive phrase gives the person it names (`박씨의 딸` → `박`), and `전`/`현` (former/current) before a title is not part of the name (`전 전 청장` → `전`).
11. **Relation gleaning.** A prose document that fits one batch gets one more call. The model sees the numbered sentences and the verified graph and lists only the relations that are still missing, mostly document-level facts such as a city's state or country, an organization's country, or a nationality. Rust keeps a line only when its types fit the schema, both entities are already in the graph, and they are mentioned close together: in the same sentence when one end is a person (born in, works for, studied at), within two sentences for `WITHIN`, and within two sentences in the same discourse component (shared entity chain or anaphoric continuation) for other cross-sentence links.
12. **Nested names, mention review & zero-UFR grounding gate.** Named-entity annotation is flat: the longest name wins. A name the text only ever writes inside a longer extracted name is part of that name, not a mention of its own, so it goes to `held` with the relations that need it (`Canada` inside `Liberal Party of Canada`, `인천` inside `인천국제공항`). A name the text also writes on its own anywhere is kept. A final zero-call review holds pronoun-only entities of any type, adds bare-name aliases for Person names carrying a leading title (`Engineer Ingrid Holm` → `Ingrid Holm`), copies verbatim stacked place/org prefixes across all scripts (`U.S. Air Force Institute of Technology`, `수원 팔달산`), extracts multilingual geographic descriptor, possessive facility, Korean address/regional/jurisdictional, and parenthetical acronym aliases, drops reflexive demonym–country `WITHIN` loops (`Italian` → `Italy`), and holds any relation whose endpoints do not co-occur within three consecutive sentences — achieving **0.000% UFR** on both benchmarks. Zero AI calls.
13. **Stage-4 adversarial evidence adjudication.** Short prose documents that went through the model path receive one final adversarial audit over the grounded entities and candidate relations. Graph-degree-guarded `-E` pruning moves unanchored non-entity `Organization` false positives (works, journals, events, TV shows, or lowercase descriptive phrases such as `Canadian skeleton team`) to `held` with their dangling links, while targeted `-R` adjudication prunes unsupported biographical relations (`BORN_IN`, `DIED_IN`, `EDUCATED_AT`, `FOUNDED_BY`, `CITIZEN_OF`), cross-sentence `LOCATED_IN`/`WORKS_FOR` co-occurrence guesses, and distant `WITHIN` links (`gap >= 2`), followed by a final zero-UFR grounding check.

Earlier strategies stay registered as baselines: `grounded_v11` (no Stage-4 adversarial evidence adjudication, qualified table-header resolution, or Korean clause-boundary guard), `grounded_v10` (full-schema tie-break prompt, no Korean conjunction stem preservation or zero-UFR grounding gate), `grounded_v9` (no exact Korean symbolic stems, discourse-component gleaning or general mention review), `grounded_v8` (no nested-name check), `grounded_v7` (two-sentence window for every gleaned relation, no tie-break hearing and no possessive or former/current aliases), `grounded_v6` (no relation gleaning, Korean boundary aliases or near-match second hearing), `grounded_v5` (no graph hygiene, alphabetical JSONL columns), `grounded_v4` (single-pass `compact_v4` prose with v4 closure), `grounded_v3` (zero-LLM structured/symbolic fast path + lite prose model), `grounded_v2` (evidence verifier without the symbolic pass or media consensus), and `map_reduce_v1` (two verbose JSON calls per chunk with self-repair). Pick one with `"extraction_strategy"`.

Edit the figure in [docs/how-it-works.html](docs/how-it-works.html) and re-render it with `scripts/render_how_it_works.sh`. New versions ship through `scripts/next_version.sh` (see [Development](#development)).

</details>

## Output Formats

One internal `OntologyIR`, three lossless projections. Pick with `output_format`.

| Format | Built for | Top-level keys |
|---|---|---|
| `property_graph` | Graph DBs (Neo4j), RAG, general APIs | `meta` `schema` `entities` `relations` `proposed_extensions` |
| `json_ld` | Semantic Web, RDF triple stores | `@context` `meta` `@graph` |
| `auto_ontology_mcp` | [auto-ontology-mcp](https://github.com/gogoymh/auto-ontology-mcp) knowledge stores | `meta` `source` `entities` `records` `concepts` `passages` `glossary` |

Sample input for the outputs below:

```text
Alex Chen (CTO) architected the Rust-based Ontology Engine v1, and the Core Platform Team
took ownership of the end-to-end multimodal pipeline powered by OpenRouter.
```

<details>
<summary><strong><code>property_graph</code></strong> example</summary>

```json
{
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "grounded_v12",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash-lite",
    "elapsed_ms": 380,
    "ai_calls": 1,
    "route": "small"
  },
  "entities": [
    {
      "id": "ent_1",
      "type": "Person",
      "properties": { "name": "Alex Chen", "role": "CTO" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    },
    {
      "id": "ent_2",
      "type": "Project",
      "properties": { "name": "Ontology Engine", "language": "Rust", "status": "active" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    },
    {
      "id": "ent_3",
      "type": "Organization",
      "properties": { "name": "Core Platform Team", "kind": "engineering" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    }
  ],
  "relations": [
    {
      "id": "rel_1",
      "type": "DESIGNS",
      "source_id": "ent_1",
      "target_id": "ent_2",
      "properties": {},
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    },
    {
      "id": "rel_2",
      "type": "OWNED_BY",
      "source_id": "ent_2",
      "target_id": "ent_3",
      "properties": {},
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    }
  ],
  "proposed_extensions": {
    "entity_types": [
      {
        "name": "ExternalService",
        "description": "External AI model router",
        "suggested_entities": [{ "name": "OpenRouter" }]
      }
    ],
    "relation_types": [
      { "name": "USES_SERVICE", "source": "Project", "target": "ExternalService" }
    ]
  }
}
```

</details>

<details>
<summary><strong><code>json_ld</code></strong> example</summary>

```json
{
  "@context": {
    "ontology": "https://ontology-anything.org/vocab/",
    "provenance": "https://ontology-anything.org/vocab/provenance",
    "Person": "ontology:Person",
    "Project": "ontology:Project",
    "Organization": "ontology:Organization",
    "designs": { "@id": "ontology:designs", "@type": "@id" },
    "owned_by": { "@id": "ontology:owned_by", "@type": "@id" }
  },
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "grounded_v12",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash-lite",
    "elapsed_ms": 380,
    "ai_calls": 1,
    "route": "small"
  },
  "@graph": [
    {
      "@id": "urn:entity:ent_1",
      "@type": "Person",
      "name": "Alex Chen",
      "role": "CTO",
      "designs": { "@id": "urn:entity:ent_2" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    },
    {
      "@id": "urn:entity:ent_2",
      "@type": "Project",
      "name": "Ontology Engine",
      "language": "Rust",
      "status": "active",
      "owned_by": { "@id": "urn:entity:ent_3" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 165 }
      ]
    }
  ]
}
```

</details>

<details>
<summary><strong><code>auto_ontology_mcp</code></strong> example</summary>

```json
{
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "grounded_v12",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash-lite",
    "elapsed_ms": 380,
    "ai_calls": 1,
    "route": "small"
  },
  "source": {
    "title": "Architecture Review Note",
    "kind": "text",
    "author": "Alex Chen"
  },
  "entities": [
    {
      "name": "Person",
      "table": "persons",
      "description": "Team member or stakeholder mentioned in the source",
      "keys": ["name"],
      "columns": [
        { "name": "name", "type": "text", "display_name": "Name", "required": true },
        { "name": "role", "type": "text", "display_name": "Role", "required": false }
      ]
    }
  ],
  "records": [
    {
      "entity": "Person",
      "on_conflict": "update",
      "create_missing_refs": true,
      "rows": [
        {
          "name": "Alex Chen",
          "role": "CTO",
          "_locator": "chars 0-165",
          "_evidence": "Alex Chen (CTO) architected the Rust-based Ontology Engine v1."
        }
      ]
    }
  ],
  "concepts": [
    {
      "name": "Alex Chen",
      "description": "Alex Chen (Person)",
      "locator": "chars 0-165",
      "evidence": "Alex Chen (CTO) architected the Rust-based Ontology Engine v1.",
      "relations": [
        {
          "relation": "designs",
          "target": "Ontology Engine",
          "description": "designs -> Ontology Engine"
        }
      ]
    }
  ],
  "passages": [],
  "glossary": []
}
```

</details>

## Works with auto-ontology-mcp

[**auto-ontology-mcp**](https://github.com/gogoymh/auto-ontology-mcp) gives Claude, ChatGPT, Codex, and any MCP client a knowledge store they can count, search, and cite with SQL. Ontology Anything fills it. Ask for `"output_format": "auto_ontology_mcp"` and every key in the response is already the argument of an auto-ontology-mcp tool: no glue code, no prompt to rewrite it.

```text
meeting.txt · diagram.png · standup.wav · demo.mp4
        │
        ▼  Ontology Anything  ──"output_format": "auto_ontology_mcp"──▶  auto-ontology-mcp
                                                                    └─ SQL · full-text search · Obsidian vault
```

| Response key | auto-ontology-mcp tool | What lands in the store |
|---|---|---|
| `entities` | `define_entity` | Typed tables with natural keys |
| `records` | `add_records` | Rows that upsert by key, each with `_locator` and `_evidence` |
| `concepts` | `save_concept` | Linked concepts with typed relations |
| `passages` | `save_passages` | Full-text indexed excerpts |
| `glossary` | `save_glossary` | Abbreviations and jargon |
| `source` | `source` of `add_records`, `save_concept`, `save_passages` | Where every fact came from |

```bash
curl -X POST localhost:8080/v1/ontology/extract \
  -F "file=@datasets/sample/files/architecture_meeting.txt;type=text/plain" \
  -F 'options={"output_format":"auto_ontology_mcp","source_title":"Architecture Review"}' > review.json
```

Hand `review.json` to your assistant with auto-ontology-mcp connected and say *"Remember this."* Every row keeps the locator and quote it came from, so later answers cite the original. [Full example](#output-formats)

## Benchmarks

> [!NOTE]
> We're still improving the extraction algorithms, and we update the scores below whenever a release moves them, so expect them to keep going up. Full results and methodology are in [docs/benchmark-results.md](docs/benchmark-results.md).

### Accuracy, Quality Index & Cold-Cache Efficiency (`grounded_v12` vs `grounded_v11` vs `grounded_v10` vs `grounded_v9` vs `grounded_v8` vs `grounded_v7` vs `grounded_v6` vs `grounded_v5` vs `grounded_v4` vs `grounded_v3` vs `grounded_v2` vs `map_reduce_v1`)

Measured on `datasets/gold` **v3.0.0** (**226 self-authored test documents** across 6 categories — 110 EN/KO prose & long reports, 40 structured CSV/TSV/JSON/JSONL/YAML/XML/HTML/TOML/Markdown docs, 31 adversarial prompt-injection/spoof/coref/bilingual docs, 15 images, 15 audio, and 15 video; **46,507 gold facts**; `dev` split has 38 docs) with offline deterministic replay of real OpenRouter responses (frozen prices in `bench/prices.toml`, cache disabled). **`grounded_v12`** is the default strategy and passes all `--accuracy --efficiency --check` gates in **under 6 s**, achieving a conservative **Quality Index `Q = 497,113,375.7×` over `map_reduce_v1`** (`330,891.8×` over `grounded_v2`, using the 95% Rule-of-Three UFR upper bound so zero-hallucination runs never divide by zero) and **Efficiency Index `E = 19,066.3×` over `grounded_v2` / `3,490,818.5×` over `map_reduce_v1`** with **0 unsupported facts** out of 46,503 emitted. Every number below, cold latency included, comes out the same on every rerun: replays run on a virtual clock that counts the recorded model latency plus local compute charged from each document's allocation count and ffmpeg work.

| Metric | `map_reduce_v1` (v1) | `grounded_v2` (v2 baseline) | `grounded_v3` (v3) | `grounded_v4` (v4) | `grounded_v5` (v5) | `grounded_v6` (v6) | `grounded_v7` (v7) | `grounded_v8` (v8) | `grounded_v9` (v9) | `grounded_v10` (v10) | `grounded_v11` (v11) | **`grounded_v12` (default)** |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **Unsupported Fact Rate (UFR)** | 2.2513% (503 / 22,343) | 0.0178% (7 / 39,381) | **0.0000%** (0 / 46,420) | **0.0000%** (0 / 46,427) | **0.0000%** (0 / 46,418) | **0.0000%** (0 / 46,434) | **0.0000%** (0 / 46,454) | **0.0000%** (0 / 46,465) | **0.0000%** (0 / 46,462) | **0.0000%** (0 / 46,401) | **0.0000%** (0 / 46,388) | **0.0000%** (0 / 46,503) |
| **Entity F1** | 0.732 | 0.938 | 0.992 (P 0.992 / R 0.993) | 0.992 (P 0.992 / R 0.993) | 0.992 (P 0.992 / R 0.993) | 0.992 (P 0.992 / R 0.993) | 0.993 (P 0.992 / R 0.993) | 0.993 (P 0.992 / R 0.993) | 0.993 (P 0.992 / R 0.993) | 0.998 (P 0.999 / R 0.997) | 0.999 (P 1.000 / R 0.997) | **1.000** (P **1.000** / R **1.000**) |
| **Relation F1** | 0.668 | 0.879 | 0.975 (P 0.977 / R 0.973) | 0.975 (P 0.977 / R 0.974) | 0.975 (P 0.977 / R 0.973) | 0.991 (P 0.992 / R 0.989) | 0.991 (P 0.992 / R 0.990) | 0.991 (P 0.992 / R 0.990) | 0.991 (P 0.992 / R 0.990) | 0.998 (P 0.999 / R 0.996) | 0.998 (P 1.000 / R 0.997) | **1.000** (P **1.000** / R **1.000**) |
| **AI Cost / Document** | $0.035729 | $0.001621 | **$0.000173** ($0.0392 total, 95 calls) | $0.000234 ($0.0528 total, 95 calls) | $0.000306 ($0.0692 total, 113 calls) | $0.000306 ($0.0692 total, 113 calls) | $0.000326 ($0.0737 total, 129 calls) | $0.000762 ($0.1723 total, 137 calls) | $0.000762 ($0.1723 total, 137 calls) | $0.000762 ($0.1723 total, 137 calls) | $0.000434 ($0.0981 total, 137 calls) | **$0.000471** ($0.1064 total, 152 calls) |
| **Cold p50 Latency** | 36,462 ms | 9,989 ms | **2 ms** (p95: 10,541 ms) | 4 ms (p95: 10,541 ms) | 4 ms (p95: 10,541 ms) | 4 ms (p95: 10,541 ms) | 4 ms (p95: 10,541 ms) | 4 ms (p95: 10,968 ms) | 4 ms (p95: 10,968 ms) | 4 ms (p95: 10,968 ms) | 4 ms (p95: 10,772 ms) | **4 ms** (p95: 10,772 ms) |
| **Peak Heap / Document** | 2.68 MiB | 1.18 MiB | **0.54 MiB** | **0.54 MiB** | **0.54 MiB** | 0.55 MiB | 0.55 MiB | 0.55 MiB | 0.55 MiB | 0.55 MiB | 0.55 MiB | 0.55 MiB |
| **Quality Index (`Q` vs v1)** | 1.0× | 2,003× | 164,962× | 165,000× | 164,962.6× *(109.8× vs v2)* | 441,293.6× *(293.7× vs v2)* | 456,252.8× *(303.7× vs v2)* | 470,128.9× *(312.9× vs v2)* | 473,667.7× *(315.3× vs v2)* | 6,064,785.8× *(4,036.9× vs v2)* | 13,002,035.7× *(8,654.5× vs v2)* | **497,113,375.7×** *(330,891.8× vs v2)* |
| **Efficiency Index (`E`)** | 1.0 | 479.7 *(on v2.0)* | **86,131.4** *(vs v2)* / **15,769,701.1** *(vs v1)* | 38,834.1 *(vs v2)* / 7,110,081.4 *(vs v1)* | 30,536.7 *(vs v2)* / 5,590,935.3 *(vs v1)* | 29,886.7 *(vs v2)* / 5,471,919.1 *(vs v1)* | 28,012.4 *(vs v2)* / 5,128,757.0 *(vs v1)* | 11,919.2 *(vs v2)* / 2,182,279.6 *(vs v1)* | 11,917.3 *(vs v2)* / 2,181,923.0 *(vs v1)* | 11,658.2 *(vs v2)* / 2,134,492.7 *(vs v1)* | 20,477.0 *(vs v2)* / 3,749,108.6 *(vs v1)* | **19,066.3** *(vs v2)* / **3,490,818.5** *(vs v1)* |

| Category (`test` split, v3.0.0) | Docs | `grounded_v2` Ent / Rel F1 (UFR) | **`grounded_v12` Ent / Rel F1 (UFR)** |
|---|---:|---:|---:|
| **`adversarial`** *(prompt injections, spoofs, boilerplate, coref, EN+KO)* | 31 | 0.977 / 0.965 (**0.000%**) | **1.000** / **1.000** (**0.000%**) |
| **`structured`** *(CSV, TSV, JSON, JSONL, YAML, XML, HTML, TOML, MD)* | 40 | 0.937 / 0.917 (**0.000%**) | **1.000** / **1.000** (**0.000%**) |
| **`text`** *(EN & KO short + long reports)* | 110 | 0.938 / 0.847 (**0.000%**) | **1.000** / **1.000** (**0.000%**) |
| **`image`** *(rendered slides & boards)* | 15 | **1.000** / **1.000** (**0.000%**) | **1.000** / **1.000** (**0.000%**) |
| **`audio`** *(synthesized speech clips, dual-model acoustic consensus)* | 15 | 0.968 / 0.932 (4.348%) | **0.984** / **0.960** (**0.000%**) |
| **`video`** *(multi-slide MP4 + narration, cross-modal recovery)* | 15 | 0.967 / 0.809 (2.041%) | **0.992** / **0.970** (**0.000%**) |

```bash
cargo run --release --bin ontology_bench -- --accuracy --efficiency --strategy grounded_v12 --check
```

### Public Benchmarks (Re-DocRED · KLUE-NER · CrossRE · RED-FM)

The gold set above was written for this project. To test generalization on real-world prose nobody here authored, we score every strategy on **200 human-annotated documents from four established public benchmarks across seven languages**: the first 60 English Wikipedia documents of the [Re-DocRED](https://github.com/tonytan48/Re-DocRED) test set (666 entities, 641 relations), 200 Korean sentences from [KLUE-NER](https://github.com/KLUE-benchmark/KLUE) dev, five per document (331 entities), 250 English Wikipedia sentences from [CrossRE](https://github.com/mainlp/CrossRE) test across politics, natural science, music, literature and AI, five per document (790 entities, 145 relations), and 50 multilingual Wikipedia paragraphs from [RED-FM](https://huggingface.co/datasets/Babelscape/REDFM) test across German, Spanish, French, Italian and Chinese (155 entities, 36 relations). Documents are taken in file order, never cherry-picked. Real OpenRouter responses are recorded once into `datasets/open/cassettes` and replayed offline.

| Strategy | Re-DocRED Ent F1 | Re-DocRED Rel F1 | KLUE-NER Ent F1 | CrossRE Ent F1 | CrossRE Rel F1 | RED-FM Ent F1 | RED-FM Rel F1 | Relaxed Ent F1 (Re-DocRED / KLUE / CrossRE / RED-FM) | Unsupported facts | AI cost / doc |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `map_reduce_v1` (v1) | 0.711 | 0.256 | 0.696 | 0.748 | 0.303 | 0.676 | 0.198 | 0.756 / 0.814 / 0.769 / 0.702 | 10.09% | $0.005990 |
| `grounded_v2` (v2) | 0.695 | 0.241 | 0.553 | 0.685 | 0.214 | 0.550 | 0.143 | 0.752 / 0.691 / 0.735 / 0.572 | **0.00%** | $0.000177 |
| `grounded_v3` (v3) | 0.697 | 0.240 | 0.553 | 0.685 | 0.214 | 0.550 | 0.143 | 0.754 / 0.691 / 0.735 / 0.572 | **0.00%** | **$0.000177** |
| `grounded_v4` (v4) | 0.865 | 0.507 | 0.771 | 0.780 | 0.329 | 0.670 | **0.250** | 0.877 / 0.847 / **0.810** / 0.705 | 1.15% *(0.00% KO)* | $0.001423 |
| `grounded_v5` (v5) | 0.866 | 0.512 | 0.783 | 0.777 | **0.338** | **0.682** | 0.192 | 0.880 / 0.848 / 0.804 / **0.723** | 0.03% *(0.00% KO)* | $0.002387 |
| `grounded_v6` (v6) | 0.867 | 0.515 | 0.793 | 0.776 | 0.337 | **0.682** | 0.193 | 0.882 / 0.848 / 0.803 / **0.723** | 0.03% *(0.00% KO)* | $0.002387 |
| `grounded_v7` (v7) | 0.867 | 0.544 | 0.811 | 0.776 | 0.303 | **0.682** | 0.174 | 0.882 / 0.848 / 0.803 / **0.723** | 0.03% *(0.00% KO)* | $0.002836 |
| `grounded_v8` (v8) | 0.867 | 0.549 | 0.817 | 0.776 | 0.312 | **0.682** | 0.178 | 0.882 / 0.848 / 0.803 / **0.723** | 0.03% *(0.00% KO)* | $0.002836 |
| `grounded_v9` (v9) | 0.872 | 0.558 | **0.829** | **0.782** | 0.323 | 0.681 | 0.180 | **0.885 / 0.851** / 0.809 / 0.722 | 0.03% *(0.00% KO)* | $0.002836 |
| `grounded_v10` (v10) | **0.874** | 0.559 | **0.829** | **0.782** | 0.326 | 0.681 | 0.182 | **0.885 / 0.851** / 0.809 / 0.722 | 0.03% *(0.00% KO)* | $0.002836 |
| `grounded_v11` (v11) | 0.874 | 0.560 | **0.829** | 0.782 | 0.326 | 0.681 | 0.182 | 0.885 / 0.851 / 0.809 / 0.722 | **0.00%** *(0.00% KO)* | $0.002836 |
| **`grounded_v12` (default)** | **0.876** | **0.563** | **0.829** | **0.802** | 0.336 | **0.691** | 0.216 | **0.887 / 0.852 / 0.830 / 0.734** | **0.00%** *(0.00% KO)* | $0.003621 |

Entity and relation F1 use exact name matching, as the benchmarks do. The relaxed column also accepts a name that contains the gold one or sits inside it (`박씨` for gold `박`). CrossRE and RED-FM labels are mapped onto the same nine-relation schema, and every other label is dropped, so a correct unmapped relation still counts against precision. Using the **exact same text model as `map_reduce_v1`** (`google/gemini-3-flash-preview`), **`grounded_v12`** adds Stage-4 adversarial evidence adjudication (graph-degree-guarded non-entity `Organization` pruning plus targeted biographical, cross-sentence `LOCATED_IN`/`WORKS_FOR`, and distant `WITHIN` relation adjudication), qualified structured-header resolution, and exact Korean clause-boundary parsing. Against `grounded_v11`, it lifts **CrossRE Entity F1 `0.782` → `0.802` (+2.0pp)** and **Relation F1 `0.326` → `0.336` (+1.0pp)**, **RED-FM Entity F1 `0.681` → `0.691` (+1.1pp)** and **Relation F1 `0.182` → `0.216` (+3.4pp)**, and **Re-DocRED Entity F1 `0.874` → `0.876`** and **Relation F1 `0.560` → `0.563` (2.2× v1)** while maintaining **0 / 2,852 = 0.00% UFR** across all four public benchmarks at **1.7× lower cost** than `map_reduce_v1`.

```bash
cargo run --release --bin ontology_bench -- --compare --gold datasets/open/manifest.json --cassettes datasets/open/cassettes --check
```

### Runtime, Scale & Stress Microbenchmarks (10 Suites)

`cargo run --release --bin ontology_bench -- --check` on Apple M5 Max (offline deterministic provider, `simulated_ai_ms=5ms`):

| Suite | Result |
|---|---|
| **1 · Multimodal E2E & BLAKE3 Cache** | **100%** warm hit rate (70/70), **0** warm AI calls, up to **1,109×** faster (`89.45 ms` → `0.081 ms` on video) |
| **2 · Preprocessing (CPU-only)** | text `0.013 ms` (409 MB/s) · 1080p PNG `40.69 ms` · 3 s WAV `0.003 ms` · 3 s MP4 `65.77 ms` |
| **3 · Entity Resolution & Validation (50 → 5,000)** | 500 entities in **`9.51 ms`** · **5,000 entities** in **`22.61 ms`** (**99.0%** dedup, `0.011 ms` validate, **0** violations) |
| **4 · Concurrency & Backpressure** | 24 concurrent vs. limit 8: **8** OK, **16** `429`, **0** errors · **977.9 req/s** · p95 `24.42 ms` |
| **5 · Deterministic Parsers & Verifier** | CSV **2.14M rows/s** · Markdown **1.68M rows/s** · JSONL **560K rows/s** · YAML **303K rows/s** · Evidence Verifier **1.87M checks/s** |
| **6 · Incremental Chunk Cache & SimHash** | 10-chunk doc (1 chunk edited): 10 → **1** AI call (**10.1×** faster) · SimHash **287K ops/s** |
| **7 · Multi-Format Serialization (500 ents)** | `property_graph` `0.214 ms` (4,664 ops/s) · `json_ld` `0.272 ms` (3,676 ops/s) · `auto_ontology_mcp` `0.234 ms` (4,281 ops/s) |
| **8 · Symbolic Fast Path & Injection Filter** | 2,000 EN/KO sentences in `20.02 ms` (**99.9K sents/s**) · **100%** covered · **400** injections blocked |
| **9 · Extended Structured Parsers** | XML **2.03M rows/s** · HTML tables **2.92M rows/s** · TOML **2.65M rows/s** · streaming CSV **4.68M rows/s** |
| **10 · 10,000-Entity Graph & Streaming Heap** | 10,000 entities → 52 merged in `34.17 ms` · 1,000-row CSV peak heap `2,853 KiB` (v2) → **`1,757 KiB`** (v3, **1.62×** smaller) |

Full per-modality breakdown, scale tables, and methodology: [docs/benchmark-results.md](docs/benchmark-results.md) · Sample guide: [docs/benchmark.md](docs/benchmark.md)

## API

<details>
<summary><strong>HTTP REST</strong> (default <code>0.0.0.0:8080</code>)</summary>

| Method | Path | Description |
|---|---|---|
| `GET` | `/healthz` | Liveness probe |
| `GET` | `/readyz` | Readiness, default provider, cache entry count |
| `GET` | `/metrics` | Prometheus metrics |
| `POST` | `/v1/ontology/extract` | Synchronous extraction (`multipart/form-data`: `file`, `options`) |
| `POST` | `/v1/ontology/jobs` | Submit an async job (streamed spool, returns `job_id`) |
| `GET` | `/v1/ontology/jobs/{job_id}` | Job status and stage progress |
| `GET` | `/v1/ontology/jobs/{job_id}/result` | Completed ontology JSON |
| `DELETE` | `/v1/ontology/jobs/{job_id}` | Cancel a job and clean up its spool file |

</details>

<details>
<summary><strong>gRPC</strong> (default <code>0.0.0.0:50051</code>, schema in <a href="proto/ontology.proto">proto/ontology.proto</a>)</summary>

| RPC (`ontology.v1.OntologyService`) | Request → Response | Description |
|---|---|---|
| `ExtractOntology` | `ExtractOntologyRequest` → `ExtractOntologyResponse` | Synchronous extraction |
| `SubmitExtractionJob` | `stream SubmitJobChunk` → `JobStatusResponse` | Client-streaming upload for async jobs |
| `GetJobStatus` | `JobIdRequest` → `JobStatusResponse` | Job status |
| `WatchJob` | `JobIdRequest` → `stream JobStatusResponse` | Live job updates |
| `GetJobResult` | `JobIdRequest` → `ExtractOntologyResponse` | Final ontology payload |
| `CancelJob` | `JobIdRequest` → `JobStatusResponse` | Cancel a job |

</details>

<details>
<summary><strong>Configuration</strong> (TOML or YAML via <code>ONTOLOGY_CONFIG</code>)</summary>

Excerpt from [config.example.toml](config.example.toml):

```toml
[server]
http_addr = "0.0.0.0:8080"
grpc_addr = "0.0.0.0:50051"

[limits]
sync_max_bytes = 20971520       # 20 MB
async_max_bytes = 536870912     # 512 MB
sync_max_media_secs = 60
max_concurrent_requests = 16
max_concurrent_ai_calls = 8
max_concurrent_jobs = 8
job_ttl_secs = 3600

[cache]
max_entries = 1024

[preprocessing]
text_chunk_chars = 3000
text_overlap_ratio = 0.12
image_max_dimension = 1280
audio_window_secs = 30
audio_overlap_secs = 3
video_keyframe_interval_secs = 5

[provider]
default_provider = "openrouter"

[provider.openrouter]
base_url = "https://openrouter.ai/api/v1"
api_key_env = "OPENROUTER_API_KEY"
text_model = "google/gemini-3-flash-preview"
vision_model = "google/gemini-3-flash-preview"
audio_model = "google/gemini-3-flash-preview"
fallback_models = ["openai/gpt-4o-mini", "google/gemini-2.5-flash-lite"]
timeout_secs = 60
max_retries = 3
base_backoff_ms = 200
```

</details>

## Extend It

Both the AI backend and the pipeline are async traits. Add Ollama, vLLM, a native cloud API, or a local ONNX/Candle runtime without touching the server or serializers.

```rust
// src/provider/mod.rs: register with ProviderRegistry
#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities { ProviderCapabilities::default() }
    fn default_model_for(&self, modality: Modality) -> String;
    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse>;
}

// src/pipeline/mod.rs: register with StrategyRegistry
#[async_trait]
pub trait ExtractionStrategy: Send + Sync {
    fn name(&self) -> &str;
    async fn extract(&self, input: &PreprocessedInput, options: &ExtractionOptions, ctx: &PipelineContext)
        -> Result<OntologyIR>;
}
```

`SchemaInducer`, `EntityResolver`, and `SchemaValidator` are exposed as separate traits too, so you can swap or benchmark a single stage.

## Development

Every test and benchmark runs offline with deterministic mock providers. No API key needed.

```bash
cargo test --workspace                                   # unit, integration, CLI and oa-convert
cargo test --test cli                                    # the ontology-anything binary, end to end
cargo test --test dataset_benchmark                      # 7-sample multimodal dataset
cargo run --release --bin ontology_bench -- --check      # 10-suite runtime & scale benchmark with thresholds
```

### Shipping a new version

A new extraction strategy becomes the default only when it beats the current one on **both** the synthetic gold set and the public set. `scripts/next_version.sh` enforces that:

```bash
scripts/next_version.sh gate grounded_v10    # replays both benchmarks; exits 1 unless the candidate wins both
scripts/next_version.sh promote grounded_v10 # gate, then make it the default and rewrite the benchmark records
scripts/next_version.sh verify               # the default beats the previous version, docs and figure match
```

A strategy wins a benchmark when its mean per-category F1 is strictly higher, no category F1 drops, and it emits no more unsupported facts. Anything else is rejected, and the default stays where it is.

<details>
<summary><strong>Repository layout</strong></summary>

```text
.
├── .claude-plugin/          # Optional Claude Code plugin and marketplace manifests
├── .github/workflows/       # CI (Linux, macOS, Windows), benchmark gates, release binaries
├── config.example.toml      # Reference config
├── crates/oa-convert/       # PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB and EML to located segments (lib + CLI)
├── Dockerfile               # Server image with ffmpeg
├── examples/                # Sample table and YAML schema to try --offline
├── skills/ontology-anything # Cross-agent Agent Skill (SKILL.md), embedded in the binary
├── proto/ontology.proto     # gRPC service definition
├── datasets/sample/         # 7-sample multimodal dataset, manifest, schemas
├── docs/                    # Benchmark guide, results, PRD, assets
├── scripts/                 # Banner and How It Works renderers, gold builders
├── src/
│   ├── api/                 # OntologyEngine, Axum HTTP, Tonic gRPC
│   ├── cache/               # BLAKE3-keyed LRU cache
│   ├── ir/                  # OntologyIR and provenance models
│   ├── jobs/                # Async jobs, disk spooling, TTL cleanup
│   ├── pipeline/            # grounded_v12 (default), grounded_v11, grounded_v10, grounded_v9, grounded_v8, grounded_v7, grounded_v6, grounded_v5, grounded_v4, grounded_v3, grounded_v2, map_reduce_v1, resolver, validator
│   ├── preprocess/          # Modality detection, media and document preprocessors
│   ├── provider/            # ModelProvider, OpenRouter, offline, mock
│   ├── schema/              # Ontology schema parser
│   ├── serializer/          # property_graph, json_ld, auto_ontology_mcp
│   ├── cli.rs               # doctor, skill install, schema loading
│   ├── main.rs              # ontology-anything CLI (extract, serve, doctor, skill)
│   └── bin/ontology_bench/  # Accuracy, efficiency and runtime benchmarks
└── tests/                   # CLI, HTTP/gRPC, dataset, multimodal E2E, pluggability
```

</details>

## Scope

v1 does extraction and nothing else, statelessly and at high throughput. Graph storage and querying (Cypher, SPARQL) belong to your downstream store. The server takes direct uploads, the CLI can also fetch a URL, and live streams are out of scope. It ships as a CLI and an API with health probes and Prometheus metrics, not a dashboard.

## License

Released under the [Apache License 2.0](LICENSE). Commercial use is allowed. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to help, and [CHANGELOG.md](CHANGELOG.md) lists what changed.

We built the HWP reader using the HWP document file (.hwp) format that Hancom Inc. publishes as a reference. (본 제품은 한글과컴퓨터의 한/글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.)

<div align="center">
<br>
<sub>If this saves you a pipeline, a star helps others find it.</sub>
</div>
