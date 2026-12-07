# oa-convert

Turn PDF, DOCX, PPTX, XLSX, HWP, HWPX, EPUB and EML files into **located segments**: text, or a page image for scanned PDF pages, plus where it came from.

| Format | Locator |
|---|---|
| PDF | `page` (a page with no text layer yields its embedded JPEG or PNG image) |
| DOCX | `paragraph`, with the heading above it as `section`; headings keep their level |
| PPTX | `slide`, with speaker notes as `section: "notes"` |
| XLSX | `sheet` and `cell_range`; rows are rendered as CSV, 50 rows per segment |
| HWP, HWPX | `paragraph`, with the outline heading (`개요 N` style or outline paragraph shape) above it as `section`; table rows as `a \| b` |
| EPUB | `chapter` (spine order), with the chapter heading as `section` |
| EML | `section`: `headers` (From, To, Cc, Date, Subject), `body` (plain text, else HTML stripped), `attachments` |

Pure Rust with permissively licensed dependencies (`pdf-extract`, `lopdf`, `zip`, `quick-xml`, `flate2`), so it needs no system libraries and builds wherever Rust does. The HWP and HWPX readers, including the compound-file (OLE2) reader under HWP, are written from Hancom's public format documents and carry no third-party HWP code. It is part of [ontology-anything](https://github.com/gogoymh/ontology-anything), which uses it to keep page, slide and cell locators on every extracted fact.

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

The HWP reader was developed with reference to the HWP document file (.hwp) format published by Hancom Inc. (본 제품은 한글과컴퓨터의 한/글 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.)
