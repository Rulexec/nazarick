//! The routes `/v1/<method>`: the methods of the API for the agents (FR-54).
//!
//! Each route is `POST /v1/<method>` with a JSON body. The token is in the header
//! `Authorization: Bearer <token>`. Nazarick never reads a token from a URL or from a body.
//! The admin token of the daemon gives the human identity. The routes of the reads accept no
//! header: the call is then a read without an identity.
//!
//! Each route is one call of [`dispatch`]: the credential, the body, the shared call function
//! of [`crate::calls`] (which runs on the blocking thread pool of Tokio), the response, and the
//! log line. The admin routes use [`dispatch`] with the credential [`Credential::Admin`].

use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header::AUTHORIZATION};
use axum::response::{IntoResponse, Json};
use nazarick_app::{Auth, dto};
use nazarick_core::error::{Error, Result};
use serde_json::Value;

use crate::calls;
use crate::error::error_response;
use crate::{AppState, post_only};

/// The credential that a route accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Credential {
    /// The route needs no credential.
    None,
    /// The admin token gives the human identity. Each other token is the token of an agent.
    /// No header gives the credential of a read without an identity: the API accepts it for
    /// the methods of a read, and it answers `unauthorized` with the reason `missing` for
    /// each other method.
    Any,
    /// Only the admin token is accepted.
    Admin,
}

/// Adds the routes of the methods of the agents.
pub(crate) fn routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/v1/identity", post_only(identity))
        .route("/v1/whoami", post_only(whoami))
        .route("/v1/describe", post_only(describe))
        .route("/v1/create_item", post_only(create_item))
        .route("/v1/update_item", post_only(update_item))
        .route("/v1/delete_item", post_only(delete_item))
        .route("/v1/undelete_item", post_only(undelete_item))
        .route("/v1/list_items", post_only(list_items))
        .route("/v1/get_item", post_only(get_item))
        .route("/v1/item_at_version", post_only(item_at_version))
        .route("/v1/load_skill", post_only(load_skill))
        .route("/v1/graph", post_only(graph))
        .route("/v1/search", post_only(search))
        .route("/v1/ask", post_only(ask))
        .route("/v1/gates", post_only(gates))
        .route("/v1/release_gate", post_only(release_gate))
        .route("/v1/discard_gate", post_only(discard_gate))
        .route("/v1/rename_gate", post_only(rename_gate))
}

async fn identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "identity",
        Credential::None,
        parse::<dto::IdentityRequest>,
        |state, _, request| calls::identity(state, request),
    )
    .await
}

async fn whoami(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "whoami",
        Credential::Any,
        nothing,
        |state, auth, ()| calls::whoami(state, auth),
    )
    .await
}

async fn describe(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "describe",
        Credential::Any,
        nothing,
        |state, auth, ()| calls::describe(state, auth),
    )
    .await
}

async fn create_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "create_item",
        Credential::Any,
        parse::<dto::CreateItemRequest>,
        calls::create_item,
    )
    .await
}

async fn update_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "update_item",
        Credential::Any,
        update_request,
        calls::update_item,
    )
    .await
}

async fn delete_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "delete_item",
        Credential::Any,
        parse::<dto::DeleteItemRequest>,
        calls::delete_item,
    )
    .await
}

async fn undelete_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "undelete_item",
        Credential::Any,
        parse::<dto::UndeleteItemRequest>,
        calls::undelete_item,
    )
    .await
}

async fn list_items(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "list_items",
        Credential::Any,
        parse::<dto::ListItemsRequest>,
        calls::list_items,
    )
    .await
}

async fn get_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "get_item",
        Credential::Any,
        parse::<dto::GetItemRequest>,
        calls::get_item,
    )
    .await
}

async fn item_at_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "item_at_version",
        Credential::Any,
        parse::<dto::ItemAtVersionRequest>,
        calls::item_at_version,
    )
    .await
}

async fn load_skill(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "load_skill",
        Credential::Any,
        parse::<dto::LoadSkillRequest>,
        calls::load_skill,
    )
    .await
}

async fn graph(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "graph",
        Credential::Any,
        parse::<dto::GraphRequest>,
        calls::graph,
    )
    .await
}

async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "search",
        Credential::Any,
        parse::<dto::SearchInput>,
        calls::search,
    )
    .await
}

async fn ask(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "ask",
        Credential::Any,
        parse::<dto::AskInput>,
        calls::ask,
    )
    .await
}

async fn gates(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "gates",
        Credential::Any,
        parse::<dto::GatesRequest>,
        calls::gates,
    )
    .await
}

async fn release_gate(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "release_gate",
        Credential::Any,
        parse::<dto::ReleaseGateRequest>,
        calls::release_gate,
    )
    .await
}

async fn discard_gate(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "discard_gate",
        Credential::Any,
        parse::<dto::DiscardGateRequest>,
        calls::discard_gate,
    )
    .await
}

async fn rename_gate(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    dispatch(
        state,
        headers,
        body,
        "rename_gate",
        Credential::Any,
        parse::<dto::RenameGateRequest>,
        calls::rename_gate,
    )
    .await
}

