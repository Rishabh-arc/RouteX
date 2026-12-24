mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ORIGIN, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, Request, StatusCode};
use common::{FakeEngine, core_with, one_line_store};
use http_body_util::BodyExt;
use routex_control::auth::Auth;
use routex_control::http::{Assets, CSP, router};
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-secret-token";

fn app() -> Router {
    let engine = FakeEngine::new();
    let core = Arc::new(core_with(engine, one_line_store()));
    router(core, Assets::embedded(), Auth::token(TOKEN))
}

fn get(path: &str, token: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder().method("GET").uri(path);
    if let Some(token) = token {
        builder = builder.header("X-Token", token);
    }
    builder.body(Body::empty()).unwrap()
}

fn post_json(path: &str, token: Option<&str>, value: Value) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("Content-Type", "application/json");
    if let Some(token) = token {
        builder = builder.header("X-Token", token);
    }
    builder.body(Body::from(value.to_string())).unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

fn json_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

#[tokio::test]
async fn root_serves_embedded_ui_with_security_headers() {
    let app = app();
    let (status, headers, body) = send(&app, get("/", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, include_bytes!("../../../../ui/index.html"));
    assert_eq!(headers[CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(headers[CACHE_CONTROL], "no-cache");
    assert_eq!(headers[CONTENT_SECURITY_POLICY], CSP);
    assert_eq!(
        headers[CONTENT_SECURITY_POLICY],
        "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'"
    );
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
}

#[tokio::test]
async fn other_embedded_assets_have_types_csp_and_unchanged_bytes() {
    let app = app();
    for (path, content_type, expected) in [
        (
            "/app.js",
            "text/javascript; charset=utf-8",
            include_bytes!("../../../../ui/app.js").as_slice(),
        ),
        (
            "/styles.css",
            "text/css; charset=utf-8",
            include_bytes!("../../../../ui/styles.css").as_slice(),
        ),
        (
            "/favicon.svg",
            "image/svg+xml",
            include_bytes!("../../../../ui/favicon.svg").as_slice(),
        ),
    ] {
        let (status, headers, body) = send(&app, get(path, None)).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(body, expected, "{path}");
        assert_eq!(headers[CONTENT_TYPE], content_type, "{path}");
        assert_eq!(headers[CACHE_CONTROL], "no-cache", "{path}");
        assert_eq!(headers[CONTENT_SECURITY_POLICY], CSP, "{path}");
        assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff", "{path}");
    }
}

#[tokio::test]
async fn ping_needs_no_token_but_state_does() {
    let app = app();
    let (status, _, body) = send(&app, get("/api/ping", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body), json!({ "ok": true }));

    let (status, _, body) = send(&app, get("/api/state", None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(&body),
        json!({ "error": "Open RouteX from its shortcut." })
    );

    let (status, _, body) = send(&app, get("/api/state", Some("wrong"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(&body),
        json!({ "error": "Open RouteX from its shortcut." })
    );

    let (status, headers, body) = send(&app, get("/api/state", Some(TOKEN))).await;
    assert_eq!(status, StatusCode::OK);
    let state = json_body(&body);
    assert_eq!(state["mode"], "standalone");
    assert_eq!(state["version"], "1.3.0");
    assert_eq!(state["lines"].as_array().unwrap().len(), 1);
    assert_eq!(headers[CONTENT_TYPE], "application/json; charset=utf-8");
    assert_eq!(headers[CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn valid_token_can_read_history_and_verify() {
    let app = app();
    for path in ["/api/history", "/api/verify", "/api/installed-apps"] {
        let (status, _, body) = send(&app, get(path, Some(TOKEN))).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(json_body(&body).is_object(), "{path}");
    }
    let (status, _, body) = send(&app, get("/api/history", Some(TOKEN))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body), json!({ "days": {} }));
}

#[tokio::test]
async fn unknown_api_route_returns_404_after_token_check() {
    let app = app();
    let (status, _, body) = send(&app, get("/api/nope", Some(TOKEN))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body), json!({ "error": "Not found" }));

    let (status, _, _) = send(&app, get("/api/nope", None)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _, body) = send(&app, post_json("/api/nope", Some(TOKEN), json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body), json!({ "error": "Not found" }));
}

#[tokio::test]
async fn action_client_error_returns_400_with_field() {
    let app = app();
    let (status, _, body) = send(
        &app,
        post_json(
            "/api/app-line",
            Some(TOKEN),
            json!({ "path": "C:\\Apps\\game.exe", "line": "missing" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(&body),
        json!({
            "error": "That line isn’t there any more.",
            "field": "line",
        })
    );

    let (status, _, body) = send(
        &app,
        post_json(
            "/api/lines/add",
            Some(TOKEN),
            json!({ "proxy": { "protocol": "socks5", "server": "bad" } }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let reply = json_body(&body);
    assert!(reply["error"].as_str().unwrap().contains("host:port"));
    assert!(reply.get("field").is_none());
}

#[tokio::test]
async fn routing_post_changes_state_and_bad_origin_is_forbidden() {
    let app = app();
    let mut request = post_json("/api/routing", Some(TOKEN), json!({ "on": true }));
    request
        .headers_mut()
        .insert(ORIGIN, "http://evil.example".parse().unwrap());
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(json_body(&body), json!({ "error": "Forbidden" }));

    let (status, _, body) = send(
        &app,
        post_json("/api/routing", Some(TOKEN), json!({ "on": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body)["routing"]["status"], "on");

    let mut request = post_json("/api/routing", Some(TOKEN), json!({ "on": false }));
    request
        .headers_mut()
        .insert(ORIGIN, "http://127.0.0.1:47822".parse().unwrap());
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body)["routing"]["status"], "off");
}

#[tokio::test]
async fn bad_and_oversized_post_bodies_return_400() {
    let app = app();
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/settings")
        .header("X-Token", TOKEN);
    builder = builder.header("Content-Type", "application/json");
    let request = builder.body(Body::from("{not json")).unwrap();
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(&body),
        json!({ "error": "The request could not be read." })
    );

    let big = vec![b' '; 70000];
    let request = Request::builder()
        .method("POST")
        .uri("/api/settings")
        .header("X-Token", TOKEN)
        .body(Body::from(big))
        .unwrap();
    let (status, _, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json_body(&body), json!({ "error": "Request too large." }));
}

#[tokio::test]
async fn path_traversal_and_unknown_static_paths_return_404() {
    let app = app();
    for path in [
        "/../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/Cargo.toml",
        "/ui/app.js",
        "/nope",
    ] {
        let (status, _, body) = send(&app, get(path, None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(json_body(&body), json!({ "error": "Not found" }), "{path}");
    }
}

#[tokio::test]
async fn icon_is_a_placeholder_404() {
    let app = app();
    let (status, _, body) = send(&app, get("/api/icon?key=test", Some(TOKEN))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body), json!({ "error": "Not found" }));
    let (status, _, body) = send(&app, get("/api/icon?key=test", None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(json_body(&body), json!({ "error": "Not found" }));
}

#[tokio::test]
async fn pair_endpoint_uses_handler_and_is_auth_exempt() {
    let engine = FakeEngine::new();
    let core = Arc::new(core_with(engine, one_line_store()));
    let auth = Auth::token(TOKEN).with_pair(Arc::new(|code: &str| {
        if code == "123456" {
            Ok("paired-token".to_string())
        } else {
            Err("bad code".to_string())
        }
    }));
    let app = router(core, Assets::embedded(), auth);

    let (status, _, body) = send(
        &app,
        post_json("/api/pair", None, json!({ "code": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_body(&body), json!({ "token": "paired-token" }));

    let (status, _, body) = send(
        &app,
        post_json("/api/pair", None, json!({ "code": "000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        json_body(&body)["error"]
            .as_str()
            .unwrap()
            .contains("code is invalid or expired")
    );

    let (status, _, body) = send(
        &app,
        post_json("/api/pair", None, json!({ "code": 123456 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        json_body(&body)["error"]
            .as_str()
            .unwrap()
            .contains("six-digit code")
    );

    let (status, _, _) = send(
        &app,
        post_json(
            "/api/pair",
            None,
            json!({ "code": "123456", "pad": "x".repeat(200) }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn open_auth_accepts_any_request_for_dev() {
    let engine = FakeEngine::new();
    let core = Arc::new(core_with(engine, one_line_store()));
    let app = router(core, Assets::embedded(), Auth::open());
    let (status, _, _) = send(&app, get("/api/state", None)).await;
    assert_eq!(status, StatusCode::OK);
}
