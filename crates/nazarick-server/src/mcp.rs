//! The MCP endpoint `POST /mcp` (FR-55): the 17 tools of Nazarick on Streamable HTTP.
//!
//! Each tool is one shared call function of [`crate::calls`]: the 2 interfaces (REST and MCP)
//! agree on each rule. The token is in the argument `token` of the tool only: the service does
//! not read the header `Authorization`. The argument is necessary on each tool except
//! `identity` and the tools of a read (`READ_TOOLS`): a call with no token is a read without
//! an identity. No admin operation is a tool.
//!
//! The result of a tool has `structured_content` (the JSON of the response) and `content` (the
//! same JSON as text). The error of a tool has `is_error: true` and `structured_content` =
//! `{error: {code, message, details}}`, with the same JSON as text in `content`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use nazarick_app::api::Auth;
use nazarick_app::dto::{ItemFormat, Operation, RelationInput, Sort};
use nazarick_app::use_cases::describe::READ_TOOLS;
use nazarick_core::error::{Error, Result as Answer};
use nazarick_core::model::{GateState, ItemId, Kind, RelatedTo, Status, StatusFilter};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, ListToolsResult, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::schemars::{JsonSchema, Schema};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleServer, tool, tool_handler, tool_router};
use serde::Deserialize;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::map::Entry;
use serde_json::{Value, json};

use crate::AppState;
use crate::calls;

/// The name of the server in the result of `initialize`.
const SERVER_NAME: &str = "nazarick";

/// Adds the MCP endpoint to the router: `/mcp` with the Streamable HTTP service and the
/// local session manager. The mode is stateful (`legacy_session_mode`, the default of rmcp):
/// `initialize` makes a session for the client, and the next requests carry its id.
pub(crate) fn route(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    let state = state.clone();
    let service = StreamableHttpService::new(
        move || Ok(NazarickTools::new(state.clone())),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );
    router.route_service("/mcp", service)
}

/// The handler of MCP: the 17 tools. The names and the order agree with `describe::TOOLS`.
#[derive(Clone)]
struct NazarickTools {
    /// The state of the daemon.
    state: AppState,
    /// The router of the tools.
    tool_router: ToolRouter<Self>,
}

impl NazarickTools {
    /// Makes the handler on the state.
    fn new(state: AppState) -> Self {
        Self {
            state,
            tool_router: Self::tool_router(),
        }
    }

    /// Makes the credential of the token and runs the call function on the blocking thread
    /// pool. No token gives the credential of a read without an identity: the API accepts it
    /// for the tools of a read, and it answers `unauthorized` with the reason `missing` for
    /// each other tool.
    fn run(
        &self,
        token: Option<&str>,
        call: impl FnOnce(AppState, Auth) -> Pin<Box<dyn Future<Output = Answer<Value>> + Send>>
        + Send
        + 'static,
    ) -> Pin<Box<dyn Future<Output = Answer<Value>> + Send>> {
        let auth = calls::authenticate(&self.state, token);
        let state = self.state.clone();
        Box::pin(async move { call(state, auth?).await })
    }

