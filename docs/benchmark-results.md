# Ontology Engine 릴리즈 벤치마크 결과 보고서

> 본 문서는 `ontology-anything` (`ontology-engine`)의 `--release` 프로파일 벤치마크 실행 결과(Gold 데이터셋 기반 실제 모델 Replay 정확도·효율 벤치마크 및 4개 오프라인 런타임 스위트)를 정리한 보고서입니다.

---

## 0. Gold 데이터셋 정확도·효율 벤치마크 (`grounded_v2` vs `map_reduce_v1`)

- **데이터셋**: `ontology-gold` v1.0.0 (`datasets/gold/test`, 41문서: 텍스트 16, 정형 표 10, 이미지 5, 음성 5, 비디오 5; 정답 사실 5,921건)
- **실행 방식**: 실제 OpenRouter 응답을 `datasets/gold/cassettes/`에 녹화한 뒤 네트워크 없이 결정론적으로 Replay, 캐시 비활성화(`max_entries = 0`) Cold 경로 측정
- **모델 및 가격 스냅샷**: `map_reduce_v1`은 `google/gemini-3-flash-preview`, `grounded_v2`는 `google/gemini-2.5-flash-lite`, 비용은 `bench/prices.toml` 고정 가격표 적용
- **기준선 파일**: `docs/baseline-v1.json`, dev 튜닝 임계값: `bench/calibration.toml` (`confidence_threshold = 0.75`)

### 0.1 종합 비교

| 지표 | `map_reduce_v1` (기준선) | `grounded_v2` | 배율 / 변화 |
|---|---:|---:|---:|
| **비근거 사실 비율 (UFR)** | 0.7477% (38 / 5,082) | **0.0000%** (0 / 5,754) | **∞x 낮음** |
| **Entity Precision / Recall / F1** | 0.728 / 0.719 / 0.724 | **0.999 / 0.975 / 0.987** | **+0.264** |
| **Relation Precision / Recall / F1** | 0.784 / 0.582 / 0.668 | **0.999 / 0.967 / 0.983** | **+0.315** |
| **문서당 AI 비용** | $0.035579 (총 $1.4587, 151 calls) | **$0.000145** (총 $0.0059, 41 calls) | **245.7x 절감** |
| **Cold p50 / p95 지연** | 7,306 ms / 141,517 ms | **1,663 ms / 9,062 ms** | **4.4x 단축** (p50) |
| **프로세스 피크 RSS** | 23.9 MiB | **23.0 MiB** | **1.04x** |
| **효율 지수 $E = \frac{C_0}{C_1}\frac{L_0}{L_1}\frac{M_0}{M_1}$** | 1.0 | **1,120.6** | **1,120.6x** |
| **최대 에스컬레이션 비율** | 0.0% | **0.0%** | ≤ 10% |

### 0.2 모달리티별 분해 (`test` 분할)

| 카테고리 | 문서 수 | `map_reduce_v1` Ent F1 | `map_reduce_v1` Rel F1 | `map_reduce_v1` UFR | `grounded_v2` Ent F1 | `grounded_v2` Rel F1 | `grounded_v2` UFR |
|---|---:|---:|---:|---:|---:|---:|---:|
| `text` | 16 | 0.929 | 0.899 | 6.566% | **0.985** | **0.931** | **0.000%** |
| `structured` | 10 | 0.712 | 0.656 | 0.274% | **0.991** | **0.988** | **0.000%** |
| `image` | 5 | 1.000 | 1.000 | 0.000% | **1.000** | **1.000** | **0.000%** |
| `audio` | 5 | 0.905 | 0.706 | 18.421% | 0.000 (ASR 보류) | 0.000 (ASR 보류) | **0.000%** |
| `video` | 5 | 0.706 | 0.649 | 9.804% | **1.000** | **0.786** | **0.000%** |

### 0.3 레버 제거 실험 (Ablation)

| 구성 | UFR | Entity F1 | Relation F1 | 문서당 비용 | 비고 |
|---|---:|---:|---:|---:|---|
| `full` (`grounded_v2`) | **0.0000%** | **0.987** | **0.983** | $0.000145 | 전체 레버 활성 (cassette miss 0) |
| `no_verifier` | 0.0000% | 0.961 | 0.963 | $0.000145 | 결정론적 근거 검증기 비활성 시 F1 -0.026 / -0.020 (cassette miss 0) |

