# oa-convert

Turn PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB and EML files into **located segments**: text, or a page image for scanned PDF pages, plus where it came from.

| Format | Locator |
|---|---|
| PDF | `page`, read in column order, with table rows as `cell \| cell` (a page with no text layer yields its embedded JPEG or PNG image) |
| DOCX | `paragraph`, with the heading above it as `section`; headings keep their level |
| PPTX | `slide`, with speaker notes as `section: "notes"` |
| XLSX | `sheet` and `cell_range`; rows are rendered as CSV, 50 rows per segment |
| HWP, HWPX | `paragraph`, with the outline heading (`개요 N` style or outline paragraph shape) above it as `section`; table rows as `a \| b` |
| EPUB | `chapter` (spine order), with the chapter heading as `section` |
| EML | `section`: `headers` (From, To, Cc, Date, Subject), `body` (plain text, else HTML stripped), `attachments` |

Pure Rust with permissively licensed dependencies (`pdf-extract`, `lopdf`, `zip`, `quick-xml`, `flate2`), so it needs no system libraries and builds wherever Rust does. We wrote the HWP and HWPX readers, and the compound-file (OLE2) reader that opens HWP files, from Hancom's public format documents, with no third-party HWP code. It is part of [ontology-anything](https://github.com/gogoymh/ontology-anything), which uses it to keep page, slide and cell locators on every extracted fact.

## PDF layout

`pdf-extract` decodes the glyphs; oa-convert places them. It rebuilds words from glyph gaps, so Korean text in CID fonts keeps its spaces, then reads columns left to right and turns aligned rows into `cell | cell` lines. It moves sideways margin stamps (arXiv IDs) to the end of the page so they no longer split body lines, and it decodes Korean CID fonts that have no `ToUnicode` map (macOS Quartz writes them) through the Adobe-Korea1 collection.

The gold set in [`tests/pdf-gold`](tests/pdf-gold) has seven PDFs from real producers, Chrome's Skia/PDF and macOS Quartz: CSS and plain-text columns, columns painted line by line across the page, ruled and borderless tables, and Korean in CID and Type3 fonts. The benchmark scores each one against text we wrote by hand. In each cell, the left number is `pdf-extract` alone, in content-stream order:

| Document | Text | Reading order | Table rows |
|---|---|---|---|
| Two CSS columns (Chrome) | 1.00 → 1.00 | 1.00 → 1.00 | – |
| Three positioned columns, painted 3-1-2 (Chrome) | 0.43 → **1.00** | 0.29 → **1.00** | – |
| Korean columns, painted line by line (Chrome, Type3) | 0.00 → **1.00** | 0.00 → **1.00** | – |
| Korean ruled table (Chrome, CID TrueType) | 1.00 → 1.00 | 1.00 → 1.00 | 0.00 → **1.00** |
| Borderless table, right-aligned numbers (Chrome) | 1.00 → 1.00 | 1.00 → 1.00 | 0.00 → **1.00** |
| Korean report with a space-aligned table (Quartz, CID without ToUnicode) | 0.67 → **1.00** | 0.67 → **1.00** | 0.00 → **1.00** |
| Plain-text columns sharing each line (Quartz) | 0.33 → **1.00** | 0.33 → **1.00** | – |

```bash
cargo test -p oa-convert --test pdf_gold -- --nocapture   # prints this table
crates/oa-convert/tests/pdf-gold/build.sh                  # rebuilds the PDFs (macOS, Chrome)
```

## CLI

```bash
cargo install --git https://github.com/gogoymh/ontology-anything oa-convert

oa-convert report.pdf            # one JSON document
oa-convert deck.pptx --jsonl     # one segment per line
oa-convert book.xlsx --text      # [Sales!A1:D50] name,region,... for a quick look
oa-convert 공고.hwp --text         # [paragraph 3, 개요] ...
cat mail.eml | oa-convert - --type eml
```

Logs go to stderr; set `RUST_LOG=info` to see progress.

## Library

```rust
let bytes = std::fs::read("report.pdf")?;
let doc = oa_convert::convert(&bytes, None)?; // format detected from the bytes
for seg in &doc.segments {
    match &seg.content {
        oa_convert::Content::Text { text } => println!("[{}] {text}", seg.locator.describe()),
        oa_convert::Content::Image { mime, data } => println!("[{}] {mime}, {} bytes", seg.locator.describe(), data.len()),
    }
}
for w in &doc.warnings {
    eprintln!("warning: {w}"); // e.g. "page 7 skipped: no text and no image that could be decoded"
}
```

`oa_convert::sniff(&bytes)` tells the format from magic bytes alone: `%PDF-`, a ZIP with OOXML parts or an EPUB or HWPX `mimetype`, a compound file with an HWP 5.0 header, or an RFC 822 header block.

## License

Apache-2.0

We built the HWP reader using the HWP document file (.hwp) format that Hancom Inc. publishes as a reference. (본 제품은 한글과컴퓨터의 한/글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.)
