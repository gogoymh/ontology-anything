//! Apache Parquet: read into CSV text, then handled exactly like an uploaded CSV file.
//! Each row's locator is its CSV line (line 1 is the header).

use tracing::{info, warn};

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::DocLocator;
use crate::preprocess::{text, LocatedInput, LocatorMap};

pub const PARQUET_MIME: &str = "application/vnd.apache.parquet";

/// Rows read from one file; the rest is reported in a warning.
const MAX_ROWS: usize = 100_000;

/// `PAR1` at both ends of the file.
pub fn is_parquet(data: &[u8]) -> bool {
    data.len() >= 12 && data.starts_with(b"PAR1") && data.ends_with(b"PAR1")
}

fn csv_cell(v: &str) -> String {
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}

/// The file as CSV lines: a header of column names, then one line per row.
pub fn to_csv_lines(data: &[u8]) -> Result<(Vec<String>, usize)> {
    use parquet::file::reader::{FileReader, SerializedFileReader};
    let reader = SerializedFileReader::new(bytes::Bytes::copy_from_slice(data))
        .map_err(|e| EngineError::InvalidMedia(format!("cannot read parquet: {e}")))?;
    let meta = reader.metadata().file_metadata();
    let total = usize::try_from(meta.num_rows()).unwrap_or(0);
    let header: Vec<String> = meta
        .schema_descr()
        .root_schema()
        .get_fields()
        .iter()
        .map(|f| csv_cell(f.name()))
        .collect();
    let mut lines = Vec::with_capacity(total.min(MAX_ROWS) + 1);
    lines.push(header.join(","));
    let rows = reader
        .get_row_iter(None)
        .map_err(|e| EngineError::InvalidMedia(format!("cannot read parquet rows: {e}")))?;
    for row in rows.take(MAX_ROWS) {
        let row = row.map_err(|e| EngineError::InvalidMedia(format!("bad parquet row: {e}")))?;
        let cells: Vec<String> = row
            .get_column_iter()
            .map(|(_, f)| {
                crate::ontologybench::lake::field_text(f)
                    .map(|v| csv_cell(&v))
                    .unwrap_or_default()
            })
            .collect();
        lines.push(cells.join(","));
    }
    Ok((lines, total))
}

pub fn preprocess_parquet(data: &[u8], cfg: &PreprocessingConfig) -> Result<Vec<LocatedInput>> {
    let (lines, total) = to_csv_lines(data)?;
    let read = lines.len() - 1;
    let mut warnings = Vec::new();
    if total > read {
        warn!(rows = total, read, "parquet rows beyond the limit skipped");
        warnings.push(format!(
            "parquet has {total} rows; only the first {read} were read"
        ));
    }
    let mut csv = String::new();
    let mut spans = Vec::with_capacity(lines.len());
    let mut chars = 0usize;
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            csv.push('\n');
            chars += 1;
        }
        let n = l.chars().count();
        spans.push((
            chars,
            chars + n,
            DocLocator {
                line: Some(i as u32 + 1),
                ..DocLocator::default()
            },
        ));
        csv.push_str(l);
        chars += n;
    }
    let mut input = text::preprocess_text(csv.as_bytes(), "text/csv".to_string(), cfg)?;
    let map = LocatorMap {
        chunk_starts: input
            .chunks
            .iter()
            .map(|c| c.provenance.char_start.unwrap_or(0))
            .collect(),
        spans,
        frames: Vec::new(),
    };
    for c in &mut input.chunks {
        if let Some(l) = c.provenance.char_start.and_then(|s| map.at_char(s)) {
            c.provenance.doc = l.clone();
        }
    }
    info!(
        rows = read,
        columns = lines[0].split(',').count(),
        "parquet read as csv"
    );
    let mut part = LocatedInput::new(input, Some(map));
    part.warnings = warnings;
    Ok(vec![part])
}
