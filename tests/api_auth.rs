//! The optional API token (`[server] api_token` / `ONTOLOGY_API_TOKEN`) over HTTP and gRPC,
//! and the loopback default for both listeners.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use std::sync::Arc;
use tower::ServiceExt;

use ontology_engine::api::grpc::pb::ontology_service_client::OntologyServiceClient;
use ontology_engine::api::grpc::pb::JobIdRequest;
use ontology_engine::api::grpc::GrpcOntologyService;
use ontology_engine::api::http;
use ontology_engine::api::OntologyEngine;
use ontology_engine::config::{is_loopback_addr, ApiToken, EngineConfig};

fn engine_with_token(token: Option<&str>) -> Arc<OntologyEngine> {
    let mut config = EngineConfig::default();
    config.server.api_token = token.and_then(ApiToken::new);
    Arc::new(OntologyEngine::new(config).unwrap())
}

async fn status_of(app: &axum::Router, uri: &str, auth: Option<&str>) -> StatusCode {
    let mut req = Request::builder().uri(uri);
    if let Some(a) = auth {
        req = req.header(header::AUTHORIZATION, a);
    }
    app.clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[test]
fn default_listeners_are_loopback_only() {
    let config = EngineConfig::default();
    for addr in [&config.server.http_addr, &config.server.grpc_addr] {
        let addr: std::net::SocketAddr = addr.parse().unwrap();
        assert!(
            is_loopback_addr(&addr),
            "{addr} should be loopback by default"
        );
    }
    assert!(config.server.api_token.is_none());
}

#[test]
fn token_checks_bearer_scheme_and_value() {
    assert!(ApiToken::new("").is_none());
    assert!(ApiToken::new("   ").is_none());
    let t = ApiToken::new("s3cret-token").unwrap();
    assert!(t.matches_bearer(Some("Bearer s3cret-token")));
    assert!(t.matches_bearer(Some("bearer s3cret-token")));
    assert!(!t.matches_bearer(Some("Bearer s3cret-tokeN")));
    assert!(!t.matches_bearer(Some("Bearer ")));
    assert!(!t.matches_bearer(Some("Basic s3cret-token")));
    assert!(!t.matches_bearer(Some("s3cret-token")));
    assert!(!t.matches_bearer(None));
    assert_eq!(format!("{t:?}"), "ApiToken(***)");
    // A secret read from a file usually ends in a newline; it must still match.
    for configured in ["s3cret-token\n", "s3cret-token ", "\ts3cret-token\r\n"] {
        let t = ApiToken::new(configured).unwrap();
        assert!(t.matches_bearer(Some("Bearer s3cret-token")), "{configured:?}");
        assert!(!t.matches_bearer(Some("Bearer s3cret-tokeN")), "{configured:?}");
    }
}

#[tokio::test]
async fn http_without_token_configured_stays_open() {
    let app = http::router(engine_with_token(None));
    assert_eq!(
        status_of(&app, "/v1/strategies", None).await,
        StatusCode::OK
    );
    assert_eq!(status_of(&app, "/metrics", None).await, StatusCode::OK);
}

#[tokio::test]
async fn http_with_token_guards_everything_but_probes() {
    let app = http::router(engine_with_token(Some("s3cret-token")));

    assert_eq!(status_of(&app, "/healthz", None).await, StatusCode::OK);
    assert_eq!(status_of(&app, "/readyz", None).await, StatusCode::OK);

    for uri in [
        "/metrics",
        "/v1/strategies",
        "/v1/verifiers",
        "/v1/ontology/jobs/00000000-0000-0000-0000-000000000000",
    ] {
        assert_eq!(
            status_of(&app, uri, None).await,
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
        assert_eq!(
            status_of(&app, uri, Some("Bearer wrong")).await,
            StatusCode::UNAUTHORIZED,
            "{uri}"
        );
    }

    assert_eq!(
        status_of(&app, "/v1/strategies", Some("Bearer s3cret-token")).await,
        StatusCode::OK
    );
    // Past the token check, an unknown job is the handler's 404, not a 401.
    assert_eq!(
        status_of(
            &app,
            "/v1/ontology/jobs/00000000-0000-0000-0000-000000000000",
            Some("Bearer s3cret-token")
        )
        .await,
        StatusCode::NOT_FOUND
    );

    // A POST is rejected before its body is read.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/ontology/extract")
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=x")
                .body(Body::from("--x--\r\n"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(resp.headers()[header::WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn grpc_with_token_rejects_calls_without_it() {
    let engine = engine_with_token(Some("s3cret-token"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
    let svc = GrpcOntologyService::new(engine).into_authenticated_server();
    let server = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(svc)
            .serve_with_incoming(incoming)
            .await
            .unwrap();
    });

    let mut client = OntologyServiceClient::connect(format!("http://{addr}"))
        .await
        .unwrap();
    let job = || JobIdRequest {
        job_id: "00000000-0000-0000-0000-000000000000".to_string(),
    };

    let err = client.get_job_status(job()).await.unwrap_err();
    assert_eq!(err.code(), tonic::Code::Unauthenticated);

    let mut wrong = tonic::Request::new(job());
    wrong
        .metadata_mut()
        .insert("authorization", "Bearer wrong".parse().unwrap());
    let err = client.get_job_status(wrong).await.unwrap_err();
    assert_eq!(err.code(), tonic::Code::Unauthenticated);

    let mut right = tonic::Request::new(job());
    right
        .metadata_mut()
        .insert("authorization", "Bearer s3cret-token".parse().unwrap());
    let err = client.get_job_status(right).await.unwrap_err();
    assert_eq!(
        err.code(),
        tonic::Code::NotFound,
        "past the check, the job is unknown"
    );

    server.abort();
}
