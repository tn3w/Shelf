use crate::http::{NO_STORE, with_cache};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

async fn challenge() -> Response {
    let body = json!({ "c": "0".repeat(48), "d": 0, "k": 1, "n": 2, "r": 1 });
    with_cache(Json(body).into_response(), NO_STORE)
}

async fn solve() -> Response {
    with_cache(Json(json!({ "t": "open" })).into_response(), NO_STORE)
}

pub fn routes() -> Router {
    Router::new().route("/api/pow", get(challenge).post(solve))
}
