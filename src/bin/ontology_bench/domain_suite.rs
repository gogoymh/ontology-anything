//! Domain suite (`ontology_bench --domains`): user schemas from five domains scored on
//! self-authored gold. See `ontology_engine::bench::domains`.
//!
//! * `--domains` replays the recorded responses and prints the table.
//! * `--live --budget-usd N` records missing responses from OpenRouter first.
//! * `--write-results` stores the run in `docs/domain-bench.json`.
//! * `--write-baseline` stores the run as the frozen baseline (`datasets/domains/baseline.json`),
//!   tagged with the current commit. Only for the code before tuning.
//!
//! Like the other suites, run it from a scratch folder with `datasets` and `docs`
//! symlinked when the checkout must stay untouched; it writes only the files asked for.

use std::path::PathBuf;

use ontology_engine::bench::domains::{self, DEFAULT_MANIFEST, RESULTS_PATH};
use ontology_engine::provider::cassette::CassetteMode;

pub fn is_invocation(args: &[String]) -> bool {
    args.iter().any(|a| a == "--domains")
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
    let mut it = raw.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--domains" => {}
            "--manifest" => manifest = it.next().map(PathBuf::from).unwrap_or(manifest),
            "--live" => live = true,
            "--budget-usd" => budget = it.next().and_then(|v| v.parse().ok()).unwrap_or(budget),
            "--write-results" => write = true,
            "--write-baseline" => baseline = true,
            "-h" | "--help" => {
                println!(
                    "Usage: ontology_bench --domains [--live --budget-usd N] [--write-results] [--write-baseline] [--manifest PATH]"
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
    let mut report = match domains::run(&manifest, mode).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    print!("{}", domains::render(&report));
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
        let body = serde_json::to_string_pretty(&report).unwrap() + "\n";
        if let Err(e) = std::fs::write(RESULTS_PATH, body) {
            eprintln!("error: write {RESULTS_PATH}: {e}");
            return 1;
        }
        println!("wrote {RESULTS_PATH}");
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
