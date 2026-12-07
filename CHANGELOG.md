# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- `ontology-anything` command line: `extract` a file to JSON without running a server, `serve` the HTTP and gRPC API, `doctor` to check config, API key and `ffmpeg`, and `skill install` to set up the agent skill.
- `extract --offline` parses CSV, TSV, JSON, JSONL, YAML and Markdown tables with zero model calls and no network.
- Claude Code plugin (`.claude-plugin/`) and agent skill (`skills/ontology-anything/SKILL.md`).
- `examples/` with a table and a YAML schema that run offline.
- CI on Linux, macOS and Windows, benchmark gates, release binaries for five targets, and a Docker image.

### Changed
- The crate is now published as `ontology-anything` (the library is still imported as `ontology_engine`).
- When the header-mapping model call fails, `grounded_v2` keeps the columns Rust could map instead of failing the whole document.

## [0.1.0]

### Added
- Stateless HTTP and gRPC extraction service for text, images, audio and video.
- `grounded_v2` strategy with evidence verification, capped escalation and held facts; `map_reduce_v1` baseline.
- `property_graph`, `json_ld` and `auto_ontology_mcp` output formats.
- BLAKE3 result cache, async jobs with disk spooling, Prometheus metrics.
- Gold benchmark (142 documents) with offline replay of recorded model responses.
