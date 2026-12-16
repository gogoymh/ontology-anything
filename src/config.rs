use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::error::{EngineError, Result};

/// True when the path ends in `.yaml` or `.yml`, in any letter case.
pub fn is_yaml_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub server: ServerConfig,
    pub limits: LimitsConfig,
    pub cache: CacheConfig,
    pub preprocessing: PreprocessingConfig,
    pub provider: ProviderConfig,
    pub pipeline: PipelineConfig,
    /// Your own algorithms, run as external commands (`[[strategies]]`).
    pub strategies: Vec<crate::pipeline::plugin::PluginStrategyConfig>,
    /// Your own evidence verifiers, run as external commands (`[[verifiers]]`).
    pub verifiers: Vec<crate::pipeline::plugin::PluginStrategyConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PipelineConfig {
    /// Strategy used when a request names none. Built-in or from `[[strategies]]`.
    pub default_strategy: Option<String>,
}

impl EngineConfig {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| EngineError::Config(format!("failed to read config file: {e}")))?;
        let yaml = is_yaml_path(path.as_ref());
        tracing::debug!(path = %path.as_ref().display(), format = if yaml { "yaml" } else { "toml" }, "config file read");
        let mut cfg: Self = if yaml {
            serde_yaml::from_str(&content)
                .map_err(|e| EngineError::Config(format!("invalid YAML config: {e}")))?
        } else {
            toml::from_str(&content)
                .map_err(|e| EngineError::Config(format!("invalid TOML config: {e}")))?
        };
        // `api_token = ""` means no token, the same as leaving it out.
        cfg.server.api_token = cfg.server.api_token.take().and_then(|t| ApiToken::new(t.0));
        // Plugin commands resolve against the config file's folder, not the caller's.
        let base = path
            .as_ref()
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let base = std::fs::canonicalize(&base).unwrap_or(base);
        for s in &mut cfg.strategies {
            s.resolve_paths(&base);
        }
        for s in &mut cfg.verifiers {
            s.resolve_paths(&base);
        }
        Ok(cfg)
    }

    pub fn from_env_or_file() -> Result<Self> {
        let mut cfg = if let Ok(path) = std::env::var("ONTOLOGY_CONFIG") {
            Self::from_file(path)?
        } else {
            Self::default()
        };

        if let Ok(v) = std::env::var("ONTOLOGY_DEFAULT_STRATEGY") {
            if !v.trim().is_empty() {
                cfg.pipeline.default_strategy = Some(v.trim().to_string());
            }
        }
        if let Ok(v) = std::env::var("ONTOLOGY_HTTP_ADDR") {
            cfg.server.http_addr = v;
        }
        if let Ok(v) = std::env::var("ONTOLOGY_GRPC_ADDR") {
            cfg.server.grpc_addr = v;
        }
        if let Ok(v) = std::env::var("ONTOLOGY_API_TOKEN") {
            cfg.server.api_token = ApiToken::new(v);
        }
        if let Ok(v) = std::env::var("OPENROUTER_BASE_URL") {
            cfg.provider.openrouter.base_url = v;
        }
        if let Ok(v) = std::env::var("OPENROUTER_TEXT_MODEL") {
            cfg.provider.openrouter.text_model = v;
        }
        if let Ok(v) = std::env::var("OPENROUTER_VISION_MODEL") {
            cfg.provider.openrouter.vision_model = v;
        }
        if let Ok(v) = std::env::var("OPENROUTER_AUDIO_MODEL") {
            cfg.provider.openrouter.audio_model = v;
        }
        if let Ok(v) = std::env::var("OPENROUTER_DECISION_MODEL") {
            if v.trim().is_empty()
                || v.eq_ignore_ascii_case("off")
                || v.eq_ignore_ascii_case("none")
            {
                cfg.provider.openrouter.decisions_enabled = false;
            } else {
                cfg.provider.openrouter.decision_model = v;
            }
        }
        if let Ok(v) = std::env::var("OPENROUTER_MAX_OUTPUT_TOKENS") {
            match v.trim().parse::<u32>() {
                Ok(n) if n >= 256 => cfg.provider.openrouter.max_output_tokens = n,
                _ => {
                    tracing::warn!(value = %v, "OPENROUTER_MAX_OUTPUT_TOKENS is not a number >= 256; ignored")
                }
            }
        }
        tracing::debug!(
            text_model = %cfg.provider.openrouter.text_model,
            decision_model = %cfg.provider.openrouter.decision_model,
            decisions_enabled = cfg.provider.openrouter.decisions_enabled,
            "provider models resolved"
        );

        Ok(cfg)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Defaults to loopback. Set `0.0.0.0:8080` (or `ONTOLOGY_HTTP_ADDR`) to accept other
    /// machines, and set `api_token` when you do.
    pub http_addr: String,
    pub grpc_addr: String,
    /// When set, every `/v1/...` and `/metrics` HTTP request and every gRPC call must send
    /// `Authorization: Bearer <token>`. `/healthz` and `/readyz` stay open for probes.
    /// Prefer `ONTOLOGY_API_TOKEN` to writing the token into a config file.
    #[serde(default, skip_serializing)]
    pub api_token: Option<ApiToken>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            http_addr: "127.0.0.1:8080".to_string(),
            grpc_addr: "127.0.0.1:50051".to_string(),
            api_token: None,
        }
    }
}

