# Postmortem: INC-2026-1201 Ingestion Gateway Latency Spike

## Executive Summary
On 2026-12-01 at 14:12 UTC, incident INC-2026-1201 (severity SEV1) caused elevated p99 latency and intermittent HTTP 503 errors on Ingestion Gateway. The root cause was unbounded retry amplification between Ingestion Gateway and Media Preprocessor when a burst of malformed WebM uploads saturated worker threads. On-call responder Han Jihoon (Incident Commander) and Seo Jiwon (Storage SRE) mitigated the incident within 38 minutes by enabling strict magic-byte pre-filtering and capping concurrent preprocessing slots.

## Affected Services and Dependency Topology
Ingestion Gateway acts as the public HTTP and gRPC entry point for all multimodal extraction traffic. Ingestion Gateway depends on Media Preprocessor for image downscaling, audio segmentation, and video keyframe extraction. Media Preprocessor depends on Spool Storage for temporary disk-backed streaming buffers, while Ingestion Gateway also depends on Cache Layer (BLAKE3 content-addressed LRU) to short-circuit repeated requests. During INC-2026-1201, Cache Layer remained healthy with a 74% hit ratio on text workloads, which prevented a complete platform-wide outage.

## Detailed Timeline (UTC)
- 14:08: A batch client began uploading 420 corrupted video files claiming `video/mp4` with truncated headers.
- 14:12: Ingestion Gateway p99 latency crossed 4,500ms; automated paging alerted Han Jihoon as Incident Commander.
- 14:16: Media Preprocessor CPU utilization hit 99% because ffmpeg processes were spawned concurrently without a bounded semaphore on malformed streams.
- 14:21: Seo Jiwon joined the bridge and inspected Spool Storage disk IOPS, confirming temporary files were accumulating faster than cleanup workers drained them.
- 14:27: Han Jihoon deployed emergency rate limiting on Ingestion Gateway and enabled fail-fast magic-byte validation prior to queueing jobs.
- 14:35: Seo Jiwon triggered the orphan spool reaper on Spool Storage, recovering 18 GB of temporary disk space in 90 seconds.
- 14:42: Media Preprocessor CPU dropped below 35%, and Ingestion Gateway error rate returned to 0.02%.
- 14:50: INC-2026-1201 officially resolved after 10 minutes of stable p99 latency (< 180ms).

## Root Cause Analysis
1. **Missing Early Header Validation**: Prior to the fix, malformed containers passed initial MIME checks and triggered full ffmpeg decoding in Media Preprocessor.
2. **Unbounded Concurrency in Blocking Pool**: Spawning CPU-bound media decoders without backpressure starved Tokio runtime threads serving `/healthz` and `/readyz`.
3. **Retry Storm from Upstream Clients**: Clients retried 503 responses immediately without jittered exponential backoff, tripling request volume to Ingestion Gateway.

## Cross-Chunk Entity Consistency Notes
Throughout this postmortem, Han Jihoon (also referenced as J. Han) coordinated directly with Seo Jiwon (also referenced as Jiwon Seo) across Ingestion Gateway, Media Preprocessor, Cache Layer, and Spool Storage. In addition, secondary incident INC-2026-1202 (severity SEV2) was logged for delayed Prometheus metrics scraping on Metrics Collector, which depends on Ingestion Gateway. INC-2026-1202 was mitigated by Han Jihoon after Ingestion Gateway recovered.

## Follow-up Engineering Improvements
First, Media Preprocessor now enforces strict magic-byte and container header checks before spawning any external decoder, returning HTTP 400 with zero AI provider invocations. Second, Ingestion Gateway applies semaphore-based concurrency backpressure and returns HTTP 429 immediately when saturated, protecting tail latency for in-flight requests. Third, Spool Storage integrates deterministic cleanup on job completion, failure, cancellation, and TTL expiration so zero temporary files leak across long-running workloads. Fourth, Cache Layer key derivation incorporates BLAKE3 content hashes alongside canonical schema hashes, mode, strategy, provider, and output format so identical multimodal payloads bypass both preprocessing retries and external AI calls.

## Verification and Benchmark Targets
Following remediation, the platform team established automated benchmark gates using a curated multimodal sample dataset covering text, image, audio, and video payloads. Under synthetic load tests, Ingestion Gateway and Media Preprocessor must sustain high throughput on cached requests, maintain sub-millisecond Entity Resolution on graphs with hundreds of entities, and reject invalid or oversized inputs before incurring upstream model costs. Both Han Jihoon and Seo Jiwon signed off on the new SLA targets for Ingestion Gateway, Media Preprocessor, Cache Layer, Spool Storage, and Metrics Collector.

## Appendix: Extended Operational Log Excerpts
Segment A: At 14:14 UTC, Ingestion Gateway logged 1,284 rejected multipart frames while Cache Layer served 3,910 cached responses without calling external providers. Han Jihoon confirmed that strict schema validation caught 100% of malformed payloads once the patch rolled out.
Segment B: At 14:29 UTC, Media Preprocessor processed 64 valid WAV audio clips and 32 PNG architecture diagrams with median preprocessing time under 15ms per item. Seo Jiwon verified that Spool Storage stayed below 12% disk utilization and zero file descriptor leaks occurred.
Segment C: At 14:46 UTC, Metrics Collector resumed normal 15-second scrape intervals from Ingestion Gateway, reporting accurate counters for `ontology_requests_total`, `ontology_cache_hits_total`, `ontology_ai_calls_total`, and `ontology_request_latency_ms_sum`.
