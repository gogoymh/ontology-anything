# Ontology Engine (`ontology-anything`)

**어떤 비정형 멀티모달 데이터(텍스트, 이미지, 음성, 비디오)든 AI 모델을 활용해 사용자가 원하는 온톨로지 구조로 변환하는 Rust 기반 Stateless 마이크로서비스 엔진**입니다.

RAG, 지식 그래프(Knowledge Graph), 에이전트 메모리, 데이터 파이프라인에 즉시 활용할 수 있도록 HTTP REST와 gRPC 단일 진입점으로 멀티모달 입력을 받아 `property_graph`, `json_ld`, `auto_ontology_mcp` 3종 포맷으로 직렬화합니다.

---

## 주요 기능

- **4종 멀티모달 직접 업로드 지원**: 텍스트(`UTF-8`, Markdown, JSON/CSV), 이미지(`PNG`, `JPEG`, `WebP`), 음성(`WAV`, `MP3`, `M4A`, `FLAC`), 비디오(`MP4`, `WebM`, `MOV`)를 매직 바이트로 검증하고 모달리티별 Rust 전처리 파이프라인으로 처리합니다.
- **3가지 사용자 정의 스키마 모드**:
  - `strict`: 정의된 엔티티·관계·속성 스키마에 부합하는 항목만 추출하고 미정의 항목은 폐기합니다.
  - `hybrid`: 사용자 스키마를 최우선으로 따르며, 새롭게 발견된 개념·관계는 `proposed_extensions`로 제안합니다.
  - `auto`: 스키마가 주어지지 않아도 2-Pass 스키마 유도를 통해 공통 온톨로지 스키마와 인스턴스를 자동 생성합니다.
- **3종 타겟 출력 포맷**: 내부 통합 `OntologyIR`에서 `property_graph`, `json_ld`, `auto_ontology_mcp` 번들 JSON으로 무손실 직렬화하며, 모든 엔티티·관계에 원본 근거 위치(`Provenance`)를 첨부합니다.
- **교체 가능한 AI 추상화 (`ModelProvider`)**: 벤더 종속성 없이 모델과 프로바이더를 교체할 수 있으며, 기본 구현체로 **OpenRouter**를 탑재합니다(모달리티별 모델 매핑, 폴백 체인, 지수 백오프 재시도 지원).
- **교체 가능한 추출 전략 (`ExtractionStrategy`)**: 추출 파이프라인을 전략 패턴으로 분리했으며, 기본 전략으로 6단계 하이브리드 파이프라인 **`map_reduce_v1`**을 제공합니다.
- **BLAKE3 콘텐츠 캐시 단락(Short-Circuit)**: `BLAKE3(입력 바이트) + 스키마 해시 + 모드 + 전략 + Provider + 모델 + 출력 포맷`을 키로 전처리 이전에 캐시를 조회해 중복 AI 호출과 미디어 디코딩 비용을 0으로 줄입니다.
- **Union-Find 엔티티 병합 & 결정론적 검증**: 청크별 추출 결과를 Union-Find(Exact + Alias/Fuzzy 유사도)로 중복 병합하고, Rust 검증기가 스키마 제약과 Dangling Edge를 $O(V+E)$로 검증 및 국소 보정(Self-Repair)합니다.
- **동시성 백프레셔 & 비동기 Job 스풀링**: 세마포어 기반 Fail-Fast 백프레셔(`429 Too Many Requests`)로 과부하를 방지하고, 대용량 파일은 스트리밍 임시 스풀링 기반 비동기 Job API로 처리합니다.

---

## 아키텍처 (`map_reduce_v1` 6단계 파이프라인 & BLAKE3 캐시)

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

---

## 입출력 빠른 비교 (`Input -> 3 Output Formats`)

동일한 입력(`datasets/sample/files/architecture_meeting.txt` + `datasets/sample/schemas/org_project.json`)에서 추출된 내부 `OntologyIR`은 `output_format` 옵션에 따라 아래와 같이 직렬화됩니다.

### 입력 예시
```text
김철수 CTO가 Rust 기반 Ontology Engine의 v1 아키텍처를 설계하고 Core Platform Team이 전체 파이프라인을 소유하기로 합의했다.
```

### 출력 포맷 비교

| 포맷 | 주요 용도 | 최상위 키 구조 | 특징 |
|---|---|---|---|
| `property_graph` | 그래프 DB(Neo4j 등), RAG, 일반 API | `meta`, `schema`, `entities`, `relations`, `proposed_extensions` | 표준 노드/엣지 배열 + `provenance` 위치 메타데이터 |
| `json_ld` | 시맨틱 웹, RDF 트리플 스토어 | `@context`, `meta`, `@graph` | `urn:entity:*` 식별자, `snake_case` 관계 링크(`@type: @id`) |
| `auto_ontology_mcp` | `auto-ontology-mcp` Knowledge Store 적재 | `meta`, `source`, `entities`, `records`, `concepts`, `passages`, `glossary` | `define_entity`/`add_records`/`save_concept` 호환 스키마 및 `_locator`/`_evidence` 자동 매핑 |