> **참고 (`--check` 잔여 2건)**: 현 41문서 test 세트에서 UFR(0.0000%), F1(0.987/0.983), 비용(245.7x), p50 지연(4.4x), 효율 지수 $E$(1,120.6)는 모두 목표를 크게 상회했으나, (1) 기준선 UFR 0.7477% 기준 Rule of Three 하한(40,122 사실 vs 현재 5,754 사실)과 (2) 소형 파일(5~27 KB) 기준 프로세스 전체 `ru_maxrss` 하한으로 인한 피크 RSS 배율(1.04x vs 2.0x)은 데이터셋 규모 및 프로세스 고정 RSS 특성상 미달 상태입니다.

---

## 1. 개요 및 테스트 환경 (Sample 스위트)

| 항목 | 값 |
|---|---|
| **데이터셋** | `ontology-anything-sample-v1` v1.0.0 (`datasets/sample/manifest.json`, 멀티모달 7종) |
| **측정 시각 (UTC)** | `2026-12-06T05:30:55Z` |
| **하드웨어 / OS** | Apple M5 Max (18코어, 36 GiB RAM) / macOS 26.7.3 (Darwin 25.6.0 `arm64`) |
| **Rust 컴파일러** | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| **FFmpeg** | `ffmpeg 9.0.2` (비디오 키프레임 및 오디오 트랙 분리용) |
| **빌드 프로파일** | `--release` (최적화 빌드) |
| **실행 명령** | `cargo run --release --bin ontology_bench -- --check --json-out /tmp/bench_report.json` |
| **벤치마크 설정** | `iterations=10`, `concurrency=24`, `simulated_ai_ms=5ms` |
| **AI Provider (오프라인)** | `DatasetBenchmarkProvider` (`src/dataset.rs`, 결정론적 스키마 인식 Mock) |
| **종합 판정 (`--check`)** | **PASS** (`checks_passed: true`, 실패 항목 0건) |

---

## 2. 핵심 요약 (Executive Summary)

| 스위트 | 핵심 측정 항목 | 릴리즈 측정 결과 | 판정 |
|---|---|---|---|
| **Suite 1: 멀티모달 E2E (Cold vs. Warm)** | 7종 멀티모달 BLAKE3 캐시 히트율 / Warm AI 호출 수 / 최대 가속비 | **100.0% (70/70)** / **0회** / 최대 **4,234.5x** (`video_demo_walkthrough`) | PASS |
| **Suite 2: 전처리 마이크로 벤치마크 (CPU)** | 텍스트(6청크) / 1080p PNG 리사이징 / 3초 WAV / 3초 MP4 | `0.007ms` / `18.818ms` / `0.001ms` / `43.729ms` | PASS |
| **Suite 3: Entity Resolution & 검증** | 200 엔티티 병합 지연 / 중복 제거율 / 스키마 위반 | `20.169ms` / **72.5%** (200→55) / **0건** (검증 `0.0060ms`) | PASS |
| **Suite 4: 동시성 및 백프레셔 부하** | 24 동시 요청 (제한 8) 처리 결과 / 처리량 / 성공 p95 | 성공 **8건**, `429` 차단 **16건**, 오류 **0건** / **976.7 req/s** / `24.47ms` | PASS |

---

## 3. Suite 1: 멀티모달 E2E (Cold vs. Warm BLAKE3 캐시)

7종의 멀티모달 샘플 각각에 대해 최초 1회 Cold 추출을 수행한 뒤, 동일 입력·스키마·모드·포맷 조합으로 10회(`iterations=10`) Warm 재요청을 수행하여 BLAKE3 콘텐츠 캐시 효과와 AI 호출 절감량을 측정했습니다.

