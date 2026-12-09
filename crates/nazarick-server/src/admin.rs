//! The routes `/v1/admin/<operation>`: the admin operations (FR-54).
//!
//! Only the admin token is accepted: it is the credential of the human identity. Each other
//! token, also a valid token of an agent, gives `unauthorized` with the reason `not_admin`.
//!
//! The operations are `identity_release`, `history`, `export`, `import`, `restore`, `undo`,
//! `snapshot`, `snapshots`, `purge` and `reload`. `reload` is the only one that is not a
//! method of the `Api`: it is an operation of the daemon, which has the path of its config
//! file (`crate::reload`).
//!
//! The routes `restart` and `status` are on the process of the daemon, not on the API. Their
//! handlers read the handover of the daemon, a layer `Extension` that the daemon adds to its
//! router. Without the layer, the 2 routes give `500`.

use axum::Extension;
use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use nazarick_app::dto;
use nazarick_core::error::{Error, Result};
use serde_json::Value;

use crate::AppState;
use crate::calls;
use crate::handover::Handover;
use crate::post_only;
use crate::rest::{Credential, admin_route, dispatch, parse};

/// Adds the routes of the admin operations.
pub(crate) fn routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/v1/admin/history", post_only(history))
        .route("/v1/admin/identity_release", post_only(identity_release))
        .route("/v1/admin/export", post_only(export))
        .route("/v1/admin/import", post_only(import))
        .route("/v1/admin/restore", post_only(restore))
        .route("/v1/admin/undo", post_only(undo))
        .route("/v1/admin/snapshot", post_only(snapshot))
        .route("/v1/admin/snapshots", post_only(snapshots))
        .route("/v1/admin/purge", post_only(purge))
        .route("/v1/admin/reload", post_only(reload))
        .route("/v1/admin/restart", post_only(restart))
        .route("/v1/admin/status", post_only(status))
}

/// Starts a new process of the daemon on the two listeners of this one. The route answers when
/// the new process has its config and its listeners. Then this process stops its servers, and
/// the caller reads [`status`] until the new process answers.
async fn restart(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(handover): Extension<std::sync::Arc<Handover>>,
) -> impl IntoResponse {
    admin_route(&headers, &state, "restart", move || async move {
        let answer = handover.restart().await?;
        json_of(&answer)
    })
    .await
}

/// The pid of this process and the state of its last restart.
async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(handover): Extension<std::sync::Arc<Handover>>,
) -> impl IntoResponse {
    admin_route(&headers, &state, "status", move || async move {
        json_of(&handover.status())
    })
    .await
}

/// The JSON of an answer of a route on the process of the daemon.
fn json_of<T: serde::Serialize>(answer: &T) -> Result<Value> {
    serde_json::to_value(answer).map_err(Error::internal)
}

/// The reload of the config: the daemon reads its config file again. The call blocks (a file
/// and the lock of the store), thus it runs on the blocking thread pool of Tokio.
async fn reload(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "reload",
        Credential::Admin,
        parse::<dto::EmptyInput>,
        |state, _, _| async move {
            let reload = state
                .reload
                .ok_or_else(|| Error::not_found("operation", "reload"))?;
            let report = tokio::task::spawn_blocking(move || reload.reload())
                .await
                .map_err(|error| {
                    Error::internal(format!("The method reload stopped by a panic: {error}"))
                })??;
            serde_json::to_value(report).map_err(|error| {
                Error::internal(format!("Cannot encode the answer of reload: {error}"))
            })
        },
    )
    .await
}

async fn restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "restore",
        Credential::Admin,
        parse::<dto::RestoreInput>,
        |state, _, request| calls::run(state, "restore", move |api| api.restore(request)),
    )
    .await
}

async fn undo(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "undo",
        Credential::Admin,
        parse::<dto::UndoInput>,
        |state, _, request| calls::run(state, "undo", move |api| api.undo(request)),
    )
    .await
}

async fn snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "snapshot",
        Credential::Admin,
        parse::<dto::EmptyInput>,
        |state, _, _| calls::run(state, "snapshot", move |api| api.snapshot()),
    )
    .await
}

async fn snapshots(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "snapshots",
        Credential::Admin,
        parse::<dto::EmptyInput>,
        |state, _, _| calls::run(state, "snapshots", move |api| api.snapshots()),
    )
    .await
}

async fn purge(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "purge",
        Credential::Admin,
        parse::<dto::PurgeInput>,
        |state, _, request| calls::run(state, "purge", move |api| api.purge(request)),
    )
    .await
}

async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "export",
        Credential::Admin,
        parse::<dto::ExportInput>,
        |state, _, request| calls::run(state, "export", move |api| api.export(request)),
    )
    .await
}

async fn import(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "import",
        Credential::Admin,
        parse::<dto::ImportInput>,
        |state, _, request| calls::run(state, "import", move |api| api.import(request)),
    )
    .await
}

async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "history",
        Credential::Admin,
        parse::<dto::HistoryRequest>,
        |state, _, request| calls::run(state, "history", move |api| api.history(request)),
    )
    .await
}

async fn identity_release(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "identity_release",
        Credential::Admin,
        parse::<dto::IdentityReleaseRequest>,
        |state, _, request| {
            calls::run(state, "identity_release", move |api| {
                api.identity_release(request)
            })
        },
    )
    .await
}
