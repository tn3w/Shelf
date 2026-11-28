use crate::http::{CACHE_LONG, with_cache};
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};

const SPEC: &str = include_str!("../openapi.json");
const SWAGGER: &str = "https://cdn.jsdelivr.net/npm/swagger-ui-dist@5.17.14";
const STYLE_HASH: &str =
    "sha384-wxLW6kwyHktdDGr6Pv1zgm/VGJh99lfUbzSn6HNHBENZlCN7W602k9VkGdxuFvPn";
const BUNDLE_HASH: &str =
    "sha384-wmyclcVGX/WhUkdkATwhaK1X1JtiNrr2EoYJ+diV3vj4v6OC5yCeSu+yW13SYJep";

pub async fn page() -> Response {
    let page = format!(
        "<!doctype html><html lang=en><meta charset=utf-8>\
<meta name=viewport content=\"width=device-width,initial-scale=1\">\
<title>Shelf API</title><link rel=icon href={icon}>\
<link rel=stylesheet href={SWAGGER}/swagger-ui.css integrity={STYLE_HASH} \
crossorigin=anonymous>\
<div id=swagger-ui></div>\
<script src={SWAGGER}/swagger-ui-bundle.js integrity={BUNDLE_HASH} \
crossorigin=anonymous></script>\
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
