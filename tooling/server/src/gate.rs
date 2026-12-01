use crate::http::{ApiError, NO_STORE, with_cache};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use pow::{Check, Kind, Pow, SCRYPT_BLOCK_SIZE, SCRYPT_LOG_COST, SOLUTIONS};
use serde::Deserialize;
use serde_json::json;
use std::net::IpAddr;
use std::sync::Arc;

const COOKIE: &str = "__Host-t";
const TOR_GATE: &str = "x-tor-gate";
const REALM: &str = r#"Bearer realm="shelf""#;
const BODY_LIMIT_BYTES: usize = 4096;

pub struct Gate {
    pub pow: Pow,
}

#[derive(Deserialize)]
struct Solution {
    c: String,
    n: Vec<u32>,
}

impl Gate {
    pub fn new(pow: Pow) -> Arc<Gate> {
        Arc::new(Gate { pow })
    }
}

pub fn routes(gate: Arc<Gate>) -> Router {
    Router::new()
        .route("/api/pow", get(challenge).post(solve))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .with_state(gate)
}

pub async fn guard(
    State(gate): State<Arc<Gate>>,
    request: Request,
    next: Next,
) -> Response {
    if request.headers().contains_key(TOR_GATE) {
        return next.run(request).await;
    }
    let client = client(request.headers());
    match token(request.headers()).map(|token| gate.pow.check(&token, &client)) {
        Some(Check::Valid) => next.run(request).await,
        Some(Check::Limited) => limited(),
        _ => unauthorized(),
    }
}

fn unauthorized() -> Response {
    let message = "Solve /api/pow and send the token as a Bearer token";
    let mut response = error(StatusCode::UNAUTHORIZED, "pow_required", message);
    let realm = HeaderValue::from_static(REALM);
    response.headers_mut().insert(header::WWW_AUTHENTICATE, realm);
    response
}

fn token(headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let cookie = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| part.trim().strip_prefix(COOKIE)?.strip_prefix('='));
    bearer.or(cookie).map(str::to_string)
}

fn address(headers: &HeaderMap) -> &str {
    let address = headers.get("cf-connecting-ip").and_then(|value| value.to_str().ok());
    address.unwrap_or_default()
}

fn network(headers: &HeaderMap) -> Vec<u8> {
    match address(headers).parse() {
        Ok(IpAddr::V4(address)) => address.octets()[..3].to_vec(),
        Ok(IpAddr::V6(address)) => address.octets()[..8].to_vec(),
        Err(_) => Vec::new(),
    }
}

fn client(headers: &HeaderMap) -> Vec<u8> {
    let agent = headers.get(header::USER_AGENT).map_or(&[][..], |value| value.as_bytes());
    [&network(headers)[..], b"\0", agent].concat()
}

fn error(status: StatusCode, code: &'static str, message: &str) -> Response {
    with_cache(ApiError::new(status, code, message).into_response(), NO_STORE)
}

fn limited() -> Response {
    let mut response =
        error(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many requests");
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
    response
}

fn issued(token: String, kind: Kind) -> Response {
    let seconds = kind.seconds();
    let cookie = format!(
        "{COOKIE}={token}; Path=/; Max-Age={seconds}; Secure; HttpOnly; SameSite=Lax"
    );
    let response = [(header::SET_COOKIE, cookie)];
    with_cache((response, Json(json!({ "t": token }))).into_response(), NO_STORE)
}

async fn challenge(State(gate): State<Arc<Gate>>) -> Response {
    let body = json!({
        "c": gate.pow.challenge(),
        "d": gate.pow.difficulty(),
        "k": SOLUTIONS,
        "n": 1 << SCRYPT_LOG_COST,
        "r": SCRYPT_BLOCK_SIZE,
    });
    with_cache(Json(body).into_response(), NO_STORE)
}

async fn solve(
    State(gate): State<Arc<Gate>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !gate.pow.attempt(&network(&headers)) {
        return limited();
    }
    let client = client(&headers);
    let verify = move || {
        let solution = serde_json::from_slice::<Solution>(&body).ok()?;
        gate.pow.redeem(&solution.c, &solution.n, &client)
    };
    match tokio::task::spawn_blocking(verify).await.ok().flatten() {
        Some(token) => issued(token, Kind::Work),
        None => {
            error(StatusCode::FORBIDDEN, "invalid_solution", "Invalid or reused solution")
        }
    }
}