    /// The tools in the order of FR-55, from the attributes of the methods of the router.
    fn tools() -> Vec<Tool> {
        [
            Self::identity_tool_attr(),
            Self::whoami_tool_attr(),
            Self::describe_tool_attr(),
            Self::search_tool_attr(),
            Self::ask_tool_attr(),
            Self::list_items_tool_attr(),
            Self::get_item_tool_attr(),
            Self::graph_tool_attr(),
            Self::load_skill_tool_attr(),
            Self::create_item_tool_attr(),
            Self::update_item_tool_attr(),
            Self::delete_item_tool_attr(),
            Self::undelete_item_tool_attr(),
            Self::gates_tool_attr(),
            Self::release_gate_tool_attr(),
            Self::discard_gate_tool_attr(),
            Self::rename_gate_tool_attr(),
        ]
        .into_iter()
        .map(|mut tool| {
            // The argument `token` accepts an absent value (see `TokenArg`), and the derive
            // puts no property for it in the schema. The schema of each tool except `identity`
            // declares the property. FR-55 says that the argument is required: it is, on each
            // tool of a write. It is optional on the tools of a read (`READ_TOOLS`): a call
            // with no token is a read without an identity.
            if tool.name != "identity" {
                let schema = Arc::make_mut(&mut tool.input_schema);
                schema["properties"]["token"] = json!({ "type": "string" });
                if !READ_TOOLS.contains(&tool.name.as_ref()) {
                    match schema.entry("required") {
                        Entry::Occupied(mut entry) => {
                            entry.get_mut().as_array_mut().unwrap().push(json!("token"));
                        }
                        Entry::Vacant(entry) => {
                            entry.insert(json!(["token"]));
                        }
                    }
                }
            }
            tool
        })
        .collect()
    }
}

#[tool_router]
impl NazarickTools {
    /// Makes the identity of an agent and gives its token. Use this tool before a write:
    /// each tool of a write needs the token. `name` is the name of the agent, `workspace`
    /// the workspace, and `branch` the branch. `project` is the name of a configured project
    /// (Nazarick finds it from the workspace when the argument is omitted). `gate` is the
    /// label of the gate: it is mandatory on a branch that is not a trunk.
    #[tool]
    async fn identity(&self, Parameters(a): Parameters<IdentityArgs>) -> CallToolResult {
        let request = request(&a);
        answer(match request {
            Err(error) => Err(error),
            Ok(request) => calls::identity(self.state.clone(), request).await,
        })
    }

    /// Gives the identity of the token: the name, the workspace, the branch and the gate of
    /// the agent. Use it to know who the token is.
    #[tool]
    async fn whoami(&self, Parameters(a): Parameters<TokenArgs>) -> CallToolResult {
        answer(
            self.run(a.token.0.as_deref(), |state, auth| {
                Box::pin(calls::whoami(state, auth))
            })
            .await,
        )
    }

    /// Describes this Nazarick: the version, the kinds with their statuses and fields, the
    /// relation types, the projects with their trunks, the tools and the commands of the CLI.
    /// Use it to know what this Nazarick knows before a write.
    #[tool]
    async fn describe(&self, Parameters(a): Parameters<TokenArgs>) -> CallToolResult {
        answer(
            self.run(a.token.0.as_deref(), |state, auth| {
                Box::pin(calls::describe(state, auth))
            })
            .await,
        )
    }

