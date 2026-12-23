use crate::App;
use axum::{
    Router,
    extract::Request,
    middleware::{self, Next},
    response::{Html, Response},
    routing::get,
};
use std::sync::Arc;
pub fn routes() -> Router<Arc<App>> {
    Router::new()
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
    let mut response = next.run(request).await;
    for (key, value) in [
        (
            "content-security-policy",
            "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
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
