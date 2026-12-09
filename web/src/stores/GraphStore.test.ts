import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {GraphStore} from './GraphStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import type {GraphResponse} from '../lib/api/schemas.js';
import {
  browserNavigatesTo,
  createFalseApi,
  deferred,
  flush,
  makeGraph,
  makeRow,
  setBrowserUrl,
  waitFor
} from './testHelpers.js';

const GRAPH: GraphResponse = makeGraph(
  [
    makeRow({id: 7, kind: 'task', slug: 'a-task', title: 'A task', status: 'todo'}),
    makeRow({id: 8, kind: 'plan', slug: 'a-plan', title: 'A plan', status: 'Draft'})
  ],
  [{from: 7, type: 'has-plan', to: 8}]
);

describe('GraphStore', () => {
  let api: ReturnType<typeof createFalseApi>;
  let app: AppStore;

  beforeEach(() => {
    setBrowserUrl('/');
    api = createFalseApi();
    app = new AppStore({api});
    // The router listens to the browser: the tests simulate the button Back.
    app.router.start();
  });

  afterEach(() => {
    app.dispose();
  });

  it('starts empty', () => {
    const store = new GraphStore({app, api});

    expect(store.graph).toBeNull();
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.fieldError).toBeNull();
  });

  it('loads the graph when the route gets its data, and gives the filters to the API', async () => {
    setBrowserUrl('/graph?kind=task&status=Draft&project=nazarick&type=has-plan');
    const other = new AppStore({api});
    api.graph.mockResolvedValue(GRAPH);

    const store = other.graph;
    await waitFor(() => !store.loading);

    expect(api.graph).toHaveBeenCalledTimes(1);
    expect(api.graph).toHaveBeenCalledWith({
      kinds: ['task'],
      status: ['Draft'],
      project: 'nazarick',
      types: ['has-plan']
    });
    expect(store.graph).toEqual(GRAPH);
    expect(store.error).toBeNull();
    other.dispose();
  });

  it('loads again when the filters change, and replaces the graph', async () => {
    api.graph.mockResolvedValue(GRAPH);
    const store = app.graph;

    store.open();
    await waitFor(() => store.graph !== null);
    expect(api.graph).toHaveBeenLastCalledWith({});
    expect(window.location.pathname).toBe('/graph');

    api.graph.mockResolvedValue(makeGraph([GRAPH.nodes[1]!]));
    store.setFilters({kinds: ['plan']});
    await waitFor(() => store.graph?.nodes.length === 1);

    expect(api.graph).toHaveBeenLastCalledWith({kinds: ['plan']});
    expect(app.graphRoute.data).toEqual({kinds: ['plan'], replaceCounter: 1});
    expect(window.location.search).toBe('?kind=plan');
  });

  it('clears the graph when the data is null, and loads again when the browser comes back', async () => {
    api.graph.mockResolvedValue(GRAPH);
    const store = app.graph;

    store.open();
    await waitFor(() => store.graph !== null);

    browserNavigatesTo('/');
    expect(store.graph).toBeNull();
    expect(store.loading).toBe(false);

    browserNavigatesTo('/graph?status=active');
    await waitFor(() => store.graph !== null);
    expect(api.graph).toHaveBeenLastCalledWith({status: 'active'});
  });

  it('keeps the message and the field of an ApiError, and the next load clears them', async () => {
    api.graph.mockRejectedValue(new ApiError('invalid_argument', 'No such kind.', {field: 'kind'}));
    const store = app.graph;

    store.setFilters({kinds: ['nope']});
    await waitFor(() => !store.loading);

    expect(store.error).toBe('No such kind.');
    expect(store.fieldError).toBe('kind');
    expect(store.apiError?.code).toBe('invalid_argument');
    expect(store.graph).toBeNull();

    api.graph.mockResolvedValue(GRAPH);
    store.setFilters({kinds: []});
    await waitFor(() => store.graph !== null);
    expect(store.error).toBeNull();
    expect(store.fieldError).toBeNull();
  });

  it('keeps the message of a TypeError when the daemon is not reachable', async () => {
    api.graph.mockRejectedValue(new TypeError('Failed to fetch'));
    const store = app.graph;

    store.open();
    await waitFor(() => !store.loading);

    expect(store.error).toBe('Failed to fetch');
    expect(store.fieldError).toBeNull();
  });

  it('a slow load that is not the last does not replace the answer of the last load', async () => {
    const slow = deferred<GraphResponse>();
    const fast = deferred<GraphResponse>();
    api.graph.mockImplementation((filters) =>
      filters.status === 'active' ? fast.promise : slow.promise
    );
    const store = app.graph;

    store.open();
    store.setFilters({status: 'active'});
    fast.resolve(makeGraph([GRAPH.nodes[0]!]));
    await waitFor(() => store.graph !== null);

    slow.resolve(GRAPH);
    await flush();

    expect(store.graph?.nodes.length).toBe(1);
  });
});