```json
// property_graph (발췌)
{
  "entities": [
    { "id": "ent_1", "type": "Person", "properties": { "name": "김철수", "role": "CTO" } },
    { "id": "ent_2", "type": "Project", "properties": { "name": "Ontology Engine", "language": "Rust" } }
  ],
  "relations": [
    { "id": "rel_1", "type": "DESIGNS", "source_id": "ent_1", "target_id": "ent_2" }
  ]
}
```

```json
// json_ld (발췌)
{
  "@context": { "ontology": "https://ontology-anything.org/vocab/", "designs": { "@id": "ontology:designs", "@type": "@id" } },
  "@graph": [
    { "@id": "urn:entity:ent_1", "@type": "Person", "name": "김철수", "designs": { "@id": "urn:entity:ent_2" } }
  ]
}
```

```json
// auto_ontology_mcp (발췌)
{
  "entities": [{ "name": "Person", "table": "persons", "keys": ["name"], "columns": [{ "name": "name", "type": "text", "required": true }] }],
  "records": [{ "entity": "Person", "on_conflict": "update", "rows": [{ "name": "김철수", "role": "CTO", "_locator": "chars 0-1624" }] }],
  "concepts": [{ "name": "김철수", "relations": [{ "relation": "designs", "target": "Ontology Engine" }] }]
}
```

---

## 벤치마크 하이라이트 (`--release`)

`ontology-anything-sample-v1` v1.0.0(멀티모달 7종) 기준 `cargo run --release --bin ontology_bench -- --check` 측정 요약입니다. 상세 수치, 4개 스위트 분석, 입출력 JSON 전문은 [docs/benchmark-results.md](docs/benchmark-results.md)를 참고하세요.

| 스위트 | 핵심 지표 | 측정 결과 |
|---|---|---|
| **Suite 1: 멀티모달 E2E (BLAKE3 캐시)** | Warm 캐시 히트율 / Warm AI 호출 / 최대 가속비 | **100.0% (70/70)** / **0회** / 최대 **4,234.5x** (`video_demo_walkthrough`: `111.23ms` → `0.026ms`) |
| **Suite 2: 전처리 (CPU-only)** | 텍스트 6청크 / 1080p PNG 리사이징 / 3초 WAV / 3초 MP4 | `0.007ms` (`781 MB/s`) / `18.82ms` / `0.001ms` / `43.73ms` |
| **Suite 3: Union-Find 병합 & 검증** | 200 엔티티 병합 / 중복 제거율 / 스키마 검증 | `20.17ms` / **72.5%** (200→55) / `0.0060ms` (위반 `0`건) |
| **Suite 4: 동시성 & 백프레셔** | 24 동시 요청 vs 제한 8 / 처리량 / 성공 p95 | 성공 **8**, `429` **16**, 오류 **0** / **976.7 req/s** / `24.47ms` |

---

## 빠른 시작 (Quick Start)

### 1. 설정 파일 및 환경 변수 준비

```bash
cp config.example.toml config.toml
export ONTOLOGY_CONFIG=./config.toml
export OPENROUTER_API_KEY="sk-or-v1-..."
```

> 비디오 전처리를 사용하려면 시스템에 `ffmpeg`가 설치되어 있어야 합니다.

### 2. 서버 실행 (HTTP `:8080` + gRPC `:50051`)

```bash
cargo run --release
```

### 3. 동기 추출 요청 예시 (`curl`)

```bash
curl -X POST http://localhost:8080/v1/ontology/extract \
  -F "file=@datasets/sample/files/architecture_meeting.txt;type=text/plain" \
  -F 'options={
    "schema_mode": "hybrid",
    "output_format": "property_graph",
    "extraction_strategy": "map_reduce_v1",
    "provider": { "name": "openrouter", "model": "google/gemini-2.5-flash" }
  }'
```

### 4. 테스트 및 벤치마크 실행

```bash
# 전체 단위·통합 테스트 실행
cargo test

# 데이터셋 통합 테스트 실행
cargo test --test dataset_benchmark

# 릴리즈 벤치마크 및 임계치(--check) 검증 실행
cargo run --release --bin ontology_bench -- --check
```

---

## API 엔드포인트

### HTTP REST API (기본 주소: `0.0.0.0:8080`)

