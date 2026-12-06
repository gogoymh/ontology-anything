# Ontology Engine Release Benchmark Results

> Release-profile benchmark results for `ontology-anything` (`ontology-engine`): the gold-dataset accuracy and efficiency benchmark (offline replay of real model responses) and four offline runtime suites.

---

## 0. Gold Dataset Accuracy & Efficiency (`grounded_v2` vs `map_reduce_v1`)

- **Dataset**: `ontology-gold` v1.0.0 (`datasets/gold/test`, 76 documents: 16 short texts, 35 long reports, 10 structured tables, 5 images, 5 audio, 5 video; 16,413 gold facts)
- **Method**: real OpenRouter responses recorded in `datasets/gold/cassettes/` and replayed offline and deterministically, cache disabled (`max_entries = 0`), cold path
- **Models and prices**: `google/gemini-3-flash-preview` for `map_reduce_v1`, `google/gemini-2.5-flash-lite` for `grounded_v2`, costs from the frozen price table `bench/prices.toml`
- **Baseline**: `docs/baseline-v1.json`; dev-tuned threshold in `bench/calibration.toml`
- **Memory**: peak heap per document above the pre-extraction level, measured by a counting allocator in a sequential replay (one document owns the heap at a time). Process RSS is dominated by the fixed runtime and does not separate the strategies, so it is reported for reference only.

### 0.1 Summary

| Metric | `map_reduce_v1` (baseline) | `grounded_v2` | Multiplier / Delta |
|---|---:|---:|---:|
| **Unsupported Fact Rate (UFR)** | 1.9770% (205 / 10,369) | **0.0000%** (0 / 14,483) | **∞x lower** |
| **Entity Precision / Recall / F1** | 0.811 / 0.602 / 0.691 | **0.994 / 0.932 / 0.962** | **+0.271** |
| **Relation Precision / Recall / F1** | 0.862 / 0.468 / 0.607 | **0.990 / 0.830 / 0.903** | **+0.296** |
| **AI cost per document** | $0.029428 (total $2.2365, 327 calls) | **$0.001352** (total $0.1027, 110 calls) | **21.8x cheaper** |
| **Cold p50 / p95 latency** | 34,558 ms / 141,533 ms | **8,855 ms** / 200,766 ms | **3.9x faster** (p50) |
| **Peak heap per document** | 1.86 MiB | **0.82 MiB** | **2.3x smaller** |
| **Process peak RSS (reference)** | 21.6 MiB | 22.3 MiB | 0.97x |
| **Efficiency index $E = \frac{C_0}{C_1}\frac{L_0}{L_1}\frac{M_0}{M_1}$** | 1.0 | **193.4** | **193.4x** |
| **Max escalation ratio** | 0.0% | **0.0%** | ≤ 10% |

### 0.2 By Modality (`test` split)

| Category | Docs | `map_reduce_v1` Ent F1 | `map_reduce_v1` Rel F1 | `map_reduce_v1` UFR | `grounded_v2` Ent F1 | `grounded_v2` Rel F1 | `grounded_v2` UFR |
|---|---:|---:|---:|---:|---:|---:|---:|
| `text` | 51 | 0.673 | 0.576 | 3.282% | **0.946** | **0.858** | **0.000%** |
| `structured` | 10 | 0.712 | 0.656 | 0.274% | **0.991** | **0.988** | **0.000%** |
| `image` | 5 | 1.000 | 1.000 | 0.000% | **1.000** | **1.000** | **0.000%** |
| `audio` | 5 | 0.905 | 0.706 | 18.421% | 0.000 (ASR facts held) | 0.000 (ASR facts held) | **0.000%** |
| `video` | 5 | 0.706 | 0.649 | 9.804% | **1.000** | **0.786** | **0.000%** |

### 0.3 Ablations

| Configuration | UFR | Entity F1 | Relation F1 | Cost / doc | Note |
|---|---:|---:|---:|---:|---|
| `full` (`grounded_v2`) | **0.0000%** | **0.962** | **0.903** | $0.001352 | all levers on (0 cassette misses) |
| `no_verifier` | 0.0000% | 0.522 | 0.484 | $0.001352 | deterministic grounding verifier off: F1 -0.440 / -0.419 (0 cassette misses) |

