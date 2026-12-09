import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {ItemHistoryStore} from './ItemHistoryStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {
  browserNavigatesTo,
  createFalseApi,
  flush,
  makeHistoryEntry,
  makeItem,
  setBrowserUrl,
  waitFor
} from './testHelpers.js';

describe('ItemHistoryStore', () => {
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
    const store = new ItemHistoryStore({app, api});

    expect(store.item).toBeNull();
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.rows).toEqual([]);
    expect(store.versions).toEqual([]);
  });

  it('loads the item with its history when the route gets its data', async () => {
    setBrowserUrl('/items/7/history');
    const other = new AppStore({api});
    api.item.mockResolvedValue(makeItem({history: [makeHistoryEntry()]}));

    const store = other.itemHistory;
    await waitFor(() => !store.loading);

    expect(api.item).toHaveBeenCalledWith('7', true);
    expect(store.item?.id).toBe(7);
    expect(store.rows).toHaveLength(1);
    expect(store.rows[0]).toMatchObject({seq: 1, operation: 'set_title', entity: 'item', after: 'title: "A" -> "B", version: 1 -> 2'});
    other.dispose();
  });

  it('loads when the data of the route changes, and clears when the data is null', async () => {
    const store = app.itemHistory;
    api.item.mockResolvedValue(makeItem({history: [makeHistoryEntry()]}));

    app.historyRoute.open('7');
    await waitFor(() => store.item !== null);
    expect(api.item).toHaveBeenLastCalledWith('7', true);
    expect(store.rows).toHaveLength(1);

    api.item.mockResolvedValue(makeItem({id: 8, history: [makeHistoryEntry(), makeHistoryEntry({seq: 2, entry: 2})]}));
    app.historyRoute.open('8');
    await waitFor(() => store.item?.id === 8);

    expect(store.rows.map((row) => row.seq)).toEqual([1, 2]);

    browserNavigatesTo('/items/8');
    expect(store.item).toBeNull();
    expect(store.rows).toEqual([]);
    expect(store.loading).toBe(false);
  });

  it('keeps the message of an error', async () => {
    const store = app.itemHistory;
    api.item.mockRejectedValue(new ApiError('not_found', 'No item 9.'));

    app.historyRoute.open('9');
    await waitFor(() => !store.loading);

    expect(store.error).toBe('No item 9.');
    expect(store.apiError?.code).toBe('not_found');
  });

  it('open() opens the page of the history', () => {
    const store = app.itemHistory;

    store.open('7');

    expect(app.historyRoute.data).toEqual({id: '7'});
    expect(window.location.pathname).toBe('/items/7/history');
  });

  it('a slow load that is not the last does not replace the answer of the last load', async () => {
    const store = app.itemHistory;
    let resolveSlow!: (item: ReturnType<typeof makeItem>) => void;
    api.item.mockImplementation((id) =>
      id === '7' ? new Promise((resolve) => (resolveSlow = resolve)) : Promise.resolve(makeItem({id: 8}))
    );

    app.historyRoute.open('7');
    app.historyRoute.open('8');
    await waitFor(() => store.item?.id === 8);

    resolveSlow(makeItem({id: 7}));
    await flush();

    expect(store.item?.id).toBe(8);
  });
});
