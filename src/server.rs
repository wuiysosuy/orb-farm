//! HTTP server cục bộ + API cho giao diện.

use std::sync::Arc;

use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::engine::{self, App};

const INDEX_HTML: &str = include_str!("../web/index.html");

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(|| async { "ok" }))
        .nest("/api", api_router(app.clone()))
        .with_state(app)
}

fn api_router(app: Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/state", get(get_state))
        .route("/token", post(set_token).delete(clear_token))
        .route("/refresh", post(refresh))
        .route("/quests/{id}/accept", post(accept))
        .route("/quests/{id}/claim", post(claim))
        .route("/quests/{id}/farm", post(farm))
        .route("/quests/{id}/stop", post(stop))
        .route("/farm-all", post(farm_all))
        .route("/farm-stop", post(farm_stop))
        .layer(axum::middleware::from_fn_with_state(app, require_key))
}

/// Chỉ chấp nhận request có khoá phiên (header `x-orb-key` hoặc `?k=`).
async fn require_key(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let header_ok = req
        .headers()
        .get("x-orb-key")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == app.session)
        .unwrap_or(false);
    let query_ok = req
        .uri()
        .query()
        .map(|q| q.split('&').any(|p| p == format!("k={}", app.session)))
        .unwrap_or(false);
    if header_ok || query_ok {
        next.run(req).await
    } else {
        status_json(StatusCode::UNAUTHORIZED, "Thiếu khoá truy cập")
    }
}

async fn index(State(app): State<Arc<App>>) -> Html<String> {
    Html(
        INDEX_HTML
            .replace("__ORB_KEY__", &app.session)
            .replace("__VERSION__", env!("CARGO_PKG_VERSION")),
    )
}

fn status_json(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "ok": false, "error": message }))).into_response()
}

fn ok_json(value: Value) -> Response {
    Json(value).into_response()
}

#[derive(Deserialize)]
struct StateQuery {
    #[serde(default)]
    after: Option<u64>,
}

async fn get_state(State(app): State<Arc<App>>, Query(q): Query<StateQuery>) -> Response {
    ok_json(app.snapshot(q.after.unwrap_or(0)))
}

#[derive(Deserialize)]
struct TokenBody {
    token: String,
}

async fn set_token(State(app): State<Arc<App>>, Json(body): Json<TokenBody>) -> Response {
    match engine::login(&app, &body.token).await {
        Ok(user) => ok_json(json!({ "ok": true, "user": user })),
        Err(e) => status_json(StatusCode::UNAUTHORIZED, &e),
    }
}

async fn clear_token(State(app): State<Arc<App>>) -> Response {
    *app.api.write().unwrap() = None;
    *app.user.write().unwrap() = None;
    app.quests.write().unwrap().clear();
    engine::clear_saved_token();
    app.log("warn", "Đã đăng xuất và xoá token khỏi máy.");
    ok_json(json!({ "ok": true }))
}

async fn refresh(State(app): State<Arc<App>>) -> Response {
    match engine::refresh(&app).await {
        Ok(n) => ok_json(json!({ "ok": true, "count": n })),
        Err(e) => status_json(StatusCode::BAD_REQUEST, &e),
    }
}

async fn accept(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    match engine::accept(&app, &id).await {
        Ok(()) => ok_json(json!({ "ok": true })),
        Err(e) => status_json(StatusCode::BAD_REQUEST, &e),
    }
}

async fn claim(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    match engine::claim(&app, &id).await {
        Ok(()) => ok_json(json!({ "ok": true })),
        Err(e) => status_json(StatusCode::BAD_REQUEST, &e),
    }
}

async fn farm(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    engine::enqueue(&app, vec![id]);
    ok_json(json!({ "ok": true }))
}

async fn stop(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    engine::stop_one(&app, &id);
    ok_json(json!({ "ok": true }))
}

async fn farm_all(State(app): State<Arc<App>>) -> Response {
    if app.api().is_none() {
        return status_json(StatusCode::UNAUTHORIZED, "Chưa đăng nhập");
    }
    let ids: Vec<String> = {
        let quests = app.quests.read().unwrap();
        quests
            .iter()
            .filter(|q| !q.claimed && !q.completed && q.target > 0)
            .filter(|q| {
                q.tasks
                    .iter()
                    .any(|t| t.supported && !t.done && t.kind != "PLAY_ACTIVITY")
            })
            .map(|q| q.id.clone())
            .collect()
    };
    let n = ids.len();
    if n == 0 {
        return ok_json(json!({ "ok": true, "count": 0, "message": "Không có nhiệm vụ nào farm được" }));
    }
    engine::enqueue(&app, ids);
    app.log("info", format!("Đưa {n} nhiệm vụ vào hàng đợi."));
    ok_json(json!({ "ok": true, "count": n }))
}

async fn farm_stop(State(app): State<Arc<App>>) -> Response {
    engine::stop_all(&app);
    ok_json(json!({ "ok": true }))
}