The other levers (`no_structured`, `no_batching`, `no_dedupe`, `no_routing`) send different requests than the recorded ones, so their replays have cassette misses and are not comparable; they are not reported here.

> **Open gate (`--check`)**: every gate passes except the rule of three. With the baseline UFR at 1.9770%, the target is 0.01977%, and claiming it at 95% confidence with zero observed errors needs at least 3 / 0.0001977 = 15,175 output facts; `grounded_v2` emits 14,483 (692 facts short). Adding 4–5 more long reports (`python3 scripts/build_gold_long.py 40`, then `--live` and `--freeze-baseline`) will close the remaining gap once OpenRouter credit is topped up.

---

## 1. Overview and Test Environment (Sample Suite)

| Item | Value |
|---|---|
| **Dataset** | `ontology-anything-sample-v1` v1.0.0 (`datasets/sample/manifest.json`, 7 multimodal samples) |
| **Measured at (UTC)** | `2026-12-06T05:30:55Z` |
| **Hardware / OS** | Apple M5 Max (18 cores, 36 GiB RAM) / macOS 26.7.3 (Darwin 25.6.0 `arm64`) |
| **Rust compiler** | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| **FFmpeg** | `ffmpeg 9.0.2` (video keyframe extraction and audio track separation) |
| **Build profile** | `--release` (optimized build) |
| **Command** | `cargo run --release --bin ontology_bench -- --check --json-out /tmp/bench_report.json` |
| **Benchmark settings** | `iterations=10`, `concurrency=24`, `simulated_ai_ms=5ms` |
| **AI provider (offline)** | `DatasetBenchmarkProvider` (`src/dataset.rs`, deterministic schema-aware mock) |
| **Overall verdict (`--check`)** | **PASS** (`checks_passed: true`, 0 failed checks) |

---

## 2. Executive Summary

| Suite | Key metrics | Release result | Verdict |
|---|---|---|---|
| **Suite 1: Multimodal E2E (Cold vs. Warm)** | BLAKE3 cache hit rate across 7 multimodal samples / Warm AI calls / max speedup | **100.0% (70/70)** / **0** / up to **4,234.5x** (`video_demo_walkthrough`) | PASS |
| **Suite 2: Preprocessing micro-benchmark (CPU)** | Text (6 chunks) / 1080p PNG resize / 3 s WAV / 3 s MP4 | `0.007ms` / `18.818ms` / `0.001ms` / `43.729ms` | PASS |
| **Suite 3: Entity Resolution & validation** | 200-entity merge latency / dedup rate / schema violations | `20.169ms` / **72.5%** (200→55) / **0** (validation `0.0060ms`) | PASS |
| **Suite 4: Concurrency and backpressure load** | 24 concurrent requests (limit 8) outcome / throughput / success p95 | **8** succeeded, **16** rejected with `429`, **0** errors / **976.7 req/s** / `24.47ms` | PASS |

---

## 3. Suite 1: Multimodal E2E (Cold vs. Warm BLAKE3 Cache)

For each of the 7 multimodal samples, we ran one cold extraction, then repeated the same input, schema, mode, and format combination 10 times (`iterations=10`) as warm requests to measure the effect of the BLAKE3 content cache and the reduction in AI calls.

