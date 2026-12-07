//! Helpers behind the `ontology-anything` command line: content-type guessing,
//! schema loading, environment checks (`doctor`) and agent skill installation.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::info;

use crate::config::EngineConfig;
use crate::error::{EngineError, Result};
use crate::schema::OntologySchema;

/// The agent skill shipped with the binary, so `skill install` works offline.
pub const SKILL_MD: &str = include_str!("../skills/ontology-anything/SKILL.md");
pub const SKILL_NAME: &str = "ontology-anything";

/// Guesses a MIME type from the file extension. Binary media is still detected by
/// magic bytes later; this mostly tells text, CSV, Markdown, JSON and YAML apart.
pub fn content_type_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "tsv" | "tab" => "text/tab-separated-values",
        "json" => "application/json",
        "jsonl" | "ndjson" => "application/x-ndjson",
        "yaml" | "yml" => "application/yaml",
        "html" | "htm" => "text/html",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => return None,
    })
}

/// Loads an ontology schema from a JSON or YAML file and validates it.
pub fn load_schema(path: &Path) -> Result<OntologySchema> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        EngineError::BadRequest(format!("cannot read schema {}: {e}", path.display()))
    })?;
    let is_yaml = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
    let schema: OntologySchema = if is_yaml {
        serde_yaml::from_str(&raw)
            .map_err(|e| EngineError::InvalidSchema(format!("{}: {e}", path.display())))?
    } else {
        serde_json::from_str(&raw)
            .map_err(|e| EngineError::InvalidSchema(format!("{}: {e}", path.display())))?
    };
    schema.validate()?;
    info!(
        path = %path.display(),
        entity_types = schema.entity_types.len(),
        relation_types = schema.relation_types.len(),
        "schema loaded"
    );
    Ok(schema)
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    /// `false` when a failure only disables part of the engine.
    pub required: bool,
    pub detail: String,
}

/// Checks what the engine needs at run time: config, API key and `ffmpeg`.
pub fn doctor() -> Vec<Check> {
    let mut checks = Vec::with_capacity(4);

    let config = EngineConfig::from_env_or_file();
    let config_detail = match (&config, std::env::var("ONTOLOGY_CONFIG")) {
        (Ok(_), Ok(p)) => format!("loaded {p}"),
        (Ok(_), Err(_)) => "built-in defaults (set ONTOLOGY_CONFIG to use a file)".to_string(),
        (Err(e), _) => e.to_string(),
    };
    checks.push(Check {
        name: "config",
        ok: config.is_ok(),
        required: true,
        detail: config_detail,
    });

    let key_env = config
        .as_ref()
        .map(|c| c.provider.openrouter.api_key_env.clone())
        .unwrap_or_else(|_| "OPENROUTER_API_KEY".to_string());
    let has_key = std::env::var(&key_env).map(|v| !v.trim().is_empty()).unwrap_or(false);
    checks.push(Check {
        name: "api_key",
        ok: has_key,
        required: false,
        detail: if has_key {
            format!("{key_env} is set")
        } else {
            format!("{key_env} is not set; only `extract --offline` (tables) will work")
        },
    });

    let ffmpeg = Command::new("ffmpeg").arg("-version").output();
    let (ff_ok, ff_detail) = match ffmpeg {
        Ok(out) if out.status.success() => {
            let first = String::from_utf8_lossy(&out.stdout);
            let line = first.lines().next().unwrap_or("ffmpeg").to_string();
            (true, line)
        }
        _ => (false, "ffmpeg not found on PATH; video input is disabled".to_string()),
    };
    checks.push(Check {
        name: "ffmpeg",
        ok: ff_ok,
        required: false,
        detail: ff_detail,
    });

    let skill = default_skill_dir().map(|d| d.join(SKILL_NAME).join("SKILL.md"));
    let skill_ok = skill.as_ref().map(|p| p.exists()).unwrap_or(false);
    checks.push(Check {
        name: "agent_skill",
        ok: skill_ok,
        required: false,
        detail: match skill {
            Some(p) if skill_ok => format!("installed at {}", p.display()),
            _ => "not installed; run `ontology-anything skill install`".to_string(),
        },
    });

    for c in &checks {
        info!(check = c.name, ok = c.ok, required = c.required, detail = %c.detail, "doctor check");
    }
    checks
}

/// `~/.claude/skills`, where Claude Code looks for personal skills.
pub fn default_skill_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".claude").join("skills"))
}

/// Writes `<dir>/ontology-anything/SKILL.md` and returns its path.
pub fn install_skill(dir: &Path) -> Result<PathBuf> {
    let target = dir.join(SKILL_NAME);
    std::fs::create_dir_all(&target).map_err(|e| {
        EngineError::Internal(format!("cannot create {}: {e}", target.display()))
    })?;
    let path = target.join("SKILL.md");
    std::fs::write(&path, SKILL_MD)
        .map_err(|e| EngineError::Internal(format!("cannot write {}: {e}", path.display())))?;
    info!(path = %path.display(), "agent skill installed");
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_tabular_types() {
        assert_eq!(content_type_for(Path::new("a.CSV")), Some("text/csv"));
        assert_eq!(content_type_for(Path::new("a.yml")), Some("application/yaml"));
        assert_eq!(content_type_for(Path::new("a")), None);
    }

    #[test]
    fn skill_has_front_matter() {
        assert!(SKILL_MD.starts_with("---\nname: ontology-anything\n"));
    }
}
