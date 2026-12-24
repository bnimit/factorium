use crate::App;
use axum::{
    Router,
    extract::Request,
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
};
use std::sync::Arc;
fn asset(file: &str) -> Result<String, axum::http::StatusCode> {
    let root = if cfg!(debug_assertions) {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/console/dist")
    } else {
        "/opt/factorium"
    };
    std::fs::read_to_string(format!("{root}/{file}"))
        .map_err(|_| axum::http::StatusCode::SERVICE_UNAVAILABLE)
}
pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/prompts",get(||async{Html(include_str!("../web/prompts.html"))}))
        .route("/prompts.js",get(||async{([("content-type","text/javascript")],include_str!("../web/prompts.js"))}))
        .route("/products",get(||async{Html(r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Factorium · Product workspace</title><link rel="stylesheet" href="/products.css"><script defer src="/products.js"></script></head><body><div id="root">Opening workspace…</div></body></html>"#)}))
        .route("/products.js",get(||async{([("content-type","text/javascript")],asset("products.js"))}))
        .route("/products.css",get(||async{([("content-type","text/css")],asset("products.css"))}))
        .route(
            "/discovery",
            get(|| async { Html(include_str!("../web/discovery.html")) }),
        )
        .route(
            "/discovery.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/discovery.js"),
                )
            }),
        )
        .route(
            "/settings",
            get(|| async { Html(include_str!("../web/settings.html")) }),
        )
        .route(
            "/settings.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/settings.css"),
                )
            }),
        )
        .route(
            "/settings.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/settings.js"),
                )
            }),
        )
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/pilot.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/pilot.css"),
                )
            }),
        )
        .route(
            "/pilot.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/pilot.js"),
                )
            }),
        )
}
pub fn secure(router: Router) -> Router {
    router.layer(middleware::from_fn(headers))
}
async fn headers(request: Request, next: Next) -> Response {
    let products = request.uri().path() == "/products";
    let mut response = next.run(request).await;
    for (key, value) in [
        (
            "content-security-policy",
            if products {
                "default-src 'none'; img-src data:; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            } else {
                "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            },
        ),
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("cross-origin-resource-policy", "same-origin"),
    ] {
        response
            .headers_mut()
            .insert(key, axum::http::HeaderValue::from_static(value));
    }
    response
}
