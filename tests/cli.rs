//! End-to-end tests of the `ontology-anything` binary. No network, no API key.

use serde_json::Value;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ontology-anything"));
    c.current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("RUST_LOG");
    c
}

fn run(args: &[&str]) -> Output {
    bin().args(args).output().expect("binary runs")
}

fn json(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn name_of<'a>(doc: &'a Value, id: &str) -> &'a str {
    doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .and_then(|e| e["properties"]["name"].as_str())
        .unwrap()
}

#[test]
fn help_lists_every_subcommand() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for cmd in ["extract", "serve", "doctor", "skill"] {
        assert!(help.contains(cmd), "missing {cmd} in help:\n{help}");
    }
}

#[test]
fn offline_extract_parses_a_table_with_zero_model_calls() {
    let doc = json(&run(&[
        "extract",
        "examples/team.csv",
        "--offline",
        "--schema",
        "examples/team.schema.yaml",
        "-m",
        "strict",
    ]));
    assert_eq!(doc["meta"]["ai_calls"], 0);
    assert_eq!(doc["meta"]["provider"], "offline");
    assert_eq!(doc["entities"].as_array().unwrap().len(), 11);

    let rels: Vec<(String, String, String)> = doc["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                name_of(&doc, r["source_id"].as_str().unwrap()).to_string(),
                r["type"].as_str().unwrap().to_string(),
                name_of(&doc, r["target_id"].as_str().unwrap()).to_string(),
            )
        })
        .collect();
    assert!(rels.contains(&("Alex Chen".into(), "LEADS".into(), "Ontology Engine".into())));
    assert!(rels.contains(&(
        "Hana Kim".into(),
        "WORKS_AT".into(),
        "Developer Experience".into()
    )));

    // Every fact points back at the exact cell it came from.
    let text = std::fs::read_to_string("examples/team.csv").unwrap();
    for e in doc["entities"].as_array().unwrap() {
        let p = &e["provenance"][0];
        let (s, t) = (
            p["char_start"].as_u64().unwrap() as usize,
            p["char_end"].as_u64().unwrap() as usize,
        );
        let cell: String = text.chars().skip(s).take(t - s).collect();
        assert_eq!(cell, e["properties"]["name"].as_str().unwrap());
    }
}