    /// Searches the items with a lexical query and gives the items with the blocks that
    /// match. `query` is the text of the query. `kinds` is the list of the kinds of the
    /// items. `projects`, `status`, `tags`, `mentions` and `related_to` filter the items.
    /// `updated_after` and `updated_before` are dates. `limit` is the maximum number of
    /// blocks in the answer.
    #[tool]
    async fn search(&self, Parameters(a): Parameters<SearchArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::search(state, auth, request))
                })
                .await
            }
        })
    }

    /// Answers a question in natural language from the items of this Nazarick. `question`
    /// is the question. `kinds` limits the kinds of the items, `projects` the projects, and
    /// `limit` the number of blocks in the answer. Use it when a search needs a sentence.
    #[tool]
    async fn ask(&self, Parameters(a): Parameters<AskArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::ask(state, auth, request))
                })
                .await
            }
        })
    }

    /// Lists the items of a kind and gives their rows. `kind` is the kind. `project`,
    /// `status`, `tags` and `related_to` filter the items. `min_tokens` keeps the items
    /// with a count of tokens at or above that number. `limit` is the maximum number of
    /// items, and `sort` the order (`updated_desc`, `updated_asc`, `title_asc`,
    /// `title_desc`, `status`, `tokens_desc` or `tokens_asc`). Each row has `token_count`:
    /// the count of the tokens of the page of the item.
    #[tool]
    async fn list_items(&self, Parameters(a): Parameters<ListItemsArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::list_items(state, auth, request))
                })
                .await
            }
        })
    }

    /// Reads one item with the blocks of its page and their flags (the gate, the origin, the
    /// gaps). `item` is the id of the item as digits, or its slug. A slug that is in more
    /// than one project gives an error with the candidates: give `project` to get the item
    /// of that project. `format` is `blocks` (the default), `markdown` or `clean`. `clean`
    /// gives the page with no marker line, and without the blocks that are phantom for you.
    /// `history` is `true` to add the history of the item. Read an item before an
    /// `update_item`, to get the version and the ids of the blocks.
    #[tool]
    async fn get_item(&self, Parameters(a): Parameters<GetItemArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::get_item(state, auth, request))
                })
                .await
            }
        })
    }

    /// Gives the items that are reachable from an item, and the relations between them. The
    /// start item is the first of `items`. `item` is the id of the item as digits, or its
    /// slug. A slug that is in more than one project gives an error with the candidates:
    /// give `project` to get the item of that project. `depth` is the number of steps (1 by
    /// default, 3 at most).
    #[tool]
    async fn graph(&self, Parameters(a): Parameters<GraphArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::graph(state, auth, request))
                })
                .await
            }
        })
    }

    /// Reads the page of a skill as Markdown, with no marker line and without the blocks that
    /// are phantom for the caller. `skill` is the slug of an item of the kind `skill`.
    /// `project` is the name of its project. Read the page before you follow the instructions
    /// of a skill. A deleted skill gives `not_found`.
    #[tool]
    async fn load_skill(&self, Parameters(a): Parameters<LoadSkillArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::load_skill(state, auth, request))
                })
                .await
            }
        })
    }

    /// Makes an item and gives it with its blocks. `kind` and `title` are mandatory. `project`
    /// is the name of a configured project, `status` the status (the first status of the kind
    /// by default), and `slug` the slug (Nazarick makes it from the title when the argument
    /// is omitted). `tags` are the tags, `fields` the values of the fields of the kind, and
    /// `markdown` the page: Nazarick parses it into blocks. `relations` are the relations
    /// that start from the item (`{type, to}`). `gate` is the label of the gate of the new
    /// blocks.
    #[tool]
    async fn create_item(&self, Parameters(a): Parameters<CreateItemArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::create_item(state, auth, request))
                })
                .await
            }
        })
    }

    /// Applies operations to an item, in the order of `ops`, and gives the item. Use it to
    /// change the page of an item. `id` is the id of the item. `expected_version` is the
    /// version of the item that the caller read: a difference gives `conflict`. Each
    /// operation is one object with the key `op`: `replace_block` (`block_id`, `markdown`),
    /// `insert_blocks` (`after`: a block id, `start` or `end`; and `markdown`), `delete_block`
    /// (`block_id`), `set_block_gate` (`block_id`, `gate`) or `set_project` (`project`: the
    /// name of a configured project, or an empty text to remove the project). A block id
    /// accepts the prefix `nz:` of the format `markdown`; Nazarick removes it.
    #[tool]
    async fn update_item(&self, Parameters(a): Parameters<UpdateItemArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::update_item(state, auth, request))
                })
                .await
            }
        })
    }

    /// Deletes an item (a soft delete: `undelete_item` restores it). `id` is the id of the
    /// item. `expected_version` is the version that the caller read: a difference gives
    /// `conflict`.
    #[tool]
    async fn delete_item(&self, Parameters(a): Parameters<DeleteItemArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::delete_item(state, auth, request))
                })
                .await
            }
        })
    }

    /// Restores a deleted item. `id` is the id of the item.
    #[tool]
    async fn undelete_item(&self, Parameters(a): Parameters<UndeleteItemArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::undelete_item(state, auth, request))
                })
                .await
            }
        })
    }

    /// Lists the gates. `state` is the state of the gates (`open`, `released`, `discarded`
    /// or `merged`): the result has each gate when the argument is omitted. `branch` keeps the
    /// gates that an identity of that branch picked.
    #[tool]
    async fn gates(&self, Parameters(a): Parameters<GatesArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::gates(state, auth, request))
                })
                .await
            }
        })
    }

    /// Releases gates: the content of their blocks becomes part of the trunk. `gates` is the
    /// list of the labels. Each one must exist and be `open`.
    #[tool]
    async fn release_gate(&self, Parameters(a): Parameters<ReleaseGateArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::release_gate(state, auth, request))
                })
                .await
            }
        })
    }

    /// Discards gates and lists or deletes their blocks. `gates` is the list of the labels.
    /// `dry_run` is `true` by default: the call lists the blocks and changes nothing. `false`
    /// deletes the blocks.
    #[tool]
    async fn discard_gate(&self, Parameters(a): Parameters<DiscardGateArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::discard_gate(state, auth, request))
                })
                .await
            }
        })
    }

    /// Renames a gate. `from` is the label of the gate (it must exist and be `open`). `to` is
    /// the new label (`open` or new).
    #[tool]
    async fn rename_gate(&self, Parameters(a): Parameters<RenameGateArgs>) -> CallToolResult {
        answer(match request(&a) {
            Err(error) => Err(error),
            Ok(request) => {
                self.run(a.token.0.as_deref(), move |state, auth| {
                    Box::pin(calls::rename_gate(state, auth, request))
                })
                .await
            }
        })
    }
}

