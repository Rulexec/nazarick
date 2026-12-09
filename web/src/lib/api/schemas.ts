/**
 * The TypeScript types of the JSON that the daemon gives on the web port (`/api/...`).
 *
 * The types are written by hand. Each type names the type of Rust that gives the JSON, and
 * the names of the keys are the JSON names (`type_` of Rust is `type` here). The enumerations
 * are union types, with the JSON names of serde.
 */

/* ============================================================================
 * The model (`crates/nazarick-core/src/model.rs`)
 * ============================================================================ */

/** The kind of an item. Rust: `nazarick_core::model::Kind`. The eight kinds are built in. */
export type Kind = 'task' | 'plan' | 'ticket' | 'branch' | 'pr' | 'memory' | 'skill' | 'doc';

/** The kind of a block. Rust: `nazarick_core::model::BlockKind`. */
export type BlockKind =
  | 'heading'
  | 'paragraph'
  | 'list_item'
  | 'table_row'
  | 'code_block'
  | 'quote'
  | 'math'
  | 'html';

/** The empty space between a block and the block before it. Rust: `nazarick_core::model::Gap`. */
export type Gap = 'newline' | 'blank' | 'quote';

/** The state of a gate. Rust: `nazarick_core::model::GateState`. */
export type GateState = 'open' | 'released' | 'discarded' | 'merged';

/** The status of an item. Rust: `nazarick_core::model::Status`, a newtype around a string. */
export type Status = string;

/**
 * The filter of the status of a list or of a search.
 * Rust: `nazarick_core::model::StatusFilter`. The JSON forms are `"active"`, `"all"` and a
 * list of statuses.
 */
export type StatusFilter = 'active' | 'all' | Status[];

/** The type of a relation: the name of a built-in type or of a type of the config. Rust: `RelationType`. */
export type RelationType = string;

/**
 * Who wrote a block. Rust: `nazarick_core::model::Origin`.
 *
 * The three forms have one key each, so the key tells the form:
 * `{human: true}`, `{import: "<source>"}` and `{agent, workspace, branch}`.
 */
export type Origin = { human: true } | { import: string } | { agent: string; workspace: string; branch: string };

/** The item of `related_to` in a list or in a search. Rust: `nazarick_core::model::RelatedTo`. */
export interface RelatedTo {
  /** The id of the item. Rust: `ItemId`, a JSON number. */
  id: number;
  /** The type of the relation, or absent for a relation of any type. Rust: `type_`. */
  type?: RelationType;
}

/* ============================================================================
 * The views (`crates/nazarick-app/src/block_view.rs` and `crates/nazarick-app/src/dto.rs`)
 * ============================================================================ */

/** A block in a read result, with the flags of the gates. Rust: `nazarick_app::block_view::BlockView`. */
export interface BlockView {
  /** The id of the block. Rust: `BlockId`, a JSON string. */
  id: string;
  /** The position of the block on the page, from 0. */
  position: number;
  /** The kind of the block. */
  kind: BlockKind;
  /** The empty space before the block. */
  gap_before: Gap;
  /** The markup of the block, with its indentation. */
  markdown: string;
  /** The label of the gate of the block, or `null`. */
  gate: string | null;
  /** Who wrote the block. */
  origin: Origin;
  /** The block has a gate and that gate is open. */
  phantom: boolean;
  /** The block is phantom for the reader. */
  phantom_for_you: boolean;
  /** The time of the creation, in RFC 3339 in UTC. */
  created_at: string;
  /** The time of the last change, in RFC 3339 in UTC. */
  updated_at: string;
}

/** One item of a list, without its page. Rust: `nazarick_app::dto::ItemRow`. */
export interface ItemRow {
  /** The id of the item. Rust: `ItemId`, a JSON number. */
  id: number;
  /** The kind of the item. */
  kind: Kind;
  /** The slug: kebab-case, unique in one project. */
  slug: string;
  /** The title. */
  title: string;
  /** The status. */
  status: Status;
  /** The name of the project, or `null`. */
  project: string | null;
  /** The value of the field `priority`, or `null`. */
  priority: string | null;
  /** The time of the last change, in RFC 3339 in UTC. */
  updated_at: string;
  /** The count of the tokens of the page of the item. */
  token_count: number;
  /** `true` when the item is deleted. */
  deleted: boolean;
}

/** The side of an item in a relation. Rust: `nazarick_app::dto::Direction`. */
export type Direction = 'out' | 'in';

