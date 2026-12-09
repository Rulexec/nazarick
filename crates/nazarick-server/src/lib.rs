//! The server of Nazarick: the REST API, the admin routes, MCP, the web page and the start of
//! the daemon.
//!
//! The daemon `nazarick-ctl serve` listens on the local host.

use std::sync::Arc;

use axum::Router;
use axum::handler::Handler;
use axum::response::IntoResponse;
use axum::routing::{MethodRouter, post};
use nazarick_app::api::Api;

pub mod admin;
pub mod auth;
pub mod calls;
pub mod daemon;
pub mod error;
pub mod handover;
pub mod mcp;
pub mod reload;
pub mod rest;
pub mod web;

use crate::auth::AdminToken;
use crate::error::not_found_response;
use crate::reload::ConfigReload;

/// The state of the handlers of the router.
#[derive(Clone)]
pub struct AppState {
    /// The API: the use cases of the daemon.
    pub api: Arc<dyn Api>,
    /// The admin token: the credential of the human identity.
    pub admin: AdminToken,
    /// The reload of the config. `None` when the daemon started with no config file: then the
    /// route `/v1/admin/reload` gives `not_found` for the operation.
    pub reload: Option<Arc<ConfigReload>>,
}

/// Makes the router of a daemon that has no config file: [`router_with_reload`] with `None`.
pub fn router(api: Arc<dyn Api>, admin: AdminToken) -> Router {
    router_with_reload(api, admin, None)
}

/// Makes the router of the daemon: the routes `/v1/<method>`, the admin routes
/// `/v1/admin/<operation>`, the MCP endpoint `/mcp`, and the response `404` for each other
/// request. A request with a method other than `POST` on a REST route gives the same response.
///
/// `reload` is the reload of the config ([`ConfigReload`]). `None` when the daemon has no
/// config file.
pub fn router_with_reload(
    api: Arc<dyn Api>,
    admin: AdminToken,
    reload: Option<Arc<ConfigReload>>,
) -> Router {
    let state = AppState { api, admin, reload };
    admin::routes(rest::routes(mcp::route(Router::new(), &state)))
        .fallback(unknown_path)
        .with_state(state)
}

/// The response for a request to an unknown path: `404` with the error shape.
pub(crate) async fn unknown_path() -> impl IntoResponse {
    not_found_response("unknown path")
}

/// A route that accepts `POST` only. A request with another method gives the response of an
/// unknown path.
pub(crate) fn post_only<H, T>(handler: H) -> MethodRouter<AppState>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    post(handler).fallback(unknown_path)
}
