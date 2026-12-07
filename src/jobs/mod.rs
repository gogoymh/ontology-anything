use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, RwLock, Semaphore};
use tracing::{info, warn};
use uuid::Uuid;

use crate::error::{EngineError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Preprocessing,
    Extracting,
    Merging,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobState::Queued => "queued",
            JobState::Preprocessing => "preprocessing",
            JobState::Extracting => "extracting",
            JobState::Merging => "merging",
            JobState::Completed => "completed",
            JobState::Failed => "failed",
            JobState::Cancelled => "cancelled",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobState::Completed | JobState::Failed | JobState::Cancelled
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStatus {
    pub job_id: String,
    pub status: JobState,
    pub progress: f32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

struct JobRecord {
    status: JobStatus,
    result: Option<Value>,
    spool_path: Option<PathBuf>,
    cancel_tx: Option<tokio::sync::oneshot::Sender<()>>,
    tx: broadcast::Sender<JobStatus>,
    completed_at: Option<Instant>,
}

pub struct JobManager {
    jobs: RwLock<HashMap<String, JobRecord>>,
    spool_dir: PathBuf,
    worker_semaphore: Arc<Semaphore>,
    ttl: Duration,
}

impl JobManager {
    pub fn new(
        max_concurrent_jobs: usize,
        ttl_secs: u64,
        spool_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let dir = match spool_dir {
            Some(d) => {
                std::fs::create_dir_all(&d)
                    .map_err(|e| EngineError::Internal(format!("create spool dir failed: {e}")))?;
                d
            }
            None => {
                let d = std::env::temp_dir().join(format!("ontology-spool-{}", Uuid::new_v4()));
                std::fs::create_dir_all(&d)
                    .map_err(|e| EngineError::Internal(format!("create spool dir failed: {e}")))?;
                d
            }
        };

        Ok(Self {
            jobs: RwLock::new(HashMap::new()),
            spool_dir: dir,
            worker_semaphore: Arc::new(Semaphore::new(max_concurrent_jobs.max(1))),
            ttl: Duration::from_secs(ttl_secs.max(1)),
        })
    }

    pub fn spool_dir(&self) -> &Path {
        &self.spool_dir
    }

    pub fn allocate_spool_path(&self, job_id: &str) -> PathBuf {
        self.spool_dir.join(format!("{job_id}.spool"))
    }

    pub fn worker_semaphore(&self) -> Arc<Semaphore> {
        self.worker_semaphore.clone()
    }

    pub async fn create_job(
        &self,
        job_id: String,
        spool_path: PathBuf,
    ) -> (JobStatus, tokio::sync::oneshot::Receiver<()>) {
        let now = Utc::now();
        let status = JobStatus {
            job_id: job_id.clone(),
            status: JobState::Queued,
            progress: 0.0,
            message: "job queued".to_string(),
            error: None,
            created_at: now,
            updated_at: now,
        };
        let (tx, _) = broadcast::channel(32);
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
        let _ = tx.send(status.clone());

        let record = JobRecord {
            status: status.clone(),
            result: None,
            spool_path: Some(spool_path),
            cancel_tx: Some(cancel_tx),
            tx,
            completed_at: None,
        };

        self.jobs.write().await.insert(job_id, record);
        (status, cancel_rx)
    }

    pub async fn update_progress(
        &self,
        job_id: &str,
        state: JobState,
        progress: f32,
        message: impl Into<String>,
    ) {
        let mut jobs = self.jobs.write().await;
        if let Some(rec) = jobs.get_mut(job_id) {
            if rec.status.status.is_terminal() {
                return;
            }
            rec.status.status = state;
            rec.status.progress = progress.clamp(0.0, 1.0);
            rec.status.message = message.into();
            rec.status.updated_at = Utc::now();
            let _ = rec.tx.send(rec.status.clone());
        }
    }

    pub async fn complete_job(&self, job_id: &str, result: Value) {
        let mut spool_to_remove = None;
        {
            let mut jobs = self.jobs.write().await;
            if let Some(rec) = jobs.get_mut(job_id) {
                if rec.status.status == JobState::Cancelled {
                    spool_to_remove = rec.spool_path.take();
                } else {
                    rec.status.status = JobState::Completed;
                    rec.status.progress = 1.0;
                    rec.status.message = "extraction completed".to_string();
                    rec.status.updated_at = Utc::now();
                    rec.result = Some(result);
                    rec.cancel_tx = None;
                    rec.completed_at = Some(Instant::now());
                    spool_to_remove = rec.spool_path.take();
                    let _ = rec.tx.send(rec.status.clone());
                }
            }
        }
        remove_spool_file(spool_to_remove);
    }

    pub async fn fail_job(&self, job_id: &str, error: String) {
        let mut spool_to_remove = None;
        {
            let mut jobs = self.jobs.write().await;
            if let Some(rec) = jobs.get_mut(job_id) {
                if !rec.status.status.is_terminal() {
                    rec.status.status = JobState::Failed;
                    rec.status.message = "extraction failed".to_string();
                    rec.status.error = Some(error);
                    rec.status.updated_at = Utc::now();
                    rec.cancel_tx = None;
                    rec.completed_at = Some(Instant::now());
                    let _ = rec.tx.send(rec.status.clone());
                }
                spool_to_remove = rec.spool_path.take();
            }
        }
        remove_spool_file(spool_to_remove);
    }

    pub async fn cancel_job(&self, job_id: &str) -> Result<JobStatus> {
        let (status, spool_to_remove) = {
            let mut jobs = self.jobs.write().await;
            let rec = jobs
                .get_mut(job_id)
                .ok_or_else(|| EngineError::NotFound(format!("job '{job_id}' not found")))?;

            if !rec.status.status.is_terminal() {
                if let Some(tx) = rec.cancel_tx.take() {
                    let _ = tx.send(());
                }
                rec.status.status = JobState::Cancelled;
                rec.status.message = "job cancelled by client".to_string();
                rec.status.updated_at = Utc::now();
                rec.completed_at = Some(Instant::now());
                let _ = rec.tx.send(rec.status.clone());
            }
            let spool = rec.spool_path.take();
            (rec.status.clone(), spool)
        };
        remove_spool_file(spool_to_remove);
        Ok(status)
    }

    pub async fn get_status(&self, job_id: &str) -> Result<JobStatus> {
        let jobs = self.jobs.read().await;
        jobs.get(job_id)
            .map(|r| r.status.clone())
            .ok_or_else(|| EngineError::NotFound(format!("job '{job_id}' not found")))
    }

    pub async fn get_result(&self, job_id: &str) -> Result<Value> {
        let jobs = self.jobs.read().await;
        let rec = jobs
            .get(job_id)
            .ok_or_else(|| EngineError::NotFound(format!("job '{job_id}' not found")))?;
        match rec.status.status {
            JobState::Completed => rec
                .result
                .clone()
                .ok_or_else(|| EngineError::Internal("completed job missing result".to_string())),
            JobState::Failed => Err(EngineError::UnprocessableEntity(
                rec.status
                    .error
                    .clone()
                    .unwrap_or_else(|| "job failed".to_string()),
            )),
            JobState::Cancelled => Err(EngineError::UnprocessableEntity(
                "job was cancelled".to_string(),
            )),
            _ => Err(EngineError::BadRequest(format!(
                "job '{job_id}' is not completed yet (status: {})",
                rec.status.status.as_str()
            ))),
        }
    }

    pub async fn subscribe(
        &self,
        job_id: &str,
    ) -> Result<(JobStatus, broadcast::Receiver<JobStatus>)> {
        let jobs = self.jobs.read().await;
        let rec = jobs
            .get(job_id)
            .ok_or_else(|| EngineError::NotFound(format!("job '{job_id}' not found")))?;
        Ok((rec.status.clone(), rec.tx.subscribe()))
    }

    /// Removes expired terminal jobs and any lingering spool files.
    pub async fn cleanup_expired(&self) -> usize {
        let now = Instant::now();
        let mut to_remove_spools = Vec::new();
        let removed_count = {
            let mut jobs = self.jobs.write().await;
            let expired_ids: Vec<String> = jobs
                .iter()
                .filter_map(|(id, rec)| {
                    rec.completed_at
                        .filter(|t| now.duration_since(*t) >= self.ttl)
                        .map(|_| id.clone())
                })
                .collect();

            for id in &expired_ids {
                if let Some(mut rec) = jobs.remove(id) {
                    if let Some(p) = rec.spool_path.take() {
                        to_remove_spools.push(p);
                    }
                }
            }
            expired_ids.len()
        };

        for p in to_remove_spools {
            remove_spool_file(Some(p));
        }
        if removed_count > 0 {
            info!(removed = removed_count, "cleaned up expired jobs");
        }
        removed_count
    }
}

pub fn remove_spool_file(path: Option<PathBuf>) {
    if let Some(p) = path {
        if p.exists() {
            if let Err(e) = std::fs::remove_file(&p) {
                warn!(path = %p.display(), error = %e, "failed to remove spool file");
            }
        }
    }
}
