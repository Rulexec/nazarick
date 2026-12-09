import {describe, it, expect, afterEach, beforeEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';
import ItemList from './ItemList.svelte';
import {ApiError} from '../api/nazarickApi.js';
import {appContext, clickEvent, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {makeRow} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';

describe('ItemList', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    ({app, api} = startTestApp('/'));
  });

  afterEach(() => {
    endTestApp(app);
  });

  it('shows the rows of the list and the count', async () => {
    api.items.mockResolvedValue({
      items: [
        makeRow({id: 1, title: 'The memory index'}),
        makeRow({id: 2, title: 'The plan', kind: 'plan', project: 'nazarick', status: 'draft'}),
        makeRow({id: 3, title: 'Old', deleted: true})
      ]
    });

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 3);

    const rows = screen.container.querySelectorAll('tr.item');
    expect(rows).toHaveLength(3);
    expect(rows[0]!.querySelector('td')!.textContent).toBe('1');
    expect(rows[1]!.textContent).toContain('plan');
    expect(rows[1]!.textContent).toContain('nazarick');
    expect(rows[2]!.textContent).toContain('-');
    // The status is a badge with the name of the status.
    const badges = [...rows[1]!.querySelectorAll('.status-badge')].map((badge) =>
      badge.textContent?.trim()
    );
    expect(badges).toEqual(['draft']);
    expect(rows[0]!.querySelector('time')!.getAttribute('datetime')).toBe('2026-12-02T10:00:00Z');
    // The column of the tokens shows the count of the tokens of each page.
    expect([...rows].map((row) => row.querySelector('td.tokens')!.textContent)).toEqual([
      '57',
      '57',
      '57'
    ]);
    expect(screen.getByText('3 items')).toBeTruthy();
  });

  it('the select Sort sets the sort of the list, and the list loads in that order', async () => {
    api.items.mockResolvedValue({items: [makeRow()]});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 1 && app.describe.output !== null);

    const sort = screen.getByLabelText('Sort') as HTMLSelectElement;
    expect(sort.value).toBe('updated_desc');
    expect([...sort.options].map((option) => option.textContent)).toEqual([
      'last change first',
      'tokens, largest first',
      'tokens, smallest first'
    ]);

    sort.value = 'tokens_desc';
    await fireEvent.change(sort);
    expect(app.itemsRoute.data).toMatchObject({sort: 'tokens_desc'});
    await settle(() => !app.itemsList.loading);
    expect(api.items).toHaveBeenLastCalledWith({sort: 'tokens_desc'});
  });

  it('reads the sort from the URL', async () => {
    endTestApp(app);
    ({app, api} = startTestApp('/?sort=tokens_asc'));
    api.items.mockResolvedValue({items: []});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.describe.output !== null && !app.itemsList.loading);

    expect((screen.getByLabelText('Sort') as HTMLSelectElement).value).toBe('tokens_asc');
    expect(api.items).toHaveBeenLastCalledWith({sort: 'tokens_asc'});
  });

  it('calls setFilter with the value of each filter, and the list loads again', async () => {
    api.items.mockResolvedValue({items: [makeRow()]});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 1 && app.describe.output !== null);

    // The kinds and the projects come from the description.
    const kind = screen.getByLabelText('Kind') as HTMLSelectElement;
    expect([...kind.options].map((option) => option.textContent)).toEqual([
      'All',
      'task',
      'memory'
    ]);
    expect([
      ...(screen.getByLabelText('Project') as HTMLSelectElement).options
    ].map((option) => option.textContent)).toEqual(['All', 'nazarick']);

    kind.value = 'memory';
    await fireEvent.change(kind);
    expect(app.itemsRoute.data).toEqual({kind: 'memory', replaceCounter: 1});
    expect(window.location.search).toBe('?kind=memory');

    const project = screen.getByLabelText('Project') as HTMLSelectElement;
    project.value = 'nazarick';
    await fireEvent.change(project);
    expect(app.itemsRoute.data).toMatchObject({kind: 'memory', project: 'nazarick'});

    const status = screen.getByLabelText('Status') as HTMLSelectElement;
    expect([...status.options].map((option) => option.value)).toEqual(['active', 'all', 'archived']);
    status.value = 'archived';
    await fireEvent.change(status);
    expect(app.itemsRoute.data).toMatchObject({
      kind: 'memory',
      project: 'nazarick',
      status: 'archived'
    });

    await settle(() => !app.itemsList.loading);
    expect(api.items).toHaveBeenLastCalledWith({
      kind: 'memory',
      project: 'nazarick',
      status: 'archived'
    });

    // "All" removes the filter.
    kind.value = '';
    await fireEvent.change(kind);
    expect(app.itemsRoute.data).toMatchObject({project: 'nazarick', status: 'archived'});
    expect(app.itemsRoute.data!.kind).toBeUndefined();
  });

  it('reads the current value of the filters from the URL', async () => {
    endTestApp(app);
    ({app, api} = startTestApp('/?kind=task&project=nazarick&status=all'));
    api.items.mockResolvedValue({items: []});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.describe.output !== null && !app.itemsList.loading);

    expect((screen.getByLabelText('Kind') as HTMLSelectElement).value).toBe('task');
    expect((screen.getByLabelText('Project') as HTMLSelectElement).value).toBe('nazarick');
    expect((screen.getByLabelText('Status') as HTMLSelectElement).value).toBe('all');
    expect(screen.getByText('No item.')).toBeTruthy();
  });

  it('opens the item of a row', async () => {
    api.items.mockResolvedValue({items: [makeRow({id: 12, title: 'The plan'})]});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 1);

    const link = screen.getByRole('link', {name: 'The plan'});
    expect(link.getAttribute('href')).toBe('/items/12');
    await fireEvent.click(link);

    expect(window.location.pathname).toBe('/items/12');
  });

  it('the browser keeps the click with the meta key: the item opens in a new tab', async () => {
    api.items.mockResolvedValue({items: [makeRow({id: 12, title: 'The plan'})]});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 1);

    // The event is not prevented: the browser opens the item in a new tab. This tab stays.
    const event = clickEvent(screen.getByRole('link', {name: 'The plan'}), {metaKey: true});
    expect(event.defaultPrevented).toBe(false);
    expect(window.location.pathname).toBe('/');
  });

  it('copies the reference of the id of a row, and the title is still a link', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: {writeText},
      configurable: true
    });
    api.items.mockResolvedValue({items: [makeRow({id: 12, title: 'The plan'})]});

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.rows.length === 1);

    // The button is in the cell of the id, after the digits. It has no text, thus the text
    // of the cell is the digits. The class `id` keeps the two on one line.
    const cell = screen.container.querySelector('tr.item td')!;
    expect(cell.classList.contains('id')).toBe(true);
    expect(cell.textContent).toBe('12');
    const button = screen.getByRole('button', {name: 'Copy #12'});
    expect(cell.contains(button)).toBe(true);

    await fireEvent.click(button);
    await settle(() => screen.queryByRole('button', {name: 'Copied'}) !== null);

    expect(writeText).toHaveBeenCalledWith('#12');
    // The copy does not open the item. The link of the title is still there.
    expect(window.location.pathname).toBe('/');
    expect(screen.getByRole('link', {name: 'The plan'}).getAttribute('href')).toBe('/items/12');
  });

  it('shows the error of a load', async () => {
    api.items.mockRejectedValue(new ApiError('invalid_argument', 'Unknown kind.', {field: 'kind'}));

    const screen = render(ItemList, {context: appContext(app)});
    await settle(() => app.itemsList.error !== null);

    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain('invalid_argument');
    expect(alert.textContent).toContain('{"field":"kind"}');
    expect(screen.queryByText('No item.')).toBeNull();
  });

  it('shows the state loading', async () => {
    const screen = render(ItemList, {context: appContext(app)});
    expect(screen.getByText('Loading the items...')).toBeTruthy();
    await settle(() => !app.itemsList.loading);
    expect(screen.queryByText('Loading the items...')).toBeNull();
  });
});
