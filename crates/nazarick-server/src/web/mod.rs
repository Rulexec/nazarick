//! The web port of the daemon (FR-61): the JSON routes `/api/...` for the frontend, and the
//! files of the frontend from the disk.
//!
//! The router runs on its own listener, `127.0.0.1:<server.web_port>`. It has no route of
//! the API, and the router of the API has no route of the web port. The caller is the human
//! identity: no route needs a token. The port sends no header `Access-Control-Allow-Origin`:
//! thus a page of another origin cannot read the answers in a browser.

mod api;
mod query;
mod views;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::Markup;
use nazarick_app::use_cases::UseCases;
use nazarick_core::error::Result;
use tower_http::services::{ServeDir, ServeFile};

/// The name of the file of the frontend: its presence means that the frontend is built.
const INDEX: &str = "index.html";

/// The state of the handlers of the JSON routes: the use cases of the daemon.
#[derive(Clone)]
pub struct WebState {
    use_cases: Arc<UseCases>,
}

/// Makes the router of the web port, for the use cases `use_cases` and the directory of the
/// files of the frontend `web_dir` (`server.web_dir`).
///
/// The router has two parts:
///
/// - Under `/api`, the JSON routes of [`api::api_router`]. A path under `/api/` that is
///   unknown gives `404` with the JSON error shape, and never a file of the frontend.
/// - For each other path, the files of `web_dir` ([`ServeDir`]). A file that is absent
///   gives `index.html` with the status `200`: `/` and each route of the SPA, for example
///   `/items/7` or `/search`, give the SPA. A file that exists, for example
///   `/assets/app.js`, comes with its content type. A method other than `GET` and `HEAD`
///   gives `405`.
///
/// The router reads the presence of `web_dir/index.html` at its construction. When the file
/// is absent, `/` and each other path give the status `503` with the page of
/// [`views::not_built`]. A build of the frontend after the start of the daemon needs a
/// restart of the daemon.
pub fn web_router(use_cases: Arc<UseCases>, web_dir: PathBuf) -> Router {
    let router = Router::new().nest("/api", api::api_router(WebState { use_cases }));
    // The nest does not match the path `/api/` (the prefix and a slash, nothing else):
    // the route is explicit, with the same `404` as the fallback of the nest.
    let router = router.route("/api/", get(crate::unknown_path));
    if web_dir.join(INDEX).is_file() {
        // `fallback` keeps the status of the file (`200`). `not_found_service` would give
        // `index.html` with the status `404`.
        let index = ServeFile::new(web_dir.join(INDEX));
        router.fallback_service(ServeDir::new(&web_dir).fallback(index))
    } else {
        let directory = web_dir;
        router.fallback(move || async move { not_built(&directory) })
    }
}

/// Calls the use cases on the blocking thread pool of Tokio (the store is synchronous). A
/// panic in the use case gives `internal`.
async fn blocking<T, F>(call: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    match tokio::task::spawn_blocking(call).await {
        Ok(result) => result,
        Err(error) => Err(nazarick_core::error::Error::internal(format!(
            "The web port stopped by a panic: {error}"
        ))),
    }
}

/// Makes the response of a page: the status and HTML.
fn html_response(status: StatusCode, markup: Markup) -> Response {
    let mut response = markup.into_response();
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

/// The page of the status `503` that says that the frontend is not built, for the directory
/// `web_dir`.
fn not_built(web_dir: &Path) -> Response {
    html_response(StatusCode::SERVICE_UNAVAILABLE, views::not_built(web_dir))
}
