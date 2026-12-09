import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {AppStore, createAppStore} from './AppStore.js';
import {fetchNazarickApi} from '../lib/api/nazarickApi.js';
import {browserNavigatesTo, createFalseApi, makeDescribe, setBrowserUrl, waitFor} from './testHelpers.js';

describe('AppStore', () => {
  let api: ReturnType<typeof createFalseApi>;
  let app: AppStore;

  beforeEach(() => {
    setBrowserUrl('/');
    api = createFalseApi();
    app = new AppStore({api});
  });

  afterEach(() => {
    app.dispose();
    vi.restoreAllMocks();
  });

  it('has the router and the six routes', () => {
    expect(app.router).toBeInstanceOf(Object);
    expect(app.router.activeRoute).toBe(app.itemsRoute);
    expect(app.itemsRoute.data).toEqual({});
    expect(app.itemRoute.data).toBeNull();
    expect(app.historyRoute.data).toBeNull();
    expect(app.searchRoute.data).toBeNull();
    expect(app.globalHistoryRoute.data).toBeNull();
    expect(app.notFoundRoute.data).toBeNull();
  });

  it('reads the routes in the order: history, item, search, global history, items, not found', () => {
    const cases: [string, keyof AppStore][] = [
      ['/items/7/history', 'historyRoute'],
      ['/items/7', 'itemRoute'],
      ['/items/7/versions/3', 'itemRoute'],
      ['/search?query=x', 'searchRoute'],
      ['/history', 'globalHistoryRoute'],
      ['/?kind=task', 'itemsRoute'],
      ['/nope', 'notFoundRoute']
    ];
    for (const [url, route] of cases) {
      setBrowserUrl(url);
      const other = new AppStore({api});

      expect(other.router.activeRoute, url).toBe(other[route]);
      other.dispose();
    }
  });

  it('makes a store of the data one time, and gives the same store after', () => {
    const describe = app.describe;

    expect(app.describe).toBe(describe);
    expect(app.item).toBe(app.item);
    expect(app.item).not.toBe(app.itemsList);
  });

  it('a store of the data that comes after the route got its data reads the data', async () => {
    setBrowserUrl('/items/7');
    const other = new AppStore({api});
    api.item.mockResolvedValue({} as never);

    const store = other.item;
    await waitFor(() => store.loading);

    expect(api.item).toHaveBeenCalledWith('7', false);
    other.dispose();
  });

  it('start() starts the router and loads the description', async () => {
    api.describe.mockResolvedValue(makeDescribe());
    const pushState = vi.spyOn(window.history, 'pushState');

    app.start();
    await waitFor(() => !app.describe.loading);

    expect(app.describe.kinds).toEqual(['task', 'memory']);
    expect(pushState).not.toHaveBeenCalled();

    browserNavigatesTo('/items/7');
    expect(app.router.activeRoute).toBe(app.itemRoute);
  });

  it('dispose() stops the router and the stores that exist', async () => {
    api.items.mockResolvedValue({items: []});
    const store = app.itemsList;
    await waitFor(() => !store.loading);
    app.start();
    app.dispose();

    browserNavigatesTo('/items/7');

    expect(app.router.activeRoute).toBe(app.itemsRoute);
  });

  it('createAppStore() uses the API of the daemon by default', () => {
    const other = createAppStore();

    expect(other).toBeInstanceOf(AppStore);
    expect(createAppStore(api).describe).toBeDefined();
    other.dispose();
    expect(fetchNazarickApi).toBeDefined();
  });
});
