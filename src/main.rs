use std::net::SocketAddr;
use std::sync::Arc;
use tracing::info;
use tracing_subscriber::EnvFilter;

use ontology_engine::api::grpc::GrpcOntologyService;
use ontology_engine::api::http;
use ontology_engine::api::OntologyEngine;
use ontology_engine::config::EngineConfig;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .json()
        .init();

    let config = EngineConfig::from_env_or_file()?;
    let http_addr: SocketAddr = config.server.http_addr.parse()?;
    let grpc_addr: SocketAddr = config.server.grpc_addr.parse()?;

    let engine = Arc::new(OntologyEngine::new(config)?);
    let _reaper = engine.spawn_ttl_reaper(60);

    let http_router = http::router(engine.clone());
    let grpc_service = GrpcOntologyService::new(engine.clone()).into_server();

    let http_listener = tokio::net::TcpListener::bind(http_addr).await?;
    info!(%http_addr, "HTTP REST server listening");
    info!(%grpc_addr, "gRPC server listening");

    let http_srv = async move {
        axum::serve(http_listener, http_router)
            .await
            .map_err(|e| format!("HTTP server error: {e}"))
    };

    let grpc_srv = async move {
        tonic::transport::Server::builder()
            .add_service(grpc_service)
            .serve(grpc_addr)
            .await
            .map_err(|e| format!("gRPC server error: {e}"))
    };

    tokio::try_join!(http_srv, grpc_srv)?;
    Ok(())
}