#[tool_handler(router = self.tool_router)]
impl rmcp::ServerHandler for NazarickTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            rmcp::model::Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")),
        )
    }

    /// The 17 tools, in the order of FR-55 (the order of `describe::TOOLS`). The router of
    /// rmcp sorts the tools by name, so the handler builds the list itself.
    async fn list_tools(
        &self,
        _: Option<rmcp::model::PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, rmcp::ErrorData> {
        Ok(ListToolsResult::with_all_items(Self::tools()))
    }
}

/// The result of a tool: `structured_content` is the JSON of the response, and `content` is
/// the same JSON as text. An error gives `is_error: true`, and `structured_content` is
/// `{error: {code, message, details}}` with the same JSON as text.
fn answer(result: Answer<Value>) -> CallToolResult {
    let (value, failed) = match result {
        Ok(value) => (value, false),
        Err(error) => (calls::error_body(&error), true),
    };
    let mut result = CallToolResult::success(vec![ContentBlock::text(value.to_string())]);
    result.structured_content = Some(value);
    result.is_error = Some(failed);
    result
}

/// The arguments of a tool as the request `R` of the API. The arguments have the keys of the
/// request, and the key `token` (which is not serialized). A value that the request refuses
/// gives `invalid_argument` with the field `arguments` and the message of serde.
fn request<R: DeserializeOwned>(args: &impl Serialize) -> Answer<R> {
    let value = serde_json::to_value(args).map_err(|error| {
        Error::internal(format!("Cannot encode the arguments of a tool: {error}"))
    })?;
    let Value::Object(mut object) = value else {
        return Err(Error::internal("The arguments of a tool are not an object"));
    };
    object.remove("token");
    // An omitted optional argument is `null` here. The request omits it too.
    object.retain(|_, value| !value.is_null());
    serde_json::from_value(Value::Object(object))
        .map_err(|error| Error::invalid("arguments", error.to_string()))
}

// The argument types of the tools, in the order of FR-55. Each one derives `Deserialize` and
// `JsonSchema`. The argument `token` is a required string on each tool except `identity` and
// the tools of a read, where it is optional (`tools` sets the schema).

/// The arguments of `identity`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct IdentityArgs {
    /// The name of the agent.
    name: String,
    /// The workspace.
    workspace: String,
    /// The branch.
    branch: String,
    /// The name of a configured project. Nazarick finds the project from the workspace when
    /// the argument is omitted.
    #[serde(default)]
    project: Option<String>,
    /// The label of the gate. It is mandatory on a branch that is not a trunk.
    #[serde(default)]
    gate: Option<String>,
}

