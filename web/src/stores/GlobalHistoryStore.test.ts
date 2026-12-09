import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {GlobalHistoryStore} from './GlobalHistoryStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {browserNavigatesTo, createFalseApi, flush, makeHistoryEntry, setBrowserUrl, waitFor} from './testHelpers.js';

describe('GlobalHistoryStore', () => {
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
    const store = new GlobalHistoryStore({app, api});

    expect(store.entries).toEqual([]);
    expect(store.rows).toEqual([]);
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
  });

  it('loads the entries when the route gets its data', async () => {
    setBrowserUrl('/history?identity=bob&limit=20');
    const other = new AppStore({api});
    api.history.mockResolvedValue({entries: [makeHistoryEntry()]});

    const store = other.globalHistory;
    await waitFor(() => !store.loading);

    expect(api.history).toHaveBeenCalledWith({item: undefined, identity: 'bob', since: undefined, limit: 20});
    expect(store.entries).toHaveLength(1);
    expect(store.rows[0]).toMatchObject({seq: 1, identity: 'human', operation: 'set_title'});
    other.dispose();
  });

  it('loads when the data of the route changes, and clears when the data is null', async () => {
    api.history.mockResolvedValue({entries: [makeHistoryEntry()]});
    const store = app.globalHistory;

    store.open();
    await waitFor(() => store.entries.length === 1);
    expect(api.history).toHaveBeenLastCalledWith({item: undefined, identity: undefined, since: undefined, limit: undefined});

    api.history.mockResolvedValue({entries: [makeHistoryEntry(), makeHistoryEntry({seq: 2, entry: 2})]});
    store.setFilter('limit', 50);
    await waitFor(() => store.entries.length === 2);
    expect(api.history).toHaveBeenLastCalledWith({item: undefined, identity: undefined, since: undefined, limit: 50});

    browserNavigatesTo('/');
    expect(store.entries).toEqual([]);
    expect(store.rows).toEqual([]);
    expect(store.loading).toBe(false);
  });

  it('setFilter() removes a filter with an empty value', async () => {
    api.history.mockResolvedValue({entries: []});
    const store = app.globalHistory;
    store.open();
    await waitFor(() => !store.loading);

    store.setFilter('identity', 'bob');
    await waitFor(() => !store.loading);
    store.setFilter('identity', '');
    await waitFor(() => !store.loading);

    expect(api.history).toHaveBeenLastCalledWith({item: undefined, identity: undefined, since: undefined, limit: undefined});
    expect(window.location.pathname).toBe('/history');
    expect(window.location.search).toBe('');
  });

  it('keeps the message of an error', async () => {
    api.history.mockRejectedValue(new ApiError('invalid_argument', 'Bad limit.', {field: 'limit'}));
    const store = app.globalHistory;

    store.open();
    await waitFor(() => !store.loading);

    expect(store.error).toBe('Bad limit.');
    expect(store.apiError?.field).toBe('limit');
    expect(store.entries).toEqual([]);
  });

  it('a slow load that is not the last does not replace the answer of the last load', async () => {
    const store = app.globalHistory;
    let resolveSlow!: (entries: {entries: ReturnType<typeof makeHistoryEntry>[]}) => void;
    api.history.mockImplementation((filters) =>
      filters.limit === undefined ? new Promise((resolve) => (resolveSlow = resolve)) : Promise.resolve({entries: [makeHistoryEntry(), makeHistoryEntry({seq: 2})]})
    );

    store.open();
    store.setFilter('limit', 50);
    await waitFor(() => store.entries.length === 2);

    resolveSlow({entries: [makeHistoryEntry()]});
    await flush();

    expect(store.entries).toHaveLength(2);
  });
});
