mod gold_suite;


#[global_allocator]
static GLOBAL: ontology_engine::bench::heap::CountingAlloc = ontology_engine::bench::heap::CountingAlloc;

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use ontology_engine::api::OntologyEngine;
use ontology_engine::config::{EngineConfig, PreprocessingConfig};
use ontology_engine::dataset::{DatasetBenchmarkProvider, DatasetManifest};
use ontology_engine::error::EngineError;
use ontology_engine::ir::{Entity, Modality, Provenance, Relation};
use ontology_engine::pipeline::resolver::resolve_entities_and_relations;
use ontology_engine::pipeline::validator::validate_graph;
use ontology_engine::preprocess::preprocess_input;
use ontology_engine::schema::{
    EntityTypeDef, ExtractionOptions, OntologySchema, OutputFormat, PropertyDef, RelationTypeDef,
    SchemaMode,
};

struct CliArgs {
    manifest: PathBuf,
    iterations: usize,
    concurrency: usize,
    simulated_ai_ms: u64,
    json_out: Option<PathBuf>,
    check: bool,
}

fn parse_args() -> CliArgs {
    let mut args = CliArgs {
        manifest: PathBuf::from("datasets/sample/manifest.json"),
        iterations: 10,
        concurrency: 24,
        simulated_ai_ms: 5,
        json_out: None,
        check: false,
    };

    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--manifest" => {
                if let Some(v) = it.next() {
                    args.manifest = PathBuf::from(v);
                }
            }
            "--iterations" => {
                if let Some(v) = it.next() {
                    if let Ok(n) = v.parse::<usize>() {
                        args.iterations = n.max(1);
                    }
                }
            }
            "--concurrency" => {
                if let Some(v) = it.next() {
                    if let Ok(n) = v.parse::<usize>() {
                        args.concurrency = n.max(1);
                    }
                }
            }
            "--simulated-ai-ms" => {
                if let Some(v) = it.next() {
                    if let Ok(n) = v.parse::<u64>() {
                        args.simulated_ai_ms = n;
                    }
                }
            }
            "--json-out" => {
                if let Some(v) = it.next() {
                    args.json_out = Some(PathBuf::from(v));
                }
            }
            "--check" => {
                args.check = true;
            }
            "-h" | "--help" => {
                println!(
                    "Usage: ontology_bench [OPTIONS]\n\
                     Options:\n\
                     \t--manifest <PATH>        Path to dataset manifest (default: datasets/sample/manifest.json)\n\
                     \t--iterations <N>         Iterations per microbenchmark / warm loop (default: 10)\n\
                     \t--concurrency <N>        Concurrent requests for load test (default: 24)\n\
                     \t--simulated-ai-ms <MS>   Simulated AI latency in ms for E2E/load tests (default: 5)\n\
                     \t--json-out <PATH>        Write structured JSON report to file\n\
                     \t--check                  Enforce performance & correctness thresholds"
                );
                std::process::exit(0);
            }
            other => {
                eprintln!("Unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    args
}

#[derive(Debug, Clone, Serialize)]
struct LatencyStats {
    count: usize,
    mean_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    min_ms: f64,
    max_ms: f64,
}

fn compute_stats(samples_ms: &[f64]) -> LatencyStats {
    if samples_ms.is_empty() {
        return LatencyStats {
            count: 0,
            mean_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            min_ms: 0.0,
            max_ms: 0.0,
        };
    }
    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let mean_ms = sorted.iter().sum::<f64>() / (n as f64);
    let p50_ms = sorted[(n - 1) * 50 / 100];
    let p95_ms = sorted[(n - 1) * 95 / 100];
    LatencyStats {
        count: n,
        mean_ms,
        p50_ms,
        p95_ms,
        min_ms: sorted[0],
        max_ms: sorted[n - 1],
    }
}

#[derive(Debug, Serialize)]
struct SampleE2EResult {
    id: String,
    modality: String,
    input_bytes: usize,
    cold_ms: f64,
    warm_stats: LatencyStats,
    cache_speedup: f64,
    cold_ai_calls: usize,
    warm_ai_calls: usize,
}

#[derive(Debug, Serialize)]
struct PreprocessBenchResult {
    sample_id: String,
    modality: String,
    input_bytes: usize,
    chunks_produced: usize,
    stats: LatencyStats,
    ops_per_sec: f64,
    throughput_mb_per_sec: f64,
}

#[derive(Debug, Serialize)]
struct ResolverBenchResult {
    raw_entities: usize,
    canonical_entities: usize,
    raw_relations: usize,
    canonical_relations: usize,
    dedup_ratio: f64,
    resolve_stats: LatencyStats,
    validate_stats: LatencyStats,
    violations: usize,
}

#[derive(Debug, Serialize)]
struct ConcurrencyBenchResult {
    total_requests: usize,
    max_concurrent_limit: usize,
    succeeded: usize,
    rate_limited_429: usize,
    unexpected_errors: usize,
    wall_time_ms: f64,
    throughput_req_per_sec: f64,
    success_latency: LatencyStats,
}

#[derive(Debug, Serialize)]
struct BenchmarkReport {
    dataset_name: String,
    dataset_version: String,
    timestamp_utc: String,
    e2e_samples: Vec<SampleE2EResult>,
    cache_hit_rate: f64,
    total_warm_ai_calls: usize,
    preprocessing: Vec<PreprocessBenchResult>,
    entity_resolution: Vec<ResolverBenchResult>,
    concurrency: ConcurrencyBenchResult,
    checks_passed: bool,
    check_failures: Vec<String>,
}

fn synthetic_graph(raw_entities: usize) -> (OntologySchema, Vec<Entity>, Vec<Relation>) {
    let mut person_props = BTreeMap::new();
    person_props.insert(
        "name".to_string(),
        PropertyDef {
            prop_type: "string".to_string(),
            required: true,
            description: None,
            enum_values: None,
        },
    );
    let mut project_props = BTreeMap::new();
    project_props.insert(
        "name".to_string(),
        PropertyDef {
            prop_type: "string".to_string(),
            required: true,
            description: None,
            enum_values: None,
        },
    );

    let schema = OntologySchema {
        entity_types: vec![
            EntityTypeDef {
                name: "Person".to_string(),
                description: Some("Engineer".to_string()),
                properties: person_props,
                keys: vec!["name".to_string()],
                synonyms: vec![],
            },
            EntityTypeDef {
                name: "Project".to_string(),
                description: Some("System".to_string()),
                properties: project_props,
                keys: vec!["name".to_string()],
                synonyms: vec![],
            },
        ],
        relation_types: vec![RelationTypeDef {
            name: "DESIGNS".to_string(),
            description: None,
            source: "Person".to_string(),
            target: "Project".to_string(),
            properties: BTreeMap::new(),
            cardinality: None,
        }],
        constraints: vec![],
    };

    let first_names = [
        "Alice", "Bruno", "Chloe", "Darius", "Elena", "Felix", "Grace", "Hector", "Iris", "Jonas",
        "Klara", "Liam", "Mina", "Noah", "Olivia", "Pavel", "Quinn", "Rosa", "Soren", "Tessa",
    ];
    let last_names = [
        "Kim", "Patel", "Nakamura", "Garcia", "Lindqvist", "Okafor", "Kowalski", "Rossi",
        "Haddad", "Dubois", "Silva", "Chen", "Varga", "Bauer", "Mori",
    ];
    let proj_adj = [
        "Aurora", "Boreal", "Cipher", "Draco", "Eclipse", "Falcon", "Granite", "Helios", "Ion",
        "Kestrel", "Lumen", "Matrix", "Nebula", "Orion", "Pulse", "Quartz", "Relay", "Stratos",
        "Titan", "Vertex",
    ];
    let proj_noun = [
        "Gateway", "Indexer", "Broker", "Planner", "Router", "Spooler", "Cache", "Vault",
        "Scanner", "Bridge", "Mesh", "Engine", "Ledger", "Harbor", "Fabric",
    ];

    let unique_groups = (raw_entities / 2).max(2);
    let mut entities = Vec::with_capacity(raw_entities);
    let mut person_ids = Vec::new();
    let mut project_ids = Vec::new();

    for i in 0..raw_entities {
        let is_person = i % 2 == 0;
        let group = i % unique_groups;
        let id = format!("raw_e_{i}");
        let (etype, name, aliases) = if is_person {
            person_ids.push(id.clone());
            let f = first_names[group % first_names.len()];
            let l = last_names[(group / first_names.len()) % last_names.len()];
            let base = format!("{f} {l}");
            let short_alias = format!("{}. {l}", &f[..1]);
            if i >= unique_groups {
                // Duplicate with alias & whitespace variation
                ("Person".to_string(), format!("  {short_alias} "), vec![base])
            } else {
                ("Person".to_string(), base, vec![short_alias])
            }
        } else {
            project_ids.push(id.clone());
            let a = proj_adj[group % proj_adj.len()];
            let n = proj_noun[(group / proj_adj.len()) % proj_noun.len()];
            let base = format!("{a} {n}");
            if i >= unique_groups {
                // Exact/case duplicate
                ("Project".to_string(), base.to_uppercase(), vec![])
            } else {
                ("Project".to_string(), base, vec![])
            }
        };

        let mut props = BTreeMap::new();
        props.insert("name".to_string(), Value::String(name));

        entities.push(Entity {
            id,
            entity_type: etype,
            properties: props,
            aliases,
            provenance: vec![Provenance {
                modality: Modality::Text,
                chunk_id: Some(i % 8),
                char_start: Some(i * 10),
                char_end: Some(i * 10 + 25),
                frame_index: None,
                start_ms: None,
                end_ms: None,
                evidence: Some(format!("segment {i}")),
                bbox: None,
                verified: None,
            }],
            confidence: None,
        });
    }

    let mut relations = Vec::with_capacity(raw_entities);
    for i in 0..person_ids.len().min(project_ids.len()) {
        relations.push(Relation {
            id: format!("raw_r_{i}"),
            relation_type: "DESIGNS".to_string(),
            source_id: person_ids[i].clone(),
            target_id: project_ids[i].clone(),
            properties: BTreeMap::new(),
            provenance: vec![Provenance {
                modality: Modality::Text,
                chunk_id: Some(i % 8),
                char_start: Some(i * 10),
                char_end: Some(i * 10 + 40),
                frame_index: None,
                start_ms: None,
                end_ms: None,
                evidence: Some(format!("relation {i}")),
                bbox: None,
                verified: None,
            }],
            confidence: None,
        });
    }

    (schema, entities, relations)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if gold_suite::is_gold_invocation(&raw) {
        let rt = if raw.iter().any(|a| a == "--worker") {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build current_thread runtime")
        } else {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build multi_thread runtime")
        };
        rt.block_on(gold_suite::run(&raw));
        return;
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build multi_thread runtime");
    rt.block_on(run_sample_bench());
}

async fn run_sample_bench() {
    let args = parse_args();
    let (manifest, base_dir) = DatasetManifest::load(&args.manifest)
        .unwrap_or_else(|e| panic!("failed to load manifest: {e}"));

    println!("=== Ontology Engine Benchmark ===");
    println!(
        "Dataset: {} v{} ({} samples)",
        manifest.dataset_name,
        manifest.version,
        manifest.samples.len()
    );
    println!(
        "Config: iterations={}, concurrency={}, simulated_ai_ms={}ms\n",
        args.iterations, args.concurrency, args.simulated_ai_ms
    );

    // -------------------------------------------------------------------------
    // Suite 1: Sample Dataset Multimodal E2E (Cold vs Warm BLAKE3 Cache)
    // -------------------------------------------------------------------------
    let mut cfg = EngineConfig::default();
    cfg.preprocessing.text_chunk_chars = 1200; // ensures incident_postmortem.md splits into multiple chunks
    cfg.preprocessing.text_overlap_ratio = 0.15;
    let engine = Arc::new(OntologyEngine::new(cfg.clone()).expect("init engine"));
    let provider = Arc::new(DatasetBenchmarkProvider::new(
        "bench_provider",
        args.simulated_ai_ms,
    ));
    let ai_counter = provider.call_counter();
    engine.register_provider(provider, true);

    let mut e2e_results = Vec::new();
    let mut warm_total = 0usize;
    let mut warm_hits = 0usize;
    let mut total_warm_ai_calls = 0usize;
    let mut loaded_samples = Vec::new();

    println!("[1/4] Multimodal Dataset E2E (Cold vs. Warm BLAKE3 Cache)");
    println!(
        "{:<28} {:<7} {:>8} {:>10} {:>10} {:>9} {:>8}",
        "Sample ID", "Mod", "Bytes", "Cold(ms)", "Warm(ms)", "Speedup", "WarmAI"
    );

    for sample in &manifest.samples {
        let bytes = sample
            .load_bytes(&base_dir)
            .unwrap_or_else(|e| panic!("load sample {}: {e}", sample.id));
        let opts = sample
            .build_options(&base_dir)
            .unwrap_or_else(|e| panic!("build opts {}: {e}", sample.id));
        let filename = sample
            .file_path(&base_dir)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sample")
            .to_string();

        let calls_before_cold = ai_counter.load(Ordering::SeqCst);
        let t_cold = Instant::now();
        let cold_res = engine
            .extract_sync(
                &bytes,
                filename.clone(),
                Some(sample.content_type.clone()),
                opts.clone(),
            )
            .await
            .unwrap_or_else(|e| panic!("cold extraction failed for {}: {e}", sample.id));
        let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
        let cold_ai_calls = ai_counter.load(Ordering::SeqCst) - calls_before_cold;
        assert_eq!(cold_res["meta"]["cache_hit"], json!(false));

        let mut warm_latencies = Vec::with_capacity(args.iterations);
        let calls_before_warm = ai_counter.load(Ordering::SeqCst);
        for _ in 0..args.iterations {
            let t_warm = Instant::now();
            let warm_res = engine
                .extract_sync(
                    &bytes,
                    filename.clone(),
                    Some(sample.content_type.clone()),
                    opts.clone(),
                )
                .await
                .unwrap_or_else(|e| panic!("warm extraction failed for {}: {e}", sample.id));
            warm_latencies.push(t_warm.elapsed().as_secs_f64() * 1000.0);
            warm_total += 1;
            if warm_res["meta"]["cache_hit"] == json!(true) {
                warm_hits += 1;
            }
        }
        let warm_ai_calls = ai_counter.load(Ordering::SeqCst) - calls_before_warm;
        total_warm_ai_calls += warm_ai_calls;

        let warm_stats = compute_stats(&warm_latencies);
        let speedup = if warm_stats.mean_ms > 0.0001 {
            cold_ms / warm_stats.mean_ms
        } else {
            cold_ms / 0.0001
        };

        println!(
            "{:<28} {:<7} {:>8} {:>10.2} {:>10.3} {:>8.1}x {:>8}",
            sample.id,
            sample.modality,
            bytes.len(),
            cold_ms,
            warm_stats.mean_ms,
            speedup,
            warm_ai_calls
        );

        e2e_results.push(SampleE2EResult {
            id: sample.id.clone(),
            modality: sample.modality.clone(),
            input_bytes: bytes.len(),
            cold_ms,
            warm_stats,
            cache_speedup: speedup,
            cold_ai_calls,
            warm_ai_calls,
        });

        loaded_samples.push((sample.clone(), bytes, filename, opts));
    }

    let cache_hit_rate = if warm_total > 0 {
        (warm_hits as f64) / (warm_total as f64)
    } else {
        0.0
    };
    println!(
        "  -> Warm cache hit rate: {:.1}% ({}/{}), total warm AI calls: {}\n",
        cache_hit_rate * 100.0,
        warm_hits,
        warm_total,
        total_warm_ai_calls
    );

    // -------------------------------------------------------------------------
    // Suite 2: Preprocessing Micro-Benchmarks
    // -------------------------------------------------------------------------
    println!("[2/4] Preprocessing Micro-Benchmarks (CPU-only, no AI)");
    println!(
        "{:<28} {:<7} {:>7} {:>10} {:>10} {:>10} {:>10}",
        "Sample ID", "Mod", "Chunks", "Mean(ms)", "P95(ms)", "Ops/sec", "MB/sec"
    );

    let pre_cfg = PreprocessingConfig {
        text_chunk_chars: 1200,
        text_overlap_ratio: 0.15,
        ..PreprocessingConfig::default()
    };

    let target_pre_ids = [
        "text_incident_postmortem",
        "image_highres_board",
        "audio_standup_clip",
        "video_demo_walkthrough",
    ];
    let mut pre_results = Vec::new();

    for (sample, bytes, _, _) in &loaded_samples {
        if !target_pre_ids.contains(&sample.id.as_str()) {
            continue;
        }
        // Video spawns ffmpeg, so cap iterations at 3 to keep benchmark fast
        let iters = if sample.modality == "video" {
            args.iterations.min(3)
        } else {
            args.iterations
        };
        let mut lats = Vec::with_capacity(iters);
        let mut chunks_produced = 0usize;

        for _ in 0..iters {
            let t = Instant::now();
            let out = preprocess_input(bytes, Some(&sample.content_type), &pre_cfg)
                .unwrap_or_else(|e| panic!("preprocess {} failed: {e}", sample.id));
            lats.push(t.elapsed().as_secs_f64() * 1000.0);
            chunks_produced = out.chunks.len();
        }
        let stats = compute_stats(&lats);
        let ops_per_sec = if stats.mean_ms > 0.0 {
            1000.0 / stats.mean_ms
        } else {
            0.0
        };
        let throughput_mb_per_sec =
            (bytes.len() as f64 / (1024.0 * 1024.0)) * ops_per_sec;

        println!(
            "{:<28} {:<7} {:>7} {:>10.3} {:>10.3} {:>10.1} {:>10.2}",
            sample.id,
            sample.modality,
            chunks_produced,
            stats.mean_ms,
            stats.p95_ms,
            ops_per_sec,
            throughput_mb_per_sec
        );

        pre_results.push(PreprocessBenchResult {
            sample_id: sample.id.clone(),
            modality: sample.modality.clone(),
            input_bytes: bytes.len(),
            chunks_produced,
            stats,
            ops_per_sec,
            throughput_mb_per_sec,
        });
    }
    println!();

    // -------------------------------------------------------------------------
    // Suite 3: Entity Resolution & Graph Validation Scale Benchmark
    // -------------------------------------------------------------------------
    println!("[3/4] Entity Resolution (Union-Find) & Schema Validation Benchmark");
    println!(
        "{:>10} {:>10} {:>9} {:>12} {:>12} {:>10}",
        "RawEnts", "Merged", "Dedup%", "Resolve(ms)", "Validate(ms)", "Violations"
    );

    let mut resolver_results = Vec::new();
    for &scale in &[50usize, 200, 500] {
        let (schema, raw_ents, raw_rels) = synthetic_graph(scale);
        let iters = if scale >= 500 {
            args.iterations.min(3)
        } else {
            args.iterations
        };

        let mut res_lats = Vec::with_capacity(iters);
        let mut val_lats = Vec::with_capacity(iters);
        let mut canonical_entities = 0usize;
        let mut canonical_relations = 0usize;
        let mut violations = 0usize;

        for _ in 0..iters {
            let t_res = Instant::now();
            let (ents, rels) = resolve_entities_and_relations(raw_ents.clone(), raw_rels.clone());
            res_lats.push(t_res.elapsed().as_secs_f64() * 1000.0);

            let t_val = Instant::now();
            let v = validate_graph(&schema, SchemaMode::Strict, &ents, &rels);
            val_lats.push(t_val.elapsed().as_secs_f64() * 1000.0);

            canonical_entities = ents.len();
            canonical_relations = rels.len();
            violations = v.len();
        }

        let resolve_stats = compute_stats(&res_lats);
        let validate_stats = compute_stats(&val_lats);
        let dedup_ratio = 1.0 - (canonical_entities as f64 / raw_ents.len() as f64);

        println!(
            "{:>10} {:>10} {:>8.1}% {:>12.3} {:>12.4} {:>10}",
            raw_ents.len(),
            canonical_entities,
            dedup_ratio * 100.0,
            resolve_stats.mean_ms,
            validate_stats.mean_ms,
            violations
        );

        resolver_results.push(ResolverBenchResult {
            raw_entities: raw_ents.len(),
            canonical_entities,
            raw_relations: raw_rels.len(),
            canonical_relations,
            dedup_ratio,
            resolve_stats,
            validate_stats,
            violations,
        });
    }
    println!();

    // -------------------------------------------------------------------------
    // Suite 4: Concurrent Throughput & Backpressure Benchmark
    // -------------------------------------------------------------------------
    println!("[4/4] Concurrency Throughput & Backpressure Load Test");
    let max_concurrent_limit = 8usize;
    let mut load_cfg = EngineConfig::default();
    load_cfg.limits.max_concurrent_requests = max_concurrent_limit;
    load_cfg.limits.max_concurrent_ai_calls = max_concurrent_limit;
    let load_engine = Arc::new(OntologyEngine::new(load_cfg).expect("init load engine"));
    load_engine.register_provider(
        Arc::new(DatasetBenchmarkProvider::new(
            "load_provider",
            args.simulated_ai_ms.max(10),
        )),
        true,
    );

    let wall_start = Instant::now();
    let mut handles = Vec::with_capacity(args.concurrency);
    for i in 0..args.concurrency {
        let eng = load_engine.clone();
        handles.push(tokio::spawn(async move {
            // Unique payload per request to force cold extraction and exercise concurrency limits
            let text = format!(
                "Load test request #{i}: 김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다."
            );
            let t = Instant::now();
            let res = eng
                .extract_sync(
                    text.as_bytes(),
                    format!("load_{i}.txt"),
                    Some("text/plain".to_string()),
                    ExtractionOptions {
                        schema_mode: SchemaMode::Auto,
                        output_format: OutputFormat::PropertyGraph,
                        ..Default::default()
                    },
                )
                .await;
            (res, t.elapsed().as_secs_f64() * 1000.0)
        }));
    }

    let mut succeeded = 0usize;
    let mut rate_limited_429 = 0usize;
    let mut unexpected_errors = 0usize;
    let mut success_lats = Vec::new();

    for h in handles {
        match h.await.expect("load task join") {
            (Ok(_), ms) => {
                succeeded += 1;
                success_lats.push(ms);
            }
            (Err(EngineError::TooManyRequests(_)), _) => {
                rate_limited_429 += 1;
            }
            (Err(e), _) => {
                eprintln!("Unexpected load error: {e}");
                unexpected_errors += 1;
            }
        }
    }
    let wall_time_ms = wall_start.elapsed().as_secs_f64() * 1000.0;
    let throughput_req_per_sec = if wall_time_ms > 0.0 {
        (args.concurrency as f64) / (wall_time_ms / 1000.0)
    } else {
        0.0
    };
    let success_latency = compute_stats(&success_lats);

    println!(
        "  total={}, limit={}, ok={}, 429_backpressure={}, errors={}, wall={:.2}ms, throughput={:.1} req/s, ok_p95={:.2}ms\n",
        args.concurrency,
        max_concurrent_limit,
        succeeded,
        rate_limited_429,
        unexpected_errors,
        wall_time_ms,
        throughput_req_per_sec,
        success_latency.p95_ms
    );

    let concurrency = ConcurrencyBenchResult {
        total_requests: args.concurrency,
        max_concurrent_limit,
        succeeded,
        rate_limited_429,
        unexpected_errors,
        wall_time_ms,
        throughput_req_per_sec,
        success_latency,
    };

    // -------------------------------------------------------------------------
    // Threshold Verification (--check)
    // -------------------------------------------------------------------------
    let mut check_failures = Vec::new();
    if (cache_hit_rate - 1.0).abs() > f64::EPSILON {
        check_failures.push(format!(
            "expected 100% warm cache hit rate, got {:.2}%",
            cache_hit_rate * 100.0
        ));
    }
    if total_warm_ai_calls != 0 {
        check_failures.push(format!(
            "expected 0 warm AI calls, got {total_warm_ai_calls}"
        ));
    }
    if let Some(text_pre) = pre_results.iter().find(|r| r.modality == "text") {
        if text_pre.stats.mean_ms > 50.0 {
            check_failures.push(format!(
                "text preprocessing too slow: {:.2}ms > 50ms",
                text_pre.stats.mean_ms
            ));
        }
    }
    if let Some(img_pre) = pre_results.iter().find(|r| r.modality == "image") {
        if img_pre.stats.mean_ms > 500.0 {
            check_failures.push(format!(
                "image preprocessing too slow: {:.2}ms > 500ms",
                img_pre.stats.mean_ms
            ));
        }
    }
    if let Some(aud_pre) = pre_results.iter().find(|r| r.modality == "audio") {
        if aud_pre.stats.mean_ms > 50.0 {
            check_failures.push(format!(
                "audio preprocessing too slow: {:.2}ms > 50ms",
                aud_pre.stats.mean_ms
            ));
        }
    }
    if let Some(res200) = resolver_results.iter().find(|r| r.raw_entities == 200) {
        if res200.resolve_stats.mean_ms > 500.0 {
            check_failures.push(format!(
                "entity resolution (200) too slow: {:.2}ms > 500ms",
                res200.resolve_stats.mean_ms
            ));
        }
        if res200.dedup_ratio < 0.25 {
            check_failures.push(format!(
                "entity resolution (200) dedup ratio too low: {:.2} < 0.25",
                res200.dedup_ratio
            ));
        }
        if res200.violations != 0 {
            check_failures.push(format!(
                "entity resolution (200) produced {} validation violations",
                res200.violations
            ));
        }
    }
    if concurrency.unexpected_errors > 0 {
        check_failures.push(format!(
            "concurrency load test had {} unexpected errors",
            concurrency.unexpected_errors
        ));
    }
    if concurrency.succeeded == 0 {
        check_failures.push("concurrency load test had 0 succeeded requests".to_string());
    }

    let checks_passed = check_failures.is_empty();
    let report = BenchmarkReport {
        dataset_name: manifest.dataset_name,
        dataset_version: manifest.version,
        timestamp_utc: chrono::Utc::now().to_rfc3339(),
        e2e_samples: e2e_results,
        cache_hit_rate,
        total_warm_ai_calls,
        preprocessing: pre_results,
        entity_resolution: resolver_results,
        concurrency,
        checks_passed,
        check_failures: check_failures.clone(),
    };

    if let Some(path) = args.json_out {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let body = serde_json::to_string_pretty(&report).expect("serialize benchmark report");
        std::fs::write(&path, body).expect("write benchmark JSON report");
        println!("Saved JSON benchmark report to {}", path.display());
    }

    if checks_passed {
        println!("Benchmark checks: PASS");
    } else {
        eprintln!("Benchmark checks: FAIL");
        for f in &check_failures {
            eprintln!("  - {f}");
        }
        if args.check {
            std::process::exit(1);
        }
    }
}
