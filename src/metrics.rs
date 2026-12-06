use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct EngineMetrics {
    pub requests_total: AtomicU64,
    pub requests_failed: AtomicU64,
    pub cache_hits: AtomicU64,
    pub cache_misses: AtomicU64,
    pub ai_calls_total: AtomicU64,
    pub ai_calls_failed: AtomicU64,
    pub ai_tokens_prompt: AtomicU64,
    pub ai_tokens_completion: AtomicU64,
    pub jobs_submitted: AtomicU64,
    pub jobs_completed: AtomicU64,
    pub jobs_failed: AtomicU64,
    pub jobs_cancelled: AtomicU64,
    pub total_latency_ms: AtomicU64,
}

impl EngineMetrics {
    pub fn record_request(&self, elapsed_ms: u64, ok: bool) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        self.total_latency_ms
            .fetch_add(elapsed_ms, Ordering::Relaxed);
        if !ok {
            self.requests_failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_cache_hit(&self) {
        self.cache_hits.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_cache_miss(&self) {
        self.cache_misses.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_ai_call(&self, prompt_tokens: u64, completion_tokens: u64, ok: bool) {
        self.ai_calls_total.fetch_add(1, Ordering::Relaxed);
        self.ai_tokens_prompt
            .fetch_add(prompt_tokens, Ordering::Relaxed);
        self.ai_tokens_completion
            .fetch_add(completion_tokens, Ordering::Relaxed);
        if !ok {
            self.ai_calls_failed.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn render_prometheus(&self) -> String {
        let reqs = self.requests_total.load(Ordering::Relaxed);
        let fails = self.requests_failed.load(Ordering::Relaxed);
        let hits = self.cache_hits.load(Ordering::Relaxed);
        let misses = self.cache_misses.load(Ordering::Relaxed);
        let ai_calls = self.ai_calls_total.load(Ordering::Relaxed);
        let ai_fails = self.ai_calls_failed.load(Ordering::Relaxed);
        let tok_in = self.ai_tokens_prompt.load(Ordering::Relaxed);
        let tok_out = self.ai_tokens_completion.load(Ordering::Relaxed);
        let jobs_sub = self.jobs_submitted.load(Ordering::Relaxed);
        let jobs_done = self.jobs_completed.load(Ordering::Relaxed);
        let jobs_fail = self.jobs_failed.load(Ordering::Relaxed);
        let jobs_cancel = self.jobs_cancelled.load(Ordering::Relaxed);
        let lat_ms = self.total_latency_ms.load(Ordering::Relaxed);

        format!(
            "# HELP ontology_requests_total Total extraction requests processed\n\
             # TYPE ontology_requests_total counter\n\
             ontology_requests_total {reqs}\n\
             # HELP ontology_requests_failed_total Total failed extraction requests\n\
             # TYPE ontology_requests_failed_total counter\n\
             ontology_requests_failed_total {fails}\n\
             # HELP ontology_cache_hits_total Total content cache hits\n\
             # TYPE ontology_cache_hits_total counter\n\
             ontology_cache_hits_total {hits}\n\
             # HELP ontology_cache_misses_total Total content cache misses\n\
             # TYPE ontology_cache_misses_total counter\n\
             ontology_cache_misses_total {misses}\n\
             # HELP ontology_ai_calls_total Total AI provider calls\n\
             # TYPE ontology_ai_calls_total counter\n\
             ontology_ai_calls_total {ai_calls}\n\
             # HELP ontology_ai_calls_failed_total Total failed AI provider calls\n\
             # TYPE ontology_ai_calls_failed_total counter\n\
             ontology_ai_calls_failed_total {ai_fails}\n\
             # HELP ontology_ai_tokens_prompt_total Total prompt tokens consumed\n\
             # TYPE ontology_ai_tokens_prompt_total counter\n\
             ontology_ai_tokens_prompt_total {tok_in}\n\
             # HELP ontology_ai_tokens_completion_total Total completion tokens generated\n\
             # TYPE ontology_ai_tokens_completion_total counter\n\
             ontology_ai_tokens_completion_total {tok_out}\n\
             # HELP ontology_jobs_submitted_total Total async jobs submitted\n\
             # TYPE ontology_jobs_submitted_total counter\n\
             ontology_jobs_submitted_total {jobs_sub}\n\
             # HELP ontology_jobs_completed_total Total async jobs completed\n\
             # TYPE ontology_jobs_completed_total counter\n\
             ontology_jobs_completed_total {jobs_done}\n\
             # HELP ontology_jobs_failed_total Total async jobs failed\n\
             # TYPE ontology_jobs_failed_total counter\n\
             ontology_jobs_failed_total {jobs_fail}\n\
             # HELP ontology_jobs_cancelled_total Total async jobs cancelled\n\
             # TYPE ontology_jobs_cancelled_total counter\n\
             ontology_jobs_cancelled_total {jobs_cancel}\n\
             # HELP ontology_request_latency_ms_sum Cumulative request latency in milliseconds\n\
             # TYPE ontology_request_latency_ms_sum counter\n\
             ontology_request_latency_ms_sum {lat_ms}\n"
        )
    }
}
