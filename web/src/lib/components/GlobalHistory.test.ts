import {describe, it, expect, afterEach, beforeEach} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';
import GlobalHistory from './GlobalHistory.svelte';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {makeHistoryEntry} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';

describe('GlobalHistory', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    ({app, api} = startTestApp('/history'));
  });

  afterEach(() => {
    endTestApp(app);
  });

  it('shows the entries with the column of the item', async () => {
    api.history.mockResolvedValue({
      entries: [
        makeHistoryEntry({seq: 5, entry: 5, item_id: 8}),
        makeHistoryEntry({seq: 4, entry: 4, operation: 'set_status', item_id: 7})
      ]
    });

    const screen = render(GlobalHistory, {context: appContext(app)});
    await settle(() => app.globalHistory.entries.length === 2);

    expect(api.history).toHaveBeenCalledWith({});
    expect(screen.getByRole('columnheader', {name: 'item'})).toBeTruthy();
    expect(screen.container.querySelectorAll('tr.entry')).toHaveLength(2);
    expect(screen.getByRole('link', {name: '#8'}).getAttribute('href')).toBe('/items/8');
    expect(screen.getByText('2 entries')).toBeTruthy();
  });

  it('sets a filter on each change of a field, and removes it on an empty value', async () => {
    api.history.mockResolvedValue({entries: []});

    const screen = render(GlobalHistory, {context: appContext(app)});
    await settle(() => !app.globalHistory.loading);

    const item = screen.getByLabelText('Item (id)') as HTMLInputElement;
    item.value = '7';
    await fireEvent.input(item);
    expect(app.globalHistoryRoute.data).toEqual({item: 7, replaceCounter: 1});

    const identity = screen.getByLabelText('Identity') as HTMLInputElement;
    identity.value = 'coder';
    await fireEvent.input(identity);
    const since = screen.getByLabelText('Since') as HTMLInputElement;
    since.value = '2026-12-01';
    await fireEvent.input(since);
    const limit = screen.getByLabelText('Limit') as HTMLSelectElement;
    limit.value = '20';
    await fireEvent.change(limit);

    expect(app.globalHistoryRoute.data).toMatchObject({
      item: 7,
      identity: 'coder',
      since: '2026-12-01',
      limit: 20
    });
    expect(window.location.search).toBe('?item=7&identity=coder&since=2026-12-01&limit=20');
    await settle(() => !app.globalHistory.loading);
    expect(api.history).toHaveBeenLastCalledWith({
      item: 7,
      identity: 'coder',
      since: '2026-12-01',
      limit: 20
    });

    item.value = '';
    await fireEvent.input(item);
    expect(app.globalHistoryRoute.data!.item).toBeUndefined();
    expect(window.location.search).toBe('?identity=coder&since=2026-12-01&limit=20');
  });

  it('reads the filters from the URL', async () => {
    endTestApp(app);
    ({app, api} = startTestApp('/history?identity=coder&limit=50'));
    api.history.mockResolvedValue({entries: []});

    const screen = render(GlobalHistory, {context: appContext(app)});
    await settle(() => !app.globalHistory.loading);

    expect((screen.getByLabelText('Identity') as HTMLInputElement).value).toBe('coder');
    expect((screen.getByLabelText('Limit') as HTMLSelectElement).value).toBe('50');
    expect(api.history).toHaveBeenCalledWith({identity: 'coder', limit: 50});
  });

  it('opens the item of an entry', async () => {
    api.history.mockResolvedValue({entries: [makeHistoryEntry({item_id: 8})]});

    const screen = render(GlobalHistory, {context: appContext(app)});
    await settle(() => app.globalHistory.entries.length === 1);

    await fireEvent.click(screen.getByRole('link', {name: '#8'}));

    expect(window.location.pathname).toBe('/items/8');
  });
});
