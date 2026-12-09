//! The shared call functions of REST and MCP: one function for each method of the API of
//! the agents (FR-54, FR-55).
//!
//! [`authenticate`] makes the credential of a token: the admin token of the daemon gives the
//! human identity, each other token is the token of an agent, and no token gives the
//! credential of a read without an identity. The API says whether the method accepts each
//! credential: the methods of a read accept the credential without a token, and each other
//! method gives `unauthorized` with the reason `missing`. Each function takes the state, that
//! credential and the input. It calls the API on the blocking thread pool of Tokio (the store
//! is synchronous) and gives the JSON of the response. The admin operations stay in
//! `admin.rs`: they are never MCP tools.

use std::sync::Arc;

use nazarick_app::api::{Api, Auth};
use nazarick_app::dto;
use nazarick_core::error::{Error, Result};
use serde::Serialize;
use serde_json::{Value, json};

use crate::AppState;

/// The JSON of the response of a method.
pub type Output = Value;

/// The credential of a token. No token gives [`Auth::Anonymous`]: the credential of a read
/// without an identity, which only the methods of a read accept. The admin token gives the
/// human identity. Each other token is the token of an agent: the use case says whether it is
/// valid.
pub(crate) fn authenticate(state: &AppState, token: Option<&str>) -> Result<Auth> {
    match token {
        None => Ok(Auth::Anonymous),
        Some(token) if state.admin.verify(token) => Ok(Auth::Human),
        Some(token) => Ok(Auth::Token(token.to_string())),
    }
}

/// Calls the API on the blocking thread pool of Tokio and gives the JSON of the response.
/// A panic in the use case gives `internal`.
pub(crate) async fn run<T>(
    state: AppState,
    method: &'static str,
    call: impl FnOnce(Arc<dyn Api>) -> Result<T> + Send + 'static,
) -> Result<Value>
where
    T: Serialize + Send + 'static,
{
    let api = state.api.clone();
    let value = match tokio::task::spawn_blocking(move || call(api)).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => return Err(error),
        Err(error) => {
            return Err(Error::internal(format!(
                "The method {method} stopped by a panic: {error}"
            )));
        }
    };
    serde_json::to_value(value)
        .map_err(|error| Error::internal(format!("Cannot encode the answer of {method}: {error}")))
}

/// Makes an identity of an agent and gives its token. The call needs no credential.
pub(crate) async fn identity(state: AppState, request: dto::IdentityRequest) -> Result<Output> {
    run(state, "identity", move |api| api.identity(request)).await
}

/// The identity of the token.
pub(crate) async fn whoami(state: AppState, auth: Auth) -> Result<Output> {
    run(state, "whoami", move |api| api.whoami(&auth)).await
}

/// What this Nazarick knows and what it does.
pub(crate) async fn describe(state: AppState, auth: Auth) -> Result<Output> {
    run(state, "describe", move |api| api.describe(&auth)).await
}

/// Searches the items with a lexical query.
pub(crate) async fn search(
    state: AppState,
    auth: Auth,
    request: dto::SearchInput,
) -> Result<Output> {
    run(state, "search", move |api| api.search(&auth, request)).await
}

/// Answers a question.
pub(crate) async fn ask(state: AppState, auth: Auth, request: dto::AskInput) -> Result<Output> {
    run(state, "ask", move |api| api.ask(&auth, request)).await
}

/// Lists the items of a kind.
pub(crate) async fn list_items(
    state: AppState,
    auth: Auth,
    request: dto::ListItemsRequest,
) -> Result<Output> {
    run(state, "list_items", move |api| {
        api.list_items(&auth, request)
    })
    .await
}

/// Reads one item.
pub(crate) async fn get_item(
    state: AppState,
    auth: Auth,
    request: dto::GetItemRequest,
) -> Result<Output> {
    run(state, "get_item", move |api| api.get_item(&auth, request)).await
}

/// Reads one item as it was at one of its versions.
pub(crate) async fn item_at_version(
    state: AppState,
    auth: Auth,
    request: dto::ItemAtVersionRequest,
) -> Result<Output> {
    run(state, "item_at_version", move |api| {
        api.item_at_version(&auth, request)
    })
    .await
}

/// Reads the page of a skill.
pub(crate) async fn load_skill(
    state: AppState,
    auth: Auth,
    request: dto::LoadSkillRequest,
) -> Result<Output> {
    run(state, "load_skill", move |api| {
        api.load_skill(&auth, request)
    })
    .await
}

/// The items that are reachable from an item.
pub(crate) async fn graph(
    state: AppState,
    auth: Auth,
    request: dto::GraphRequest,
) -> Result<Output> {
    run(state, "graph", move |api| api.graph(&auth, request)).await
}

/// Makes an item.
pub(crate) async fn create_item(
    state: AppState,
    auth: Auth,
    request: dto::CreateItemRequest,
) -> Result<Output> {
    run(state, "create_item", move |api| {
        api.create_item(&auth, request)
    })
    .await
}

/// Applies operations to an item.
pub(crate) async fn update_item(
    state: AppState,
    auth: Auth,
    request: dto::UpdateItemRequest,
) -> Result<Output> {
    run(state, "update_item", move |api| {
        api.update_item(&auth, request)
    })
    .await
}

/// Deletes an item.
pub(crate) async fn delete_item(
    state: AppState,
    auth: Auth,
    request: dto::DeleteItemRequest,
) -> Result<Output> {
    run(state, "delete_item", move |api| {
        api.delete_item(&auth, request)
    })
    .await
}

/// Restores a deleted item.
pub(crate) async fn undelete_item(
    state: AppState,
    auth: Auth,
    request: dto::UndeleteItemRequest,
) -> Result<Output> {
    run(state, "undelete_item", move |api| {
        api.undelete_item(&auth, request)
    })
    .await
}

/// Lists the gates.
pub(crate) async fn gates(
    state: AppState,
    auth: Auth,
    request: dto::GatesRequest,
) -> Result<Output> {
    run(state, "gates", move |api| api.gates(&auth, request)).await
}

/// Releases gates.
pub(crate) async fn release_gate(
    state: AppState,
    auth: Auth,
    request: dto::ReleaseGateRequest,
) -> Result<Output> {
    run(state, "release_gate", move |api| {
        api.release_gate(&auth, request)
    })
    .await
}

/// Discards gates, and lists or deletes their blocks.
pub(crate) async fn discard_gate(
    state: AppState,
    auth: Auth,
    request: dto::DiscardGateRequest,
) -> Result<Output> {
    run(state, "discard_gate", move |api| {
        api.discard_gate(&auth, request)
    })
    .await
}

/// Renames a gate.
pub(crate) async fn rename_gate(
    state: AppState,
    auth: Auth,
    request: dto::RenameGateRequest,
) -> Result<Output> {
    run(state, "rename_gate", move |api| {
        api.rename_gate(&auth, request)
    })
    .await
}

/// The body of an error for a client: `{error: {code, message, details}}` (FR-54).
pub(crate) fn error_body(error: &Error) -> Value {
    json!({ "error": error })
}