/// The arguments of the tools that have the token only: `whoami` and `describe`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct TokenArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
}

/// The arguments of `search`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct SearchArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The text of the query.
    query: String,
    /// The kinds of the items: one or more, for example `["task", "memory"]`.
    kinds: Arg<Vec<Kind>>,
    /// The names of the projects of the items. Each project when the argument is omitted.
    #[serde(default)]
    projects: Option<Vec<String>>,
    /// The filter of the status: `"active"` (the default), `"all"`, or a list of statuses.
    #[serde(default)]
    status: Option<Arg<StatusFilter>>,
    /// The tags that the items have.
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// The mentions that the blocks have.
    #[serde(default)]
    mentions: Option<Vec<String>>,
    /// The item of the relations: `{"id": <item id>, "type": "<relation type>"}`. The key
    /// `type` is optional.
    #[serde(default)]
    related_to: Option<Arg<RelatedTo>>,
    /// The items that changed after this date, as `YYYY-MM-DD`.
    #[serde(default)]
    updated_after: Option<String>,
    /// The items that changed before this date, as `YYYY-MM-DD`.
    #[serde(default)]
    updated_before: Option<String>,
    /// The maximum number of blocks in the answer: 20 by default, 100 at most.
    #[serde(default)]
    limit: Option<u32>,
}

/// The arguments of `ask`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct AskArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The question, in natural language.
    question: String,
    /// The kinds of the items. An empty list (the default) is each kind of the schema.
    #[serde(default)]
    kinds: Option<Arg<Vec<Kind>>>,
    /// The names of the projects of the items. Each project when the argument is omitted.
    #[serde(default)]
    projects: Option<Vec<String>>,
    /// The maximum number of blocks in the answer, 100 at most.
    #[serde(default)]
    limit: Option<u32>,
}

/// The arguments of `list_items`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct ListItemsArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The kind of the items, for example `"task"`.
    kind: Arg<Kind>,
    /// The name of a configured project.
    #[serde(default)]
    project: Option<String>,
    /// The filter of the status: `"active"` (the default), `"all"`, or a list of statuses.
    #[serde(default)]
    status: Option<Arg<StatusFilter>>,
    /// The tags that the items have.
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// The item of the relations: `{"id": <item id>, "type": "<relation type>"}`.
    #[serde(default)]
    related_to: Option<Arg<RelatedTo>>,
    /// The items with a count of tokens at or above this number.
    #[serde(default)]
    min_tokens: Option<u32>,
    /// The maximum number of items: 100 by default, 1000 at most.
    #[serde(default)]
    limit: Option<u32>,
    /// The order of the items. `updated_desc` by default.
    #[serde(default)]
    sort: Option<Arg<Sort>>,
}

/// The arguments of `get_item`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct GetItemArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The id of the item as digits, or its slug. A slug that is in more than one project
    /// gives an error: give `project`.
    item: String,
    /// The format of the page: `blocks` (the default), `markdown` or `clean`.
    #[serde(default)]
    format: Option<Arg<ItemFormat>>,
    /// `true` adds the history of the item, the newest entry first.
    #[serde(default)]
    history: Option<bool>,
    /// The name of a project. When `item` is a slug, the answer is the item of that
    /// project, for example `nazarick cli get_item todo-list --project sample_app`.
    #[serde(default)]
    project: Option<String>,
}

/// The arguments of `graph`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct GraphArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The id of the item as digits, or its slug. A slug that is in more than one project
    /// gives an error: give `project`.
    item: String,
    /// The number of steps: 1 by default, 3 at most.
    #[serde(default)]
    depth: Option<u8>,
    /// The name of a project. When `item` is a slug, the answer is the item of that
    /// project.
    #[serde(default)]
    project: Option<String>,
}