| Sample ID | 모달리티 | 크기 (Bytes) | Cold (ms) | Cold AI 호출 | Warm Mean (ms) | Warm p50 (ms) | Warm p95 (ms) | 가속비 (Speedup) | Warm AI 호출 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `text_architecture_meeting` | text | 1,624 | 7.10 | 1 | 0.015 | 0.013 | 0.019 | **472.7x** | 0 |
| `text_incident_postmortem` | text | 5,589 | 7.15 | 6 | 0.019 | 0.018 | 0.021 | **369.8x** | 0 |
| `text_product_catalog_csv` | text | 628 | 13.43 | 2 | 0.005 | 0.004 | 0.005 | **2,946.3x** | 0 |
| `image_architecture_diagram` | image | 2,073 | 8.30 | 1 | 0.009 | 0.008 | 0.010 | **908.4x** | 0 |
| `image_highres_board` | image | 8,763 | 26.46 | 1 | 0.013 | 0.012 | 0.015 | **2,015.3x** | 0 |
| `audio_standup_clip` | audio | 96,078 | 6.68 | 1 | 0.049 | 0.048 | 0.050 | **137.1x** | 0 |
| `video_demo_walkthrough` | video | 41,747 | 111.23 | 1 | 0.026 | 0.025 | 0.028 | **4,234.5x** | 0 |

- **Warm 캐시 히트율**: `100.0%` (`70 / 70`)
- **Warm 총 AI 호출 수**: `0`회

### 상세 분석
1. **전처리 이전 BLAKE3 캐시 단락(Short-Circuit)**: `OntologyEngine::extract_internal` (`src/api/mod.rs`)은 무거운 CPU/FFmpeg 전처리 전에 매직 바이트 기반 모달리티 탐지(`detect_modality`)와 `BLAKE3(입력 바이트) + 스키마 해시 + 모드 + 전략 + Provider + 모델 + 출력 포맷` 캐시 키 조회를 먼저 수행합니다. 그 결과 고해상도 이미지 다운스케일링(`image_highres_board`, Cold `26.46ms` → Warm `0.013ms`, **2,015.3x**)과 MP4 FFmpeg 디코딩(`video_demo_walkthrough`, Cold `111.23ms` → Warm `0.026ms`, **4,234.5x**)을 완전히 건너뜁니다.
2. **병렬 청크 추출 효과 (`text_incident_postmortem`)**: `text_chunk_chars=1200`, `text_overlap_ratio=0.15` 설정으로 6개 청크가 생성되어 Cold AI 호출이 6회 발생하지만, `tokio` 비동기 태스크와 세마포어로 병렬 실행되어 전체 Cold 지연 시간은 단일 청크(`7.10ms`)와 거의 동일한 `7.15ms`로 유지되었습니다.
3. **2-Pass `auto` 스키마 유도 (`text_product_catalog_csv`)**: 스키마가 없는 `auto` 모드에서는 Pass 1(대표 샘플 기반 스키마 초안 유도) + Pass 2(고정 스키마 기반 추출)로 순차 2회 AI 호출이 발생해 Cold `13.43ms`가 소요되며, Warm 히트 시 `0.005ms`(**2,946.3x**)로 응답합니다.
4. **페이로드 크기와 BLAKE3 해싱 비용**: `audio_standup_clip`(96,078 bytes)은 다른 샘플보다 바이트 크기가 커 Warm 해싱 시간이 `0.049ms`로 소폭 높지만 여전히 50µs 미만입니다.

---

## 4. Suite 2: 전처리 마이크로 벤치마크 (CPU-only, AI 호출 없음)

외부 AI 호출 없이 순수 Rust 전처리 파이프라인(`preprocess_input`)의 모달리티별 처리 성능을 측정했습니다. 비디오는 외부 `ffmpeg` 프로세스를 호출하므로 벤치마크 실행 시간을 고려해 3회 반복(`iterations.min(3)`), 나머지는 10회 반복 측정했습니다.

| Sample ID | 모달리티 | 입력 크기 (Bytes) | 생성 청크 수 | 반복 횟수 | Mean (ms) | p50 (ms) | p95 (ms) | 처리량 (Ops/sec) | 대역폭 (MB/sec) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `text_incident_postmortem` | text | 5,589 | 6 | 10 | 0.007 | 0.006 | 0.008 | 146,518.0 | 780.95 |
| `image_highres_board` | image | 8,763 | 1 | 10 | 18.818 | 18.539 | 18.745 | 53.1 | 0.44 |
| `audio_standup_clip` | audio | 96,078 | 1 | 10 | 0.001 | 0.001 | 0.001 | 766,753.6 | 70,255.42 |
| `video_demo_walkthrough` | video | 41,747 | 1 | 3 | 43.729 | 41.497 | 41.497 | 22.9 | 0.91 |

