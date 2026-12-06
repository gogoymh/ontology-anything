<div align="center">

<img src="docs/assets/banner.gif" alt="Ontology Anything — any data in, ontology out (8-bit banner)" width="100%">

# ontology-anything

**Turn any unstructured multimodal data into a verified, schema-grounded ontology — in one Rust microservice.**

[![Rust](https://img.shields.io/badge/Rust-2021%20Edition-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Protocols](https://img.shields.io/badge/API-HTTP%20REST%20%2B%20gRPC-0ea5e9?style=flat-square)](#api-reference)
[![Modalities](https://img.shields.io/badge/Modalities-Text%20%7C%20Image%20%7C%20Audio%20%7C%20Video-6366f1?style=flat-square)](#key-features)
[![Cache](https://img.shields.io/badge/Cache-BLAKE3%20Short--Circuit-10b981?style=flat-square)](#benchmarks)
[![Pipeline](https://img.shields.io/badge/Pipeline-map__reduce__v1-f59e0b?style=flat-square)](#architecture)

<p align="center">
  <a href="#why-ontology-anything">Why</a> &middot;
  <a href="#key-features">Key Features</a> &middot;
  <a href="#architecture">Architecture</a> &middot;
  <a href="#quick-start">Quick Start</a> &middot;
  <a href="#one-input-three-output-formats">Output Formats</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#api-reference">API Reference</a> &middot;
  <a href="#configuration">Configuration</a> &middot;
  <a href="#extensibility">Extensibility</a>
</p>

</div>

---

## Why `ontology-anything`?

Real-world knowledge lives across documents, architecture diagrams, meeting recordings, and walkthrough videos. Turning that raw multimodal material into structured entities, typed relations, and grounded provenance for **RAG**, **Knowledge Graphs**, **Agent Memory**, and **data pipelines** usually requires stitching together separate media preprocessors, ad-hoc LLM prompts, custom deduplication scripts, and brittle schema checks.

`ontology-anything` unifies that entire workflow into a **stateless, high-efficiency Rust microservice**:

- **One entrypoint for every modality** — upload text, images, audio, or video over HTTP REST or gRPC and receive a validated ontology JSON payload.
- **Schema-first control** — enforce strict domain contracts (`strict`), extend your schema safely with model-suggested additions (`hybrid`), or induce a consistent schema automatically (`auto`).
- **Built for throughput and predictability** — pre-preprocessing BLAKE3 caching, Rust-native media handling, Union-Find entity resolution, $O(V+E)$ deterministic validation, and fail-fast backpressure keep latency and AI costs under tight control.
- **Zero vendor or algorithm lock-in** — swap AI backends via `ModelProvider` (shipping with **OpenRouter** out of the box) and swap extraction algorithms via `ExtractionStrategy` (shipping with **`map_reduce_v1`**).

---

## Key Features

| Capability | What It Delivers |
|---|---|
| **4 Multimodal Inputs** | Direct upload of **Text** (`UTF-8`, Markdown, JSON/CSV), **Image** (`PNG`, `JPEG`, `WebP`), **Audio** (`WAV`, `MP3`, `M4A`, `FLAC`), and **Video** (`MP4`, `WebM`, `MOV`) with magic-byte validation and per-modality Rust preprocessing. |
| **3 Schema Modes** | `strict` (enforce user schema, discard undefined items), `hybrid` (prioritize user schema and surface new discoveries under `proposed_extensions`), and `auto` (2-Pass schema induction across chunks when no schema is supplied). |
| **3 Output Formats** | Lossless serialization from a unified internal `OntologyIR` to `property_graph`, `json_ld`, and `auto_ontology_mcp` bundles. |
| **Grounded Provenance** | Every extracted entity and relation carries source coordinates (character offsets, chunk IDs, image frame indices, audio/video timestamps), automatically mapped to `_locator` and `_evidence` in `auto_ontology_mcp` output. |
| **BLAKE3 Cache Short-Circuit** | Hashes `BLAKE3(input_bytes) + schema_hash + mode + strategy + provider + model + output_format` **before** preprocessing, cutting warm repeat requests to **0 AI calls** and sub-millisecond latency. |
| **Union-Find Entity Resolution** | Normalizes text (NFC, whitespace, `snake_case`) and merges cross-chunk duplicates using Exact + Alias/Fuzzy (Jaro-Winkler) matching while remapping relation endpoints and consolidating provenance. |
| **$O(V+E)$ Validation & Self-Repair** | Deterministic Rust validator checks required properties, value types, relation `source`/`target` constraints, and dangling edges, triggering up to 2 targeted local self-repair passes on violations. |
| **Backpressure & Async Job Spooling** | Semaphore-guarded fail-fast backpressure (`429 Too Many Requests`) protects latency under bursts; large media files stream to temp-file spooling via the Async Job API with automatic TTL cleanup. |
| **Pluggable Providers & Strategies** | Clean `ModelProvider` (OpenRouter default with per-modality routing, fallback chains, and exponential backoff) and `ExtractionStrategy` (`map_reduce_v1` default) traits for zero-friction extension. |

---

## Architecture

`ontology-anything` runs a **BLAKE3 cache short-circuit** ahead of its 6-stage **`map_reduce_v1`** hybrid pipeline. Identical requests bypass both media decoding and AI inference completely.

```mermaid
flowchart TD
    Req["Client Request (HTTP :8080 / gRPC :50051)"] --> BP["Semaphore Backpressure & Size Limit (429 / 413)"]
    BP --> Magic["Magic-Byte Modality Detection (detect_modality)"]
    Magic --> Cache{"BLAKE3 Content Cache Lookup"}
    Cache -- "Cache Hit (0 AI Calls)" --> FastResp["Immediate Response (cache_hit: true)"]
    Cache -- "Cache Miss" --> S1["1. Multimodal Preprocessing & Chunking (Text / Image / Audio / Video)"]
    S1 --> S2["2. Schema Compile / 2-Pass Auto Induction"]
    S2 --> S3["3. Parallel Chunk Extraction (tokio + AI Semaphore + ModelProvider)"]
    S3 --> S4["4. Normalization & Union-Find Entity Resolution"]
    S4 --> S5["5. Deterministic Schema Validation & Local Self-Repair"]
    S5 --> S6["6. Unified OntologyIR -> Target Format Serialization"]
    S6 --> Store["Store in BLAKE3 LRU Cache"]
    Store --> Resp["JSON Response (property_graph / json_ld / auto_ontology_mcp)"]
```

### Pipeline Stages (`map_reduce_v1`)

1. **Adaptive Preprocessing & Chunking** — Sentence/boundary text chunking with configurable overlap, aspect-preserving image downscaling, audio header/window segmentation, and `ffmpeg` keyframe + audio track extraction for video.
2. **Schema Compilation / 2-Pass Induction** — Compiles user schemas (`strict`/`hybrid`) into structured-output JSON Schemas, or runs Pass 1 schema induction on representative chunks (`auto`) so every chunk shares a consistent vocabulary.
3. **Parallel Chunk Extraction** — Dispatches chunks concurrently through `tokio` and a bounded AI semaphore, injecting lightweight anchor context to preserve entity consistency across chunk boundaries.
4. **Normalization & Union-Find Entity Resolution** — Applies Unicode NFC and naming normalization, merges duplicates via Union-Find (Exact + Alias/Jaro-Winkler), and remaps relations without orphans.
5. **Deterministic Validation & Local Self-Repair** — Verifies required fields, types, and `source`/`target` constraints in $O(V+E)$ time; if violations occur, sends only the failing items for up to 2 targeted repair retries.
6. **Target Format Serialization** — Projects the validated `OntologyIR` into `property_graph`, `json_ld`, or `auto_ontology_mcp` JSON.

---

## Quick Start

### Prerequisites

- **Rust** (stable toolchain, 2021 edition)
- **OpenRouter API Key** (`OPENROUTER_API_KEY`) for live model inference
- **`ffmpeg`** on your `PATH` *(optional — required only for video preprocessing)*

### 1. Configure and Run the Server

```bash
cp config.example.toml config.toml
export ONTOLOGY_CONFIG=./config.toml
export OPENROUTER_API_KEY="sk-or-v1-..."

# Starts HTTP REST on 0.0.0.0:8080 and gRPC on 0.0.0.0:50051
cargo run --release
```

### 2. Synchronous Extraction (`POST /v1/ontology/extract`)

Ideal for documents, images, and short audio clips (default limit: 20 MB / 60s media):

```bash
curl -X POST http://localhost:8080/v1/ontology/extract \
  -F "file=@datasets/sample/files/architecture_meeting.txt;type=text/plain" \
  -F 'options={
    "schema_mode": "hybrid",
    "output_format": "property_graph",
    "extraction_strategy": "map_reduce_v1",
    "provider": {
      "name": "openrouter",
      "model": "google/gemini-2.5-flash"
    }
  }'
```

### 3. Asynchronous Job Extraction (`POST /v1/ontology/jobs`)

Ideal for large videos, long audio recordings, and bulk documents (default limit: 512 MB, streamed to disk spooling):

```bash
# Submit an async extraction job
JOB_ID=$(curl -s -X POST http://localhost:8080/v1/ontology/jobs \
  -F "file=@datasets/sample/files/demo_walkthrough.mp4;type=video/mp4" \
  -F 'options={
    "schema_mode": "hybrid",
    "output_format": "auto_ontology_mcp",
    "extraction_strategy": "map_reduce_v1"
  }' | jq -r '.job_id')

# Poll job status and progress
curl -s "http://localhost:8080/v1/ontology/jobs/${JOB_ID}" | jq

# Fetch the completed ontology JSON result
curl -s "http://localhost:8080/v1/ontology/jobs/${JOB_ID}/result" | jq
```

---

## One Input, Three Output Formats

Given a single unstructured input and schema, the engine builds one internal `OntologyIR` and serializes it into whichever target format your downstream stack expects.

**Sample Input**

```text
Alex Chen (CTO) architected the Rust-based Ontology Engine v1, and the Core Platform Team
took ownership of the end-to-end multimodal pipeline powered by OpenRouter.
```

| Format | Best For | Top-Level Keys | Key Characteristics |
|---|---|---|---|
| `property_graph` | Graph DBs (e.g. Neo4j), RAG, general APIs | `meta`, `schema`, `entities`, `relations`, `proposed_extensions` | Standard node/edge arrays with full `provenance` metadata and hybrid extension proposals |
| `json_ld` | Semantic Web, RDF triple stores | `@context`, `meta`, `@graph` | `urn:entity:*` identifiers and `snake_case` typed relation links (`@type: @id`) |
| `auto_ontology_mcp` | [auto-ontology-mcp](https://github.com/gogoymh/auto-ontology-mcp) Knowledge Store ingestion | `meta`, `source`, `entities`, `records`, `concepts`, `passages`, `glossary` | Ready-to-load `define_entity`, `add_records`, and `save_concept` payloads with `_locator` / `_evidence` |

<details>
<summary><strong>1. <code>property_graph</code> output (click to expand)</strong></summary>

```json
{
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash",
    "elapsed_ms": 380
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
<summary><strong>2. <code>json_ld</code> output (click to expand)</strong></summary>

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
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash",
    "elapsed_ms": 380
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
<summary><strong>3. <code>auto_ontology_mcp</code> output (click to expand)</strong></summary>

```json
{
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "openrouter",
    "model_used": "google/gemini-2.5-flash",
    "elapsed_ms": 380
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

---

## Benchmarks

Measured with `cargo run --release --bin ontology_bench -- --check` against the 7-sample multimodal dataset (`ontology-anything-sample-v1` v1.0.0) on Apple M5 Max (18-core, 36 GiB RAM, `rustc 1.100.0`, `ffmpeg 9.0.2`) using the deterministic offline `DatasetBenchmarkProvider` (`simulated_ai_ms=5ms`).

| Benchmark Suite | Key Metrics | `--release` Result | Status |
|---|---|---|---|
| **Suite 1: Multimodal E2E (BLAKE3 Cache)** | Warm hit rate / Warm AI calls / Peak speedup | **100.0% (70/70)** / **0 calls** / **4,234.5x** (`video_demo_walkthrough`: `111.23ms` &rarr; `0.026ms`) | PASS |
| **Suite 2: Preprocessing (CPU-only)** | Text (6 chunks) / 1080p PNG resize / 3s WAV / 3s MP4 | `0.007ms` (`781 MB/s`) / `18.82ms` / `0.001ms` / `43.73ms` | PASS |
| **Suite 3: Union-Find Resolution & Validation** | 200-entity merge / Dedup ratio / Schema validation | `20.17ms` / **72.5%** (`200` &rarr; `55`) / `0.0060ms` (`0` violations) | PASS |
| **Suite 4: Concurrency & Backpressure** | 24 concurrent vs. limit 8 / Throughput / Success p95 | **8** OK, **16** `429`, **0** errors / **976.7 req/s** / `24.47ms` | PASS |

For full per-sample latency distributions, threshold assertions, and end-to-end sample payloads, see the detailed report in [docs/benchmark-results.md](docs/benchmark-results.md).

---

## API Reference

### HTTP REST API (default: `0.0.0.0:8080`)

| Method | Path | Description |
|---|---|---|
| `GET` | `/healthz` | Process liveness probe (`{"status":"ok"}`) |
| `GET` | `/readyz` | Readiness status, default provider name, and active cache entry count |
| `GET` | `/metrics` | Prometheus text-format metrics (latency, throughput, cache hits, AI usage) |
| `POST` | `/v1/ontology/extract` | Synchronous multimodal extraction (`multipart/form-data`: `file`, `options`) |
| `POST` | `/v1/ontology/jobs` | Asynchronous large-file job submission (streamed spooling, returns `job_id`) |
| `GET` | `/v1/ontology/jobs/{job_id}` | Query asynchronous job status and stage progress |
| `GET` | `/v1/ontology/jobs/{job_id}/result` | Fetch the completed ontology JSON result for a job |
| `DELETE` | `/v1/ontology/jobs/{job_id}` | Cancel an active job and clean up its temporary spool file |

### gRPC API (default: `0.0.0.0:50051`, schema: [proto/ontology.proto](proto/ontology.proto))

| RPC (`ontology.v1.OntologyService`) | Request &rarr; Response | Description |
|---|---|---|
| `ExtractOntology` | `ExtractOntologyRequest` &rarr; `ExtractOntologyResponse` | Synchronous extraction for small payloads |
| `SubmitExtractionJob` | `stream SubmitJobChunk` &rarr; `JobStatusResponse` | Client-streaming upload for large async jobs |
| `GetJobStatus` | `JobIdRequest` &rarr; `JobStatusResponse` | Unary status check for an async job |
| `WatchJob` | `JobIdRequest` &rarr; `stream JobStatusResponse` | Server-streaming subscription for live job state updates |
| `GetJobResult` | `JobIdRequest` &rarr; `ExtractOntologyResponse` | Retrieve the final serialized ontology payload |
| `CancelJob` | `JobIdRequest` &rarr; `JobStatusResponse` | Cancel a queued or running job |

---

## Configuration

Load settings via `ONTOLOGY_CONFIG=./config.toml` (supports TOML and YAML) and provide your OpenRouter key through `OPENROUTER_API_KEY`. Excerpt from [config.example.toml](config.example.toml):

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
text_model = "google/gemini-2.5-flash"
vision_model = "google/gemini-2.5-flash"
audio_model = "google/gemini-2.5-flash"
fallback_models = ["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku"]
timeout_secs = 60
max_retries = 3
base_backoff_ms = 200
```

---

## Extensibility

Both the AI backend and the extraction algorithm are abstracted behind async Rust traits so you can plug in custom providers (e.g. Ollama, vLLM, native Gemini/Anthropic/OpenAI, or local ONNX/Candle runtimes) and custom pipelines without touching server or serializer code.

### Custom AI Provider (`ModelProvider`)

Implement `ModelProvider` in `src/provider/mod.rs` and register it with `ProviderRegistry`:

```rust
#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn name(&self) -> &str;

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        ProviderCapabilities::default()
    }

    fn default_model_for(&self, modality: Modality) -> String;

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse>;
}
```

### Custom Extraction Strategy (`ExtractionStrategy`)

Implement `ExtractionStrategy` in `src/pipeline/mod.rs` and register it with `StrategyRegistry`. Individual stages (`SchemaInducer`, `EntityResolver`, `SchemaValidator`) are also exposed as independent traits for targeted experimentation and benchmarking:

```rust
#[async_trait]
pub trait ExtractionStrategy: Send + Sync {
    fn name(&self) -> &str;

    async fn extract(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<OntologyIR>;
}
```

---

## Development & Testing

All tests and benchmarks run completely offline with deterministic mock providers — no external API key required:

```bash
# Run the full unit and integration test suite
cargo test

# Run the 7-sample multimodal dataset integration tests
cargo test --test dataset_benchmark

# Run the 4-suite release benchmark with automated threshold verification
cargo run --release --bin ontology_bench -- --check

# Export full benchmark metrics to JSON
cargo run --release --bin ontology_bench -- --check --json-out /tmp/bench_report.json
```

---

## Repository Layout

```text
.
├── Cargo.toml                   # Crate metadata and dependencies
├── build.rs                     # tonic-build gRPC Protobuf code generation
├── config.example.toml          # Reference server, limits, cache, preprocessing, and OpenRouter config
├── proto/
│   └── ontology.proto           # gRPC OntologyService Protobuf definition
├── datasets/
│   └── sample/
│       ├── manifest.json        # 7-sample multimodal dataset manifest (v1.0.0)
│       ├── files/               # Text, image, audio, and video sample inputs
│       └── schemas/             # org_project.json, incident_postmortem.json
├── docs/
│   ├── benchmark.md             # Benchmark methodology and usage guide
│   ├── benchmark-results.md     # Detailed --release benchmark report and I/O examples
│   └── prd/                     # Product requirements documentation
├── src/
│   ├── main.rs                  # HTTP + gRPC server entrypoint
│   ├── lib.rs                   # Library exports
│   ├── config.rs                # TOML/YAML and environment configuration loader
│   ├── error.rs                 # Unified HTTP/gRPC error mapping
│   ├── metrics.rs               # Prometheus metrics collector
│   ├── dataset.rs               # Sample manifest loader and DatasetBenchmarkProvider
│   ├── api/                     # OntologyEngine core, Axum HTTP, and Tonic gRPC handlers
│   ├── cache/                   # BLAKE3-keyed LRU content cache
│   ├── ir/                      # Unified OntologyIR and Provenance data models
│   ├── jobs/                    # Async job manager, streaming disk spooling, and TTL cleanup
│   ├── pipeline/                # ExtractionStrategy, map_reduce_v1, Union-Find resolver, validator
│   ├── preprocess/              # Magic-byte detection and text/image/audio/video preprocessors
│   ├── provider/                # ModelProvider trait, OpenRouterProvider, MockProvider
│   ├── schema/                  # Custom ontology schema parser and validator
│   ├── serializer/              # property_graph, json_ld, and auto_ontology_mcp serializers
│   └── bin/
│       └── ontology_bench.rs    # 4-suite release benchmark CLI
└── tests/
    ├── api_http_grpc.rs         # HTTP and gRPC API integration tests
    ├── dataset_benchmark.rs     # 7-sample multimodal dataset tests
    ├── e2e_multimodal.rs        # 4-modality end-to-end extraction tests
    └── pipeline_and_provider.rs # Strategy and provider pluggability tests
```

---

## Design Scope

`ontology-anything` v1 is intentionally focused on high-throughput, stateless extraction:

- **Stateless transformation** — long-term graph storage and cross-request graph querying (Cypher/SPARQL) are delegated to downstream stores.
- **Direct upload only** — inputs arrive via HTTP multipart/streaming or gRPC streaming; remote URL and object-storage fetching are deferred beyond v1.
- **API-first microservice** — ships HTTP REST, gRPC, health probes, and Prometheus metrics without a bundled web dashboard.
- **OpenRouter-first provider** — ships with a production-ready `OpenRouterProvider` while keeping the `ModelProvider` trait ready for local (vLLM/Ollama/ONNX/Candle) or native cloud adapters.
- **Finite file and stream processing** — supports bounded uploads rather than continuous live streams (WebRTC/RTMP).
