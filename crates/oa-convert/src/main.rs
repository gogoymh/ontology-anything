//! `oa-convert FILE [--jsonl|--text]`: print a document's located segments.
//!
//! JSON (default) prints the whole document; `--jsonl` prints one segment per line;
//! `--text` prints `[locator] text` lines for a quick look. Logs go to stderr
//! (`RUST_LOG=info` for progress).

use std::io::{Read, Write};
use std::process::ExitCode;

const USAGE: &str = "usage: oa-convert <FILE|-> [--json | --jsonl | --text] [--type <mime|ext>]

Converts PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB and EML into located segments.
  --json    one JSON document (default)
  --jsonl   one JSON segment per line
  --text    `[locator] text` lines; images are listed, not printed
  --type    format hint when the bytes are ambiguous, e.g. eml, hwp or application/pdf";

fn main() -> ExitCode {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .compact()
        .without_time()
        .with_target(false)
        .init();

    let mut file: Option<String> = None;
    let mut mode = "json";
    let mut hint: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--json" => mode = "json",
            "--jsonl" => mode = "jsonl",
            "--text" => mode = "text",
            "--type" => hint = args.next(),
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ if file.is_none() => file = Some(a),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }
    let Some(file) = file else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let data = if file == "-" {
        let mut b = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut b) {
            eprintln!("error: cannot read stdin: {e}");
            return ExitCode::FAILURE;
        }
        b
    } else {
        match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("error: cannot read {file}: {e}");
                return ExitCode::FAILURE;
            }
        }
    };
    let hint = hint.or_else(|| {
        std::path::Path::new(&file)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
    });
    let doc = match oa_convert::convert(&data, hint.as_deref()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: {file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut out = std::io::stdout().lock();
    let res = match mode {
        "jsonl" => doc
            .segments
            .iter()
            .try_for_each(|s| writeln!(out, "{}", serde_json::to_string(s).unwrap_or_default())),
        "text" => doc.segments.iter().try_for_each(|s| match s.as_text() {
            Some(t) => writeln!(
                out,
                "[{}] {}",
                s.locator.describe(),
                t.replace('\n', "\n    ")
            ),
            None => writeln!(out, "[{}] <image>", s.locator.describe()),
        }),
        _ => writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&doc).unwrap_or_default()
        ),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
