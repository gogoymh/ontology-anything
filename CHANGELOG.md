# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- `grounded_v5` is the new default strategy, adding Pass-2 entity-conditioned relation gleaning & adversarial self-critic (`+E`/`+R`/`-E`/`-R`), deterministic Hangul compound-location coalescing, strict grounded relation locality, and demonym–country co-projection closure (`closure_v5`), plus a conservative Rule-of-Three Quality Index (`Q`) in `ontology_bench`. On `datasets/open` (Re-DocRED + KLUE-NER, 100 test docs), `grounded_v5` beats `grounded_v4` on every F1 metric (Re-DocRED Entity F1 `0.866`, Relation F1 `0.512`, KLUE-NER Entity F1 `0.783`) while slashing Re-DocRED UFR 27.8× (`2.530%` → `0.091%`, combined `0.07%` = 162× lower than v1). On `datasets/gold` v3.0.0 (226 docs, 46,507 facts), `grounded_v5` achieves `0.0000%` UFR (0 / 46,418), `0.992` Entity F1, `0.975` Relation F1, `E = 1,278.2×` vs v2 / `234,023.5×` vs v1, and `Q = 109.8×` vs v2 / `164,962.6×` vs v1.
- `grounded_v4` is the new default strategy, fixing the public-benchmark prose regression in `v2`/`v3` while preserving `v3`'s zero-LLM structured parsers, symbolic fast path, low peak heap (`0.54 MiB`), and `0.0000%` UFR on `datasets/gold`. On `datasets/open` (Re-DocRED + KLUE-NER, 100 unseen test documents), `grounded_v4` uses the resilient compact v4 protocol (`compact_v4`), grounded aliases & bridged-span recovery, Korean honorific canonicalization, pronominal coreference-aware relation verification, deterministic transitive/compositional ontology graph closure, and `google/gemini-3-flash-preview` for residual prose — reaching Re-DocRED Entity F1 `0.865` (+0.154 vs v1, +0.168 vs v3), Re-DocRED Relation F1 `0.507` (2.0× v1, 2.1× v3), and KLUE-NER Entity F1 `0.771` (+0.075 vs v1, +0.218 vs v3, 0.00% UFR) at `$0.001434/doc` (3.9× cheaper than v1).
- `ontology_bench --compare` replays `map_reduce_v1`, `grounded_v2`, `grounded_v3` and `grounded_v4` on one gold manifest and reports entity, relaxed-entity and relation P/R/F1 per dataset. `datasets/open` adds 100 human-annotated test documents from Re-DocRED (English) and KLUE-NER (Korean) with recorded model responses, so the comparison runs offline.

### Changed
- Gold replays now charge local compute on the virtual clock: 100 ns per allocation call, counted in the sequential memory run, so the count is identical on every run and machine. Documents without model calls used to wait 0 ms, and the Efficiency Index leaned on a 1 ms floor. `grounded_v5` cold p50 is now 4 ms and `E` drops from 116,323.6× to 30,536.7× vs `grounded_v2` (5,590,935.3× vs `map_reduce_v1`).
- `ontology_bench` times gold replays on a virtual clock, so cold latency is the critical path of the recorded model latencies and comes out the same on every run. Before, 64 documents shared one thread on the wall clock and added each other's compute to their latency: `grounded_v5` cold p50 moved between 77 and 91 ms, and the Efficiency Index `E` moved with it. The median document makes no model call, so p50 is now 0 ms and latency ratios divide by at least 1 ms. The verdict writes its numbers to `bench/results/<strategy>.json`, and `tests/docs_sync.rs` checks the README and `docs/benchmark-results.md` against that file. The `--check` run also drops from about 19 s to about 6 s.

