/**
 * The client of the JSON routes of the daemon on the web port.
 *
 * The daemon serves JSON on the same origin as the frontend, under `/api/`, with `GET` only
 * and with no token. In development, the dev server of Vite sends `/api` to the daemon
 * (`server.proxy` in `vite.config.ts`). Thus each URL here is relative.
 *
 * An answer with a status other than 200 gives an `ApiError`. The stores catch it and keep
 * its `code`, its `message` and its `field`.
 */

import type {
  ApiErrorBody,
  ChildrenResponse,
  DescribeOutput,
  GraphResponse,
  HistoryResponse,
  ItemFull,
  ListItemsResponse,
  SearchInput,
  SearchResults,
  StatusFilter,
  TreeRootsResponse
} from './schemas.js';

/**
 * An error of the daemon.
 *
 * `code` and `message` come from the body of the answer. `details` is the object `details`
 * of the body, and `field` is `details.field` when it is a string, or `null`. The code is
 * `unknown` when the body does not have the shape of an error (a proxy, a page of HTML).
 */
export class ApiError extends Error {
  /** The code of the error, for example `invalid_argument` or `not_found`. */
  readonly code: string;
  /** The details of the error. */
  readonly details: Record<string, unknown>;
  /** The name of the bad argument, or `null`. */
  readonly field: string | null;

  constructor(code: string, message: string, details: Record<string, unknown> = {}) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.details = details;
    this.field = typeof details.field === 'string' ? details.field : null;
  }
}

/** The sort of the list of the items (`/api/items`). Rust: `ListSort` of the web port. */
export type ItemsSort = 'updated_desc' | 'tokens_desc' | 'tokens_asc';

/** The filters of the list of the items (`/api/items`). Each absent filter gives all the items. */
export interface ItemsFilters {
  /** The kind of the items. */
  kind?: string;
  /** The name of the project. */
  project?: string;
  /** `active` by default, `all`, or `archived`. */
  status?: 'active' | 'all' | 'archived';
  /** The order of the rows. The last change first by default. */
  sort?: ItemsSort;
}

/** The filters of the global history (`/api/history`). */
export interface HistoryFilters {
  /** The id of the item. */
  item?: number;
  /** The name of the identity. */
  identity?: string;
  /** The time of the first entry (RFC 3339, or a date). */
  since?: string;
  /** The maximum number of entries. */
  limit?: number;
}

/** The filters of the graph (`/api/graph`). Each absent filter keeps everything. */
export interface GraphFilters {
  /** The kinds of the nodes. Absent gives each kind. */
  kinds?: readonly string[];
  /** The filter of the status of the nodes. Absent gives each status: the page shows the whole base. */
  status?: StatusFilter;
  /** The name of the project of the nodes. Absent gives each project. */
  project?: string;
  /** The types of the relations of the arrows. With a filter, a node stays only when an arrow of
   * the answer touches it. Absent gives each type. */
  types?: readonly string[];
}

/** The routes of the web port, one method per route. */
export interface NazarickApi {
  /** `GET /api/describe`: what this Nazarick knows. */
  describe(): Promise<DescribeOutput>;
  /** `GET /api/items`: the rows of the items, the last change first. */
  items(filters: ItemsFilters): Promise<ListItemsResponse>;
  /** `GET /api/items/{id}`: an item with its page. `withHistory` adds its history. */
  item(id: string, withHistory: boolean): Promise<ItemFull>;
  /** `GET /api/items/{id}/versions/{version}`: the item at an old version. */
  itemVersion(id: string, version: number): Promise<ItemFull>;
  /** `GET /api/items/rows?ids=`: the rows of a list of items, in the order of the ids. */
  itemRows(ids: readonly number[]): Promise<ListItemsResponse>;
  /** `GET /api/items/{id}/children`: the item and its children, for the tree of the sidebar. */
  children(id: string): Promise<ChildrenResponse>;
  /** `GET /api/tree/roots`: the roots of the tree, from the config, and the values that name no item. */
  treeRoots(): Promise<TreeRootsResponse>;
  /** `GET /api/search`: the blocks that match the query. */
  search(input: SearchInput): Promise<SearchResults>;
  /** `GET /api/history`: the entries of the history, the newest first. */
  history(filters: HistoryFilters): Promise<HistoryResponse>;
  /** `GET /api/graph`: the nodes and the arrows for the page of the graph. */
  graph(filters: GraphFilters): Promise<GraphResponse>;
}

/** A value of a query: a text, a number, a flag, or a list of texts. */
type QueryValue = string | number | boolean | readonly string[] | undefined;

/** `true` when the value goes in the query string. `0` is a value. */
function hasValue(value: QueryValue): boolean {
  if (value === undefined) {
    return false;
  }
  if (typeof value === 'string') {
    return value !== '';
  }
  if (Array.isArray(value)) {
    return value.length > 0;
  }
  return true;
}

