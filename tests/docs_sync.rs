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
    if d == "grounded_v5" {
        assert!(readme.contains("**Pass 2: glean and critique.**"));
        assert!(readme.contains("`closure_v5`"));
    }
}

#[test]
fn skill_names_the_default_strategy() {
    let d = default_strategy();
    let skill = read("skills/ontology-anything/SKILL.md");
    assert!(skill.contains(&format!("The default strategy is `{d}`")));
    assert!(skill.contains(&format!("`{d}` by default")));
    if d == "grounded_v5" {
        assert!(skill.contains("Pass 2"));
        assert!(skill.contains("low_agreement"));
    }
}

#[test]
fn how_it_works_figure_shows_the_default_strategy() {
    let d = default_strategy();
    let html = read("docs/how-it-works.html");
    assert!(html.contains(&format!("<h1>{d} <span>")));
    assert!(html.contains(&format!("(default strategy: {d})")));
    if d == "grounded_v5" {
        for stage in [
            "Pass 1 · extract",
            "Pass 2 · glean &amp; critic",
            "closure_v5",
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