| Sample ID | Modality | Size (Bytes) | Cold (ms) | Cold AI calls | Warm Mean (ms) | Warm p50 (ms) | Warm p95 (ms) | Speedup | Warm AI calls |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `text_architecture_meeting` | text | 1,624 | 7.10 | 1 | 0.015 | 0.013 | 0.019 | **472.7x** | 0 |
| `text_incident_postmortem` | text | 5,589 | 7.15 | 6 | 0.019 | 0.018 | 0.021 | **369.8x** | 0 |
| `text_product_catalog_csv` | text | 628 | 13.43 | 2 | 0.005 | 0.004 | 0.005 | **2,946.3x** | 0 |
| `image_architecture_diagram` | image | 2,073 | 8.30 | 1 | 0.009 | 0.008 | 0.010 | **908.4x** | 0 |
| `image_highres_board` | image | 8,763 | 26.46 | 1 | 0.013 | 0.012 | 0.015 | **2,015.3x** | 0 |
| `audio_standup_clip` | audio | 96,078 | 6.68 | 1 | 0.049 | 0.048 | 0.050 | **137.1x** | 0 |
| `video_demo_walkthrough` | video | 41,747 | 111.23 | 1 | 0.026 | 0.025 | 0.028 | **4,234.5x** | 0 |

- **Warm cache hit rate**: `100.0%` (`70 / 70`)
- **Total warm AI calls**: `0`

### Analysis
1. **BLAKE3 cache short-circuit before preprocessing**: `OntologyEngine::extract_internal` (`src/api/mod.rs`) runs magic-byte modality detection (`detect_modality`) and looks up the cache key `BLAKE3(input bytes) + schema hash + mode + strategy + provider + model + output format` before any heavy CPU/FFmpeg preprocessing. As a result, high-resolution image downscaling (`image_highres_board`, Cold `26.46ms` → Warm `0.013ms`, **2,015.3x**) and MP4 FFmpeg decoding (`video_demo_walkthrough`, Cold `111.23ms` → Warm `0.026ms`, **4,234.5x**) are skipped entirely.
2. **Parallel chunk extraction (`text_incident_postmortem`)**: With `text_chunk_chars=1200` and `text_overlap_ratio=0.15`, the input is split into 6 chunks, producing 6 cold AI calls. Because they run in parallel as `tokio` async tasks behind a semaphore, total cold latency stays at `7.15ms`, nearly the same as a single chunk (`7.10ms`).
3. **Two-pass `auto` schema induction (`text_product_catalog_csv`)**: In schema-less `auto` mode, Pass 1 (draft schema induction from representative samples) and Pass 2 (extraction against the fixed schema) run sequentially as 2 AI calls, taking `13.43ms` cold. A warm hit returns in `0.005ms` (**2,946.3x**).
4. **Payload size and BLAKE3 hashing cost**: `audio_standup_clip` (96,078 bytes) is larger than the other samples, so its warm hashing time is slightly higher at `0.049ms`, but still under 50µs.

---

## 4. Suite 2: Preprocessing Micro-benchmark (CPU-only, No AI Calls)

We measured per-modality performance of the pure Rust preprocessing pipeline (`preprocess_input`) without any external AI calls. Video invokes an external `ffmpeg` process, so it was run 3 times (`iterations.min(3)`) to keep benchmark time reasonable; all other modalities were run 10 times.

| Sample ID | Modality | Input size (Bytes) | Chunks produced | Iterations | Mean (ms) | p50 (ms) | p95 (ms) | Throughput (Ops/sec) | Bandwidth (MB/sec) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `text_incident_postmortem` | text | 5,589 | 6 | 10 | 0.007 | 0.006 | 0.008 | 146,518.0 | 780.95 |
| `image_highres_board` | image | 8,763 | 1 | 10 | 18.818 | 18.539 | 18.745 | 53.1 | 0.44 |
| `audio_standup_clip` | audio | 96,078 | 1 | 10 | 0.001 | 0.001 | 0.001 | 766,753.6 | 70,255.42 |
| `video_demo_walkthrough` | video | 41,747 | 1 | 3 | 43.729 | 41.497 | 41.497 | 22.9 | 0.91 |

