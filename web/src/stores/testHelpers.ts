/**
 * The helpers of the tests of the stores and of the components: a false API, fixed answers
 * of the API, the simulation of the browser, and `waitFor`.
 *
 * The tests run in jsdom. The history of jsdom does not traverse its entries: to simulate
 * the button Back, a test writes the new URL with `replaceState` and dispatch `popstate`.
 */

import {vi, type Mock} from 'vitest';
import type {
  BlockView,
  ChildView,
  ChildrenResponse,
  DescribeOutput,
  GraphEdge,
  GraphResponse,
  HistoryResponse,
  HistoryView,
  ItemFull,
  ItemRow,
  ListItemsResponse,
  MissingRoot,
  SearchInput,
  SearchResults,
  TreeRootsResponse
} from '../lib/api/schemas.js';
import type {GraphFilters, HistoryFilters, ItemsFilters} from '../lib/api/nazarickApi.js';
import {AppStore} from './AppStore.js';

/** An API with its ten methods as mocks (`vi.fn`). `itemRows` gives one row for each id. */
export type FalseApi = {
  describe: Mock<() => Promise<DescribeOutput>>;
  items: Mock<(filters: ItemsFilters) => Promise<ListItemsResponse>>;
  item: Mock<(id: string, withHistory: boolean) => Promise<ItemFull>>;
  itemVersion: Mock<(id: string, version: number) => Promise<ItemFull>>;
  itemRows: Mock<(ids: readonly number[]) => Promise<ListItemsResponse>>;
  children: Mock<(id: string) => Promise<ChildrenResponse>>;
  treeRoots: Mock<() => Promise<TreeRootsResponse>>;
  search: Mock<(input: SearchInput) => Promise<SearchResults>>;
  history: Mock<(filters: HistoryFilters) => Promise<HistoryResponse>>;
  graph: Mock<(filters: GraphFilters) => Promise<GraphResponse>>;
};

/** Makes a false API. Each method gives an empty answer; a test sets the answers it needs. */
export function createFalseApi(): FalseApi {
  const idOf = (id: string): number => (/^[1-9][0-9]*$/.test(id) ? Number(id) : 7);
  return {
    describe: vi.fn().mockImplementation(() => Promise.resolve(makeDescribe())),
    items: vi.fn().mockImplementation(() => Promise.resolve({items: []})),
    item: vi.fn().mockImplementation((id) => Promise.resolve(makeItem({id: idOf(id)}))),
    itemVersion: vi.fn().mockImplementation((id, version) =>
      Promise.resolve(makeItem({id: idOf(id), version}))
    ),
    itemRows: vi.fn().mockImplementation((ids) =>
      Promise.resolve({items: ids.map((id: number) => makeRow({id}))})
    ),
    children: vi.fn().mockImplementation(() => Promise.resolve(makeChildren())),
    treeRoots: vi.fn().mockImplementation(() => Promise.resolve(makeTreeRoots())),
    search: vi.fn().mockImplementation(() =>
      Promise.resolve({items: [], blocks: 0, truncated: false})
    ),
    history: vi.fn().mockImplementation(() => Promise.resolve({entries: []})),
    graph: vi.fn().mockImplementation(() => Promise.resolve({nodes: [], edges: []}))
  };
}

/** A promise that the test resolves or rejects when it wants. */
export interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (error: unknown) => void;
}

/** Makes a deferred promise. */
export function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return {promise, resolve, reject};
}

/**
 * Waits for a condition, with microtasks only: the flows of MobX and the answers of the
 * false API resolve in microtasks.
 *
 * @param predicate - The condition of the end of the wait.
 * @throws An error when the condition is not true after 2000 microtasks.
 */
export async function waitFor(predicate: () => boolean): Promise<void> {
  for (let i = 0; i < 2000; i++) {
    if (predicate()) {
      return;
    }
    await Promise.resolve();
  }
  throw new Error('waitFor: the condition did not become true.');
}

/** Waits until the flows that run are done. */
export async function flush(): Promise<void> {
  for (let i = 0; i < 50; i++) {
    await Promise.resolve();
  }
}

/** Writes the URL of the browser without an event: the test sets the scene. */
export function setBrowserUrl(url: string): void {
  window.history.replaceState({}, '', url);
}

/** Simulates a change of location by the browser (the button Back, a link, the hash). */
export function browserNavigatesTo(url: string): void {
  setBrowserUrl(url);
  window.dispatchEvent(new PopStateEvent('popstate'));
}

