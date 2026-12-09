import {describe, it, expect, afterEach, beforeEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';

import ItemHistoryPage from './ItemHistoryPage.svelte';
import HistoryList from './HistoryList.svelte';
import VersionList from './VersionList.svelte';
import {appContext, clickEvent, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {historyRow} from '../history/rows.js';
import {makeHistoryEntry, makeItem} from '../../stores/testHelpers.js';
import type {HistoryView} from '../api/schemas.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';

/** The history of an item with three transactions; the last one is an undo. */
function historyOfItem(): HistoryView[] {
  return [
    makeHistoryEntry({
      seq: 3,
      entry: 4,
      at: '2026-12-03T10:00:00Z',
      before: {entity: 'item', state: {title: 'B', version: 2}},
      after: {entity: 'item', state: {title: 'C', version: 3}}
    }),
    makeHistoryEntry({seq: 2, entry: 3, operation: 'undo', entity: null, before: null, after: null, ref_seq: 1}),
    makeHistoryEntry({
      seq: 1,
      entry: 2,
      at: '2026-12-01T10:00:00Z',
      operation: 'block_insert',
      entity: 'block',
      block_id: 'abcd1234',
      before: null,
      after: {entity: 'block', state: {markdown: 'The text.'}}
    }),
    makeHistoryEntry({
      seq: 1,
      entry: 1,
      at: '2026-12-01T10:00:00Z',
      before: null,
      after: {entity: 'item', state: {title: 'A', version: 1}}
    })
  ];
}

describe('HistoryList', () => {
  let app: AppStore;

  beforeEach(() => {
    ({app} = startTestApp('/history'));
  });

  afterEach(() => {
    endTestApp(app);
  });

  it('shows the rows of the history', async () => {
    const rows = [
      historyRow(
        makeHistoryEntry({
          at: '2026-12-02T10:00:00Z',
          identity: {name: 'coder', workspace: 'projects', project: 'nazarick', branch: 'feature-x', gate: 'g1'},
          operation: 'block_replace',
          entity: 'block',
          block_id: 'abcd1234',
          before: {entity: 'block', state: {markdown: 'Old text.'}},
          after: {entity: 'block', state: {markdown: 'New text.'}}
        })
      ),
      historyRow(makeHistoryEntry({entry: 2}))
    ];

    const screen = render(HistoryList, {props: {rows, showItem: false}, context: appContext(app)});

    const headers = [...screen.container.querySelectorAll('th')].map((th) => th.textContent);
    expect(headers).toEqual(['time', 'identity', 'operation', 'entity', 'block', 'before', 'after']);

    const entries = screen.container.querySelectorAll('tr.entry');
    expect(entries).toHaveLength(2);
    expect(entries[0]!.querySelector('time')!.getAttribute('datetime')).toBe('2026-12-02T10:00:00Z');
    expect(entries[0]!.textContent).toContain('coder (feature-x, g1)');
    expect(entries[0]!.textContent).toContain('block_replace');
    expect(entries[0]!.textContent).toContain('Old text.');
    expect(entries[0]!.textContent).toContain('New text.');
    expect(entries[1]!.textContent).toContain('human');
    expect(entries[1]!.textContent).toContain('title: "A" -> "B"');
  });

  it('shows the full texts after a click on the row', async () => {
    const screen = render(HistoryList, {
      props: {rows: [historyRow(makeHistoryEntry())], showItem: false},
      context: appContext(app)
    });

    const states = screen.container.querySelectorAll('pre.state');
    expect([...states].every((pre) => pre.classList.contains('collapsed'))).toBe(true);

    await fireEvent.click(screen.container.querySelector('tr.entry')!);
    expect([...states].every((pre) => !pre.classList.contains('collapsed'))).toBe(true);

    await fireEvent.click(screen.container.querySelector('tr.entry')!);
    expect([...states].every((pre) => pre.classList.contains('collapsed'))).toBe(true);
  });

  it('opens the item at the block of the entry', async () => {
    const rows = [
      historyRow(
        makeHistoryEntry({
          entity: 'block',
          block_id: 'abcd1234',
          before: null,
          after: {entity: 'block', state: {markdown: 'The text.'}}
        })
      )
    ];

    const screen = render(HistoryList, {props: {rows, showItem: false}, context: appContext(app)});

    expect(screen.getByRole('link', {name: 'abcd1234'}).getAttribute('href')).toBe(
      '/items/7#block-abcd1234'
    );

    await fireEvent.click(screen.getByRole('link', {name: 'abcd1234'}));

    expect(window.location.pathname).toBe('/items/7');
    expect(window.location.hash).toBe('#block-abcd1234');
    // The click on the link does not change the collapse of the row.
    expect(screen.container.querySelector('pre.state')!.classList.contains('collapsed')).toBe(true);
  });

  it('shows the item as a link when showItem is true', async () => {
    const rows = [historyRow(makeHistoryEntry()), historyRow(makeHistoryEntry({seq: 2, entry: 2, item_id: null}))];

    const screen = render(HistoryList, {props: {rows, showItem: true}, context: appContext(app)});

    expect(screen.getByRole('columnheader', {name: 'item'})).toBeTruthy();
    await fireEvent.click(screen.getByRole('link', {name: '#7'}));
    expect(window.location.pathname).toBe('/items/7');
    expect(screen.container.querySelector('pre.state')!.classList.contains('collapsed')).toBe(true);
    // An entry with no item shows a dash, not a link.
    expect(screen.getAllByRole('row')[2]!.textContent).toContain('-');
  });

  it('says that the history has no entry', () => {
    const screen = render(HistoryList, {props: {rows: [], showItem: false}, context: appContext(app)});

    expect(screen.getByText('No entry.')).toBeTruthy();
  });
});

describe('ItemHistoryPage', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    ({app, api} = startTestApp('/items/7/history'));
  });

  afterEach(() => {
    endTestApp(app);
  });

  it('shows the title of the item, the link Item, the versions and the entries', async () => {
    api.item.mockResolvedValue(makeItem({history: historyOfItem()}));

    const screen = render(ItemHistoryPage, {context: appContext(app)});
    await settle(() => app.itemHistory.item !== null);

    expect(screen.getByRole('heading', {level: 1}).textContent).toBe('History of The memory index');
    expect(screen.getByRole('heading', {name: 'Versions'})).toBeTruthy();
    expect(screen.getByRole('heading', {name: 'Entries'})).toBeTruthy();
    expect(screen.container.querySelectorAll('tr.entry')).toHaveLength(4);
    // The page of an item has no column of the item.
    expect(screen.queryByRole('columnheader', {name: 'item'})).toBeNull();

    // The link has the digits of the id, not the slug of a URL.
    expect(screen.getByRole('link', {name: 'Item'}).getAttribute('href')).toBe('/items/7');
    await fireEvent.click(screen.getByRole('link', {name: 'Item'}));
    expect(window.location.pathname).toBe('/items/7');
  });

  it('shows the error of a load', async () => {
    api.item.mockRejectedValue(new Error('The daemon is not reachable.'));

    const screen = render(ItemHistoryPage, {context: appContext(app)});
    await settle(() => app.itemHistory.error !== null);

    expect(screen.getByRole('alert').textContent).toContain('The daemon is not reachable.');
    expect(screen.getByRole('heading', {level: 1}).textContent).toBe('History of item 7');
  });
});