#[test]
fn reads_stdin_and_writes_other_formats() {
    let mut child = bin()
        .args([
            "extract",
            "-",
            "--content-type",
            "text/csv",
            "--offline",
            "--schema",
            "examples/team.schema.yaml",
            "-f",
            "auto_ontology_mcp",
            "--title",
            "Team",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&std::fs::read("examples/team.csv").unwrap())
        .unwrap();
    let doc = json(&child.wait_with_output().unwrap());
    assert_eq!(doc["source"]["title"], "Team");
    assert!(!doc["records"].as_array().unwrap().is_empty());
}

#[test]
fn writes_to_a_file_with_output_flag() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.json");
    let out = run(&[
        "extract",
        "examples/team.csv",
        "--offline",
        "--schema",
        "examples/team.schema.yaml",
        "-f",
        "json_ld",
        "-o",
        path.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.is_empty());
    let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(doc["@graph"].as_array().unwrap().len() >= 11);
}

/// The team table under a title and a paragraph, as Markdown and as HTML.
fn titled_team_docs() -> [(&'static str, String); 2] {
    let csv = std::fs::read_to_string("examples/team.csv").unwrap();
    let rows: Vec<Vec<&str>> = csv.lines().map(|l| l.split(',').collect()).collect();
    let mut md = String::from("# Team\n\nThe people behind the engine, one row per person.\n\n");
    for (i, r) in rows.iter().enumerate() {
        md.push_str(&format!("| {} |\n", r.join(" | ")));
        if i == 0 {
            md.push_str(&format!("|{}\n", "---|".repeat(r.len())));
        }
    }
    let mut html = String::from(
        "<html><body><h1>Team</h1><p>The people behind the engine, one row per person.</p><table>",
    );
    for (i, r) in rows.iter().enumerate() {
        let tag = if i == 0 { "th" } else { "td" };
        html.push_str("<tr>");
        for c in r {
            html.push_str(&format!("<{tag}>{c}</{tag}>"));
        }
        html.push_str("</tr>");
    }
    html.push_str("</table></body></html>");
    [("team.md", md), ("team.html", html)]
}

#[test]
fn offline_skips_prose_beside_a_table_and_keeps_the_table() {
    let dir = tempfile::tempdir().unwrap();
    for (name, body) in titled_team_docs() {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        for strategy in ["grounded_v4", "grounded_v3", "grounded_v2"] {
            let out = bin()
                .env("NO_COLOR", "1")
                .args([
                    "extract",
                    path.to_str().unwrap(),
                    "--offline",
                    "--schema",
                    "examples/team.schema.yaml",
                    "-m",
                    "strict",
                    "--strategy",
                    strategy,
                ])
                .output()
                .unwrap();
            let doc = json(&out);
            assert_eq!(doc["meta"]["ai_calls"], 0, "{name} {strategy}");
            assert_eq!(
                doc["entities"].as_array().unwrap().len(),
                11,
                "{name} {strategy}"
            );
            assert!(
                !doc["relations"].as_array().unwrap().is_empty(),
                "{name} {strategy}"
            );
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains("skipped prose"),
                "{name} {strategy}: {stderr}"
            );
        }
    }
}

#[test]
fn offline_prose_fails_with_a_clear_message() {
    let out = run(&[
        "extract",
        "datasets/sample/files/architecture_meeting.txt",
        "--offline",
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("offline mode"));
}

#[test]
fn missing_file_and_bad_schema_fail() {
    let out = run(&["extract", "no/such/file.txt"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read no/such/file.txt"));

    let out = run(&[
        "extract",
        "examples/team.csv",
        "--schema",
        "examples/team.csv",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid schema"));
}

#[test]
fn skill_install_writes_skill_md() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&["skill", "install", "--dir", dir.path().to_str().unwrap()]);
    assert!(out.status.success());
    let skill = std::fs::read_to_string(dir.path().join("ontology-anything/SKILL.md")).unwrap();
    assert_eq!(
        skill,
        std::fs::read_to_string("skills/ontology-anything/SKILL.md").unwrap()
    );
    assert!(skill.contains("name: ontology-anything"));
}

#[test]
fn skill_install_defaults_to_agents_standard_and_detected_agents() {
    let expected = std::fs::read_to_string("skills/ontology-anything/SKILL.md").unwrap();

    // Fresh HOME: only the cross-agent ~/.agents/skills folder is written.
    let home = tempfile::tempdir().unwrap();
    let out = bin()
        .args(["skill", "install"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(
            home.path()
                .join(".agents/skills/ontology-anything/SKILL.md")
        )
        .unwrap(),
        expected
    );
    assert!(!home
        .path()
        .join(".claude/skills/ontology-anything/SKILL.md")
        .exists());

    // When specific agent config dirs exist, install into them as well.
    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::create_dir_all(home.path().join(".cursor")).unwrap();
    let out = bin()
        .args(["skill", "install"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for rel in [
        ".agents/skills/ontology-anything/SKILL.md",
        ".codex/skills/ontology-anything/SKILL.md",
        ".cursor/skills/ontology-anything/SKILL.md",
    ] {
        assert_eq!(
            std::fs::read_to_string(home.path().join(rel)).unwrap(),
            expected,
            "{rel}"
        );
    }
    assert!(!home
        .path()
        .join(".claude/skills/ontology-anything/SKILL.md")
        .exists());
}

#[test]
fn skill_install_supports_each_agent_and_all() {
    let expected = std::fs::read_to_string("skills/ontology-anything/SKILL.md").unwrap();
    let cases = [
        ("agents", ".agents/skills/ontology-anything/SKILL.md"),
        ("claude", ".claude/skills/ontology-anything/SKILL.md"),
        ("codex", ".codex/skills/ontology-anything/SKILL.md"),
        ("cursor", ".cursor/skills/ontology-anything/SKILL.md"),
        ("gemini", ".gemini/skills/ontology-anything/SKILL.md"),
        (
            "opencode",
            ".config/opencode/skills/ontology-anything/SKILL.md",
        ),
        ("copilot", ".copilot/skills/ontology-anything/SKILL.md"),
        (
            "windsurf",
            ".codeium/windsurf/skills/ontology-anything/SKILL.md",
        ),
    ];
    for (agent, rel) in cases {
        let home = tempfile::tempdir().unwrap();
        let out = bin()
            .args(["skill", "install", "--agent", agent])
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{agent}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(home.path().join(rel)).unwrap(),
            expected,
            "{agent}"
        );
    }

    let home = tempfile::tempdir().unwrap();
    let out = bin()
        .args(["skill", "install", "--agent", "all"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for (_, rel) in cases {
        assert!(
            home.path().join(rel).exists(),
            "missing {rel} for --agent all"
        );
    }
}

#[test]
fn skill_install_supports_project_scope() {
    let expected = std::fs::read_to_string("skills/ontology-anything/SKILL.md").unwrap();
    let project = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();

    // Default --project writes .agents/skills
    let out = bin()
        .current_dir(project.path())
        .args(["skill", "install", "--project"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(
            project
                .path()
                .join(".agents/skills/ontology-anything/SKILL.md")
        )
        .unwrap(),
        expected
    );

    // Agent-specific --project writes that agent's project folder (e.g. .github/skills for copilot)
    let out = bin()
        .current_dir(project.path())
        .args(["skill", "install", "--project", "--agent", "copilot"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(
            project
                .path()
                .join(".github/skills/ontology-anything/SKILL.md")
        )
        .unwrap(),
        expected
    );
}

#[test]
fn doctor_reports_checks_as_json() {
    let home = tempfile::tempdir().unwrap();
    let out = bin()
        .args(["doctor", "--json"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    // No API key is a warning, not a failure.
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let checks: Value = serde_json::from_slice(&out.stdout).unwrap();
    let names: Vec<&str> = checks
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["config", "api_key", "ffmpeg", "agent_skill"]);
    assert_eq!(checks[1]["ok"], false);
    assert_eq!(checks[3]["ok"], false);
}

#[test]
fn doctor_detects_skills_for_any_agent_or_project() {
    // Personal install for a non-Claude agent (codex) is detected.
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let install = bin()
        .current_dir(project.path())
        .args(["skill", "install", "--agent", "codex"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(install.status.success());

    let out = bin()
        .current_dir(project.path())
        .args(["doctor", "--json"])
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let checks: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(checks[3]["name"], "agent_skill");
    assert_eq!(checks[3]["ok"], true);
    assert!(checks[3]["detail"].as_str().unwrap().contains(".codex"));

    // Project-scoped install (e.g. .github/skills for copilot) is also detected.
    let fresh_home = tempfile::tempdir().unwrap();
    let install = bin()
        .current_dir(project.path())
        .args(["skill", "install", "--project", "--agent", "copilot"])
        .env("HOME", fresh_home.path())
        .env("USERPROFILE", fresh_home.path())
        .output()
        .unwrap();
    assert!(install.status.success());

    let out = bin()
        .current_dir(project.path())
        .args(["doctor", "--json"])
        .env("HOME", fresh_home.path())
        .env("USERPROFILE", fresh_home.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let checks: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(checks[3]["name"], "agent_skill");
    assert_eq!(checks[3]["ok"], true);
    assert!(checks[3]["detail"].as_str().unwrap().contains(".github"));
}

#[test]
fn plugin_manifests_are_valid() {
    for f in [
        ".claude-plugin/plugin.json",
        ".claude-plugin/marketplace.json",
    ] {
        let v: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
        assert_eq!(v["name"], "ontology-anything", "{f}");
    }
}

#[path = "../crates/oa-convert/tests/fixtures/mod.rs"]
mod fixtures;

/// Serves one HTTP response on a local port and returns the base URL.
fn serve_once(content_type: &'static str, body: Vec<u8>) -> String {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body);
        }
    });
    format!("http://{addr}")
}

fn bin_no_proxy() -> Command {
    let mut c = bin();
    for k in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        c.env_remove(k);
    }
    c
}

#[test]
fn extracts_from_a_url() {
    let base = serve_once(
        "text/csv; charset=utf-8",
        std::fs::read("examples/team.csv").unwrap(),
    );
    let out = bin_no_proxy()
        .args([
            "extract",
            &format!("{base}/data/team"),
            "--offline",
            "--schema",
            "examples/team.schema.yaml",
            "-m",
            "strict",
        ])
        .output()
        .unwrap();
    let doc = json(&out);
    assert_eq!(doc["entities"].as_array().unwrap().len(), 11);
}

#[cfg(feature = "documents")]
#[test]
fn url_format_comes_from_magic_bytes_when_the_server_is_vague() {
    let csv = std::fs::read_to_string("examples/team.csv").unwrap();
    let rows: Vec<Vec<&str>> = csv.lines().map(|l| l.split(',').collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let base = serve_once(
        "application/octet-stream",
        fixtures::xlsx(&[("Team", &rows)]),
    );
    let out = bin_no_proxy()
        .args([
            "extract",
            &format!("{base}/download?id=7"),
            "--offline",
            "--schema",
            "examples/team.schema.yaml",
            "-m",
            "strict",
        ])
        .output()
        .unwrap();
    let doc = json(&out);
    assert_eq!(doc["entities"][0]["provenance"][0]["sheet"], "Team");
}

#[cfg(feature = "documents")]
#[test]
fn extracts_every_supported_file_in_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::copy("examples/team.csv", root.join("a_team.csv")).unwrap();
    let csv = std::fs::read_to_string("examples/team.csv").unwrap();
    let rows: Vec<Vec<&str>> = csv.lines().map(|l| l.split(',').collect()).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    std::fs::write(
        root.join("sub/b_team.xlsx"),
        fixtures::xlsx(&[("People", &rows)]),
    )
    .unwrap();
    std::fs::write(root.join(".hidden.csv"), "person\nGhost\n").unwrap();
    std::fs::write(root.join("c_blob.bin"), [0u8, 1, 2]).unwrap();
    std::fs::write(root.join("d_prose.txt"), "Plain prose needs a model.").unwrap();

    let out = run(&[
        "extract",
        root.to_str().unwrap(),
        "--offline",
        "--schema",
        "examples/team.schema.yaml",
        "-m",
        "strict",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let files: Vec<&str> = lines.iter().map(|l| l["file"].as_str().unwrap()).collect();
    assert_eq!(files, vec!["a_team.csv", "d_prose.txt", "sub/b_team.xlsx"]);
    assert_eq!(
        lines[0]["ontology"]["entities"].as_array().unwrap().len(),
        11
    );
    assert!(lines[1]["error"].as_str().unwrap().contains("offline mode"));
    assert_eq!(
        lines[2]["ontology"]["entities"][0]["provenance"][0]["sheet"],
        "People"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("c_blob.bin") && stderr.contains("unsupported"),
        "{stderr}"
    );
    assert!(!stderr.contains(".hidden"), "{stderr}");
}

#[test]
fn empty_or_unsupported_folder_fails() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("x.bin"), [0u8]).unwrap();
    let out = run(&["extract", dir.path().to_str().unwrap(), "--offline"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("could not extract any file in"));
}

#[test]
fn new_extensions_map_to_mime_types() {
    use ontology_engine::cli::content_type_for;
    use std::path::Path;
    let ooxml = "application/vnd.openxmlformats-officedocument";
    for (file, mime) in [
        ("a.pdf", "application/pdf".to_string()),
        ("a.docx", format!("{ooxml}.wordprocessingml.document")),
        ("a.PPTX", format!("{ooxml}.presentationml.presentation")),
        ("a.xlsx", format!("{ooxml}.spreadsheetml.sheet")),
        ("a.epub", "application/epub+zip".to_string()),
        ("a.eml", "message/rfc822".to_string()),
        ("a.hwp", "application/x-hwp".to_string()),
        ("a.HWPX", "application/hwp+zip".to_string()),
        ("a.gif", "image/gif".to_string()),
        ("a.bmp", "image/bmp".to_string()),
        ("a.tiff", "image/tiff".to_string()),
        ("a.tif", "image/tiff".to_string()),
    ] {
        assert_eq!(
            content_type_for(Path::new(file)),
            Some(mime.as_str()),
            "{file}"
        );
    }
}
