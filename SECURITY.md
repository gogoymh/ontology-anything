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
- **Prompt-injection isolation and schema verification**: Extracted outputs are verified deterministically in Rust against the active ontology schema and grounded against the cited source before emission; unsupported facts are placed in `held`.
- **Secret and payload hygiene**: Provider API keys (such as `OPENROUTER_API_KEY`) and raw uploaded payloads are never logged.