/** One relation, seen from one item. Rust: `nazarick_app::dto::RelationView`. */
export interface RelationView {
  /** The type of the relation. Rust: `type_`. */
  type: RelationType;
  /** The side of the item of the read. */
  direction: Direction;
  /** The item at the other end of the relation. */
  other: ItemRow;
  /** `true` when the database does not have the item at the other end. */
  dangling: boolean;
}

/**
 * One child of an item, for the tree of the sidebar. Rust: `nazarick_app::dto::ChildView`.
 * A child comes from a relation that starts from the item, from a code span of the page that
 * is the slug of the child, or from the two sources.
 */
export interface ChildView {
  /** The child. */
  item: ItemRow;
  /** The types of the relations that start from the item and that point to the child. Rust: `type_`. */
  relations: RelationType[];
  /** `true` when a code span of the page is the slug of the child. */
  named: boolean;
}

/**
 * The answer of `GET /api/items/{id}/children`. Rust: `nazarick_app::dto::ChildrenResponse`.
 * A deleted item and the item itself are not children.
 */
export interface ChildrenResponse {
  /** The item of the request. */
  item: ItemRow;
  /** The children, the entry that changed last first, then by title, then by id. */
  children: ChildView[];
}

/**
 * One value of `root_items` of a project in the config that names no item. Rust:
 * `nazarick_app::dto::MissingRoot`.
 */
export interface MissingRoot {
  /** The name of the project in the config. */
  project: string;
  /** The value of the config: the digits of an id, or a slug. */
  value: string;
}

/**
 * The answer of `GET /api/tree/roots`. Rust: `nazarick_app::dto::TreeRootsResponse`.
 */
export interface TreeRootsResponse {
  /** The roots of the tree: the entry that changed last first, then by title, then by id. */
  roots: ItemRow[];
  /** The values of the config that name no item. */
  missing: MissingRoot[];
}

/** An identity without its id. Rust: `nazarick_app::dto::IdentityView`. */
export interface IdentityView {
  /** The name of the agent, or of the human identity. */
  name: string;
  /** The workspace. The human identity has the workspace `host`. */
  workspace: string;
  /** The name of the project, or `null`. */
  project: string | null;
  /** The branch, or `null`. The human identity has no branch. */
  branch: string | null;
  /** The label of the gate that the identity picked, or `null`. */
  gate: string | null;
}

/** One entry of the history. Rust: `nazarick_app::dto::HistoryView`. */
export interface HistoryView {
  /** The `seq` of the transaction of the change. */
  seq: number;
  /** The id of the row of the entry. It grows with each entry. */
  entry: number;
  /** The time of the transaction, in RFC 3339 in UTC. */
  at: string;
  /** The identity of the transaction. */
  identity: IdentityView;
  /** The item of the change, or `null`. Rust: `ItemId`. */
  item_id: number | null;
  /** The block of the change, or `null`. Rust: `BlockId`. */
  block_id: string | null;
  /** The name of the operation, for example `item_create` or `block_replace`. */
  operation: string;
  /** The kind of the entity of the change (`item`, `block`, `relation` or `gate`), or `null`. */
  entity: string | null;
  /** The full state of the entity before the change, or `null`. Rust: `serde_json::Value`. */
  before: JsonValue | null;
  /** The full state of the entity after the change, or `null`. Rust: `serde_json::Value`. */
  after: JsonValue | null;
  /** For an undo entry: the `seq` of the entry that it reverses, or `null`. */
  ref_seq: number | null;
}

/** A JSON value. Rust: `serde_json::Value`. */
export type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue };

/** An item with its page. Rust: `nazarick_app::dto::ItemFull`. */
export interface ItemFull {
  /** The id of the item. */
  id: number;
  /** The kind of the item. */
  kind: Kind;
  /** The slug. */
  slug: string;
  /** The title. */
  title: string;
  /** The name of the project, or `null`. */
  project: string | null;
  /** The status. */
  status: Status;
  /** The tags. */
  tags: string[];
  /** The values of the fields of the kind. Rust: `Map<String, Value>`. */
  fields: { [name: string]: JsonValue };
  /** The name of the import source, `stub`, or `null`. */
  source: string | null;
  /** The version. It starts at 1, and it has one more on each change. */
  version: number;
  /** The time of the creation, in RFC 3339 in UTC. */
  created_at: string;
  /** The time of the last change, in RFC 3339 in UTC. */
  updated_at: string;
  /** The time of the deletion, in RFC 3339 in UTC, or `null`. */
  deleted_at: string | null;
  /** The count of the tokens of the page of the item. */
  token_count: number;
  /** The relations of the item. */
  relations: RelationView[];
  /** The blocks of the page, in the order of the positions. */
  blocks: BlockView[];
  /** The history of the item, newest first, when the caller asked for it, or `null`. */
  history: HistoryView[] | null;
}

