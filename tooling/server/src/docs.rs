use crate::http::{CACHE_LONG, with_cache};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};

const SPEC: &str = include_str!("../openapi.json");
const SWAGGER: &str = "https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.17.14";

pub async fn page() -> Response {
    let page = format!(
        "<!doctype html><html lang=en><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<title>Shelf API</title><link rel=icon href={icon}>\
<link rel=stylesheet href={SWAGGER}/swagger-ui.css>\
<div id=swagger-ui></div>\
<script src={SWAGGER}/swagger-ui-bundle.js></script>\
<script src={script} defer></script>",
        icon = crate::assets::FAVICON,
        script = crate::assets::SCRIPT,
    );
    with_cache(Html(page).into_response(), CACHE_LONG)
}

pub async fn spec() -> Response {
    let headers = [(header::CONTENT_TYPE, "application/json")];
    with_cache((headers, SPEC).into_response(), CACHE_LONG)
}