/// A shared API secret. `Debug` prints `ApiToken(***)` so the value never reaches a log.
#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct ApiToken(String);

impl ApiToken {
    /// `None` for an empty or all-space value, so `ONTOLOGY_API_TOKEN=` turns the check off
    /// rather than requiring an empty token. Surrounding whitespace is dropped, as it is from
    /// the token a client sends, so a secret read from a file with a trailing newline matches.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let v = value.into();
        let v = v.trim();
        if v.is_empty() {
            None
        } else {
            Some(Self(v.to_string()))
        }
    }

    /// Compares in constant time (BLAKE3 digests compare in constant time), so the time a
    /// wrong guess takes says nothing about how much of it was right.
    pub fn matches(&self, given: &str) -> bool {
        blake3::hash(self.0.as_bytes()) == blake3::hash(given.as_bytes())
    }

    /// Checks an `Authorization` header value of the form `Bearer <token>`.
    pub fn matches_bearer(&self, header_value: Option<&str>) -> bool {
        header_value
            .and_then(|v| {
                let (scheme, token) = v.trim().split_once(' ')?;
                scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
            })
            .is_some_and(|t| self.matches(t))
    }
}

impl std::fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiToken(***)")
    }
}

/// True when `addr` only accepts connections from this machine.
pub fn is_loopback_addr(addr: &std::net::SocketAddr) -> bool {
    addr.ip().is_loopback()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    pub sync_max_bytes: usize,
    pub async_max_bytes: usize,
    pub sync_max_media_secs: u64,
    pub max_concurrent_requests: usize,
    pub max_concurrent_ai_calls: usize,
    pub max_concurrent_jobs: usize,
    pub max_queued_jobs: usize,
    pub job_ttl_secs: u64,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            sync_max_bytes: 20 * 1024 * 1024,
            async_max_bytes: 512 * 1024 * 1024,
            sync_max_media_secs: 60,
            max_concurrent_requests: 16,
            max_concurrent_ai_calls: 8,
            max_concurrent_jobs: 8,
            max_queued_jobs: 64,
            job_ttl_secs: 3600,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheConfig {
    pub max_entries: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self { max_entries: 1024 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PreprocessingConfig {
    pub text_chunk_chars: usize,
    pub text_overlap_ratio: f32,
    pub image_max_dimension: u32,
    pub audio_window_secs: u64,
    pub audio_overlap_secs: u64,
    pub video_keyframe_interval_secs: u64,
}

impl Default for PreprocessingConfig {
    fn default() -> Self {
        Self {
            text_chunk_chars: 3000,
            text_overlap_ratio: 0.12,
            image_max_dimension: 1280,
            audio_window_secs: 30,
            audio_overlap_secs: 3,
            video_keyframe_interval_secs: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub default_provider: String,
    pub openrouter: OpenRouterConfig,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            default_provider: "openrouter".to_string(),
            openrouter: OpenRouterConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRouterConfig {
    pub base_url: String,
    pub api_key: Option<String>,
    pub api_key_env: String,
    pub text_model: String,
    pub vision_model: String,
    pub audio_model: String,
    pub fallback_models: Vec<String>,
    /// System One model for the Decisions API (`/api/alpha/decisions`).
    pub decision_model: String,
    /// Set to `false` when the account or gateway has no Decisions API; extraction then
    /// runs LLM-only instead of failing.
    pub decisions_enabled: bool,
    pub timeout_secs: u64,
    pub max_retries: usize,
    pub base_backoff_ms: u64,
    /// Output token limit of schema-driven extraction calls. A chunk whose reply still
    /// hits it is split in half and extracted again.
    pub max_output_tokens: u32,
}

impl Default for OpenRouterConfig {
    fn default() -> Self {
        Self {
            base_url: "https://openrouter.ai/api/v1".to_string(),
            api_key: None,
            api_key_env: "OPENROUTER_API_KEY".to_string(),
            text_model: "google/gemini-3-flash-preview".to_string(),
            vision_model: "google/gemini-3-flash-preview".to_string(),
            audio_model: "google/gemini-3-flash-preview".to_string(),
            fallback_models: vec![
                "openai/gpt-4o-mini".to_string(),
                "google/gemini-2.5-flash-lite".to_string(),
            ],
            decision_model: "typesafe/jev-1.14".to_string(),
            decisions_enabled: true,
            timeout_secs: 60,
            max_retries: 3,
            base_backoff_ms: 200,
            max_output_tokens: crate::provider::DEFAULT_MAX_OUTPUT_TOKENS,
        }
    }
}

impl OpenRouterConfig {
    pub fn resolve_api_key(&self) -> Option<String> {
        if let Some(ref k) = self.api_key {
            if !k.trim().is_empty() {
                return Some(k.clone());
            }
        }
        std::env::var(&self.api_key_env)
            .ok()
            .filter(|k| !k.trim().is_empty())
    }
}
