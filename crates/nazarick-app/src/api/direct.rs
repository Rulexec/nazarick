//! [`DirectApi`]: the `Api` that calls the use cases on the database file.

use std::sync::Arc;

use nazarick_core::error::{Error, Result};

use crate::api::{Api, Auth};
use crate::caller::Caller;
use crate::dto::{
    AskAnswer, AskInput, CreateItemRequest, DeleteItemRequest, DescribeOutput, DiscardGateRequest,
    DiscardGateResponse, ExportInput, ExportReport, GatesRequest, GatesResponse, GetItemRequest,
    GetItemResponse, GraphRequest, GraphResponse, HistoryRequest, HistoryResponse,
    IdentityReleaseRequest, IdentityReleaseResponse, IdentityRequest, IdentityResponse,
    IdentityView, ImportInput, ImportReport, ItemAtVersionRequest, ItemFull, ListItemsRequest,
    ListItemsResponse, LoadSkillRequest, LoadSkillResponse, PurgeAnswer, PurgeInput,
    ReleaseGateRequest, ReleaseGateResponse, RenameGateRequest, RenameGateResponse, RestartAnswer,
    RestartState, RestartView, RestoreAnswer, RestoreInput, SearchInput, SearchResults,
    SnapshotView, SnapshotsResponse, StatusAnswer, UndeleteItemRequest, UndoAnswer, UndoInput,
    UpdateItemRequest,
};
use crate::use_cases::UseCases;
use crate::use_cases::auth::authenticate;

/// The `Api` that calls the use cases on the database file. The CLI uses it when the daemon
/// does not run (FR-15). The use cases are behind an [`Arc`], because the CLI and the daemon
/// can share them.
///
/// This `Api` is the one place of the rule of the credential without a token: the methods of
/// a read accept [`Auth::Anonymous`] ([`DirectApi::reader`]), and each other method refuses it
/// with `unauthorized` and the reason `missing` ([`DirectApi::caller`]).
pub struct DirectApi {
    app: Arc<UseCases>,
}

impl DirectApi {
    /// Makes the `Api` on the use cases `app`.
    pub fn new(app: Arc<UseCases>) -> DirectApi {
        DirectApi { app }
    }

    /// The use cases.
    pub fn app(&self) -> &UseCases {
        &self.app
    }

    /// The caller of a credential for a method that needs an identity: the human identity, or
    /// the identity of the token. A read without an identity gives `unauthorized` with the
    /// reason `missing`: the method is a write, or it is about the identity of the token.
    fn caller(&self, auth: &Auth) -> Result<Caller> {
        match auth {
            Auth::Human => Ok(Caller::Human),
            Auth::Token(token) => authenticate(&self.app, token),
            Auth::Anonymous => Err(Error::unauthorized("missing")),
        }
    }

    /// The caller of a credential for a method of a read: the caller of [`Self::caller`], or
    /// the caller of a read without an identity. That caller has the view of the human, and
    /// does not see the items of the projects that refuse the reads without an identity
    /// (`projects.<name>.anonymous_reads`).
    fn reader(&self, auth: &Auth) -> Result<Caller> {
        match auth {
            Auth::Anonymous => Ok(Caller::anonymous(&self.app.current().config)),
            _ => self.caller(auth),
        }
    }
}

impl Api for DirectApi {
    fn identity(&self, request: IdentityRequest) -> Result<IdentityResponse> {
        self.app.identity(request)
    }

    fn whoami(&self, auth: &Auth) -> Result<IdentityView> {
        self.app.whoami(&self.caller(auth)?)
    }

    fn describe(&self, auth: &Auth) -> Result<DescribeOutput> {
        self.reader(auth)?;
        self.app.describe()
    }

    fn create_item(&self, auth: &Auth, request: CreateItemRequest) -> Result<ItemFull> {
        self.app.create_item(&self.caller(auth)?, request)
    }

    fn update_item(&self, auth: &Auth, request: UpdateItemRequest) -> Result<ItemFull> {
        self.app.update_item(&self.caller(auth)?, request)
    }