### Fixed
- Chrome `vertical-rl` pages lost pieces of their columns, and a horizontal table with a column of one-character cells was read as vertical writing. A stack that mostly shares baselines with horizontal words is now a table column; presentation-form parentheses (`︵注︶`) stay in their column; a two-character heading beside the columns is a column too; and digits turned sideways between `年`, `月` and `日` bridge the gaps, so `2026年5月1日` reads as one line.
- In Chrome's `writing-mode: vertical-rl`, digits combined upright in one cell (`text-combine-upright`) fell out of their column, and ruby (furigana) set on the baselines of the body glyphs made the column look like horizontal text, so whole columns broke apart. Combined digits now read as one character at their place in the column, ruby beside a column is left out, and the base glyphs Chrome spreads under long ruby join up again. Two Chrome PDFs with both, Japanese and Korean, join the gold set.
- Vertical writing from Chrome (`writing-mode: vertical-rl`) came out one character a line: Chrome uses a horizontal Identity-H font and draws each CJK glyph upright under the last, so no `-V` CMap marks the page. `oa-convert` now finds upright CJK glyphs stacked about one em apart at one x, never touching a neighbour on their baseline, reads them as columns right to left together with the digits, Latin and spaces Chrome turns sideways, and turns vertical presentation forms (`︒`, `︑`) back into `。` and `、`. Two Chrome PDFs, Japanese and Korean, join the gold set.
- Vertical text still misread in four cases: a positive `TJ` number moved the next glyph up instead of down, a page with more horizontal than vertical text glued its columns together left to right, a font with a `DW2` advance over one em split every glyph into its own word, and vertical text drawn inside a Form XObject was not rewritten. All four now read top to bottom, right column first.
- Vertical Japanese and Chinese (CID fonts on `Identity-V`, `UniJIS-UCS2-V` and other `-V` CMaps) came out with each column run sideways and the columns read left to right. `oa-convert` now places each vertical glyph where a viewer draws it and reads the columns right to left, top to bottom, with a horizontal title kept above them. Kangxi radicals, CJK radicals supplement characters and compatibility ideographs that some `ToUnicode` maps write (STHeiti maps 比 to ⽐ U+2F50) now fold into unified ideographs, so a search for `比` finds them. Three new gold PDFs cover these cases.
- A table inside one column of a two-column paper took in the other column's headings, prose and margin line numbers, because rows were found across the whole page. `oa-convert` now splits the page into columns first and finds tables inside each one, drops the line numbers of review copies, and no longer reads a grid of diagram labels above a `Figure N` caption as a table.
- Japanese and Chinese text in Quartz CID fonts without a `ToUnicode` map (Adobe-Japan1, GB1, CNS1; Japanese kana and kanji in Korea1 fonts) came out empty or garbled, and CID fonts on a predefined CMap such as `UniJIS-UCS2-H`, `UniKS-UCS2-H` or `90ms-RKSJ-H` made `pdf-extract` panic. Both now decode, through Adobe's legacy CMap ranges and the matching legacy charset. Eight new gold PDFs (Chrome, Quartz, ReportLab) cover these cases; the gold set scores 0.39 → 1.00 against `pdf-extract` alone.
- PDF pages lost their reading order and table structure. `oa-convert` now lays each page out from glyph positions: columns are read in order even when the producer paints lines across them, aligned rows become `cell | cell` lines, and sideways margin stamps no longer cut into body lines. On a new gold set of seven Chrome and Quartz PDFs the mean score goes from 0.50 to 1.00 (`cargo test -p oa-convert --test pdf_gold -- --nocapture`).
- Korean text in a CID font without a `ToUnicode` map (macOS Quartz output) was missing from the page text, and Korean text in Chrome's Type3 fonts lost its spaces. `oa-convert` now decodes the Quartz fonts through the Adobe-Korea1 collection and takes word spaces from glyph gaps. CID fonts whose `W` array uses the `first last width` form no longer fall back to the default width, which had split words like `P rices`.
- `grounded_v4` closure relations cited the wrong evidence: once a chain was longer than two hops, every premise index was clamped to the last verified relation, so `WITHIN(Vancouver, North America)` could carry an unrelated `WORKS_FOR` sentence. Each derived relation now cites exactly the relations its chain rests on.
- `grounded_v4` sent the prose of a Markdown file with tables to the old v3 prompt. The tables stay at $0 (with the same one-call header mapping v3 uses) and the prose now goes through the v4 protocol. A file whose prose adds no facts keeps v3's low peak heap.
- `grounded_v4` let a pronoun alias ground an entity the model made up (`John Smith`, alias `He`, emitted as `He`). Pronoun aliases no longer count as evidence.
- `grounded_v4` lost pronoun relations when the antecedent came from a table or the symbolic fast path, because it compared a document sentence index with a batch-local one. Mentions are now compared by document offset.
- `grounded_v4` cut `모` off Korean given names (`이정모` became `이정`). Only `<surname>모` and `<surname>모씨` are treated as anonymized.
- The `grounded_v3` symbolic fast path split prose it did not understand into garbled names ("Clara quietly") and kept them as verified facts. Each name now has to pass an entity-boundary check, and a sentence with a failed span goes to the model whole.
- BOM-less UTF-16 was still rejected when its Korean was in NFD (conjoining jamo, as macOS writes it) or full of syllables like `대` and `가` that put a NUL in the high byte. Both byte orders are now decoded and the one that reads as text wins.
- In HTML, a `<` or `>` inside a quoted attribute (`title='a<b'`) ended the tag early, so a team table lost its rows or needed a model offline. A table `<caption>` now reads as the table's title, not prose.
- Korean or other CJK text in UTF-16 without a byte-order mark or charset was rejected as binary, because few of its bytes are NUL. The byte order now comes from where most NULs fall, and the file is accepted only if it decodes to readable text.
- In HTML, a `<` with no space after it (`a<b.`, `x<y and y>z`) or a `<` inside `noscript` read as a tag and could drop the rest of the page. Now a tag needs a known element name and a closing `>` before the next `<`. A heading inside a table cell no longer splits the row.
- A table under a Markdown or HTML heading needed a model in `--offline` mode, because the heading line counted as prose. Lines that are only headings are no longer sent to the text route.
- Ogg audio failed with a corrupted-header error. The engine now detects Ogg files and tells audio (Opus, Vorbis, FLAC) from video (Theora, VP8).
- Text that is not UTF-8 failed. The engine now decodes UTF-16 with a byte-order mark and legacy text such as CP949 (EUC-KR), Shift_JIS, GBK, Big5 and Windows-1252. It uses the `charset` in the content type, or else the first encoding that reads the whole file without an invalid byte.
- A JSON file starting with a UTF-8 byte-order mark (common in Excel and Windows exports) went to the model instead of the offline table parser.
- HTML reached the model with its tags, styles and scripts. The engine now converts it to Markdown text and parses its tables offline like Markdown tables.
- MKV files were reported as `video/webm`.
- UTF-16 without a byte-order mark was rejected as binary. It is now decoded when the content type declares `charset=utf-16le` or `utf-16be`, or when its NUL bytes show the byte order.
- HTML tables whose cells hold `<p>` or `<div>` were split into one line per cell, so they went to the model. A `<` inside a `<script>` or `<style>` hid the rest of the page.