/* ============================================================================
 * The search (`crates/nazarick-search/src/types.rs`)
 * ============================================================================ */

/**
 * How a term of the query matched a block. Rust: `nazarick_search::How`.
 * The JSON forms are `exact`, `stem`, `identifier`, `substring` and `typo: <word>`.
 */
export type How = 'exact' | 'stem' | 'identifier' | 'substring' | `typo: ${string}`;

/** A term of the query that matched a block, and how it matched. Rust: `nazarick_search::Matched`. */
export interface Matched {
  /** The term of the query, as the query has it. */
  term: string;
  /** How the term matched the block. */
  how: How;
}

/** A block that matched the query. Rust: `nazarick_search::Hit`. */
export interface Hit {
  /** The id of the block. */
  id: string;
  /** The headings of the page above the block, from the first one. */
  heading_path: string[];
  /** The text of the block around the match. */
  snippet: string;
  /** `true` when the snippet is shorter than the text of the block. */
  truncated: boolean;
  /** The score of the block in the ranking. */
  score: number;
  /** The terms of the query that matched the block, and how they matched. */
  matched: Matched[];
  /** The gate of the block, or `null`. */
  gate: string | null;
  /** Who wrote the block. */
  origin: Origin;
  /** `true` when the block has a gate and that gate is open. */
  phantom: boolean;
  /** `true` when the block is phantom for the reader. */
  phantom_for_you: boolean;
}

/** The blocks of one item that matched the query. Rust: `nazarick_search::ItemHits`. */
export interface ItemHits {
  /** The id of the item. */
  id: number;
  /** The kind of the item. */
  kind: Kind;
  /** The slug of the item. */
  slug: string;
  /** The title of the item. */
  title: string;
  /** The status of the item. */
  status: Status;
  /** The name of the project of the item, or `null`. */
  project: string | null;
  /** The score of the item in the ranking. */
  score: number;
  /** The blocks of the item that matched the query. */
  blocks: Hit[];
}

/** The answer of a search. Rust: `nazarick_search::SearchResults`. */
export interface SearchResults {
  /** The items that have at least one block that matched. */
  items: ItemHits[];
  /** The number of blocks in the answer. */
  blocks: number;
  /** `true` when the candidate blocks were more than `limit`. */
  truncated: boolean;
}

/**
 * One arrow of the graph of the page `/graph`: a relation from the item `from` to the item
 * `to`. Rust: `nazarick_app::dto::GraphEdge`.
 */
export interface GraphEdge {
  /** The item that starts the relation. Rust: `ItemId`, a JSON number. */
  from: number;
  /** The type of the relation. Rust: `type_`. */
  type: RelationType;
  /** The item that the relation points to. Rust: `ItemId`, a JSON number. */
  to: number;
}

/**
 * The answer of `GET /api/graph`. Rust: `nazarick_app::dto::GraphAllResponse`. The nodes are
 * in the order of the ids. The two items of each arrow are nodes.
 */
export interface GraphResponse {
  /** The items of the graph: the entries that are not deleted and that agree with the filters. */
  nodes: ItemRow[];
  /** The relations between them. */
  edges: GraphEdge[];
}

/**
 * The input of a search, for the route `/api/search`. Rust: `nazarick_search::SearchInput`.
 *
 * This is a request type: the client writes it as a query string, thus the names are in
 * camelCase and each optional field is absent when the human gives no value. The daemon
 * reads the keys `query`, `kinds`, `projects`, `status`, `tags`, `mentions`, `related_to`,
 * `related_type`, `updated_after`, `updated_before` and `limit`. Without `kinds`, the search
 * covers each kind. Without `limit`, the answer has at most 50 blocks (100 at most).
 */