| 메서드 | 경로 | 설명 |
|---|---|---|
| `GET` | `/healthz` | 프로세스 Liveness 헬스체크 (`{"status":"ok"}`) |
| `GET` | `/readyz` | Readiness 상태, 기본 Provider 및 캐시 엔트리 수 조회 |
| `GET` | `/metrics` | Prometheus 텍스트 포맷 메트릭 노출 |
| `POST` | `/v1/ontology/extract` | 소용량 멀티모달 동기 온톨로지 추출 (`multipart/form-data`: `file`, `options`) |
| `POST` | `/v1/ontology/jobs` | 대용량 멀티모달 비동기 Job 접수 (스트리밍 스풀링 후 `job_id` 반환) |
| `GET` | `/v1/ontology/jobs/{job_id}` | 비동기 Job 상태 및 진행률 조회 |
| `GET` | `/v1/ontology/jobs/{job_id}/result` | 완료된 비동기 Job의 최종 온톨로지 JSON 결과 조회 |
| `DELETE` | `/v1/ontology/jobs/{job_id}` | 비동기 Job 취소 및 임시 스풀 파일 정리 |

### gRPC API (기본 주소: `0.0.0.0:50051`, 정의: [`proto/ontology.proto`](proto/ontology.proto))

| RPC (`ontology.v1.OntologyService`) | 요청 → 응답 | 설명 |
|---|---|---|
| `ExtractOntology` | `ExtractOntologyRequest` → `ExtractOntologyResponse` | 소용량 동기 온톨로지 추출 |
| `SubmitExtractionJob` | `stream SubmitJobChunk` → `JobStatusResponse` | 대용량 클라이언트 스트리밍 비동기 Job 접수 |
| `GetJobStatus` | `JobIdRequest` → `JobStatusResponse` | 비동기 Job 현재 상태 조회 |
| `WatchJob` | `JobIdRequest` → `stream JobStatusResponse` | 비동기 Job 상태 변화 서버 스트리밍 구독 |
| `GetJobResult` | `JobIdRequest` → `ExtractOntologyResponse` | 완료된 Job 결과 조회 |
| `CancelJob` | `JobIdRequest` → `JobStatusResponse` | 비동기 Job 취소 |

---

## 저장소 디렉토리 구조

```text
.
├── Cargo.toml                 # 크레이트 메타데이터 및 의존성 정의
├── build.rs                   # tonic-build 기반 gRPC Protobuf 코드 생성
├── config.example.toml        # 서버·제한·캐시·전처리·OpenRouter 설정 예시
├── proto/
│   └── ontology.proto         # gRPC OntologyService Protobuf 스키마
├── datasets/
│   └── sample/
│       ├── manifest.json      # 멀티모달 7종 샘플 매니페스트 (v1.0.0)
│       ├── files/             # 텍스트, 이미지, 오디오, 비디오 샘플 파일
│       └── schemas/           # org_project.json, incident_postmortem.json
├── docs/
│   ├── benchmark.md           # 벤치마크 개요 및 실행 가이드
│   ├── benchmark-results.md   # 릴리즈 벤치마크 상세 결과 보고서 및 입출력 예시
│   └── prd/                   # 제품 요구사항 문서 (PRD)
├── src/
│   ├── main.rs                # HTTP/gRPC 서버 엔트리포인트
│   ├── lib.rs                 # 라이브러리 모듈 공개
│   ├── config.rs              # TOML/YAML 및 환경 변수 설정 로더
│   ├── error.rs               # HTTP/gRPC 에러 매핑 타입
│   ├── metrics.rs             # Prometheus 메트릭 수집기
│   ├── dataset.rs             # 샘플 매니페스트 로더 및 DatasetBenchmarkProvider
│   ├── api/                   # OntologyEngine 코어, HTTP(Axum), gRPC(Tonic) 핸들러
│   ├── cache/                 # BLAKE3 기반 LRU 콘텐츠 캐시
│   ├── ir/                    # 내부 통합 온톨로지 IR 및 Provenance 모델
│   ├── jobs/                  # 비동기 Job 관리자 및 임시 스풀링/TTL 정리
│   ├── pipeline/              # ExtractionStrategy, map_reduce_v1, Union-Find resolver, validator
│   ├── preprocess/            # 텍스트·이미지·오디오·비디오 매직 바이트 탐지 및 전처리
│   ├── provider/              # ModelProvider trait, OpenRouterProvider, MockProvider
│   ├── schema/                # 사용자 정의 온톨로지 스키마 파싱 및 검증
│   ├── serializer/            # property_graph, json_ld, auto_ontology_mcp 직렬화기
│   └── bin/
│       └── ontology_bench.rs  # 4개 스위트 벤치마크 CLI 바이너리
└── tests/
    ├── api_http_grpc.rs       # HTTP/gRPC API 통합 테스트
    ├── dataset_benchmark.rs   # 7종 샘플 데이터셋 통합 테스트
    ├── e2e_multimodal.rs      # 멀티모달 4종 E2E 테스트
    └── pipeline_and_provider.rs # 파이프라인 전략·Provider 교체성 테스트
```