### 상세 분석
- **텍스트 (`0.007ms`, `780.95 MB/s`)**: UTF-8 검증 및 15% 오버랩 문장/경계 청킹이 마이크로초 단위로 완료되어 텍스트 파이프라인에서 전처리 병목이 사실상 0에 가깝습니다.
- **이미지 (`18.818ms`, `53.1 ops/s`)**: 1920×1080 PNG 디코딩, `image_max_dimension=1280` 기준 비율 유지 다운스케일링, PNG 재인코딩을 포함한 순수 CPU 비용입니다.
- **오디오 (`0.001ms`, `766,753.6 ops/s`)**: 3초 16kHz 모노 PCM WAV 헤더 파싱 및 타임스탬프 윈도우 분할이 제로-디코딩(헤더 메타데이터 기반)으로 동작해 ~1.3µs에 완료됩니다.
- **비디오 (`43.729ms`, `22.9 ops/s`)**: 3초 320×240 MP4(AAC 포함)에 대해 `ffmpeg`로 키프레임 추출 및 오디오 트랙 분리를 수행한 결과이며, 대용량 비디오는 비동기 Job API(`/v1/ontology/jobs`)로 백그라운드 처리합니다.

---

## 5. Suite 3: Entity Resolution (Union-Find) & 스키마 검증 스케일 벤치마크

합성 그래프 생성기(`synthetic_graph`)로 대소문자 변형, 앞뒤 공백, 단축 별칭(예: `Alice Kim` ↔ `  A. Kim `)이 섞인 중복 엔티티와 관계를 생성하고, Union-Find 기반 엔티티 병합(`resolve_entities_and_relations`)과 결정론적 Rust 스키마 검증기(`validate_graph`, `SchemaMode::Strict`)의 스케일별 성능을 측정했습니다.

| 원본 엔티티 | 병합 후 엔티티 | 중복 제거율 (Dedup%) | 원본 관계 → 병합 후 관계 | Resolve Mean (ms) | Resolve p95 (ms) | Validate Mean (ms) | Validate p95 (ms) | 스키마 위반 |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 50 | 48 | 4.0% | 25 → 25 | 1.248 | 1.271 | 0.0032 | 0.0038 | 0 |
| 200 | 55 | 72.5% | 100 → 50 | 20.169 | 20.507 | 0.0060 | 0.0064 | 0 |
| 500 | 70 | 86.0% | 250 → 102 | 115.169 | 114.718 | 0.0086 | 0.0085 | 0 |

### 상세 분석
- **계층적 중복 병합 품질**: 200개 원본 엔티티에서 72.5%(200→55), 500개 원본 엔티티에서 86.0%(500→70)의 중복을 병합하고, 관계의 `source_id`/`target_id` 리매핑 및 중복 엣지 제거(250→102)를 무결하게 완료했습니다.
- **검증기 $O(V+E)$ 성능**: `validate_graph`는 500개 규모 그래프에서도 평균 `0.0086ms`(8.6µs)로 동작하며, 모든 스케일에서 Dangling Edge나 스키마 위반이 `0`건이었습니다.
- **스케일 특성**: 현재 `resolve_entities_and_relations`는 동일 타입 내 쌍별(pairwise) Fuzzy 유사도(Jaro-Winkler) 비교를 포함하므로 50→200→500으로 증가할 때 약 $O(N^2)$ 추세(`1.25ms` → `20.17ms` → `115.17ms`)를 보입니다. 일반적인 문서/미디어 추출 단위(수십~수백 엔티티)에서는 20~115ms 수준으로 충분히 빠릅니다.

---

## 6. Suite 4: 동시성 처리량 및 백프레셔 부하 테스트

`max_concurrent_requests=8`, `max_concurrent_ai_calls=8`로 제한된 엔진 인스턴스에 서로 다른 24개의 고유 페이로드(Cold 캐시 강제, `SchemaMode::Auto` 2-Pass, `simulated_ai_ms=10ms`)를 `tokio::spawn`으로 동시에 투입해 백프레셔 동작과 안정성을 검증했습니다.