/// The arguments of `load_skill`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct LoadSkillArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The slug of an item of the kind `skill`.
    skill: String,
    /// The name of the project of the skill.
    #[serde(default)]
    project: Option<String>,
}

/// The arguments of `create_item`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct CreateItemArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The kind of the item, for example `"task"`.
    kind: Arg<Kind>,
    /// The title.
    title: String,
    /// The name of a configured project.
    #[serde(default)]
    project: Option<String>,
    /// The status. The first status of the kind by default.
    #[serde(default)]
    status: Option<Arg<Status>>,
    /// The slug. Nazarick makes it from the title when the argument is omitted.
    #[serde(default)]
    slug: Option<String>,
    /// The tags.
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// The values of the fields of the kind, by name of the field.
    #[serde(default)]
    fields: Option<Arg<Fields>>,
    /// The Markdown of the page. Nazarick parses it into blocks.
    #[serde(default)]
    markdown: Option<String>,
    /// The relations that start from the item:
    /// `[{"type": <relation type>, "to": <item id, key or slug>}]`.
    #[serde(default)]
    relations: Option<Arg<Vec<RelationInput>>>,
    /// The label of the gate of the new blocks. It must be a gate that exists and is `open`.
    #[serde(default)]
    gate: Option<String>,
}

/// The arguments of `update_item`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct UpdateItemArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The id of the item, as digits.
    id: Arg<ItemId>,
    /// The version of the item that the caller read. A difference gives `conflict`.
    expected_version: i64,
    /// The operations, in the order of their application.
    ops: Arg<Vec<Operation>>,
}

/// The arguments of `delete_item`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct DeleteItemArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The id of the item, as digits.
    id: Arg<ItemId>,
    /// The version of the item that the caller read. A difference gives `conflict`.
    expected_version: i64,
}

/// The arguments of `undelete_item`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct UndeleteItemArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The id of the item, as digits.
    id: Arg<ItemId>,
}

/// The arguments of `gates`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct GatesArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The state of the gates: `open`, `released`, `discarded` or `merged`. Each gate when
    /// the argument is omitted.
    #[serde(default)]
    state: Option<Arg<GateState>>,
    /// The branch. The result keeps the gates that an identity of that branch picked.
    #[serde(default)]
    branch: Option<String>,
}

/// The arguments of `release_gate`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct ReleaseGateArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The labels of the gates. Each one must exist and be `open`.
    gates: Vec<String>,
}

/// The arguments of `discard_gate`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct DiscardGateArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The labels of the gates. Each one must exist and be `open`.
    gates: Vec<String>,
    /// `true` (the default) lists the blocks and changes nothing. `false` deletes them.
    #[serde(default)]
    dry_run: Option<bool>,
}

/// The arguments of `rename_gate`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct RenameGateArgs {
    /// The token of the identity. `identity` gives it.
    #[serde(default, skip_serializing)]
    token: TokenArg,
    /// The label of the gate. It must exist and be `open`.
    from: String,
    /// The new label. It must be `open` or new.
    to: String,
}

/// The argument `token`: the first argument of each tool except `identity`. The schema of the
/// tools says that the argument is required on each tool of a write, and optional on the tools
/// of a read. A call without the argument (or with `null`) still reaches the tool: the API
/// answers the read without an identity, or `unauthorized` with the reason `missing` for a
/// write: an error of Nazarick, not an error of the protocol.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(transparent)]
struct TokenArg(Option<String>);

impl<'de> Deserialize<'de> for TokenArg {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        Option::<String>::deserialize(deserializer).map(TokenArg)
    }
}

/// An argument whose type is a type of the model (or a list of them, or a map). The types of
/// the model have no `JsonSchema`, so the argument takes any JSON value, gives the schema of
/// the type in `tools/list`, and lets the request type of the API say whether the value is
/// valid.
struct Arg<X>(Value, std::marker::PhantomData<fn() -> X>);

