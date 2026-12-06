# Sample Dataset & Performance Benchmark

## 1. Sample Dataset (`datasets/sample/`)

`datasets/sample/manifest.json` defines 7 multimodal samples covering all 4 supported modalities (`text`, `image`, `audio`, `video`), all 3 schema modes (`strict`, `hybrid`, `auto`), and all 3 output formats (`property_graph`, `json_ld`, `auto_ontology_mcp`):

| Sample ID | File | Modality | Schema Mode | Output Format | Purpose |
|---|---|---|---|---|---|
| `text_architecture_meeting` | `files/architecture_meeting.txt` | text | `hybrid` | `property_graph` | Korean/English meeting notes with `org_project` schema |
| `text_incident_postmortem` | `files/incident_postmortem.md` | text | `strict` | `property_graph` | Multi-chunk markdown exercising overlapping chunking & Union-Find merge |
| `text_product_catalog_csv` | `files/product_catalog.csv` | text | `auto` | `auto_ontology_mcp` | 2-Pass auto schema induction & `auto-ontology-mcp` bundle output |
| `image_architecture_diagram` | `files/architecture_diagram.png` | image | `hybrid` | `json_ld` | 640x480 PNG validation & JSON-LD serialization |
| `image_highres_board` | `files/highres_board.png` | image | `strict` | `property_graph` | 1920x1080 PNG exercising image downscaling (`image_max_dimension=1280`) |
| `audio_standup_clip` | `files/standup_clip.wav` | audio | `hybrid` | `property_graph` | 3s 16kHz mono PCM WAV header parsing & windowing |
| `video_demo_walkthrough` | `files/demo_walkthrough.mp4` | video | `hybrid` | `auto_ontology_mcp` | 3s 320x240 MP4 + AAC audio keyframe & audio track extraction |

## 2. Running the Benchmark & Tests

```bash
# Run dataset & benchmark integration tests
cargo test --test dataset_benchmark

# Run release benchmark suite with threshold checks and JSON report output
cargo run --release --bin ontology_bench -- --check --json-out /tmp/oa3_bench_report.json
```

## 3. Verified Benchmark Results (Release Build)

Measured with `ontology_bench --check` (`iterations=10`, `concurrency=24`, `simulated_ai_ms=5ms`):

### Multimodal Dataset E2E (Cold vs. Warm BLAKE3 Cache)
- **Warm Cache Hit Rate**: `100.0%` (`70/70`), **Warm AI Calls**: `0`
- Checking `detect_modality` + BLAKE3 cache prior to CPU/ffmpeg preprocessing reduced warm latency on heavy media payloads from ~18–37ms down to **0.016–0.029ms** (>1,700x speedup):
  - `text_architecture_meeting`: Cold `6.98ms` → Warm `0.025ms` (`274x`)
  - `text_incident_postmortem`: Cold `7.42ms` → Warm `0.035ms` (`212x`)
  - `text_product_catalog_csv`: Cold `13.75ms` → Warm `0.007ms` (`1,936x`)
  - `image_highres_board` (1920x1080): Cold `35.12ms` → Warm `0.016ms` (`2,171x`)
  - `audio_standup_clip` (3s WAV): Cold `6.82ms` → Warm `0.065ms` (`105x`)
  - `video_demo_walkthrough` (3s MP4): Cold `50.75ms` → Warm `0.029ms` (`1,757x`)

### Preprocessing Micro-Benchmarks (CPU-only)
- Multi-chunk UTF-8 text (6 chunks, 5.5 KB): `0.007ms` mean (`~138,800 ops/s`, `~740 MB/s`)
- High-res 1920x1080 PNG downscaling: `17.72ms` mean (`~56.4 ops/s`)
- 3s 16kHz PCM WAV windowing: `0.001ms` mean (`~707,800 ops/s`)
- 3s MP4 keyframe + audio separation (`ffmpeg`): `37.03ms` mean (`~27.0 ops/s`)

### Entity Resolution (Union-Find) & Schema Validation
- 50 raw entities: `1.27ms` resolve / `0.0034ms` validate (`0` violations)
- 200 raw entities: `19.65ms` resolve / `0.0052ms` validate (`72.5%` dedup, `0` violations)
- 500 raw entities: `112.99ms` resolve / `0.0078ms` validate (`86.0%` dedup, `0` violations)

### Concurrency & Backpressure Load Test
- 24 concurrent requests against `max_concurrent_requests=8`: `8` succeeded, `16` rejected cleanly with `429 Too Many Requests`, `0` unexpected errors, `980.4 req/s` throughput, `24.42ms` p95.