| 측정 항목 | 결과 |
|---|---|
| **총 동시 요청 수** | `24` |
| **동시성 제한 (`max_concurrent_requests`)** | `8` |
| **정상 완료 (`200 OK`)** | `8` |
| **백프레셔 차단 (`429 Too Many Requests`)** | `16` |
| **예기치 않은 오류 (Unexpected Errors)** | `0` |
| **전체 경과 시간 (Wall Time)** | `24.57ms` |
| **전체 요청 처리량 (Throughput)** | `976.7 req/s` |
| **성공 요청 지연 (Mean / p50 / p95 / Max)** | `24.45ms` / `24.44ms` / `24.47ms` / `24.50ms` |

### 상세 분석
- `request_semaphore.try_acquire()` 기반 Fail-Fast 백프레셔가 정확히 작동하여 허용량 8개 요청만 진입시키고, 초과 16개 요청은 큐 적체나 크래시 없이 즉시 `429 Too Many Requests`로 거절했습니다.
- 8개의 성공 요청이 2-Pass `auto` 모드(`10ms × 2 = ~20ms` + 스케줄링 오버헤드)를 병렬 완료하며 p50(`24.44ms`)과 p95(`24.47ms`) 편차가 0.03ms에 불과해 높은 지연 안정성을 보였습니다.

---

## 7. `--check` 임계치 검증 및 PRD 완료 기준 매핑

### 7.1 `ontology_bench --check` 자동 임계치 검증

| 검증 항목 | 기준 (Threshold) | 측정값 | 판정 |
|---|---|---|---|
| Warm 캐시 히트율 | `== 100.0%` | `100.0%` (70/70) | **PASS** |
| Warm 총 AI 호출 수 | `== 0` | `0` | **PASS** |
| 텍스트 전처리 평균 지연 | `<= 50.0ms` | `0.007ms` | **PASS** |
| 이미지 전처리 평균 지연 | `<= 500.0ms` | `18.818ms` | **PASS** |
| 오디오 전처리 평균 지연 | `<= 50.0ms` | `0.001ms` | **PASS** |
| Entity Resolution (200) 평균 지연 | `<= 500.0ms` | `20.169ms` | **PASS** |
| Entity Resolution (200) 중복 제거율 | `>= 25.0%` | `72.5%` | **PASS** |
| Entity Resolution (200) 스키마 위반 | `== 0` | `0` | **PASS** |
| 동시성 부하 예기치 않은 오류 | `== 0` | `0` | **PASS** |
| 동시성 부하 성공 요청 수 | `>= 1` | `8` (429 차단 16) | **PASS** |

### 7.2 PRD 성능·기능 완료 기준 매핑

| PRD 완료 기준 (`docs/prd/어떤-데이터든-간에-온톨로지로-만드는-엔진-만들기.md`) | 검증 스위트 / 테스트 | 충족 근거 |
|---|---|---|
| 텍스트·이미지·음성·비디오 4종 멀티모달 직접 업로드 → 온톨로지 추출 E2E | Suite 1, `dataset_benchmark` | 4개 모달리티 7개 샘플 전수 통과 |
| `strict` / `hybrid` / `auto` 3가지 스키마 모드 & `property_graph` / `json_ld` / `auto_ontology_mcp` 3종 포맷 | Suite 1, `dataset_benchmark` | 7개 샘플이 3종 모드와 3종 포맷을 모두 커버 |
| `map_reduce_v1` 6단계 파이프라인 (`auto` 2-Pass, Union-Find 병합, Rust 검증기) | Suite 1, Suite 3 | 2-Pass 유도(Cold AI 2회), 72.5%~86.0% 병합, 0 위반 |
| 동일 입력+스키마+모델 재요청 시 캐시 히트 & 외부 AI 호출 0회 | Suite 1 | Warm 히트율 100% (70/70), Warm AI 0회 |
| 동시 요청 부하에서 백프레셔·동시성 제한 동작 및 초과 시 크래시 없이 `429` 반환 | Suite 4 | 24 동시 요청 중 8 성공 / 16 `429` / 0 오류 |

---

## 8. 입출력 구조 및 구체적 예시

### 8.1 오프라인 벤치마크 Provider 구조 (`DatasetBenchmarkProvider`)