impl<X> std::fmt::Debug for Arg<X> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The JSON Schema of a type of the model. The types of the model have no `JsonSchema`, so
/// each schema is here, as a function that gives its JSON.
trait Plain {
    /// The schema.
    fn schema() -> Value;
}

/// The schema of one of the `names`.
fn choice(names: &[&str]) -> Value {
    json!({ "type": "string", "enum": names })
}

/// The schema of an object of an operation of `update_item`. `required` has its required keys.
fn operation(name: &str, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": {
            "op": { "type": "string", "const": name },
            "block_id": {
                "type": "string",
                "description": "The id of the block: a string of 8 characters. The prefix `nz:` is accepted and removed."
            },
            "markdown": { "type": "string", "description": "The Markdown." },
            "after": {
                "type": "string",
                "description": "The insertion point: the id of a block, `start` or `end`. The prefix `nz:` of the id is accepted and removed."
            },
            "gate": {
                "type": "string",
                "description": "The label of an open gate. An empty text clears the gate."
            },
            "project": {
                "type": "string",
                "description": "The name of a configured project. An empty text removes the project."
            }
        },
        "required": required,
        "additionalProperties": false
    })
}

impl Plain for Kind {
    fn schema() -> Value {
        choice(&[
            "task", "plan", "ticket", "branch", "pr", "memory", "skill", "doc",
        ])
    }
}

impl Plain for Status {
    fn schema() -> Value {
        json!({ "type": "string" })
    }
}

impl Plain for ItemFormat {
    fn schema() -> Value {
        choice(&["blocks", "markdown", "clean"])
    }
}

impl Plain for GateState {
    fn schema() -> Value {
        choice(&["open", "released", "discarded", "merged"])
    }
}

impl Plain for Sort {
    fn schema() -> Value {
        choice(&[
            "updated_desc",
            "updated_asc",
            "title_asc",
            "title_desc",
            "status",
            "tokens_desc",
            "tokens_asc",
        ])
    }
}

impl Plain for ItemId {
    fn schema() -> Value {
        json!({ "type": "integer" })
    }
}

/// A map of the values of the fields: a JSON object.
struct Fields;

impl Plain for Fields {
    fn schema() -> Value {
        json!({ "type": "object" })
    }
}

impl Plain for StatusFilter {
    fn schema() -> Value {
        json!({
            "anyOf": [
                choice(&["active", "all"]),
                { "type": "array", "items": { "type": "string" }, "minItems": 1 }
            ]
        })
    }
}

impl Plain for RelatedTo {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "id": { "type": "integer" }, "type": { "type": "string" } },
            "required": ["id"],
            "additionalProperties": false
        })
    }
}

impl Plain for RelationInput {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "type": { "type": "string" }, "to": { "type": "string" } },
            "required": ["type", "to"],
            "additionalProperties": false
        })
    }
}

impl Plain for Operation {
    fn schema() -> Value {
        json!({ "oneOf": [
            operation("replace_block", &["op", "block_id", "markdown"]),
            operation("insert_blocks", &["op", "after", "markdown"]),
            operation("delete_block", &["op", "block_id"]),
            operation("set_block_gate", &["op", "block_id", "gate"]),
            operation("set_project", &["op", "project"])
        ] })
    }
}

impl<X: Plain> Plain for Vec<X> {
    fn schema() -> Value {
        json!({ "type": "array", "items": X::schema() })
    }
}

impl<X> Serialize for Arg<X> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, X> Deserialize<'de> for Arg<X> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        Value::deserialize(deserializer).map(|value| Arg(value, std::marker::PhantomData))
    }
}

impl<X: Plain> JsonSchema for Arg<X> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("NazarickArgument")
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> Schema {
        schemars::Schema::try_from(X::schema()).expect("The schema of an argument is valid JSON")
    }
}