    fn delete_item(&self, auth: &Auth, request: DeleteItemRequest) -> Result<ItemFull> {
        self.app.delete_item(&self.caller(auth)?, request)
    }

    fn undelete_item(&self, auth: &Auth, request: UndeleteItemRequest) -> Result<ItemFull> {
        self.app.undelete_item(&self.caller(auth)?, request)
    }

    fn list_items(&self, auth: &Auth, request: ListItemsRequest) -> Result<ListItemsResponse> {
        self.app.list_items(&self.reader(auth)?, request)
    }

    fn get_item(&self, auth: &Auth, request: GetItemRequest) -> Result<GetItemResponse> {
        self.app.get_item(&self.reader(auth)?, request)
    }

    fn load_skill(&self, auth: &Auth, request: LoadSkillRequest) -> Result<LoadSkillResponse> {
        self.app.load_skill(&self.reader(auth)?, request)
    }

    fn item_at_version(&self, auth: &Auth, request: ItemAtVersionRequest) -> Result<ItemFull> {
        self.caller(auth)?;
        self.app.item_at_version(request)
    }

    fn graph(&self, auth: &Auth, request: GraphRequest) -> Result<GraphResponse> {
        self.app.graph(&self.reader(auth)?, request)
    }

    fn search(&self, auth: &Auth, request: SearchInput) -> Result<SearchResults> {
        self.app.search(&self.reader(auth)?, request)
    }

    fn ask(&self, auth: &Auth, request: AskInput) -> Result<AskAnswer> {
        self.app.ask(&self.reader(auth)?, request)
    }

    fn gates(&self, auth: &Auth, request: GatesRequest) -> Result<GatesResponse> {
        self.caller(auth)?;
        self.app.gates(request)
    }

    fn release_gate(
        &self,
        auth: &Auth,
        request: ReleaseGateRequest,
    ) -> Result<ReleaseGateResponse> {
        self.app.release_gate(&self.caller(auth)?, &request.gates)
    }

    fn discard_gate(
        &self,
        auth: &Auth,
        request: DiscardGateRequest,
    ) -> Result<DiscardGateResponse> {
        self.app
            .discard_gate(&self.caller(auth)?, &request.gates, request.dry_run)
    }

    fn rename_gate(&self, auth: &Auth, request: RenameGateRequest) -> Result<RenameGateResponse> {
        self.app
            .rename_gate(&self.caller(auth)?, &request.from, &request.to)
    }

    fn history(&self, request: HistoryRequest) -> Result<HistoryResponse> {
        self.app.history(request)
    }

    fn identity_release(&self, request: IdentityReleaseRequest) -> Result<IdentityReleaseResponse> {
        self.app.identity_release(&Caller::Human, request)
    }

    fn export(&self, request: ExportInput) -> Result<ExportReport> {
        self.app.export(&request.profile, request.options())
    }

    fn import(&self, request: ImportInput) -> Result<ImportReport> {
        self.app.import(&request.source, request.options())
    }

    fn restore(&self, request: RestoreInput) -> Result<RestoreAnswer> {
        self.app.restore(request)
    }

    fn undo(&self, request: UndoInput) -> Result<UndoAnswer> {
        self.app.undo(request)
    }

    fn snapshot(&self) -> Result<SnapshotView> {
        self.app.snapshot()
    }

    fn snapshots(&self) -> Result<SnapshotsResponse> {
        Ok(SnapshotsResponse {
            snapshots: self.app.snapshots()?,
        })
    }

    fn purge(&self, request: PurgeInput) -> Result<PurgeAnswer> {
        self.app.purge(request)
    }

    fn restart(&self) -> Result<RestartAnswer> {
        // A restart is a matter of the daemon: the route calls its handover, not this API.
        Err(Error::internal(
            "The operation `restart` needs the daemon: it is not a use case.",
        ))
    }

    fn status(&self) -> Result<StatusAnswer> {
        Ok(StatusAnswer {
            pid: std::process::id(),
            restart: RestartView {
                state: RestartState::Idle,
                error: None,
            },
        })
    }
}