### Analysis
- **Text (`0.007ms`, `780.95 MB/s`)**: UTF-8 validation and sentence/boundary chunking with 15% overlap finish in microseconds, so preprocessing is effectively not a bottleneck in the text pipeline.
- **Image (`18.818ms`, `53.1 ops/s`)**: Pure CPU cost of decoding a 1920×1080 PNG, aspect-preserving downscaling to `image_max_dimension=1280`, and PNG re-encoding.
- **Audio (`0.001ms`, `766,753.6 ops/s`)**: Header parsing and timestamp windowing of a 3 s 16 kHz mono PCM WAV use zero decoding (header metadata only) and finish in ~1.3µs.
- **Video (`43.729ms`, `22.9 ops/s`)**: Keyframe extraction and audio track separation with `ffmpeg` on a 3 s 320×240 MP4 (with AAC). Large videos are processed in the background through the async Job API (`/v1/ontology/jobs`).

---

## 5. Suite 3: Entity Resolution (Union-Find) & Schema Validation Scale Benchmark

The synthetic graph generator (`synthetic_graph`) produces duplicate entities and relations mixed with case variations, leading/trailing whitespace, and short aliases (e.g. `Alice Kim` ↔ `  A. Kim `). We measured how Union-Find entity merging (`resolve_entities_and_relations`) and the deterministic Rust schema validator (`validate_graph`, `SchemaMode::Strict`) perform at each scale.

| Source entities | Merged entities | Dedup rate (Dedup%) | Source relations → merged relations | Resolve Mean (ms) | Resolve p95 (ms) | Validate Mean (ms) | Validate p95 (ms) | Schema violations |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 50 | 48 | 4.0% | 25 → 25 | 1.248 | 1.271 | 0.0032 | 0.0038 | 0 |
| 200 | 55 | 72.5% | 100 → 50 | 20.169 | 20.507 | 0.0060 | 0.0064 | 0 |
| 500 | 70 | 86.0% | 250 → 102 | 115.169 | 114.718 | 0.0086 | 0.0085 | 0 |

### Analysis
- **Hierarchical merge quality**: Merged 72.5% of duplicates at 200 source entities (200→55) and 86.0% at 500 (500→70), and correctly remapped relation `source_id`/`target_id` and removed duplicate edges (250→102).
- **$O(V+E)$ validator performance**: `validate_graph` averages `0.0086ms` (8.6µs) even on the 500-entity graph, with `0` dangling edges or schema violations at every scale.
- **Scaling behavior**: `resolve_entities_and_relations` currently includes pairwise fuzzy similarity (Jaro-Winkler) comparisons within each type, so it shows a roughly $O(N^2)$ trend from 50→200→500 (`1.25ms` → `20.17ms` → `115.17ms`). For typical document/media extraction sizes (tens to hundreds of entities), 20–115ms is fast enough.

---

## 6. Suite 4: Concurrency Throughput and Backpressure Load Test

We submitted 24 distinct payloads (forced cold cache, `SchemaMode::Auto` two-pass, `simulated_ai_ms=10ms`) concurrently via `tokio::spawn` to an engine instance limited to `max_concurrent_requests=8` and `max_concurrent_ai_calls=8`, to verify backpressure behavior and stability.

| Metric | Result |
|---|---|
| **Total concurrent requests** | `24` |
| **Concurrency limit (`max_concurrent_requests`)** | `8` |
| **Completed (`200 OK`)** | `8` |
| **Rejected by backpressure (`429 Too Many Requests`)** | `16` |
| **Unexpected errors** | `0` |
| **Wall time** | `24.57ms` |
| **Overall throughput** | `976.7 req/s` |
| **Successful request latency (Mean / p50 / p95 / Max)** | `24.45ms` / `24.44ms` / `24.47ms` / `24.50ms` |

### Analysis
- Fail-fast backpressure based on `request_semaphore.try_acquire()` worked as intended: only the allowed 8 requests were admitted, and the 16 excess requests were rejected immediately with `429 Too Many Requests`, with no queue buildup or crashes.
- The 8 successful requests completed two-pass `auto` mode (`10ms × 2 = ~20ms` + scheduling overhead) in parallel, with only 0.03ms between p50 (`24.44ms`) and p95 (`24.47ms`), showing highly stable latency.

---

## 7. `--check` Threshold Validation and PRD Completion Criteria Mapping

### 7.1 `ontology_bench --check` Automatic Threshold Validation