오프라인 벤치마크와 CI 통합 테스트는 외부 OpenRouter API 키나 네트워크 변동성에 의존하지 않고 재현 가능한 성능을 측정하기 위해 `src/dataset.rs`의 **`DatasetBenchmarkProvider`**를 사용합니다.
- `ModelProvider` trait을 구현하며, 실제 엔진 파이프라인(매직 바이트 탐지 → BLAKE3 캐시 → Rust 전처리/청킹 → 6단계 `map_reduce_v1` 전략 → Union-Find 병합 → 스키마 검증 → 포맷 직렬화)은 프로덕션 경로와 100% 동일하게 실행됩니다.
- 요청의 시스템 프롬프트(`SCHEMA_INDUCTION`, 스키마 타입 키워드)와 모달리티에 따라 스키마 규격에 맞는 결정론적 JSON을 반환하며, `--simulated-ai-ms`만큼 비동기 대기(`tokio::time::sleep`)해 동시성·캐시 효과를 정밀하게 측정합니다.

### 8.2 7종 샘플 데이터셋 입력 매트릭스 (`datasets/sample/manifest.json`)

| Sample ID | 파일 경로 (`datasets/sample/`) | 모달리티 | 스키마 파일 | 스키마 모드 | 출력 포맷 | 검증 목적 |
|---|---|---|---|---|---|---|
| `text_architecture_meeting` | `files/architecture_meeting.txt` | `text` (`text/plain`) | `schemas/org_project.json` | `hybrid` | `property_graph` | 한/영 아키텍처 회의록 + `proposed_extensions` |
| `text_incident_postmortem` | `files/incident_postmortem.md` | `text` (`text/markdown`) | `schemas/incident_postmortem.json` | `strict` | `property_graph` | 6청크 오버랩 분할 및 크로스-청크 Union-Find 병합 |
| `text_product_catalog_csv` | `files/product_catalog.csv` | `text` (`text/csv`) | `null` (자동 추론) | `auto` | `auto_ontology_mcp` | 2-Pass 자동 스키마 유도 + MCP 번들 직렬화 |
| `image_architecture_diagram` | `files/architecture_diagram.png` | `image` (`image/png`) | `schemas/org_project.json` | `hybrid` | `json_ld` | 640×480 PNG 검증 및 JSON-LD 직렬화 |
| `image_highres_board` | `files/highres_board.png` | `image` (`image/png`) | `schemas/org_project.json` | `strict` | `property_graph` | 1920×1080 PNG 다운스케일링 (`image_max_dimension=1280`) |
| `audio_standup_clip` | `files/standup_clip.wav` | `audio` (`audio/wav`) | `schemas/org_project.json` | `hybrid` | `property_graph` | 3초 16kHz 모노 PCM WAV 헤더 파싱 및 윈도우 분할 |
| `video_demo_walkthrough` | `files/demo_walkthrough.mp4` | `video` (`video/mp4`) | `schemas/org_project.json` | `hybrid` | `auto_ontology_mcp` | 3초 320×240 MP4 키프레임·오디오 분리 + MCP 번들 |

### 8.3 구체적 입력 예시

#### 입력 파일 (`datasets/sample/files/architecture_meeting.txt`)
```text
# 2026-12 Architecture Review Meeting Notes

일시: 2026-12-06 10:00 KST
참석자: 김철수 (CTO, Core Platform Team), 이영희 (Staff Rust Engineer, Core Platform Team), 박민수 (ML Infra Lead, AI Routing Team)

## 1. 핵심 아키텍처 합의
김철수 CTO가 Rust 기반 Ontology Engine의 v1 아키텍처를 설계하고 Core Platform Team이 전체 파이프라인을 소유하기로 합의했다.
Ontology Engine은 텍스트, 이미지, 음성, 비디오 4종 멀티모달 입력을 단일 HTTP/gRPC 진입점으로 받아 사용자 정의 온톨로지 스키마로 변환한다.
이영희 엔지니어는 BLAKE3 콘텐츠 캐싱과 Union-Find 기반 엔티티 중복 병합(Entity Resolution) 모듈을 담당하며, 메모리 사용량을 제한하기 위해 비동기 Job 스풀링 구조를 적용한다.
```

