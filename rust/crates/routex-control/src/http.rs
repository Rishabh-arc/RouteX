use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ORIGIN, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::response::Response;
use serde_json::{Map, Value, json};

use crate::auth::Auth;
use crate::core::Core;
use crate::error::ActionError;

pub const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'";
const BODY_LIMIT: usize = 65536;
const PAIR_BODY_LIMIT: usize = 128;

/// Embedded UI files, read-only from `ui/` at build time.
#[derive(Clone, Debug)]
pub struct Assets {
    pub index: String,
    pub app_js: String,
    pub styles_css: String,
    pub favicon_svg: String,
}

impl Assets {
    pub fn embedded() -> Self {
        Self {
            index: include_str!("../../../../ui/index.html").to_string(),
            app_js: include_str!("../../../../ui/app.js").to_string(),
            styles_css: include_str!("../../../../ui/styles.css").to_string(),
            favicon_svg: include_str!("../../../../ui/favicon.svg").to_string(),
        }
    }
}

impl Default for Assets {
    fn default() -> Self {
        Self::embedded()
    }
}

#[derive(Clone)]
struct AppState {
    core: Arc<Core>,
    assets: Assets,
    auth: Auth,
}

pub fn router(core: Arc<Core>, assets: Assets, auth: Auth) -> Router {
    let state = AppState { core, assets, auth };
    Router::new().fallback(handle).with_state(state)
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let body = serde_json::to_vec(&value)
        .unwrap_or_else(|_| br#"{"error":"Something went wrong. Try again."}"#.to_vec());
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn known_route(method: &str, path: &str) -> bool {
    if method == "GET" {
        return matches!(
            path,
            "/api/ping" | "/api/state" | "/api/verify" | "/api/installed-apps" | "/api/history"
        );
    }
    if method != "POST" {
        return false;
    }
    matches!(
        path,
        "/api/routing"
            | "/api/routing/restart"
            | "/api/app-line"
            | "/api/app-places"
            | "/api/app-limit"
            | "/api/lines/add"
            | "/api/lines/remove"
            | "/api/lines/update"
            | "/api/lines/order"
            | "/api/reconnect"
            | "/api/update/check"
            | "/api/update/dismiss"
            | "/api/update/apply"
            | "/api/update/status-dismiss"
            | "/api/combine"
            | "/api/settings"
            | "/api/setup/cable-default"
            | "/api/setup/keep-both"
            | "/api/setup/undo"
            | "/api/quit"
    )
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn allowed_origin(origin: &str) -> bool {
    origin.starts_with("http://127.0.0.1") || origin.starts_with("http://localhost")
}

async fn handle(State(state): State<AppState>, request: Request<Body>) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let token = header_str(request.headers(), "x-token").to_string();
    let origin = header_str(request.headers(), ORIGIN.as_str()).to_string();

    if method != Method::GET && !origin.is_empty() && !allowed_origin(&origin) {
        return json_response(StatusCode::FORBIDDEN, json!({ "error": "Forbidden" }));
    }

    if path == "/api/pair" && method == Method::POST {
        let Some(handler) = state.auth.pair_handler() else {
            return json_response(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
        };
        let bytes = match to_bytes(request.into_body(), PAIR_BODY_LIMIT + 1).await {
            Ok(bytes) if bytes.len() <= PAIR_BODY_LIMIT => bytes,
            _ => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Enter the six-digit code shown by RouteX." }),
                );
            }
        };
        let code = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|value| {
                value
                    .get("code")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let Some(code) = code else {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({ "error": "Enter the six-digit code shown by RouteX." }),
            );
        };
        match handler(&code) {
            Ok(token) => return json_response(StatusCode::OK, json!({ "token": token })),
            Err(_) => {
                return json_response(
                    StatusCode::UNAUTHORIZED,
                    json!({ "error": "The code is invalid or expired. Open RouteX again for a new code." }),
                );
            }
        }
    }

    if path == "/api/icon" {
        // Icons need the installed app-info reader; no icon is available yet.
        return json_response(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    }

    if path.starts_with("/api/") {
        if path != "/api/ping" && !state.auth.allows_token(&token) {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({ "error": "Open RouteX from its shortcut." }),
            );
        }
        if !known_route(method.as_str(), &path) {
            return json_response(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
        }
        let mut body = Map::new();
        if method == Method::POST {
            let bytes = match to_bytes(request.into_body(), BODY_LIMIT + 1).await {
                Ok(bytes) => bytes,
                Err(_) => {
                    return json_response(
                        StatusCode::BAD_REQUEST,
                        json!({ "error": "Request too large." }),
                    );
                }
            };
            if bytes.len() > BODY_LIMIT {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "Request too large." }),
                );
            }
            if !bytes.is_empty() {
                let value: Value = match serde_json::from_slice(&bytes) {
                    Ok(value) => value,
                    Err(_) => {
                        return json_response(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "The request could not be read." }),
                        );
                    }
                };
                if value.is_null() {
                    return json_response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "Something went wrong. Try again." }),
                    );
                }
                if let Value::Object(map) = value {
                    body = map;
                }
            }
        }
        return match state.core.action(method.as_str(), &path, body).await {
            Ok(value) => json_response(StatusCode::OK, value),
            Err(ActionError::Client(err)) => {
                let mut reply = Map::new();
                reply.insert("error".to_string(), Value::String(err.message));
                if let Some(field) = err.field {
                    reply.insert("field".to_string(), Value::String(field));
                }
                json_response(StatusCode::BAD_REQUEST, Value::Object(reply))
            }
            Err(ActionError::Internal(_)) => json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "Something went wrong. Try again." }),
            ),
        };
    }

    if method != Method::GET {
        return json_response(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    }
    let asset = match path.as_str() {
        "/" => Some(("text/html; charset=utf-8", state.assets.index.as_str())),
        "/app.js" => Some((
            "text/javascript; charset=utf-8",
            state.assets.app_js.as_str(),
        )),
        "/styles.css" => Some(("text/css; charset=utf-8", state.assets.styles_css.as_str())),
        "/favicon.svg" => Some(("image/svg+xml", state.assets.favicon_svg.as_str())),
        _ => None,
    };
    let Some((content_type, content)) = asset else {
        return json_response(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    };
    let mut response = Response::new(Body::from(content.to_string()));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}
