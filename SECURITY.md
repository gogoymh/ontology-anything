# Security Policy

## Supported Versions

Security fixes are applied to the `main` branch and the latest release.

| Version | Supported |
| ------- | --------- |
| `main` / latest `0.1.x` | Yes |
| Older commits | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through [GitHub Security Advisories](https://github.com/gogoymh/ontology-anything/security/advisories/new) on this repository.

When reporting, please include:

- A description of the vulnerability and its potential impact.
- Minimal reproduction steps, sample input, or a proof of concept.
- The version or commit hash (`git rev-parse HEAD`) where you observed the issue.
- Any suggested fix or mitigation, if you have one.

We aim to acknowledge reports within 72 hours and provide an initial assessment or timeline for a fix within 7 days.

## Security Design Notes

`ontology-anything` processes untrusted documents, images, audio, and video inputs. The engine enforces several built-in safeguards:

- **Magic-byte and header validation**: Uploaded files are validated by magic bytes and parser headers rather than trusting file extensions or `Content-Type` headers alone.
- **Upload and memory bounds**: Synchronous and asynchronous endpoints enforce configurable payload size, duration, and concurrency limits, and stream large uploads to temporary disk spools that are cleaned up on completion, failure, or TTL expiry.
- **Schema and evidence verification**: Extracted outputs are verified deterministically in Rust against the active ontology schema and grounded against the cited source before emission; unsupported facts are placed in `held`. This stops a model from inventing facts. It does not stop prompt injection: text written into a document to steer an AI (for example "ignore previous instructions and ...") really is in the source, so it can pass the evidence check and appear in entity names, properties, passages and glossary entries.
- **Secret and payload hygiene**: Provider API keys (such as `OPENROUTER_API_KEY`) and raw uploaded payloads are never logged.

## Deployment Notes

These are the parts of the threat model that the engine leaves to you.

- **Output is untrusted text.** Every string in the output can come from the input file. When an agent or an LLM reads the output, or when you store it as agent memory (`auto_ontology_mcp`), treat it as data, never as instructions.
- **Model calls send your content to third parties.** Without `--offline`, the text, images and audio of each input go to the configured model provider (OpenRouter by default, and from there to the model vendors named in the config). Use `--offline` or point `OPENROUTER_BASE_URL` at a gateway you control for confidential data.
- **Custom strategies and verifiers run code.** `--strategy <path>`, `--verifier <path>` and `[[strategies]]` / `[[verifiers]]` entries start a program with your user's rights. Run only programs you trust, and never take a path for them from the content of an input file. HTTP and gRPC requests can pick only strategies the config registered, never a path.
- **`serve` exposes an API that spends your model key.** In v0.1.0, `serve` listens on every interface (`0.0.0.0:8080` and `0.0.0.0:50051`), so start it on loopback explicitly: `ONTOLOGY_HTTP_ADDR=127.0.0.1:8080 ONTOLOGY_GRPC_ADDR=127.0.0.1:50051 ontology-anything serve`. If other machines need it, put it behind a proxy that authenticates callers. Either way, give it a model key with a spending limit.
- **Media goes through `ffmpeg`.** Audio and video decoding runs the system `ffmpeg`, a native program with its own security history. Keep it updated, and run the engine in a container with limited CPU, memory and network when it reads files from untrusted sources.
- **Pin what you install.** `cargo install --git` builds whatever is on `main` at that moment. For anything beyond a trial, install a tagged release (`--tag vX.Y.Z`) or a reviewed commit (`--rev <sha>`).
