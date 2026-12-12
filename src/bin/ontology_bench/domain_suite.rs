//! Domain suite (`ontology_bench --domains`): user schemas from five domains scored on
//! self-authored gold. See `ontology_engine::bench::domains`.
//!
//! * `--domains` replays the recorded responses and prints the table.
//! * `--live --budget-usd N` records missing responses from OpenRouter first.
//! * `--write-results` stores the run in `docs/domain-bench.json`.
//! * `--write-baseline` stores the run as the frozen baseline (`datasets/domains/baseline.json`),
//!   tagged with the current commit. Only for the code before tuning.
//!
//! * `--figures` runs the same on the figure set (`datasets/figures`): PDF text pages
//!   with charts and diagrams, some facts stated only in a picture.
//! * `--verifiers` scores the figure set and the five domains under each evidence
//!   verifier (`exact`, `fuzzy`, `off`); `--write-results` stores `docs/verifier-bench.json`.
//!
//! Without OPENROUTER_API_KEY every mode replays the recorded responses and says so.
//!
//! Like the other suites, run it from a scratch folder with `datasets` and `docs`
//! symlinked when the checkout must stay untouched; it writes only the files asked for.

use std::path::PathBuf;

use ontology_engine::bench::domains::{self, DEFAULT_MANIFEST, RESULTS_PATH};
use ontology_engine::bench::verifiers;
use ontology_engine::provider::cassette::CassetteMode;

pub fn is_invocation(args: &[String]) -> bool {
    args.iter()
        .any(|a| a == "--domains" || a == "--figures" || a == "--verifiers")
}

/// Says which responses the run uses, so an offline run is never mistaken for a live one.
fn announce(live: bool) {
    if live {
        println!("mode: live (OpenRouter; missing responses are recorded)");
    } else if std::env::var_os("OPENROUTER_API_KEY").is_none() {
        println!("mode: offline fixtures (OPENROUTER_API_KEY is not set; replaying recorded responses, no network)");
    } else {
        println!(
            "mode: replay (recorded responses, no network; pass --live to record missing ones)"
        );
    }
}

pub async fn run(raw: &[String]) -> i32 {
    if std::env::var_os("RUST_LOG").is_some() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .with_ansi(false)
            .try_init();
    }
    let mut manifest = PathBuf::from(DEFAULT_MANIFEST);
    let (mut live, mut budget, mut write, mut baseline) = (false, 1.0f64, false, false);
    let mut swap = false;
    let mut it = raw.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--domains" => {}
            "--figures" => manifest = PathBuf::from(verifiers::FIGURES_MANIFEST),
            "--verifiers" => swap = true,
            "--manifest" => manifest = it.next().map(PathBuf::from).unwrap_or(manifest),
            "--live" => live = true,
            "--budget-usd" => budget = it.next().and_then(|v| v.parse().ok()).unwrap_or(budget),
            "--write-results" => write = true,
            "--write-baseline" => baseline = true,
            "-h" | "--help" => {
                println!(
                    "Usage: ontology_bench --domains|--figures [--live --budget-usd N] [--write-results] [--write-baseline] [--manifest PATH]\n       ontology_bench --verifiers [--live --budget-usd N] [--write-results]"
                );
                return 0;
            }
            other => {
                eprintln!("error: unknown --domains argument: {other}");
                return 2;
            }
        }
    }
    if live && std::env::var_os("OPENROUTER_API_KEY").is_none() {
        eprintln!("error: --live needs OPENROUTER_API_KEY");
        return 2;
    }
    let mode = if live {
        CassetteMode::Record { budget_usd: budget }
    } else {
        CassetteMode::Replay
    };
    announce(live);
    if swap {
        return run_verifiers(mode, write).await;
    }
    let mut report = match domains::run(&manifest, mode).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    print!("{}", domains::render(&report));
    if report.fixture {
        println!("note: no recorded responses for this suite yet; scored scripted fixture answers (checks the plumbing, not a model)");
    }
    for e in &report.errors {
        eprintln!("error: {e}");
    }
    if report.cassette_misses > 0 {
        eprintln!(
            "error: {} cassette misses (record with --domains --live)",
            report.cassette_misses
        );
        return 1;
    }
    if !report.errors.is_empty() {
        return 1;
    }
    if write {
        let path = if manifest.as_path() == std::path::Path::new(verifiers::FIGURES_MANIFEST) {
            verifiers::FIGURES_RESULTS_PATH
        } else {
            RESULTS_PATH
        };
        let body = serde_json::to_string_pretty(&report).unwrap() + "\n";
        if let Err(e) = std::fs::write(path, body) {
            eprintln!("error: write {path}: {e}");
            return 1;
        }
        println!("wrote {path}");
    }
    if baseline {
        let path = match domains::baseline_path(&manifest) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        };
        report.measured_at = std::process::Command::new("git")
            .args(["rev-parse", "--short=8", "HEAD"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string());
        let body = serde_json::to_string_pretty(&report).unwrap() + "\n";
        if let Err(e) = std::fs::write(&path, body) {
            eprintln!("error: write {}: {e}", path.display());
            return 1;
        }
        println!("wrote {}", path.display());
    }
    0
}

/// `--verifiers`: each suite under each verifier, from the same recorded responses.
async fn run_verifiers(mode: CassetteMode, write: bool) -> i32 {
    let manifests = verifiers::default_manifests(std::path::Path::new("."));
    let report = match verifiers::run(&manifests, mode).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    print!("{}", verifiers::render(&report));
    for r in report.exact.iter().filter(|r| r.fixture) {
        println!("note: {} has no recorded responses yet; its rows score scripted fixture answers (checks the plumbing, not a model)", r.suite);
    }
    for e in &report.errors {
        eprintln!("error: {e}");
    }
    if report.cassette_misses > 0 {
        eprintln!(
            "error: {} cassette misses (record with --figures --live or --domains --live)",
            report.cassette_misses
        );
        return 1;
    }
    if !report.errors.is_empty() {
        return 1;
    }
    if write {
        let body = serde_json::to_string_pretty(&report).unwrap() + "\n";
        if let Err(e) = std::fs::write(verifiers::RESULTS_PATH, body) {
            eprintln!("error: write {}: {e}", verifiers::RESULTS_PATH);
            return 1;
        }
        println!("wrote {}", verifiers::RESULTS_PATH);
    }
    0
}
