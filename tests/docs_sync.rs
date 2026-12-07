//! Keeps the README, the agent skill and the How It Works figure in step with the
//! strategy the code actually runs by default.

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