export interface SearchInput {
  /** The text of the query. */
  query: string;
  /** The kinds of the items. Absent gives all the kinds. */
  kinds?: Kind[];
  /** The names of the projects of the items. Absent gives each project. */
  projects?: string[];
  /** The filter of the status. Absent gives `active`. */
  status?: StatusFilter;
  /** The tags that the items have. */
  tags?: string[];
  /** The mentions that the blocks have. */
  mentions?: string[];
  /** The item of the relations. Rust: `related_to.id`. */
  relatedTo?: number;
  /** The type of the relation, with `relatedTo`. Rust: `related_to.type_`. */
  relatedType?: RelationType;
  /** The items that changed after this date (RFC 3339, or a date). */
  updatedAfter?: string;
  /** The items that changed before this date (RFC 3339, or a date). */
  updatedBefore?: string;
  /** The maximum number of blocks in the answer: 50 by default, 100 at most. */
  limit?: number;
}

/* ============================================================================
 * The description (`crates/nazarick-app/src/dto.rs`)
 * ============================================================================ */

/** A field of a kind. Rust: `nazarick_app::dto::DescribeField`. */
export interface DescribeField {
  /** The name of the field. */
  name: string;
  /** The type of the field, for example `text`, `enum` or `list`. Rust: `type_`. */
  type: string;
  /** `true` when an item of the kind must have a value for the field. */
  required: boolean;
  /** The values of an enumeration, or absent for the other types. */
  values?: string[];
}

/** A kind in the answer of `describe`. Rust: `nazarick_app::dto::DescribeKind`. */
export interface DescribeKind {
  /** The kind. */
  name: Kind;
  /** The statuses, in order. */
  statuses: Status[];
  /** The terminal statuses. An item with a terminal status is archived. */
  terminal: Status[];
  /** The fields: the built-in fields, then the fields of the config. */
  fields: DescribeField[];
}

/** A relation type in the answer of `describe`. Rust: `nazarick_app::dto::DescribeRelationType`. */
export interface DescribeRelationType {
  /** The name of the type. */
  name: RelationType;
  /** The kinds that the relation starts from. */
  from: Kind[];
  /** The kinds that the relation points to. */
  to: Kind[];
}

/** A project in the answer of `describe`. Rust: `nazarick_app::dto::DescribeProject`. */
export interface DescribeProject {
  /** The name of the project. */
  name: string;
  /** The trunk branch of the project. */
  trunk: string;
  /** The ids of the workspaces of the project. */
  workspaces: string[];
}

/** The defaults in the answer of `describe`. Rust: `nazarick_app::dto::DescribeDefaults`. */
export interface DescribeDefaults {
  /** The trunk names for a project that is not configured. */
  trunks: string[];
}

/** A group of the commands of the CLI. Rust: `nazarick_app::dto::DescribeCli`. */
export interface DescribeCli {
  /** The name of the group. */
  group: string;
  /** The commands of the group. */
  commands: string[];
}

/** The answer of `describe`: what this Nazarick knows and what it does. Rust: `nazarick_app::dto::DescribeOutput`. */
export interface DescribeOutput {
  /** The version of Nazarick. */
  version: string;
  /** The kinds, in the order of the specification. */
  kinds: DescribeKind[];
  /** The relation types: the built-in types, then the types of the config. */
  relation_types: DescribeRelationType[];
  /** The projects. */
  projects: DescribeProject[];
  /** The defaults for the values that a project does not set. */
  defaults: DescribeDefaults;
  /** The names of the tools of MCP. */
  tools: string[];
  /** The groups of the commands of the CLI. */
  cli: DescribeCli[];
}

/* ============================================================================
 * The answers that wrap a list, and the error
 * ============================================================================ */

/** The answer of `/api/items`. Rust: `nazarick_app::dto::ListItemsResponse`. */
export interface ListItemsResponse {
  /** The rows of the items. */
  items: ItemRow[];
}

/** The answer of `/api/history`. Rust: `nazarick_app::dto::HistoryResponse`. */
export interface HistoryResponse {
  /** The entries of the history, the newest entry first. */
  entries: HistoryView[];
}

/**
 * The body of an error of the daemon. Rust: `nazarick_server::error::error_response`, from
 * `nazarick_core::error::Error`. The status is 4xx or 5xx.
 */
export interface ApiErrorBody {
  error: {
    /** The code of the error, for example `invalid_argument` or `not_found`. Rust: `ErrorCode`. */
    code: string;
    /** The message. */
    message: string;
    /** The details. `details.field` names the bad argument when there is one. Rust: `serde_json::Value`. */
    details: { [key: string]: JsonValue };
  };
}
