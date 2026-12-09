import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {browserNavigatesTo, createFalseApi, deferred, flush, makeRow, setBrowserUrl, waitFor} from './testHelpers.js';

describe('ItemsListStore', () => {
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

  it('starts empty, and loads the list when the route has its data', async () => {
    const store = app.itemsList;
    expect(store.loading).toBe(true);
    expect(store.rows).toEqual([]);
    expect(store.error).toBeNull();

    await waitFor(() => !store.loading);

    expect(api.items).toHaveBeenCalledTimes(1);
    expect(api.items).toHaveBeenCalledWith({kind: undefined, project: undefined, status: undefined});
    expect(store.rows).toEqual([]);
  });

  it('loads when the route has its data, even when the store comes after the route', async () => {
    setBrowserUrl('/?kind=task&project=nazarick&status=all');
    const other = new AppStore({api});
    api.items.mockResolvedValue({items: [makeRow()]});

    const store = other.itemsList;
    await waitFor(() => !store.loading);

    expect(api.items).toHaveBeenCalledWith({kind: 'task', project: 'nazarick', status: 'all'});
    expect(store.rows).toHaveLength(1);
    expect(store.rows[0]!.id).toBe(7);
    expect(store.error).toBeNull();
    other.dispose();
  });

  it('loads the rows when the data of the route changes, and clears them when the data is null', async () => {
    api.items.mockResolvedValue({items: [makeRow()]});
    const store = app.itemsList;
    await waitFor(() => !store.loading);
    expect(api.items).toHaveBeenCalledTimes(1);
    expect(store.rows).toHaveLength(1);

    // The route of the item takes the place of the list: the data of the list is null.
    app.itemRoute.open('7');
    expect(store.rows).toEqual([]);
    expect(store.loading).toBe(false);

    api.items.mockResolvedValue({items: [makeRow(), makeRow({id: 8})]});
    browserNavigatesTo('/');
    await waitFor(() => store.rows.length === 2);

    expect(api.items).toHaveBeenCalledTimes(2);
    expect(store.rows.map((row) => row.id)).toEqual([7, 8]);
  });

  it('setFilter() writes the data of the route and the store loads with the filter', async () => {
    const store = app.itemsList;
    api.items.mockResolvedValue({items: []});
    await waitFor(() => !store.loading);

    api.items.mockResolvedValue({items: [makeRow({kind: 'task'})]});
    store.setFilter('kind', 'task');

    expect(app.itemsRoute.data).toEqual({kind: 'task', replaceCounter: 1});
    expect(window.location.search).toBe('?kind=task');
    await waitFor(() => store.rows.length === 1);
    expect(api.items).toHaveBeenLastCalledWith({kind: 'task', project: undefined, status: undefined});

    store.setFilter('kind', '');
    expect(app.itemsRoute.data).toEqual({replaceCounter: 2});
    expect(window.location.pathname).toBe('/');
    expect(window.location.search).toBe('');
  });

  it('keeps the message of an error, and clears it with the next load', async () => {
    const store = app.itemsList;
    await waitFor(() => !store.loading);

    api.items.mockRejectedValueOnce(new ApiError('invalid_argument', 'Bad kind.', {field: 'kind'}));
    store.setFilter('kind', 'nope');
    await waitFor(() => store.error !== null);

    expect(store.error).toBe('Bad kind.');
    expect(store.apiError?.field).toBe('kind');
    expect(store.loading).toBe(false);
    expect(store.rows).toEqual([]);

    store.setFilter('kind', 'task');
    await waitFor(() => !store.loading);

    expect(store.error).toBeNull();
    expect(store.apiError).toBeNull();
  });

  it('a slow load that is not the last does not replace the answer of the last load', async () => {
    const slow = deferred<{items: ReturnType<typeof makeRow>[]}>();
    const fast = deferred<{items: ReturnType<typeof makeRow>[]}>();
    api.items.mockImplementation((filters) => (filters.kind === undefined ? slow.promise : fast.promise));

    // The store loads the list with no filter, then the filter changes before the answer.
    const store = app.itemsList;
    store.setFilter('kind', 'task');
    fast.resolve({items: [makeRow({id: 8})]});
    await waitFor(() => !store.loading);
    expect(store.rows.map((row) => row.id)).toEqual([8]);

    slow.resolve({items: [makeRow({id: 7})]});
    await flush();

    expect(store.rows.map((row) => row.id)).toEqual([8]);
    expect(store.loading).toBe(false);
  });

  it('dispose() drops the reaction: the store does not load again', async () => {
    const store = app.itemsList;
    api.items.mockResolvedValue({items: []});
    await waitFor(() => !store.loading);
    vi.mocked(api.items).mockClear();

    store.dispose();
    store.setFilter('kind', 'task');
    await flush();

    expect(api.items).not.toHaveBeenCalled();
  });
});