#### 입력 스키마 (`datasets/sample/schemas/org_project.json`)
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

### 8.4 3종 출력 포맷별 JSON 구조 예시

엔진 내부의 단일 `OntologyIR` (`src/ir/mod.rs`)은 요청의 `output_format` 옵션에 따라 아래 3가지 포맷으로 무손실 직렬화됩니다.

#### 1) `property_graph` (`src/serializer/property_graph.rs`)
표준 그래프 데이터베이스/RAG 파이프라인용 JSON입니다. `hybrid` 모드에서는 `proposed_extensions`가 함께 포함됩니다.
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
    "entity_types": [ "...Person, Project, Organization 정의..." ],
    "relation_types": [ "...DESIGNS, WORKS_AT, OWNED_BY 정의..." ],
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
```

#### 2) `json_ld` (`src/serializer/json_ld.rs`)
시맨틱 웹/RDF 호환 포맷입니다. 관계 동사는 `snake_case`로 정규화되어 `@context`와 `@graph` 노드의 `@id` 링크로 연결됩니다.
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
`auto-ontology-mcp`의 Knowledge Store 툴(`define_entity`, `add_records`, `save_concept`, `save_passages`, `save_glossary`)에 별도 변환 없이 즉시 적재할 수 있는 번들 JSON입니다.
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

## 9. 재현 명령어

```bash
# 1. 데이터셋 및 벤치마크 통합 테스트 실행
cargo test --test dataset_benchmark

# 2. 릴리즈 벤치마크 + 임계치(--check) 검증 실행
cargo run --release --bin ontology_bench -- --check

# 3. JSON 리포트 파일 출력 포함 실행
cargo run --release --bin ontology_bench -- --check --json-out /tmp/bench_report.json
```

## 10. 골드셋 정확도·효율 벤치마크 (`grounded_v2` vs `map_reduce_v1`)

`datasets/gold`는 직접 쓴 글, 시드로 만든 표, 직접 렌더링·합성한 이미지·음성·영상으로만 만든 평가 세트입니다. 출처와 라이선스는 `datasets/gold/manifest.json`에 있고, `python3 scripts/build_gold.py`로 언제든 똑같이 다시 만들 수 있습니다.

| 분할 | 텍스트 | 표 | 이미지 | 음성 | 영상 | 엔티티 | 관계 |
|---|---|---|---|---|---|---|---|
| dev (튜닝 전용) | 5 | 3 | 2 | 2 | 2 | 136 | 137 |
| test (판정 전용) | 16 | 10 | 5 | 5 | 5 | 2,788 | 3,133 |

### 실행 순서

```bash
export OPENROUTER_API_KEY=...                                   # 키는 로그·커밋에 남지 않습니다
cargo run --release --bin ontology_bench -- --live --budget-usd 5   # 실제 응답을 카세트로 녹화
cargo run --release --bin ontology_bench -- --freeze-baseline       # docs/baseline-v1.json 고정
cargo run --release --bin ontology_bench -- --tune                  # dev에서만 신뢰도 임계값 선택
cargo run --release --bin ontology_bench -- --accuracy --efficiency --check
cargo run --release --bin ontology_bench -- --ablations             # 레버별 제거 실험
```

### 현재 상태

카세트와 기준선이 아직 녹화되지 않았습니다(`OPENROUTER_API_KEY` 대기). 녹화 전에는 `--check`가 카세트 누락과 기준선 부재를 이유로 명시적으로 실패하며, 가짜 숫자는 쓰지 않습니다. 모델 호출이 필요 없는 결정적 경로는 이미 동작합니다. 예를 들어 `table_04`(JSON 200행)는 모델 호출 0회로 엔티티 249/249, 관계 480/480을 정확히 추출합니다.

### 제거 실험 (ablations)

`--ablations`는 `no_verifier`, `no_structured`, `no_batching`, `no_dedupe`, `no_routing`을 test 분할에서 하나씩 끄고 재생합니다. 결과는 `target/bench/ablations.json`에 쌓이며, 녹화 후 이 표에 옮깁니다.

| 레버 제거 | UFR | F1 엔티티 | F1 관계 | 비용/문서 | p50 | 피크 RSS |
|---|---|---|---|---|---|---|
| (녹화 대기) | – | – | – | – | – | – |