| Check | Threshold | Measured | Verdict |
|---|---|---|---|
| Warm cache hit rate | `== 100.0%` | `100.0%` (70/70) | **PASS** |
| Total warm AI calls | `== 0` | `0` | **PASS** |
| Text preprocessing mean latency | `<= 50.0ms` | `0.007ms` | **PASS** |
| Image preprocessing mean latency | `<= 500.0ms` | `18.818ms` | **PASS** |
| Audio preprocessing mean latency | `<= 50.0ms` | `0.001ms` | **PASS** |
| Entity Resolution (200) mean latency | `<= 500.0ms` | `20.169ms` | **PASS** |
| Entity Resolution (200) dedup rate | `>= 25.0%` | `72.5%` | **PASS** |
| Entity Resolution (200) schema violations | `== 0` | `0` | **PASS** |
| Concurrency load unexpected errors | `== 0` | `0` | **PASS** |
| Concurrency load successful requests | `>= 1` | `8` (16 rejected with 429) | **PASS** |

### 7.2 PRD Performance and Feature Completion Criteria Mapping

| PRD completion criterion (`docs/prd/어떤-데이터든-간에-온톨로지로-만드는-엔진-만들기.md`) | Validating suite / test | Evidence |
|---|---|---|
| Direct upload of 4 modalities (text, image, audio, video) → ontology extraction E2E | Suite 1, `dataset_benchmark` | All 7 samples across 4 modalities pass |
| 3 schema modes `strict` / `hybrid` / `auto` & 3 formats `property_graph` / `json_ld` / `auto_ontology_mcp` | Suite 1, `dataset_benchmark` | The 7 samples cover all 3 modes and all 3 formats |
| `map_reduce_v1` 6-stage pipeline (`auto` two-pass, Union-Find merge, Rust validator) | Suite 1, Suite 3 | Two-pass induction (2 cold AI calls), 72.5%–86.0% merge, 0 violations |
| Cache hit & 0 external AI calls on repeat request with same input + schema + model | Suite 1 | Warm hit rate 100% (70/70), 0 warm AI calls |
| Backpressure and concurrency limits under concurrent load; returns `429` without crashing when exceeded | Suite 4 | Of 24 concurrent requests: 8 succeeded / 16 `429` / 0 errors |

---

## 8. Input/Output Structure and Concrete Examples

### 8.1 Offline Benchmark Provider (`DatasetBenchmarkProvider`)

Offline benchmarks and CI integration tests use **`DatasetBenchmarkProvider`** in `src/dataset.rs` so that performance is reproducible without depending on an external OpenRouter API key or network variability.
- It implements the `ModelProvider` trait, and the actual engine pipeline (magic-byte detection → BLAKE3 cache → Rust preprocessing/chunking → 6-stage `map_reduce_v1` strategy → Union-Find merge → schema validation → format serialization) runs exactly as it does in production.
- It returns deterministic, schema-conforming JSON based on the request's system prompt (`SCHEMA_INDUCTION`, schema type keywords) and modality, and waits asynchronously (`tokio::time::sleep`) for `--simulated-ai-ms` to measure concurrency and cache effects precisely.

### 8.2 7-Sample Dataset Input Matrix (`datasets/sample/manifest.json`)

