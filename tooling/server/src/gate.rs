//! The retired proof of work at `/api/pow`, kept so old clients get a token that every
//! route ignores.

use crate::http::{NO_STORE, with_cache};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

/// `GET /api/pow`: a challenge any counter solves, for apps that still ask.
async fn challenge() -> Response {
    let body = json!({ "c": "0".repeat(48), "d": 0, "k": 1, "n": 2, "r": 1 });
    with_cache(Json(body).into_response(), NO_STORE)
}

/// `POST /api/pow`: a token for any answer; the API ignores `Authorization`.
async fn solve() -> Response {
    with_cache(Json(json!({ "t": "open" })).into_response(), NO_STORE)
}

pub fn routes() -> Router {
    Router::new().route("/api/pow", get(challenge).post(solve))
}
