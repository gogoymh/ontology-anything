# Replay cassettes

Recorded OpenRouter responses, one JSON file per request hash (BLAKE3 over model, prompts, schema and media hashes). Replay never falls back to a mock: a missing file fails the run.

Record with `OPENROUTER_API_KEY` set:

```bash
cargo run --release --bin ontology_bench -- --live --budget-usd 5
```

Cassettes hold model output and token counts only. The API key is never written.