/**
 * Makes the query string of a route from its keys.
 *
 * A key with no value (`undefined`, an empty text, an empty list) is absent. A list gives
 * one key with its values joined by commas. The string starts with `?`, or is empty.
 */
function buildQuery(keys: { readonly [name: string]: QueryValue }): string {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries(keys)) {
    if (!hasValue(value)) {
      continue;
    }
    params.set(name, Array.isArray(value) ? value.join(',') : String(value));
  }
  const text = params.toString();
  return text === '' ? '' : `?${text}`;
}

/** Reads the body of an answer with a status other than 200, or `null` when it is not JSON. */
async function readBody(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    return null;
  }
}

/** `true` when `value` has the shape of the body of an error (`ApiErrorBody`). */
function isErrorBody(value: unknown): value is ApiErrorBody {
  if (typeof value !== 'object' || value === null || !('error' in value)) {
    return false;
  }
  const error = value.error;
  return (
    typeof error === 'object' &&
    error !== null &&
    'code' in error &&
    typeof error.code === 'string' &&
    'message' in error &&
    typeof error.message === 'string'
  );
}

/** The details of an error: the object `details` of the body, or an empty object. */
function detailsOf(body: ApiErrorBody): Record<string, unknown> {
  const { details } = body.error;
  return typeof details === 'object' && details !== null && !Array.isArray(details)
    ? (details as Record<string, unknown>)
    : {};
}

/** Reads the body of an answer with a status other than 200 and makes the `ApiError`. */
async function readError(response: Response): Promise<ApiError> {
  const body = await readBody(response);
  if (isErrorBody(body)) {
    return new ApiError(body.error.code, body.error.message, detailsOf(body));
  }
  return new ApiError('unknown', `The daemon answered with the status ${response.status}.`);
}

/** Calls a route and gives the JSON of the answer, or the `ApiError`. */
async function getJson<T>(url: string): Promise<T> {
  const response = await fetch(url);
  if (response.status !== 200) {
    throw await readError(response);
  }
  return (await response.json()) as T;
}

/** The status filter of a list or of a search, as one key of the query string. */
function statusValue(status: StatusFilter | undefined): QueryValue {
  if (status === undefined) {
    return undefined;
  }
  if (Array.isArray(status)) {
    return status.join(',');
  }
  return status;
}

/** The id of an item in a path: the digits of the id, or its slug. */
function pathId(id: string): string {
  return encodeURIComponent(id);
}

/**
 * The client that calls the daemon with `fetch`.
 *
 * Each method reads the global `fetch` when it runs. A test replaces it with
 * `vi.stubGlobal('fetch', ...)` or `vi.spyOn(globalThis, 'fetch')`.
 */
export const fetchNazarickApi: NazarickApi = {
  describe(): Promise<DescribeOutput> {
    return getJson('/api/describe');
  },

  items(filters: ItemsFilters): Promise<ListItemsResponse> {
    const query = buildQuery({ ...filters });
    return getJson(`/api/items${query}`);
  },

  item(id: string, withHistory: boolean): Promise<ItemFull> {
    const query = buildQuery({ history: withHistory ? 1 : undefined });
    return getJson(`/api/items/${pathId(id)}${query}`);
  },

  itemVersion(id: string, version: number): Promise<ItemFull> {
    return getJson(`/api/items/${pathId(id)}/versions/${version}`);
  },

  itemRows(ids: readonly number[]): Promise<ListItemsResponse> {
    const values = ids.map(String).join(',');
    return getJson(values ? `/api/items/rows?ids=${values}` : '/api/items/rows');
  },

  children(id: string): Promise<ChildrenResponse> {
    return getJson(`/api/items/${pathId(id)}/children`);
  },

  treeRoots(): Promise<TreeRootsResponse> {
    return getJson('/api/tree/roots');
  },

  search(input: SearchInput): Promise<SearchResults> {
    const query = buildQuery({
      query: input.query,
      kinds: input.kinds,
      projects: input.projects,
      status: statusValue(input.status),
      tags: input.tags,
      mentions: input.mentions,
      related_to: input.relatedTo,
      related_type: input.relatedType,
      updated_after: input.updatedAfter,
      updated_before: input.updatedBefore,
      limit: input.limit
    });
    return getJson(`/api/search${query}`);
  },

  history(filters: HistoryFilters): Promise<HistoryResponse> {
    const query = buildQuery({ ...filters });
    return getJson(`/api/history${query}`);
  },

  graph(filters: GraphFilters): Promise<GraphResponse> {
    const query = buildQuery({
      kind: filters.kinds,
      status: statusValue(filters.status),
      project: filters.project,
      type: filters.types
    });
    return getJson(`/api/graph${query}`);
  }
};
