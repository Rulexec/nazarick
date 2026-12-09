//! The `Api` trait: the interface of the commands, with its two implementations.
//!
//! The CLI uses only [`RemoteApi`] (FR-15): each command sends its requests to the daemon.
//! The daemon uses [`DirectApi`]. [`DirectApi`] calls the use cases, and [`RemoteApi`] sends
//! one HTTP request for each method. Both give the same types and the same errors.
//!
//! [`Auth`] is the credential of a call: the human identity, the token of an agent, or a
//! read without an identity.

mod direct;
mod remote;

use nazarick_core::error::Result;

use crate::dto::{
    AskAnswer, AskInput, CreateItemRequest, DeleteItemRequest, DescribeOutput, DiscardGateRequest,
    DiscardGateResponse, ExportInput, ExportReport, GatesRequest, GatesResponse, GetItemRequest,
    GetItemResponse, GraphRequest, GraphResponse, HistoryRequest, HistoryResponse,
    IdentityReleaseRequest, IdentityReleaseResponse, IdentityRequest, IdentityResponse,
    IdentityView, ImportInput, ImportReport, ItemAtVersionRequest, ItemFull, ListItemsRequest,
    ListItemsResponse, LoadSkillRequest, LoadSkillResponse, PurgeAnswer, PurgeInput,
    ReleaseGateRequest, ReleaseGateResponse, RenameGateRequest, RenameGateResponse, RestartAnswer,
    RestoreAnswer, RestoreInput, SearchInput, SearchResults, SnapshotView, SnapshotsResponse,
    StatusAnswer, UndeleteItemRequest, UndoAnswer, UndoInput, UpdateItemRequest,
};

pub use direct::DirectApi;
pub use remote::RemoteApi;

/// The credential of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// The human identity: a call with the admin token of the daemon.
    Human,
    /// The token of an agent.
    Token(String),
    /// A read without an identity: no token. Only the methods of a read accept it (the tools
    /// of [`crate::use_cases::describe::READ_TOOLS`]); each other method gives `unauthorized`
    /// with the reason `missing`.
    Anonymous,
}

/// The API of Nazarick.
///
/// The agent methods take the credential of the call. A missing, unknown, released or expired
/// token gives `unauthorized` (FR-13). The methods of a read (`describe`, `search`, `ask`,
/// `list_items`, `get_item`, `graph` and `load_skill`) accept [`Auth::Anonymous`] too: the
/// caller reads with the view of the human, and does not see the items of the projects that
/// refuse the reads without an identity. The admin operations are the operations of the human
/// identity: they need the admin token of the daemon.
pub trait Api: Send + Sync {
    /// Makes the identity of an agent and gives its token.
    fn identity(&self, request: IdentityRequest) -> Result<IdentityResponse>;
    /// The identity of the credential.
    fn whoami(&self, auth: &Auth) -> Result<IdentityView>;
    /// What this Nazarick knows and what it does.
    fn describe(&self, auth: &Auth) -> Result<DescribeOutput>;
    /// Makes an item.
    fn create_item(&self, auth: &Auth, request: CreateItemRequest) -> Result<ItemFull>;
    /// Applies operations to an item.
    fn update_item(&self, auth: &Auth, request: UpdateItemRequest) -> Result<ItemFull>;
    /// Deletes an item.
    fn delete_item(&self, auth: &Auth, request: DeleteItemRequest) -> Result<ItemFull>;
    /// Restores a deleted item.
    fn undelete_item(&self, auth: &Auth, request: UndeleteItemRequest) -> Result<ItemFull>;
    /// Lists the items of a kind.
    fn list_items(&self, auth: &Auth, request: ListItemsRequest) -> Result<ListItemsResponse>;
    /// Reads one item.
    fn get_item(&self, auth: &Auth, request: GetItemRequest) -> Result<GetItemResponse>;
    /// Reads the page of a skill, with no marker line and without the blocks that are phantom
    /// for the caller.
    fn load_skill(&self, auth: &Auth, request: LoadSkillRequest) -> Result<LoadSkillResponse>;
    /// The item as it was at one of its versions.
    fn item_at_version(&self, auth: &Auth, request: ItemAtVersionRequest) -> Result<ItemFull>;
    /// The items that are reachable from an item, and the relations between them.
    fn graph(&self, auth: &Auth, request: GraphRequest) -> Result<GraphResponse>;
    /// Searches the items with a lexical query.
    fn search(&self, auth: &Auth, request: SearchInput) -> Result<SearchResults>;
    /// Answers a question.
    fn ask(&self, auth: &Auth, request: AskInput) -> Result<AskAnswer>;
    /// Lists the gates.
    fn gates(&self, auth: &Auth, request: GatesRequest) -> Result<GatesResponse>;
    /// Releases gates.
    fn release_gate(&self, auth: &Auth, request: ReleaseGateRequest)
    -> Result<ReleaseGateResponse>;
    /// Discards gates, and lists or deletes their blocks.
    fn discard_gate(&self, auth: &Auth, request: DiscardGateRequest)
    -> Result<DiscardGateResponse>;
    /// Renames a gate.
    fn rename_gate(&self, auth: &Auth, request: RenameGateRequest) -> Result<RenameGateResponse>;

    // The admin operations: the human identity always.
    /// The entries of the history, the newest entry first.
    fn history(&self, request: HistoryRequest) -> Result<HistoryResponse>;
    /// Releases the identities of a name, or the identity of a token.
    fn identity_release(&self, request: IdentityReleaseRequest) -> Result<IdentityReleaseResponse>;
    /// Exports the items to the files of a profile (FR-48).
    fn export(&self, request: ExportInput) -> Result<ExportReport>;
    /// Imports the files of a source `nazarick-full` (FR-43, FR-46).
    fn import(&self, request: ImportInput) -> Result<ImportReport>;
    /// Restores the state of the items at a time (FR-62).
    fn restore(&self, request: RestoreInput) -> Result<RestoreAnswer>;
    /// Reverses the history entries of one identity (FR-63).
    fn undo(&self, request: UndoInput) -> Result<UndoAnswer>;
    /// Makes a snapshot with the reason `manual` (FR-64).
    fn snapshot(&self) -> Result<SnapshotView>;
    /// Lists the snapshots, the newest first (FR-64).
    fn snapshots(&self) -> Result<SnapshotsResponse>;
    /// Removes the deleted items, with `apply` (FR-66).
    fn purge(&self, request: PurgeInput) -> Result<PurgeAnswer>;

    // The operations on the process of the daemon: the human identity always. They are not
    // use cases: `DirectApi` does not apply `restart`.
    /// Starts a new process of the daemon on the two listeners of this one. The daemon answers
    /// when the new process has its listeners. Only the daemon applies it.
    fn restart(&self) -> Result<RestartAnswer>;
    /// The pid of the process of the daemon and the state of its last restart.
    fn status(&self) -> Result<StatusAnswer>;
}
