# oa-convert

Turn PDF, DOCX, PPTX, XLSX, EPUB and EML files into **located segments**: text, or a page image for scanned PDF pages, plus where it came from.

| Format | Locator |
|---|---|
| PDF | `page` (a page with no text layer yields its embedded JPEG or PNG image) |
| DOCX | `paragraph`, with the heading above it as `section`; headings keep their level |
| PPTX | `slide`, with speaker notes as `section: "notes"` |
| XLSX | `sheet` and `cell_range`; rows are rendered as CSV, 50 rows per segment |
| EPUB | `chapter` (spine order), with the chapter heading as `section` |
| EML | `section`: `headers` (From, To, Cc, Date, Subject), `body` (plain text, else HTML stripped), `attachments` |

Pure Rust with permissively licensed dependencies (`pdf-extract`, `lopdf`, `zip`, `quick-xml`), so it needs no system libraries and builds wherever Rust does. It is part of [ontology-anything](https://github.com/gogoymh/ontology-anything), which uses it to keep page, slide and cell locators on every extracted fact.

## CLI

```bash
cargo install --git https://github.com/gogoymh/ontology-anything oa-convert

oa-convert report.pdf            # one JSON document
oa-convert deck.pptx --jsonl     # one segment per line
oa-convert book.xlsx --text      # [Sales!A1:D50] name,region,... for a quick look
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

`oa_convert::sniff(&bytes)` tells the format from magic bytes alone: `%PDF-`, a ZIP with OOXML parts or an EPUB `mimetype`, or an RFC 822 header block.

## License

Apache-2.0
