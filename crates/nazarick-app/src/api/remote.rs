//! [`RemoteApi`]: the `Api` that sends HTTP requests to the daemon.
//!
//! Each method is one POST to the daemon. The body is the JSON of the request, and the answer
//! is the JSON of the result. An error of the daemon is the body `{error: {code, message,
//! details}}`; [`error_from_body`] makes the [`Error`] of it.

use std::time::Duration;

use nazarick_core::error::{Error, ErrorCode, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::Agent;

use crate::api::{Api, Auth};
use crate::dto::{
    AskAnswer, AskInput, CreateItemRequest, DeleteItemRequest, DescribeOutput, DiscardGateRequest,
    DiscardGateResponse, ExportInput, ExportReport, GatesRequest, GatesResponse, GetItemRequest,
    GetItemResponse, GraphRequest, GraphResponse, HistoryRequest, HistoryResponse,
    IdentityReleaseRequest, IdentityReleaseResponse, IdentityRequest, IdentityResponse,
    IdentityView, ImportInput, ImportReport, ItemAtVersionRequest, ItemFull, ListItemsRequest,
    ListItemsResponse, LoadSkillRequest, LoadSkillResponse, PurgeAnswer, PurgeInput,
    ReleaseGateRequest, ReleaseGateResponse, ReloadReport, RenameGateRequest, RenameGateResponse,
    RestartAnswer, RestoreAnswer, RestoreInput, SearchInput, SearchResults, SnapshotView,
    SnapshotsResponse, StatusAnswer, UndeleteItemRequest, UndoAnswer, UndoInput, UpdateItemRequest,
};

/// The only origin that the CLI accepts for the daemon. The daemon listens on `127.0.0.1`
/// only (FR-15).
const LOCAL_ORIGIN: &str = "http://127.0.0.1:";

/// The time limit of one call to the daemon.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// The `Api` that sends one HTTP request to the daemon for each method. The CLI always uses
/// it: each command is a client of the daemon (FR-15).
pub struct RemoteApi {
    agent: Agent,
    base_url: String,
    admin_token: String,
}

impl RemoteApi {
    /// Makes the `Api` on the daemon at `base_url`. The form of `base_url` is
    /// `http://127.0.0.1:<port>`; a slash at the end is accepted and removed. The admin token
    /// is the token of the human identity.
    pub fn new(base_url: &str, admin_token: &str) -> Result<RemoteApi> {
        let base_url = base_url.trim_end_matches('/');
        let port = base_url.strip_prefix(LOCAL_ORIGIN).ok_or_else(|| {
            Error::invalid(
                "base_url",
                format!("The base URL must start with {LOCAL_ORIGIN}."),
            )
        })?;
        port.parse::<u16>().map_err(|_| {
            Error::invalid(
                "base_url",
                format!("The port of the base URL is not a port number: {port}."),
            )
        })?;
        let agent: Agent = Agent::config_builder()
            .timeout_global(Some(CALL_TIMEOUT))
            .http_status_as_error(false)
            // Nazarick talks only to 127.0.0.1. The admin token must not go to a proxy.
            .proxy(None)
            .build()
            .into();
        Ok(RemoteApi {
            agent,
            base_url: base_url.to_string(),
            admin_token: admin_token.to_string(),
        })
    }

    /// The base URL, without a slash at the end.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The admin operation `reload`: the daemon reads its config file again. The result has
    /// the keys that the reload applied and the keys that need a restart of the daemon.
    ///
    /// The method is not in the [`Api`] trait: the operation is an operation of the daemon,
    /// which has the path of its config file. `DirectApi` has no file to read.
    pub fn reload(&self) -> Result<ReloadReport> {
        self.post(Some(&self.admin_token), "/v1/admin/reload", &json!({}))
    }

    /// The token of the header of a credential: the token of the agent, or the admin token for
    /// the human identity. A read without an identity has no token: the request has no header.
    fn token<'a>(&'a self, auth: &'a Auth) -> Option<&'a str> {
        match auth {
            Auth::Human => Some(&self.admin_token),
            Auth::Token(token) => Some(token),
            Auth::Anonymous => None,
        }
    }

    /// Sends one POST to `path` with the JSON `body`. `token` is the token of the header
    /// `Authorization`; `None` sends no header. The JSON of the answer is the result.
    fn post<Req: Serialize, T: DeserializeOwned>(
        &self,
        token: Option<&str>,
        path: &str,
        body: &Req,
    ) -> Result<T> {
        let mut request = self.agent.post(format!("{}{path}", self.base_url));
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response = request
            .send_json(body)
            .map_err(|error| transport_error(&self.base_url, &error))?;
        let status = response.status().as_u16();
        let value: Value = response
            .body_mut()
            .read_json()
            .map_err(|error| Error::internal(format!("HTTP {status}: {error}")))?;
        if status < 300 {
            serde_json::from_value(value).map_err(|error| {
                Error::internal(format!(
                    "HTTP {status}: the body is not the expected JSON: {error}"
                ))
            })
        } else {
            Err(error_from_body(status, &value))
        }
    }
}

impl Api for RemoteApi {
    fn identity(&self, request: IdentityRequest) -> Result<IdentityResponse> {
        self.post(None, "/v1/identity", &request)
    }

    fn whoami(&self, auth: &Auth) -> Result<IdentityView> {
        self.post(self.token(auth), "/v1/whoami", &json!({}))
    }

    fn describe(&self, auth: &Auth) -> Result<DescribeOutput> {
        self.post(self.token(auth), "/v1/describe", &json!({}))
    }

    fn create_item(&self, auth: &Auth, request: CreateItemRequest) -> Result<ItemFull> {
        self.post(self.token(auth), "/v1/create_item", &request)
    }

    fn update_item(&self, auth: &Auth, request: UpdateItemRequest) -> Result<ItemFull> {
        self.post(self.token(auth), "/v1/update_item", &request)
    }

    fn delete_item(&self, auth: &Auth, request: DeleteItemRequest) -> Result<ItemFull> {
        self.post(self.token(auth), "/v1/delete_item", &request)
    }

    fn undelete_item(&self, auth: &Auth, request: UndeleteItemRequest) -> Result<ItemFull> {
        self.post(self.token(auth), "/v1/undelete_item", &request)
    }

    fn list_items(&self, auth: &Auth, request: ListItemsRequest) -> Result<ListItemsResponse> {
        self.post(self.token(auth), "/v1/list_items", &request)
    }

    fn get_item(&self, auth: &Auth, request: GetItemRequest) -> Result<GetItemResponse> {
        self.post(self.token(auth), "/v1/get_item", &request)
    }

    fn load_skill(&self, auth: &Auth, request: LoadSkillRequest) -> Result<LoadSkillResponse> {
        self.post(self.token(auth), "/v1/load_skill", &request)
    }

    fn item_at_version(&self, auth: &Auth, request: ItemAtVersionRequest) -> Result<ItemFull> {
        self.post(self.token(auth), "/v1/item_at_version", &request)
    }

    fn graph(&self, auth: &Auth, request: GraphRequest) -> Result<GraphResponse> {
        self.post(self.token(auth), "/v1/graph", &request)
    }

    fn search(&self, auth: &Auth, request: SearchInput) -> Result<SearchResults> {
        self.post(self.token(auth), "/v1/search", &request)
    }

    fn ask(&self, auth: &Auth, request: AskInput) -> Result<AskAnswer> {
        self.post(self.token(auth), "/v1/ask", &request)
    }

    fn gates(&self, auth: &Auth, request: GatesRequest) -> Result<GatesResponse> {
        self.post(self.token(auth), "/v1/gates", &request)
    }

    fn release_gate(
        &self,
        auth: &Auth,
        request: ReleaseGateRequest,
    ) -> Result<ReleaseGateResponse> {
        self.post(self.token(auth), "/v1/release_gate", &request)
    }

    fn discard_gate(
        &self,
        auth: &Auth,
        request: DiscardGateRequest,
    ) -> Result<DiscardGateResponse> {
        self.post(self.token(auth), "/v1/discard_gate", &request)
    }

    fn rename_gate(&self, auth: &Auth, request: RenameGateRequest) -> Result<RenameGateResponse> {
        self.post(self.token(auth), "/v1/rename_gate", &request)
    }

    fn history(&self, request: HistoryRequest) -> Result<HistoryResponse> {
        self.post(Some(&self.admin_token), "/v1/admin/history", &request)
    }

    fn identity_release(&self, request: IdentityReleaseRequest) -> Result<IdentityReleaseResponse> {
        self.post(
            Some(&self.admin_token),
            "/v1/admin/identity_release",
            &request,
        )
    }

    fn export(&self, request: ExportInput) -> Result<ExportReport> {
        self.post(Some(&self.admin_token), "/v1/admin/export", &request)
    }

    fn import(&self, request: ImportInput) -> Result<ImportReport> {
        self.post(Some(&self.admin_token), "/v1/admin/import", &request)
    }

    fn restore(&self, request: RestoreInput) -> Result<RestoreAnswer> {
        self.post(Some(&self.admin_token), "/v1/admin/restore", &request)
    }

    fn undo(&self, request: UndoInput) -> Result<UndoAnswer> {
        self.post(Some(&self.admin_token), "/v1/admin/undo", &request)
    }

    fn snapshot(&self) -> Result<SnapshotView> {
        self.post(Some(&self.admin_token), "/v1/admin/snapshot", &json!({}))
    }

    fn snapshots(&self) -> Result<SnapshotsResponse> {
        self.post(Some(&self.admin_token), "/v1/admin/snapshots", &json!({}))
    }

    fn purge(&self, request: PurgeInput) -> Result<PurgeAnswer> {
        self.post(Some(&self.admin_token), "/v1/admin/purge", &request)
    }

    fn restart(&self) -> Result<RestartAnswer> {
        self.post(Some(&self.admin_token), "/v1/admin/restart", &json!({}))
    }

    fn status(&self) -> Result<StatusAnswer> {
        self.post(Some(&self.admin_token), "/v1/admin/status", &json!({}))
    }
}

/// Makes the `unavailable` error of a failure of the transport: the daemon does not answer.
/// `base_url` has no slash at the end. The other errors of ureq stay `internal`.
fn transport_error(base_url: &str, error: &ureq::Error) -> Error {
    if !is_transport_failure(error) {
        return Error::internal(error);
    }
    let address = base_url.strip_prefix("http://").unwrap_or(base_url);
    Error::unavailable(
        address,
        format!(
            "nazarick-ctl serve does not answer on {address}: {error}. Start it with: nazarick-ctl serve"
        ),
    )
}

/// `true` when the error of ureq is a failure of the transport: the daemon did not answer.
fn is_transport_failure(error: &ureq::Error) -> bool {
    matches!(
        error,
        ureq::Error::Io(_)
            | ureq::Error::Timeout(_)
            | ureq::Error::ConnectionFailed
            | ureq::Error::HostNotFound
            | ureq::Error::Protocol(_)
    )
}

/// Makes the error of the body of a response with the status `status`. The body has the form
/// `{error: {code, message, details}}`. A body of another form gives an `internal` error with
/// the status and the body.
pub(crate) fn error_from_body(status: u16, body: &Value) -> Error {
    let error = body.get("error");
    let code = error
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
        .and_then(ErrorCode::parse);
    let message = error
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str);
    match (code, message) {
        (Some(code), Some(message)) => {
            let details = error
                .and_then(|error| error.get("details"))
                .cloned()
                .unwrap_or(Value::Null);
            Error::new(code, message, details)
        }
        _ => Error::internal(format!("HTTP {status}: {body}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_body_keeps_its_code_message_and_details() {
        let error = error_from_body(
            409,
            &json!({
                "error": {
                    "code": "conflict",
                    "message": "Conflict: the current version is 3",
                    "details": { "current_version": 3 },
                },
            }),
        );
        assert_eq!(error, Error::conflict(3));

        let error = error_from_body(
            401,
            &json!({ "error": { "code": "unauthorized", "message": "x", "details": null } }),
        );
        assert_eq!(error.code, ErrorCode::Unauthorized);
        assert_eq!(error.message, "x");
        assert_eq!(error.details, Value::Null);
    }

    #[test]
    fn a_body_of_another_form_is_an_internal_error_with_the_status() {
        let bodies = [
            json!({}),
            json!({ "error": "unauthorized" }),
            json!({ "error": { "code": "unknown", "message": "x", "details": null } }),
            json!({ "error": { "code": "internal" } }),
            json!({ "message": "no error wrapper" }),
            json!(null),
            json!("error"),
        ];
        for body in &bodies {
            let error = error_from_body(503, body);
            assert_eq!(error.code, ErrorCode::Internal, "{body}");
            assert!(error.message.contains("503"), "{body}");
        }
    }

    #[test]
    fn a_failure_of_the_transport_is_known_and_another_error_is_not() {
        assert!(is_transport_failure(&ureq::Error::ConnectionFailed));
        assert!(is_transport_failure(&ureq::Error::HostNotFound));
        assert!(!is_transport_failure(&ureq::Error::TooManyRedirects));
    }
}