| Sample ID | File path (`datasets/sample/`) | Modality | Schema file | Schema mode | Output format | Purpose |
|---|---|---|---|---|---|---|
| `text_architecture_meeting` | `files/architecture_meeting.txt` | `text` (`text/plain`) | `schemas/org_project.json` | `hybrid` | `property_graph` | Korean/English architecture meeting notes + `proposed_extensions` |
| `text_incident_postmortem` | `files/incident_postmortem.md` | `text` (`text/markdown`) | `schemas/incident_postmortem.json` | `strict` | `property_graph` | 6-chunk overlapping split and cross-chunk Union-Find merge |
| `text_product_catalog_csv` | `files/product_catalog.csv` | `text` (`text/csv`) | `null` (inferred) | `auto` | `auto_ontology_mcp` | Two-pass automatic schema induction + MCP bundle serialization |
| `image_architecture_diagram` | `files/architecture_diagram.png` | `image` (`image/png`) | `schemas/org_project.json` | `hybrid` | `json_ld` | 640×480 PNG validation and JSON-LD serialization |
| `image_highres_board` | `files/highres_board.png` | `image` (`image/png`) | `schemas/org_project.json` | `strict` | `property_graph` | 1920×1080 PNG downscaling (`image_max_dimension=1280`) |
| `audio_standup_clip` | `files/standup_clip.wav` | `audio` (`audio/wav`) | `schemas/org_project.json` | `hybrid` | `property_graph` | 3 s 16 kHz mono PCM WAV header parsing and windowing |
| `video_demo_walkthrough` | `files/demo_walkthrough.mp4` | `video` (`video/mp4`) | `schemas/org_project.json` | `hybrid` | `auto_ontology_mcp` | 3 s 320×240 MP4 keyframe/audio separation + MCP bundle |

### 8.3 Concrete Input Example

#### Input file (`datasets/sample/files/architecture_meeting.txt`)
```text
# 2026-12 Architecture Review Meeting Notes

일시: 2026-12-06 10:00 KST
참석자: 김철수 (CTO, Core Platform Team), 이영희 (Staff Rust Engineer, Core Platform Team), 박민수 (ML Infra Lead, AI Routing Team)

## 1. 핵심 아키텍처 합의
김철수 CTO가 Rust 기반 Ontology Engine의 v1 아키텍처를 설계하고 Core Platform Team이 전체 파이프라인을 소유하기로 합의했다.
Ontology Engine은 텍스트, 이미지, 음성, 비디오 4종 멀티모달 입력을 단일 HTTP/gRPC 진입점으로 받아 사용자 정의 온톨로지 스키마로 변환한다.
이영희 엔지니어는 BLAKE3 콘텐츠 캐싱과 Union-Find 기반 엔티티 중복 병합(Entity Resolution) 모듈을 담당하며, 메모리 사용량을 제한하기 위해 비동기 Job 스풀링 구조를 적용한다.
```

#### Input schema (`datasets/sample/schemas/org_project.json`)
```json
{
  "entity_types": [
    {
      "name": "Person",
      "description": "Team member or stakeholder mentioned in the source",
      "properties": {
        "name": { "type": "string", "required": true, "description": "Full name" },
        "role": { "type": "string", "required": false, "description": "Job title or role" }
      },
      "keys": ["name"],
      "synonyms": ["인물", "담당자"]
    },
    {
      "name": "Project",
      "description": "Software system, engine, or engineering initiative",
      "properties": {
        "name": { "type": "string", "required": true, "description": "Project name" },
        "language": { "type": "string", "required": false, "description": "Primary implementation language" },
        "status": { "type": "string", "required": false, "description": "Lifecycle status" }
      },
      "keys": ["name"],
      "synonyms": ["프로젝트", "시스템"]
    },
    {
      "name": "Organization",
      "description": "Company, team, or external vendor",
      "properties": {
        "name": { "type": "string", "required": true, "description": "Organization name" },
        "kind": { "type": "string", "required": false, "description": "Team or vendor type" }
      },
      "keys": ["name"],
      "synonyms": ["조직", "팀"]
    }
  ],
  "relation_types": [
    { "name": "DESIGNS", "description": "Person designs or architects a Project", "source": "Person", "target": "Project" },
    { "name": "WORKS_AT", "description": "Person belongs to an Organization", "source": "Person", "target": "Organization" },
    { "name": "OWNED_BY", "description": "Project is owned by an Organization", "source": "Project", "target": "Organization" }
  ],
  "constraints": []
}
```

### 8.4 JSON Structure Examples for the 3 Output Formats

The engine's single internal `OntologyIR` (`src/ir/mod.rs`) is serialized losslessly into one of the 3 formats below, depending on the request's `output_format` option.

