use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::json;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::api::OntologyEngine;
use crate::error::{EngineError, Result};
use crate::jobs::remove_spool_file;
use crate::schema::ExtractionOptions;

pub fn router(engine: Arc<OntologyEngine>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .route("/v1/strategies", get(list_strategies))
        .route("/v1/ontology/extract", post(extract_sync))
        .route("/v1/ontology/jobs", post(submit_job))
        .route("/v1/ontology/jobs/{job_id}", get(get_job_status))
        .route("/v1/ontology/jobs/{job_id}", delete(cancel_job))
        .route("/v1/ontology/jobs/{job_id}/result", get(get_job_result))
        .layer(DefaultBodyLimit::disable())
        .with_state(engine)
}

async fn healthz() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ok" })))
}

async fn readyz(State(engine): State<Arc<OntologyEngine>>) -> impl IntoResponse {
    let default_provider = engine.providers.read().unwrap().default_name().to_string();
    (
        StatusCode::OK,
        Json(json!({
            "status": "ready",
            "default_provider": default_provider,
            "cache_entries": engine.cache.len()
        })),
    )
}

/// Every extraction strategy the server can run, custom ones first.
async fn list_strategies(State(engine): State<Arc<OntologyEngine>>) -> impl IntoResponse {
    let strategies = engine.list_strategies();
    let default = strategies
        .iter()
        .find(|s| s.default)
        .map(|s| s.name.clone());
    (
        StatusCode::OK,
        Json(json!({ "default": default, "strategies": strategies })),
    )
}

async fn metrics(State(engine): State<Arc<OntologyEngine>>) -> impl IntoResponse {
    let body = engine.metrics.render_prometheus();
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
}

fn parse_options(raw: &str) -> Result<ExtractionOptions> {
    if raw.trim().is_empty() {
        return Ok(ExtractionOptions::for_request());
    }
    serde_json::from_str(raw)
        .or_else(|_| serde_yaml::from_str(raw))
        .map_err(|e| EngineError::InvalidSchema(format!("invalid options JSON/YAML: {e}")))
}

async fn extract_sync(
    State(engine): State<Arc<OntologyEngine>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse> {
    let max_bytes = engine.config.limits.sync_max_bytes;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename = "upload".to_string();
    let mut content_type: Option<String> = None;
    let mut options = ExtractionOptions::for_request();

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| EngineError::BadRequest(format!("invalid multipart body: {e}")))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "file" => {
                if let Some(fname) = field.file_name() {
                    if !fname.is_empty() {
                        filename = fname.to_string();
                    }
                }
                content_type = field.content_type().map(|s| s.to_string());

                let mut buf = Vec::new();
                while let Some(chunk) = field.chunk().await.map_err(|e| {
                    EngineError::BadRequest(format!("failed reading file field: {e}"))
                })? {
                    if buf.len() + chunk.len() > max_bytes {
                        return Err(EngineError::PayloadTooLarge(format!(
                            "uploaded file exceeds sync limit of {} bytes",
                            max_bytes
                        )));
                    }
                    buf.extend_from_slice(&chunk);
                }
                file_bytes = Some(buf);
            }
            "options" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| EngineError::BadRequest(format!("failed reading options: {e}")))?;
                options = parse_options(&text)?;
            }
            _ => {}
        }
    }

    let bytes = file_bytes
        .ok_or_else(|| EngineError::BadRequest("multipart field 'file' is required".to_string()))?;

    let result = engine
        .extract_sync_json(&bytes, filename, content_type, options)
        .await?;
    Ok((
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        result,
    ))
}

async fn submit_job(
    State(engine): State<Arc<OntologyEngine>>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse> {
    let max_bytes = engine.config.limits.async_max_bytes;
    let spool_id = Uuid::new_v4().to_string();
    let spool_path = engine.jobs.allocate_spool_path(&spool_id);

    let mut spooled = false;
    let mut filename = "upload".to_string();
    let mut content_type: Option<String> = None;
    let mut options = ExtractionOptions::for_request();

    let parse_res: Result<()> = async {
        while let Some(mut field) = multipart
            .next_field()
            .await
            .map_err(|e| EngineError::BadRequest(format!("invalid multipart body: {e}")))?
        {
            let name = field.name().unwrap_or_default().to_string();
            match name.as_str() {
                "file" => {
                    if let Some(fname) = field.file_name() {
                        if !fname.is_empty() {
                            filename = fname.to_string();
                        }
                    }
                    content_type = field.content_type().map(|s| s.to_string());

                    let mut file = tokio::fs::File::create(&spool_path).await.map_err(|e| {
                        EngineError::Internal(format!("failed creating spool file: {e}"))
                    })?;
                    let mut written = 0usize;
                    while let Some(chunk) = field.chunk().await.map_err(|e| {
                        EngineError::BadRequest(format!("failed streaming file chunk: {e}"))
                    })? {
                        written = written.saturating_add(chunk.len());
                        if written > max_bytes {
                            return Err(EngineError::PayloadTooLarge(format!(
                                "uploaded file exceeds async limit of {} bytes",
                                max_bytes
                            )));
                        }
                        file.write_all(&chunk).await.map_err(|e| {
                            EngineError::Internal(format!("failed writing spool chunk: {e}"))
                        })?;
                    }
                    file.flush().await.map_err(|e| {
                        EngineError::Internal(format!("failed flushing spool file: {e}"))
                    })?;
                    spooled = true;
                }
                "options" => {
                    let text = field.text().await.map_err(|e| {
                        EngineError::BadRequest(format!("failed reading options: {e}"))
                    })?;
                    options = parse_options(&text)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    .await;

    if let Err(e) = parse_res {
        remove_spool_file(Some(spool_path));
        return Err(e);
    }

    if !spooled {
        remove_spool_file(Some(spool_path));
        return Err(EngineError::BadRequest(
            "multipart field 'file' is required".to_string(),
        ));
    }

    let status = engine
        .submit_spooled_job(spool_path, filename, content_type, options)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(status)))
}

async fn get_job_status(
    State(engine): State<Arc<OntologyEngine>>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse> {
    let status = engine.jobs.get_status(&job_id).await?;
    Ok((StatusCode::OK, Json(status)))
}

async fn get_job_result(
    State(engine): State<Arc<OntologyEngine>>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse> {
    let res = engine.jobs.get_result(&job_id).await?;
    Ok((StatusCode::OK, Json(res)))
}

async fn cancel_job(
    State(engine): State<Arc<OntologyEngine>>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse> {
    let status = engine.jobs.cancel_job(&job_id).await?;
    Ok((StatusCode::OK, Json(status)))
}