### Added
- `grounded_v3` is the new default strategy. Rust streams XML, HTML tables and TOML alongside the earlier table formats, a schema-compiled English and Korean symbolic pass extracts declarative sentences and drops prompt injections in `strict` mode, and the small model only sees the sentences left over. Audio names need a second model's agreement, and video relations are recovered from verified OCR and speech. On the v3.0.0 gold set it reaches entity F1 0.992 and relation F1 0.975 with 0 unsupported facts. `grounded_v2` and `map_reduce_v1` stay as baselines.
- `ontology_bench` has 10 runtime suites, adding the symbolic fast path, the new structured parsers and a 10,000-entity heap profile.
- HWP 5.0 and HWPX input. We wrote both readers from Hancom's public format documents and used no third-party HWP code. A small compound-file reader of our own opens HWP files, and the HWPX reader parses the OWPML XML parts directly. Each paragraph keeps its index and outline heading, each table row becomes one segment, the readers skip page headers and footers, and a password-protected or distribution-only file fails with a message that says so.
- Document input: PDF, DOCX, PPTX, XLSX, EPUB and EML, through the new `oa-convert` workspace crate (pure Rust, usable on its own as a library or the `oa-convert` CLI). It is behind the default-on `documents` cargo feature.
- Provenance can carry `page`, `slide`, `sheet`, `cell_range`, `paragraph`, `chapter` and `section`. Unset fields stay out of the JSON, so earlier outputs are byte-identical. auto-ontology-mcp `_locator` uses them too.
- The engine sends a PDF page with no text layer through the image path, using the page's embedded image. Rust parses each XLSX sheet as a CSV table, so `--offline` works on spreadsheets.
- GIF, BMP and TIFF images.
- `.opus`, `.oga`, `.ogv` and `.xhtml` input.
- `tests/every_extension.rs` runs a real sample of every extension the CLI accepts through the engine. An extension added without a sample fails the test.
- `extract <folder>` writes one JSON line per supported file. `extract <https://...>` downloads the input first.
- `ontology-anything` command line: `extract` a file to JSON without running a server, `serve` the HTTP and gRPC API, `doctor` to check config, API key and `ffmpeg`, and `skill install` to set up the agent skill.
- `extract --offline` parses CSV, TSV, JSON, JSONL, YAML and Markdown tables with zero model calls and no network.
- Claude Code plugin (`.claude-plugin/`) and agent skill (`skills/ontology-anything/SKILL.md`).
- `examples/` with a table and a YAML schema that run offline.
- CI on Linux, macOS and Windows, benchmark gates, release binaries for five targets, and a Docker image.

### Changed
- `ontology-anything skill install` now defaults to the cross-agent `~/.agents/skills` folder plus any detected coding agent (`~/.claude`, `~/.codex`, `~/.cursor`, `~/.gemini`, `~/.config/opencode`, `~/.copilot`, `~/.codeium/windsurf`), and adds `--agent <name|all>` and `--project`. `ontology-anything doctor` now checks all supported personal and project skill folders instead of only `~/.claude/skills`.
- The crate is now published as `ontology-anything` (the library is still imported as `ontology_engine`).
- When the header-mapping model call fails, `grounded_v2` keeps the columns Rust could map instead of failing the whole document.

## [0.1.0]

### Added
- Stateless HTTP and gRPC extraction service for text, images, audio and video.
- `grounded_v2` strategy with evidence verification, capped escalation and held facts; `map_reduce_v1` baseline.
- `property_graph`, `json_ld` and `auto_ontology_mcp` output formats.
- BLAKE3 result cache, async jobs with disk spooling, Prometheus metrics.
- Gold benchmark (142 documents) with offline replay of recorded model responses.