#### 1) `property_graph` (`src/serializer/property_graph.rs`)
JSON for standard graph databases and RAG pipelines. In `hybrid` mode, `proposed_extensions` is included as well.
```json
{
  "meta": {
    "input_modality": "text",
    "schema_mode": "hybrid",
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "bench_provider",
    "model_used": "benchmark/deterministic-v1",
    "elapsed_ms": 7
  },
  "schema": {
    "entity_types": [ "...Person, Project, Organization definitions..." ],
    "relation_types": [ "...DESIGNS, WORKS_AT, OWNED_BY definitions..." ],
    "constraints": []
  },
  "entities": [
    {
      "id": "ent_1",
      "type": "Person",
      "properties": { "name": "김철수", "role": "CTO" },
      "aliases": ["Chulsoo Kim"],
      "provenance": [
        {
          "modality": "text",
          "chunk_id": 0,
          "char_start": 0,
          "char_end": 1624,
          "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다."
        }
      ]
    },
    {
      "id": "ent_2",
      "type": "Project",
      "properties": { "name": "Ontology Engine", "language": "Rust", "status": "active" },
      "aliases": ["온톨로지 엔진"],
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 1624, "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다." }
      ]
    },
    {
      "id": "ent_3",
      "type": "Organization",
      "properties": { "name": "Core Platform Team", "kind": "engineering" },
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 1624, "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다." }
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
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 1624, "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다." }
      ]
    },
    {
      "id": "rel_2",
      "type": "WORKS_AT",
      "source_id": "ent_1",
      "target_id": "ent_3",
      "properties": {},
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 1624, "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다." }
      ]
    },
    {
      "id": "rel_3",
      "type": "OWNED_BY",
      "source_id": "ent_2",
      "target_id": "ent_3",
      "properties": {},
      "provenance": [
        { "modality": "text", "chunk_id": 0, "char_start": 0, "char_end": 1624, "evidence": "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다." }
      ]
    }
  ],
  "proposed_extensions": {
    "entity_types": [
      {
        "name": "ExternalService",
        "description": "External AI router",
        "suggested_entities": [{ "name": "OpenRouter" }]
      }
    ],
    "relation_types": [
      { "name": "USES_SERVICE", "source": "Project", "target": "ExternalService" }
    ]
  }
}

#### 2) `json_ld` (`src/serializer/json_ld.rs`)
A Semantic Web/RDF-compatible format. Relation verbs are normalized to `snake_case` and linked through `@context` and `@id` links between `@graph` nodes.
```json
{
  "@context": {
    "ontology": "https://ontology-anything.org/vocab/",
    "provenance": "https://ontology-anything.org/vocab/provenance",
    "Person": "ontology:Person",
    "Project": "ontology:Project",
    "Organization": "ontology:Organization",
    "designs": { "@id": "ontology:designs", "@type": "@id" },
    "works_at": { "@id": "ontology:works_at", "@type": "@id" },
    "owned_by": { "@id": "ontology:owned_by", "@type": "@id" }
  },
  "meta": {
    "input_modality": "image",
    "schema_mode": "hybrid",
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "bench_provider",
    "model_used": "benchmark/deterministic-v1",
    "elapsed_ms": 8
  },
  "@graph": [
    {
      "@id": "urn:entity:ent_1",
      "@type": "Person",
      "name": "김철수",
      "role": "CTO",
      "aliases": ["Chulsoo Kim"],
      "designs": { "@id": "urn:entity:ent_2" },
      "works_at": { "@id": "urn:entity:ent_3" },
      "provenance": [
        { "modality": "image", "frame_index": 0, "evidence": "Diagram block: 김철수 designs Ontology Engine in Core Platform Team." }
      ]
    },
    {
      "@id": "urn:entity:ent_2",
      "@type": "Project",
      "name": "Ontology Engine",
      "language": "Rust",
      "status": "active",
      "aliases": ["온톨로지 엔진"],
      "owned_by": { "@id": "urn:entity:ent_3" },
      "provenance": [
        { "modality": "image", "frame_index": 0, "evidence": "Diagram block: 김철수 designs Ontology Engine in Core Platform Team." }
      ]
    }
  ]
}
```

#### 3) `auto_ontology_mcp` (`src/serializer/auto_ontology_mcp.rs`)
A bundle JSON that can be loaded directly, with no conversion, into the Knowledge Store tools of `auto-ontology-mcp` (`define_entity`, `add_records`, `save_concept`, `save_passages`, `save_glossary`).
```json
{
  "meta": {
    "input_modality": "video",
    "schema_mode": "hybrid",
    "extraction_strategy": "map_reduce_v1",
    "cache_hit": false,
    "provider": "bench_provider",
    "model_used": "benchmark/deterministic-v1",
    "elapsed_ms": 111
  },
  "source": {
    "title": "Ontology Engine Demo Walkthrough",
    "kind": "video",
    "author": "김철수"
  },
  "entities": [
    {
      "name": "Person",
      "table": "persons",
      "description": "Team member or stakeholder mentioned in the source",
      "keys": ["name"],
      "synonyms": ["인물", "담당자"],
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
          "name": "김철수",
          "role": "CTO",
          "_locator": "00:00:00-00:00:03",
          "_evidence": "Demo walkthrough: 김철수 presents Ontology Engine multimodal pipeline."
        }
      ]
    }
  ],
  "concepts": [
    {
      "name": "김철수",
      "description": "김철수 (Person)",
      "body": "## Overview\nType: Person\nProperties: {\"name\":\"김철수\",\"role\":\"CTO\"}",
      "synonyms": ["Chulsoo Kim"],
      "locator": "00:00:00-00:00:03",
      "evidence": "Demo walkthrough: 김철수 presents Ontology Engine multimodal pipeline.",
      "relations": [
        {
          "relation": "designs",
          "target": "Ontology Engine",
          "description": "designs -> Ontology Engine",
          "evidence": "Demo walkthrough: 김철수 presents Ontology Engine multimodal pipeline."
        },
        {
          "relation": "works_at",
          "target": "Core Platform Team",
          "description": "works_at -> Core Platform Team",
          "evidence": "Demo walkthrough: 김철수 presents Ontology Engine multimodal pipeline."
        }
      ]
    }
  ],
  "passages": [],
  "glossary": []
}
```

---

## 9. Reproduction Commands

```bash
# 1. Run the dataset and benchmark integration tests
cargo test --test dataset_benchmark

