import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {SearchStore} from './SearchStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import type {SearchResults} from '../lib/api/schemas.js';
import {
  browserNavigatesTo,
  createFalseApi,
  deferred,
  flush,
  setBrowserUrl,
  waitFor
} from './testHelpers.js';

const RESULTS: SearchResults = {
  items: [
    {
      id: 7,
      kind: 'memory',
      slug: 'memory-index',
      title: 'The memory index',
      status: 'active',
      project: null,
      score: 1,
      blocks: []
    }
  ],
  blocks: 1,
  truncated: false
};

describe('SearchStore', () => {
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
    const store = new SearchStore({app, api});

    expect(store.results).toBeNull();
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.fieldError).toBeNull();
  });

  it('runs the search when the route gets its data', async () => {
    setBrowserUrl('/search?query=workforce&kinds=task');
    const other = new AppStore({api});
    api.search.mockResolvedValue(RESULTS);

    const store = other.search;
    await waitFor(() => !store.loading);

    expect(api.search).toHaveBeenCalledWith({query: 'workforce', kinds: ['task']});
    expect(store.results?.blocks).toBe(1);
    expect(store.error).toBeNull();
    other.dispose();
  });

  it('a page with no query is not a search: no call, no result, no error', async () => {
    const store = app.search;

    store.open();
    await flush();

    expect(api.search).not.toHaveBeenCalled();
    expect(store.results).toBeNull();
    expect(store.error).toBeNull();
    expect(store.loading).toBe(false);
    expect(window.location.pathname).toBe('/search');
  });

  it('submit() runs a search and updateInput() replaces the URL', async () => {
    api.search.mockResolvedValue(RESULTS);
    const store = app.search;

    store.submit({query: 'workforce'});
    await waitFor(() => store.results !== null);
    expect(api.search).toHaveBeenLastCalledWith({query: 'workforce'});

    api.search.mockResolvedValue({...RESULTS, blocks: 2});
    store.updateInput({query: 'workforce', limit: 20});
    await waitFor(() => store.results?.blocks === 2);

    expect(app.searchRoute.data).toEqual({query: 'workforce', limit: 20, replaceCounter: 1});
    expect(window.location.search).toBe('?query=workforce&limit=20');
    expect(api.search).toHaveBeenLastCalledWith({query: 'workforce', limit: 20});
  });

  it('clears the results when the data is null, and loads again when the browser comes back', async () => {
    api.search.mockResolvedValue(RESULTS);
    const store = app.search;

    store.submit({query: 'workforce'});
    await waitFor(() => store.results !== null);

    browserNavigatesTo('/');
    expect(store.results).toBeNull();
    expect(store.loading).toBe(false);

    browserNavigatesTo('/search?query=other');
    await waitFor(() => store.results !== null);
    expect(api.search).toHaveBeenLastCalledWith({query: 'other'});
  });

  it('puts the field of an ApiError in fieldError, and keeps its message', async () => {
    api.search.mockRejectedValue(new ApiError('invalid_argument', 'No such kind.', {field: 'kinds'}));
    const store = app.search;

    store.submit({query: 'x', kinds: ['nope' as never]});
    await waitFor(() => !store.loading);

    expect(store.error).toBe('No such kind.');
    expect(store.fieldError).toBe('kinds');
    expect(store.apiError?.code).toBe('invalid_argument');
    expect(store.results).toBeNull();

    // The next search clears the error.
    api.search.mockResolvedValue(RESULTS);
    store.submit({query: 'x'});
    await waitFor(() => store.results !== null);
    expect(store.error).toBeNull();
    expect(store.fieldError).toBeNull();
  });

  it('keeps the message of a TypeError when the daemon is not reachable', async () => {
    api.search.mockRejectedValue(new TypeError('Failed to fetch'));
    const store = app.search;

    store.submit({query: 'x'});
    await waitFor(() => !store.loading);

    expect(store.error).toBe('Failed to fetch');
    expect(store.fieldError).toBeNull();
  });

  it('a slow search that is not the last does not replace the answer of the last search', async () => {
    const slow = deferred<SearchResults>();
    const fast = deferred<SearchResults>();
    api.search.mockImplementation((input) => (input.query === 'slow' ? slow.promise : fast.promise));
    const store = app.search;

    store.submit({query: 'slow'});
    store.submit({query: 'fast'});
    fast.resolve({...RESULTS, blocks: 2});
    await waitFor(() => store.results?.blocks === 2);

    slow.resolve(RESULTS);
    await flush();

    expect(store.results?.blocks).toBe(2);
  });
});
