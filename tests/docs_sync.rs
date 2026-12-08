//! Keeps the README, the agent skill, the How It Works figure and the benchmark
//! results page in step with the strategy the code actually runs by default.

use ontology_engine::pipeline::StrategyRegistry;
use ontology_engine::schema::ExtractionOptions;

fn read(path: &str) -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/").to_owned() + path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"))
}

fn default_strategy() -> String {
    let name = ExtractionOptions::default().extraction_strategy;
    let reg = StrategyRegistry::default();
    assert_eq!(reg.get("").unwrap().name(), name);
    name
}

#[test]
fn readme_names_the_default_strategy_everywhere() {
    let d = default_strategy();
    let readme = read("README.md");
    assert!(readme.contains(&format!("the default `{d}` strategy")));
    assert!(readme.contains(&format!("alt=\"{d} pipeline")));
    assert!(readme.contains(&format!("# {d} (default)")));
    for (i, line) in readme.lines().enumerate() {
        if let Some(rest) = line.split("\"extraction_strategy\": \"").nth(1) {
            let used = rest.split('"').next().unwrap();
            assert_eq!(used, d, "README.md:{} example uses {used}", i + 1);
        }
    }
    if d == "grounded_v12" {
        assert!(readme.contains("**Pass 2: glean and critique.**"));
        assert!(readme.contains("`closure_v5`"));
        assert!(readme.contains("**Media consensus.**"));
        assert!(readme.contains("transcript-only"));
        assert!(readme.contains("third hearing"));
        assert!(readme.contains("**Graph hygiene.**"));
        assert!(readme.contains("`박씨의 딸` → `박`"));
        assert!(readme.contains("**Relation gleaning.**"));
        assert!(readme.contains("in the same sentence when one end is a person"));
        assert!(readme.contains("discourse component"));
        assert!(readme.contains("**Nested names, mention review & zero-UFR grounding gate.**"));
        assert!(readme.contains("`Canada` inside `Liberal Party of Canada`"));
        assert!(readme.contains("`Engineer Ingrid Holm`"));
        assert!(readme.contains("**Stage-4 adversarial evidence adjudication.**"));
        assert!(readme.contains("scripts/next_version.sh"));
    }
}

#[test]
fn skill_names_the_default_strategy() {
    let d = default_strategy();
    let skill = read("skills/ontology-anything/SKILL.md");
    assert!(skill.contains(&format!("The default strategy is `{d}`")));
    assert!(skill.contains(&format!("`{d}` by default")));
    if d == "grounded_v12" {
        assert!(skill.contains("Pass 2"));
        assert!(skill.contains("low_agreement"));
        assert!(skill.contains("hygiene"));
        assert!(skill.contains("relation-gleaning"));
        assert!(skill.contains("share a sentence"));
        assert!(skill.contains("discourse component"));
        assert!(skill.contains("speech hearings"));
        assert!(skill.contains("transcript-only third hearing"));
        assert!(skill.contains("inside a longer extracted name"));
        assert!(skill.contains("leading title"));
        assert!(skill.contains("three consecutive sentences"));
        assert!(skill.contains("Stage-4 adversarial evidence adjudicator"));
    }
}

#[test]
fn how_it_works_figure_shows_the_default_strategy() {
    let d = default_strategy();
    let html = read("docs/how-it-works.html");
    assert!(html.contains(&format!("<h1>{d} <span>")));
    assert!(html.contains(&format!("(default strategy: {d})")));
    if d == "grounded_v12" {
        for stage in [
            "Pass 1 · extract",
            "Pass 2 · glean &amp; critic",
            "closure_v5",
            "Graph hygiene",
            "source-ordered",
            "second hearing",
            "transcript-only 3rd hearing settles disputes",
            "Glean &amp; adjudicate",
            "Stage-4 adversarial critic",
            "Pronouns, nested &amp; ungrounded go to held",
        ] {
            assert!(html.contains(stage), "figure lacks {stage}");
        }
    }
    // The render script must screenshot the page at the size the page is laid out for.
    let script = read("scripts/render_how_it_works.sh");
    let size = html
        .split("html, body { width: ")
        .nth(1)
        .and_then(|s| s.split(';').nth(1))
        .and_then(|s| s.trim().strip_prefix("height: "))
        .and_then(|s| s.strip_suffix("px"))
        .expect("page height");
    assert!(script.contains(&format!("--window-size=1600,{size}")));
}