# 2. Run the release benchmark with threshold (--check) validation
cargo run --release --bin ontology_bench -- --check

# 3. Run with JSON report output
cargo run --release --bin ontology_bench -- --check --json-out /tmp/bench_report.json
```

## 10. Gold Set Accuracy & Efficiency Benchmark (`grounded_v2` vs `map_reduce_v1`)

`datasets/gold` is built only from self-authored text, seeded tables, long reports written from our own templates, and images, audio and video we rendered or synthesized ourselves. Sources and licenses are listed in `datasets/gold/manifest.json`, and `python3 scripts/build_gold.py` rebuilds it identically at any time (it also runs `scripts/build_gold_long.py`).

| Split | Text | Long reports | Tables | Images | Audio | Video | Entities | Relations |
|---|---|---|---|---|---|---|---|---|
| dev (tuning only) | 5 | 0 | 3 | 2 | 2 | 2 | 136 | 137 |
| test (judging only) | 16 | 35 | 10 | 5 | 5 | 5 | 7,305 | 9,108 |

### Run order

```bash
export OPENROUTER_API_KEY=...                                   # never written to logs or commits
cargo run --release --bin ontology_bench -- --live --budget-usd 5   # record real responses as cassettes
cargo run --release --bin ontology_bench -- --freeze-baseline       # freeze docs/baseline-v1.json
cargo run --release --bin ontology_bench -- --tune                  # pick the confidence threshold on dev only
cargo run --release --bin ontology_bench -- --accuracy --efficiency --check
cargo run --release --bin ontology_bench -- --ablations             # lever-by-lever ablations
```

The replay runs offline and deterministically in about 3.5 minutes. Results are in section 0.