/** Makes the root store on a false API. */
export function createTestApp(api: FalseApi = createFalseApi()): {app: AppStore; api: FalseApi} {
  return {app: new AppStore({api}), api};
}

/** A block of a page, with the values of a test. */
export function makeBlock(overrides: Partial<BlockView> = {}): BlockView {
  return {
    id: 'block-1',
    position: 0,
    kind: 'paragraph',
    gap_before: 'newline',
    markdown: 'The text.',
    gate: null,
    origin: {human: true},
    phantom: false,
    phantom_for_you: false,
    created_at: '2026-12-02T10:00:00Z',
    updated_at: '2026-12-02T10:00:00Z',
    ...overrides
  };
}

/** An item with its page, with the values of a test. */
export function makeItem(overrides: Partial<ItemFull> = {}): ItemFull {
  return {
    id: 7,
    kind: 'memory',
    slug: 'memory-index',
    title: 'The memory index',
    project: null,
    status: 'active',
    tags: [],
    fields: {},
    source: null,
    version: 3,
    created_at: '2026-12-01T10:00:00Z',
    updated_at: '2026-12-02T10:00:00Z',
    deleted_at: null,
    token_count: 57,
    relations: [],
    blocks: [makeBlock()],
    history: null,
    ...overrides
  };
}

/** A row of the list of the items, with the values of a test. */
export function makeRow(overrides: Partial<ItemRow> = {}): ItemRow {
  return {
    id: 7,
    kind: 'memory',
    slug: 'memory-index',
    title: 'The memory index',
    status: 'active',
    project: null,
    priority: null,
    updated_at: '2026-12-02T10:00:00Z',
    token_count: 57,
    deleted: false,
    ...overrides
  };
}

/** A child of an item, on a row made by `makeRow`. */
export function makeChild(row: Partial<ItemRow> = {}, child: Partial<ChildView> = {}): ChildView {
  return {item: makeRow(row), relations: [], named: false, ...child};
}

/**
 * The answer of the children of an item. By default the item 7 has no child. `row` changes
 * the item, and `children` replaces the children.
 */
export function makeChildren(
  row: Partial<ItemRow> = {},
  children: ChildView[] = []
): ChildrenResponse {
  return {item: makeRow(row), children};
}

/**
 * The answer of the roots of the tree. By default the item 7 is the only root, and no value
 * of the config is missing. `roots` replaces the roots, `row` changes the default root, and
 * `missing` replaces the missing values.
 */
export function makeTreeRoots(
  options: {roots?: ItemRow[]; row?: Partial<ItemRow>; missing?: MissingRoot[]} = {}
): TreeRootsResponse {
  return {
    roots: options.roots ?? [makeRow(options.row)],
    missing: options.missing ?? []
  };
}

/**
 * The answer of the graph of the page `/graph`. By default the graph is empty. `nodes`
 * replaces the nodes and `edges` replaces the arrows.
 */
export function makeGraph(
  nodes: ItemRow[] = [],
  edges: GraphEdge[] = []
): GraphResponse {
  return {nodes, edges};
}

/** An entry of the history, with the values of a test. */
export function makeHistoryEntry(overrides: Partial<HistoryView> = {}): HistoryView {
  return {
    seq: 1,
    entry: 1,
    at: '2026-12-02T10:00:00Z',
    identity: {name: 'human', workspace: 'host', project: null, branch: null, gate: null},
    item_id: 7,
    block_id: null,
    operation: 'set_title',
    entity: 'item',
    before: {entity: 'item', state: {title: 'A', version: 1}},
    after: {entity: 'item', state: {title: 'B', version: 2}},
    ref_seq: null,
    ...overrides
  };
}

/** A description with two kinds, one project and one relation type. */
export function makeDescribe(): DescribeOutput {
  return {
    version: '0.1.0',
    kinds: [
      {
        name: 'task',
        statuses: ['todo', 'doing', 'done'],
        terminal: ['done'],
        fields: [{name: 'priority', type: 'enum', required: false, values: ['low', 'high']}]
      },
      {
        name: 'memory',
        statuses: ['active', 'archived'],
        terminal: ['archived'],
        fields: []
      }
    ],
    relation_types: [{name: 'see-also', from: ['memory'], to: ['memory']}],
    projects: [{name: 'nazarick', trunk: 'main', workspaces: ['host']}],
    defaults: {trunks: ['main']},
    tools: ['search'],
    cli: [{group: 'item', commands: ['get_item']}]
  };
}