/// Number tokens in a table cell: "**0.0000%** (0 / 46,418)" -> ["0.0000", "0", "46,418"].
fn numbers(cell: &str) -> Vec<String> {
    cell.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .map(|t| t.trim_matches(|c| c == '.' || c == ','))
        .filter(|t| t.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

/// The cells of the column whose header names the default strategy, in the README
/// table whose header starts with `header`.
fn readme_default_column(readme: &str, header: &str, d: &str) -> Vec<(String, String)> {
    let mut lines = readme.lines().skip_while(|l| !l.starts_with(header));
    let head: Vec<&str> = lines.next().expect(header).split('|').collect();
    let col = head
        .iter()
        .position(|c| c.contains(&format!("`{d}`")))
        .unwrap_or_else(|| panic!("README table {header} has no {d} column"));
    lines
        .skip(1)
        .take_while(|l| l.starts_with('|'))
        .map(|l| {
            let cells: Vec<&str> = l.split('|').collect();
            (cells[1].trim().to_owned(), cells[col].trim().to_owned())
        })
        .collect()
}

#[test]
fn benchmark_results_match_the_default_strategy_and_readme() {
    let d = default_strategy();
    let doc = read("docs/benchmark-results.md");
    let gold = doc
        .split("## 0. Gold Dataset")
        .nth(1)
        .and_then(|s| s.split("### 0.3").next())
        .expect("gold section 0");
    assert!(gold.contains(&format!("**`{d}` (default)**")));
    assert!(gold.contains(&format!(
        "Verdict (`--accuracy --efficiency --strategy {d} --check`)**: **PASS**"
    )));
    assert!(doc.contains(&format!("**`{d}` (default)** | redocred")));
    assert!(doc.contains(
        "Verdict (`--compare --gold datasets/open/manifest.json --cassettes datasets/open/cassettes --check`)**: **PASS**"
    ));
    for (i, line) in doc.lines().enumerate() {
        if line.contains("` (default)") {
            assert!(
                line.contains(&format!("`{d}` (default)")),
                "docs/benchmark-results.md:{} marks another default",
                i + 1
            );
        }
        // Prose such as "default `grounded_v3` strategy" must name the current default too.
        for rest in line.split("default `").skip(1) {
            let named = rest.split('`').next().unwrap();
            if named.starts_with("grounded_v") || named.starts_with("map_reduce_v") {
                assert_eq!(
                    named,
                    d,
                    "docs/benchmark-results.md:{} names a stale default strategy",
                    i + 1
                );
            }
        }
    }

    let readme = read("README.md");
    for header in ["| Metric | `map_reduce_v1`", "| Category (`test` split"] {
        for (row, cell) in readme_default_column(&readme, header, &d) {
            for n in numbers(&cell) {
                assert!(
                    gold.contains(&n),
                    "README {row} says {d} = {cell}, but {n} is missing from docs/benchmark-results.md section 0"
                );
            }
        }
    }
}

/// `1234567.86` with 1 decimal -> "1,234,567.9"; with 0 decimals -> "1,234,568".
fn grouped(x: f64, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    let (int, frac) = s
        .split_once('.')
        .map_or((s.as_str(), None), |(i, f)| (i, Some(f)));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match frac {
        Some(f) => format!("{out}.{f}"),
        None => out,
    }
}

#[test]
fn grouped_formats_like_the_docs() {
    assert_eq!(grouped(116323.62759, 1), "116,323.6");
    assert_eq!(grouped(21297549.84, 1), "21,297,549.8");
    assert_eq!(grouped(10501.0, 0), "10,501");
    assert_eq!(grouped(0.0, 0), "0");
}

/// The README row whose first cell starts with `row`, in the table whose header starts
/// with `header`: the default strategy's cell.
fn readme_cell(readme: &str, header: &str, row: &str, d: &str) -> String {
    readme_default_column(readme, header, d)
        .into_iter()
        .find(|(r, _)| r.starts_with(row))
        .unwrap_or_else(|| panic!("README table {header} has no row {row}"))
        .1
}

/// The verdict writes its deterministic numbers (cold latency on the virtual clock, the
/// efficiency and quality indices) to `bench/results/<strategy>.json`; the README and the
/// results page must quote exactly those numbers for the default strategy.
#[test]
fn docs_quote_the_recorded_gold_results() {
    let d = default_strategy();
    let r: serde_json::Value = serde_json::from_str(&read(&format!("bench/results/{d}.json")))
        .unwrap_or_else(|e| panic!("bench/results/{d}.json: {e}"));
    assert_eq!(r["strategy"], d.as_str());
    assert_eq!(r["passed"], true, "the recorded {d} verdict did not pass");
    assert!(r["latency_clock"].as_str().unwrap().starts_with("virtual"));
    let num = |k: &str| r[k].as_f64().unwrap_or_else(|| panic!("results lack {k}"));
    let p50 = format!("{} ms", grouped(num("cold_p50_ms"), 0));
    let p95 = format!("{} ms", grouped(num("cold_p95_ms"), 0));
    let e2 = grouped(num("efficiency_index_vs_v2"), 1);
    let e1 = grouped(num("efficiency_index_vs_v1"), 1);
    let q2 = grouped(num("quality_index_vs_v2"), 1);
    let q1 = grouped(num("quality_index_vs_v1"), 1);
    let facts = grouped(num("output_facts"), 0);

    let readme = read("README.md");
    let table = "| Metric | `map_reduce_v1`";
    let lat = readme_cell(&readme, table, "**Cold p50 Latency**", &d);
    assert!(
        lat.starts_with(&format!("**{p50}**")) || lat.starts_with(&p50),
        "README cold p50 for {d} is {lat}, results say {p50}"
    );
    assert!(
        lat.contains(&format!("p95: {p95}")),
        "README cold p95 for {d} is {lat}, results say {p95}"
    );
    let e = readme_cell(&readme, table, "**Efficiency Index", &d);
    assert!(
        e.contains(&format!("{e2}** *(vs v2)*")) || e.contains(&format!("{e2} *(vs v2)*")),
        "README E vs v2 for {d} is {e}, results say {e2}"
    );
    assert!(
        e.contains(&format!("{e1}** *(vs v1)*")) || e.contains(&format!("{e1} *(vs v1)*")),
        "README E vs v1 for {d} is {e}, results say {e1}"
    );
    let q = readme_cell(&readme, table, "**Quality Index", &d);
    assert!(
        q.contains(&q1) && q.contains(&q2),
        "README Q for {d} is {q}, results say {q1} / {q2}"
    );
    for claim in [
        format!("`E = {e2}×` over `grounded_v2` / `{e1}×` over `map_reduce_v1`"),
        format!("`Q = {q1}×` over `map_reduce_v1`"),
        format!("out of {facts} emitted"),
    ] {
        assert!(readme.contains(&claim), "README lacks \"{claim}\"");
    }

    let doc = read("docs/benchmark-results.md");
    let row = doc
        .lines()
        .find(|l| l.starts_with("| **Cold p50 / p95 latency** | 36,462 ms"))
        .expect("gold latency row");
    assert!(
        row.contains(&format!("**{p50}** / **{p95}**")),
        "results page latency row: {row}"
    );
    let row = doc
        .lines()
        .find(|l| l.starts_with("| **Efficiency index $E"))
        .expect("gold efficiency row");
    assert!(
        row.contains(&format!(
            "**{e2}** *(vs v2)* / **{e1}** *(vs v1)* | **{e2}×** | **{e1}×** |"
        )),
        "results page E row: {row}"
    );
    for claim in [
        format!("**Efficiency Index E = {e2}× vs `grounded_v2`**"),
        format!("/ **{e1}× vs `map_reduce_v1`**"),
        format!("**Efficiency Index `E = {e2}×` vs v2 / `{e1}×` vs v1**"),
    ] {
        assert!(
            doc.contains(&claim),
            "docs/benchmark-results.md lacks \"{claim}\""
        );
    }
}