/// The steps of a route. The function reads the credential, parses the body, calls the API on
/// the blocking thread pool of Tokio (the store is synchronous), makes the response, and writes
/// the log line. The log line has the method, the status, the duration and the caller. It never
/// has the token, the header, the body or the response.
///
/// `call` gets the state, the credential and the request, and gives the JSON of the response.
/// The routes of the agents call the shared functions of [`crate::calls`]; the admin routes
/// call the API directly.
pub(crate) async fn dispatch<R, F, Fut>(
    state: AppState,
    headers: HeaderMap,
    body: Bytes,
    method: &'static str,
    credential: Credential,
    parse: impl FnOnce(&str) -> Result<R>,
    call: F,
) -> crate::error::Reply
where
    R: Send + 'static,
    F: FnOnce(AppState, Auth, R) -> Fut + Send + 'static,
    Fut: Future<Output = Result<Value>> + Send + 'static,
{
    let start = Instant::now();
    let mut caller = "none";
    let reply = match authenticate(&headers, &state, credential) {
        Err(error) => error_response(&error),
        Ok(auth) => {
            if credential != Credential::None {
                caller = match &auth {
                    Auth::Human => "human",
                    Auth::Token(_) => "agent",
                    Auth::Anonymous => "anonymous",
                };
            }
            match parse_body(&body, parse) {
                Err(error) => error_response(&error),
                Ok(request) => match call(state, auth, request).await {
                    Ok(value) => (StatusCode::OK, Json(value)),
                    Err(error) => error_response(&error),
                },
            }
        }
    };
    tracing::info!(
        method,
        status = reply.0.as_u16(),
        duration_ms = start.elapsed().as_millis() as u64,
        caller,
        "rest"
    );
    reply
}

/// The steps of a route on the process of the daemon: the credential `Admin`, then `call`. The
/// route reads no body and does not call the API. `call` gives the JSON of the response. The log
/// line is the line of [`dispatch`].
///
/// The routes are `restart` and `status` in [`crate::admin`].
pub(crate) async fn admin_route<F, Fut>(
    headers: &HeaderMap,
    state: &AppState,
    method: &'static str,
    call: F,
) -> crate::error::Reply
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Value>>,
{
    let start = Instant::now();
    let reply = match authenticate(headers, state, Credential::Admin) {
        Err(error) => error_response(&error),
        Ok(_) => match call().await {
            Ok(value) => (StatusCode::OK, Json(value)),
            Err(error) => error_response(&error),
        },
    };
    tracing::info!(
        method,
        status = reply.0.as_u16(),
        duration_ms = start.elapsed().as_millis() as u64,
        caller = "human",
        "rest"
    );
    reply
}

/// The credential of the request. The token is in the header `Authorization: Bearer <token>`.
/// With the credential `Any`, no header gives the credential of a read without an identity.
/// With the credential `Admin`, no header, or another form, gives `unauthorized` with the
/// reason `missing`.
fn authenticate(headers: &HeaderMap, state: &AppState, credential: Credential) -> Result<Auth> {
    if credential == Credential::None {
        return Ok(Auth::Human);
    }
    let Some(token) = bearer(headers) else {
        return match credential {
            Credential::Any => Ok(Auth::Anonymous),
            _ => Err(Error::unauthorized("missing")),
        };
    };
    match credential {
        Credential::None => Ok(Auth::Human),
        Credential::Any => calls::authenticate(state, Some(token)),
        Credential::Admin if state.admin.verify(token) => Ok(Auth::Human),
        Credential::Admin => Err(Error::unauthorized("not_admin")),
    }
}

/// The token of the header `Authorization: Bearer <token>`, when the header has that form and
/// the token is not empty.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then_some(token)
}

/// The body as the request type. An empty body is `{}`. A body that is not UTF-8 gives
/// `invalid_argument` with the field `body`.
fn parse_body<R>(body: &[u8], parse: impl FnOnce(&str) -> Result<R>) -> Result<R> {
    let text = if body.trim_ascii().is_empty() {
        "{}"
    } else {
        std::str::from_utf8(body).map_err(|_| Error::invalid("body", "The body is not UTF-8"))?
    };
    parse(text)
}

/// Parses the body as the request type `R`. A failure gives `invalid_argument` with the field
/// `body` and the message of serde. The request types refuse unknown fields.
pub(crate) fn parse<R: serde::de::DeserializeOwned>(body: &str) -> Result<R> {
    serde_json::from_str(body).map_err(|error| Error::invalid("body", error.to_string()))
}

/// The body as the request of `update_item`. A failure gives the field `body`, and the index and
/// the name of the operation that failed.
fn update_request(body: &str) -> Result<dto::UpdateItemRequest> {
    serde_json::from_str(body).map_err(|error| dto::body_error(body, error))
}

/// The parser of a route without a request: the route ignores the body.
fn nothing(_: &str) -> Result<()> {
    Ok(())
}