describe('VersionList', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    ({app, api} = startTestApp('/items/7/history'));
  });

  afterEach(() => {
    endTestApp(app);
    vi.restoreAllMocks();
  });

  it('shows the versions, the newest first, with the operations of each one', async () => {
    api.item.mockResolvedValue(makeItem({history: historyOfItem()}));

    const screen = render(VersionList, {context: appContext(app)});
    await settle(() => app.itemHistory.item !== null);

    const rows = [...screen.container.querySelectorAll('li.version-row')];
    expect(rows.map((row) => row.querySelector('.version')!.textContent)).toEqual([
      'Version 3',
      'Version 1'
    ]);
    expect(rows[0]!.textContent).toContain('set_title');
    expect(rows[0]!.textContent).toContain('human');
    expect(rows[1]!.textContent).toContain('block_insert, set_title');
    expect(rows[1]!.querySelector('time')!.getAttribute('datetime')).toBe('2026-12-01T10:00:00Z');
  });

  it('opens a version that can be rebuilt, and refuses a version below an undo', async () => {
    api.item.mockResolvedValue(makeItem({history: historyOfItem()}));

    const screen = render(VersionList, {context: appContext(app)});
    await settle(() => app.itemHistory.item !== null);
    const replaceState = vi.spyOn(window.history, 'replaceState');
    const pushState = vi.spyOn(window.history, 'pushState');
    replaceState.mockClear();
    pushState.mockClear();

    // Only the version 3 can be rebuilt: it has the link.
    const links = screen.getAllByRole('link', {name: 'Open'});
    expect(links).toHaveLength(1);
    expect(links[0]!.getAttribute('href')).toBe('/items/7/versions/3');
    expect(links[0]!.getAttribute('data-router')).toBe('replace');

    // A plain click replaces the entry of the page of the history, as before.
    expect(clickEvent(links[0]!).defaultPrevented).toBe(true);
    expect(String(replaceState.mock.calls[0]![2])).toBe('/items/7/versions/3');
    expect(pushState).not.toHaveBeenCalled();
    expect(app.historyRoute.data).toBeNull();

    // The undo of the seq 2 makes the version 1 impossible to rebuild: no link.
    const refused = screen.getByText('Open', {selector: 'span.disabled'});
    expect(refused.getAttribute('aria-disabled')).toBe('true');
    expect((refused.closest('.open') as HTMLElement).title).toBe('This version cannot be rebuilt exactly.');
  });

  it('says that the item has no version', async () => {
    api.item.mockResolvedValue(makeItem({history: []}));

    const screen = render(VersionList, {context: appContext(app)});
    await settle(() => app.itemHistory.item !== null);

    expect(screen.getByText('No version.')).toBeTruthy();
  });
});
