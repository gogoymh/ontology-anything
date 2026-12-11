# OntologyBench T1 results

[OntologyBench](https://arxiv.org/abs/2612.10226v1) (Gao et al., 2026) asks a builder to turn a masked enterprise data
lake into an [Apache Ossie](https://github.com/apache/ossie) three-layer ontology (semantic model **S**, mapping **M**,
ontology **O**) with EOB extensions, without seeing any schema, key or downstream question. T1 scores the result
against frozen gold ontologies with an 11-metric, column-anchored objective scorer.

This page records how `ontology-anything` does on T1, how to reproduce it, and where it falls short.

## Setup

| | |
|---|---|
| Builder | `ontology-anything ossie <lake-unit> --unit <u> --dataset <d> -o <dir>` (`src/ontologybench/`) |
| Model | none: a deterministic profiler, zero model calls. Two runs give byte-identical YAML (sha256 of all 36 files `0999b207…`) |
| Harness | [HKUST-KnowComp/OntologyBench](https://github.com/HKUST-KnowComp/OntologyBench) at `6988e1e` |
| Gold data | [Eason-nuo/OntologyBench](https://huggingface.co/datasets/Eason-nuo/OntologyBench) at `2b50d1a` |
| Lake | rebuilt with the official `lake_build/build_lake.py --units …`, all 239 files sha256-identical to the reference |
| Scorer | official `scripts/score_t1.py` + `scripts/score_report_11metrics.py` (main view, equal dataset weight) |
| Baselines | the paper's 12 released T1 predictions (`predicted-ontologies/t1`), re-scored by the same scorer on the same units |
| Units | 12: ten BI-Bench Power BI projects, RelBench `rel-f1`, KramaBench `legal` ([`units.txt`](../scripts/ontologybench/units.txt)) |

FDABench is not in this subset: its lake is rebuilt from the 8.9 GB BIRD archive. Add any FDABench unit to `units.txt`
to include it. The numbers below are for these 12 units only, not the paper's full 109-unit table.

All 12 ontologies pass the four checks the T1 prompt requires: the Apache Ossie validator for the semantic model,
ontology and mapping, and `check_eob.py` (0 errors on every unit).

## Results

Objective = mean of the S, M and O layer scores; each layer is the mean of its applicable metrics.

| Config | Rank | Objective | S | M | O | BI-Bench | RelBench | KramaBench |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| claude-claude | 1 | 0.564 | 0.537 | 0.606 | 0.549 | 0.762 | 0.740 | 0.191 |
| codex-gpt | 2 | 0.486 | 0.434 | 0.535 | 0.487 | 0.664 | 0.709 | 0.084 |
| claude-deepseek | 3 | 0.472 | 0.448 | 0.546 | 0.422 | | | |
| claude-glm | 4 | 0.468 | 0.421 | 0.569 | 0.412 | | | |
| codex-deepseek | 5 | 0.410 | 0.433 | 0.500 | 0.296 | 0.586 | 0.641 | 0.003 |
| **ontology-anything (offline)** | **6** | **0.400** | **0.407** | **0.481** | **0.313** | **0.469** | **0.679** | **0.052** |
| codex-glm | 7 | 0.341 | 0.310 | 0.456 | 0.256 | | | |
| ogda-glm | 8 | 0.315 | 0.310 | 0.520 | 0.115 | | | |
| ogda-gpt | 9 | 0.313 | 0.311 | 0.514 | 0.114 | 0.427 | 0.508 | 0.004 |
| ogda-deepseek | 10 | 0.307 | 0.291 | 0.525 | 0.106 | | | |
| auto_ontology-gpt | 11 | 0.150 | 0.209 | 0.234 | 0.007 | 0.198 | 0.250 | 0.002 |
| auto_ontology-glm | 12 | 0.140 | 0.203 | 0.211 | 0.007 | | | |
| auto_ontology-deepseek | 13 | 0.139 | 0.199 | 0.212 | 0.007 | | | |

With no model at all, the adapter places sixth of 13: above every OGDA and NVIDIA auto-ontology configuration and
above Codex + GLM, below the Claude Code agents and Codex with GPT or DeepSeek.

### The 11 metrics

| Layer | Metric | ontology-anything | claude-claude | codex-gpt | ogda-gpt |
|---|---|---:|---:|---:|---:|
| S | parse | 0.445 | 0.527 | 0.489 | 0.380 |
| S | grain_lenient | **0.673** | 0.674 | 0.594 | 0.551 |
| S | join_semantic_f1 | 0.535 | 0.613 | 0.538 | 0.523 |
| S | attr_semantics | 0.119 | 0.536 | 0.577 | 0.000 |
| S | metrics | 0.225 | 0.567 | 0.183 | 0.000 |
| M | column_binding | 0.447 | 0.555 | 0.495 | 0.493 |
| M | concept_match | 0.532 | 0.703 | 0.600 | 0.534 |
| M | conditional_mapping | 0.000 | 0.000 | 0.000 | 0.000 |
| O | relations | 0.293 | 0.457 | 0.351 | 0.326 |
| O | hierarchy | 0.355 | 0.581 | 0.443 | 0.000 |
| O | constraints | 0.335 | 0.639 | 0.678 | 0.000 |

Diagnostics: primary-key exact match 0.601, plain join F1 0.541, column mapping coverage 0.703.

### Per unit

| Unit | S | M | O | Objective |
|---|---:|---:|---:|---:|
| bi-bench/106024162 | 0.625 | 0.239 | 0.000 | 0.288 |
| bi-bench/107951886 | 0.300 | 0.308 | 0.027 | 0.212 |
| bi-bench/109267352 | 0.688 | 0.693 | 0.734 | 0.705 |
| bi-bench/122000300 | 0.333 | 0.542 | 0.000 | 0.292 |
| bi-bench/149612320 | 0.574 | 0.722 | 0.212 | 0.503 |
| bi-bench/169833271 | 0.650 | 1.000 | 0.837 | 0.829 |
| bi-bench/254957695 | 0.623 | 0.877 | 0.641 | 0.714 |
| bi-bench/310701654 | 0.588 | 0.132 | 0.263 | 0.328 |
| bi-bench/514950901 | 0.375 | 0.168 | 0.000 | 0.181 |
| bi-bench/554151827 | 0.613 | 0.706 | 0.606 | 0.641 |
| relbench/rel-f1 | 0.617 | 0.851 | 0.571 | 0.679 |
| kramabench/legal | 0.066 | 0.053 | 0.036 | 0.052 |

On relational lakes the adapter is close to the best agents: on `rel-f1` it recovers all 13 gold joins with exact
cardinality (join F1 1.000) and every grain, and on BI-Bench `169833271` it reaches M = 1.000 and joins 0.917.

## How the adapter works

1. **Read** every CSV, TSV, JSON, JSONL and Parquet file of the unit (the engine's own CSV/JSON parsers, the
   `parquet` crate for Parquet). Decorated exports are handled: title rows above the header and footnotes below the
   data become `parse.skiprows` / `parse.nrows`, `1,204`-style numbers become `parse.thousands`, non-UTF-8 files get
   `parse.encoding`. Other formats are listed in an EOB note instead of being dropped silently.
2. **Profile** each column: Ossie datatype, missing-value sentinels (`-`, `N/A`, `\N`, empty cells) as `na_values`,
   uniqueness, year columns as time dimensions.
3. **Keys**: the minimal unique column set (single column, then pair, then triple), preferring identifier-like names.
4. **Joins**: inclusion dependencies into unique columns of other tables, accepted when at least 90% of distinct
   values are found and the names agree (or the values are non-trivial string codes); composite joins into
   multi-column keys; dates join only into calendar tables; cardinality from uniqueness on the many side.
5. **Ontology**: one entity per table identified by its key, attributes as typed value types, joins as entity
   relationships, dated fact tables under `Event`, and `requires` constraints that hold on every row
   (`>= 0` measures, `^ITEM-[0-9]{6}$`-style code formats).
6. **Metrics**: `SUM` of additive measures, `COUNT(DISTINCT key)` of referenced tables.
7. **Check** the three documents with a Rust port of `check_eob.py` and the Ossie schema rules before writing them.

## Limits and what would close the gap

| Gap | Cause | Next step |
|---|---|---|
| `attr_semantics` 0.119 vs 0.536 | `value_labels` (code → meaning) and `unit` need domain knowledge the data does not carry | one pinned-model pass over the low-cardinality columns, verified against the values |
| `constraints`, `hierarchy`, `relations` | gold encodes domain rules and concept splits (e.g. one table holding two entity kinds) | model-proposed rules, kept only when they execute and hold on the data |
| `metrics` 0.225 | gold keeps a few business measures; the adapter proposes every additive column (precision) | rank measures by the role of their table in the join graph |
| `parse` and M on reshaped tables | wide month/year columns, transposed sheets and several tables in one CSV (`514950901`, `122000300`, KramaBench `legal`) are unpivoted or split in gold | detect wide layouts and emit `transforms` with a SQL `source` |
| KramaBench `legal` 0.052 | gold unions ~50 same-schema per-state files into one partitioned dataset (5,581 file-pair join edges) | treat folders of same-schema files as one partitioned dataset with `raw.paths` |
| `conditional_mapping` | 0 for every builder on these units | none needed here |
| xlsx, html, gpkg inputs | not read by the adapter yet | route through the `oa-convert` crate |

## Reproduce

```bash
scripts/ontologybench/run_t1.sh                    # ~1 min after the first download
OB_WORK=/tmp/ob UNITS_FILE=my_units.txt scripts/ontologybench/run_t1.sh
```

The script clones the harness at the pinned commit, creates a Python env (`uv` or `python3.11+`), downloads the gold
ontologies and the paper's predictions for the chosen units from the pinned Hugging Face revision, rebuilds and
verifies the masked lake, builds every unit with `ontology-anything ossie`, runs the four official checks (it stops on
any failure), and scores our ontologies next to the 12 baselines. Everything lands in `.ontologybench/` (git-ignored);
the report is `.ontologybench/t1/scores-11metrics/scores_11metrics.md`.

The scorer's parse check runs in a spawned process that only sees paths through `EOB_DATA_DIR`, `EOB_GOLD_DIR`,
`EOB_EVAL_META_DIR` and `EOB_LAKE_DIR`; the script exports them. Without them every config scores `parse = 0`.

Offline unit tests (`cargo test --lib ontologybench`) cover the reader (decorated CSV, delimiters, encodings, JSON,
Parquet), the profiler, key and join inference, YAML rendering that keeps timestamp-like headers as strings, the
validator against broken cross-layer references, and byte-for-byte determinism. They need no network or Python.
