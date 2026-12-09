import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';

import RelationTable from './RelationTable.svelte';
import {appContext, clickEvent, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {createFalseApi, makeDescribe, makeItem, makeRow, type FalseApi} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {DescribeOutput, ItemRow, RelationView} from '../api/schemas.js';

describe('RelationTable', () => {
  /** The description with the statuses of `task` and of `memory` of the daemon. */
  const DESCRIBE: DescribeOutput = {
    ...makeDescribe(),
    kinds: [
      {
        name: 'task',
        statuses: ['Initial', 'Draft', 'Completed', 'Cancelled'],
        terminal: ['Completed', 'Cancelled'],
        fields: []
      },
      {name: 'memory', statuses: ['Active', 'Archived'], terminal: ['Archived'], fields: []}
    ]
  };

  /** A relation of the item 7. */
  function relation(
    id: number,
    row: Partial<ItemRow>,
    relation: Partial<RelationView> = {}
  ): RelationView {
    return {
      type: 'see-also',
      direction: 'out',
      other: makeRow({id, kind: 'task', status: 'Initial', title: `Item ${id}`, ...row}),
      dangling: false,
      ...relation
    };
  }

  /**
   * The relations of the item, by id of the other item:
   * 1 `Zed` (task, Initial, out), 2 `Alpha` (task, Draft, in), 3 `Beta` (task, Initial, out),
   * 4 `Gamma` (memory, Active, in), 5 `Delta` (task, Completed, out), 6 `Epsilon` (memory,
   * Archived, in), and 7 a dangling relation.
   */
  const RELATIONS: RelationView[] = [
    relation(1, {title: 'Zed', updated_at: '2026-12-01T10:00:00Z'}),
    relation(
      2,
      {title: 'Alpha', status: 'Draft', updated_at: '2026-12-03T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(3, {title: 'Beta', updated_at: '2026-12-05T10:00:00Z'}, {type: 'has-plan'}),
    relation(
      4,
      {kind: 'memory', status: 'Active', title: 'Gamma', updated_at: '2026-12-04T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(5, {title: 'Delta', status: 'Completed', updated_at: '2026-12-02T10:00:00Z'}),
    relation(
      6,
      {kind: 'memory', status: 'Archived', title: 'Epsilon', updated_at: '2026-12-06T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(
      7,
      {title: '', status: '', updated_at: '', deleted: true},
      {direction: 'in', dangling: true}
    )
  ];

  let app: AppStore;
  let api: FalseApi;

  /** Opens the item 7 with its relations. The description loads before the item. */
  function start(relations: RelationView[] = RELATIONS): void {
    const falseApi = createFalseApi();
    // The answers are set before the start: the load of the description starts with the store.
    falseApi.describe.mockResolvedValue(DESCRIBE);
    falseApi.item.mockResolvedValue(makeItem({relations}));
    ({app, api} = startTestApp('/items/7', falseApi));
  }

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  /** Renders the table and waits for the item and the description. */
  async function show(relations: RelationView[] = RELATIONS) {
    start(relations);
    const screen = render(RelationTable, {context: appContext(app)});
    await settle(() => app.item.item !== null && app.describe.output !== null);
    return screen;
  }

  /** The titles of the rows of the table, in their order. A missing item has no link. */
  function titles(screen: Awaited<ReturnType<typeof show>>): (string | undefined)[] {
    const cells = [...screen.container.querySelectorAll('table.relations-table tbody td.title')];
    return cells.map((cell) => cell.textContent?.replace(/\s+/g, ' ').trim());
  }

  /** The order of the sort on the head of a column: the attribute `aria-sort`, or `null`. */
  function sortOf(screen: Awaited<ReturnType<typeof show>>, label: string): string | null {
    const head = screen.getByRole('columnheader', {name: label});
    return head.getAttribute('aria-sort');
  }

  async function select(screen: Awaited<ReturnType<typeof show>>, label: string, value: string): Promise<void> {
    const control = screen.getByLabelText(label) as HTMLSelectElement;
    control.value = value;
    await fireEvent.change(control);
    await settle(() => true);
  }

  it('shows the relations in one table, by title, with the count', async () => {
    const screen = await show();

    // The empty title of the missing item is first. The terminal statuses are not there.
    expect(titles(screen)).toEqual([
      'missing item',
      '#2 Alpha',
      '#3 Beta',
      '#4 Gamma',
      '#1 Zed'
    ]);
    expect(screen.getByText('5 of 7 relations')).toBeTruthy();
    expect(screen.getByRole('columnheader', {name: 'Title'}).getAttribute('aria-sort')).toBe('ascending');
    expect(screen.getByText('↑')).toBeTruthy();
    expect(screen.queryByText('↓')).toBeNull();

    // The six heads are buttons.
    for (const label of ['Title', 'Status', 'Kind', 'Direction', 'Type', 'Updated']) {
      expect(screen.getByRole('button', {name: label}).tagName).toBe('BUTTON');
    }

    // The columns of a row: the status is a badge, then the kind, the direction and the type.
    const first = screen.container.querySelector('table.relations-table tbody tr')!;
    expect([...first.querySelectorAll('td')].map((cell) => cell.className)).toEqual([
      'title',
      'status',
      'kind',
      'direction',
      'type',
      'updated'
    ]);
    const second = screen.container.querySelectorAll('table.relations-table tbody tr')[1]!;
    expect(second.querySelector('td.status .status-badge')!.textContent?.trim()).toBe('Draft');
    expect(second.querySelector('td.kind')!.textContent?.trim()).toBe('task');
    expect(second.querySelector('td.direction')!.textContent?.trim()).toBe('in');
    expect(second.querySelector('td.type')!.textContent?.trim()).toBe('see-also');
    expect(second.querySelector('time')!.getAttribute('datetime')).toBe('2026-12-03T10:00:00Z');
    expect(
      (screen.getByRole('link', {name: '#2 Alpha'}).getAttribute('href'))
    ).toBe('/items/2');
  });

  it('filters by the group of the statuses', async () => {
    const screen = await show();
    expect((screen.getByLabelText('Status') as HTMLSelectElement).value).toBe('open');

    await select(screen, 'Status', 'done');
    expect(titles(screen)).toEqual(['#5 Delta', '#6 Epsilon']);
    expect(screen.getByText('2 of 7 relations')).toBeTruthy();

    await select(screen, 'Status', 'all');
    expect(titles(screen)).toHaveLength(7);
    expect(screen.getByText('7 of 7 relations')).toBeTruthy();
  });

  it('hides a status from the popup of the statuses', async () => {
    const screen = await show();
    const details = screen.container.querySelector<HTMLDetailsElement>('details.relation-statuses')!;
    expect(details.open).toBe(false);

    clickEvent(screen.getByText('Statuses'));
    await settle(() => true);
    expect(details.open).toBe(true);
    // The group is open: the popup has the three statuses that are not terminal.
    const labels = [...details.querySelectorAll('label.check')].map((label) =>
      label.textContent?.replace(/\s+/g, ' ').trim()
    );
    expect(labels).toEqual(['Initial', 'Draft', 'Active']);

    await fireEvent.click(screen.getByLabelText('Initial'));
    await settle(() => app.item.relationHiddenList.length === 1);
    expect(titles(screen)).toEqual(['missing item', '#2 Alpha', '#4 Gamma']);
    expect(screen.getByText('3 of 7 relations')).toBeTruthy();
    expect(screen.getByText(/1 hidden/)).toBeTruthy();
    expect(localStorage.getItem('nazarick.relations.hiddenStatuses')).toBe('["Initial"]');

    // A second group checks each checkbox again.
    await select(screen, 'Status', 'all');
    const boxes = [...details.querySelectorAll('label.check')].map((label) =>
      label.textContent?.replace(/\s+/g, ' ').trim()
    );
    expect(boxes).toEqual(['Initial', 'Draft', 'Completed', 'Active', 'Archived']);
    for (const box of details.querySelectorAll('input[type="checkbox"]')) {
      expect((box as HTMLInputElement).checked).toBe(true);
    }
  });

  it('filters by the kind', async () => {
    const screen = await show();
    const control = screen.getByLabelText('Kind') as HTMLSelectElement;
    expect([...control.options].map((option) => option.value)).toEqual(['', 'task', 'memory']);

    await select(screen, 'Kind', 'memory');
    expect(titles(screen)).toEqual(['#4 Gamma']);

    await select(screen, 'Kind', 'task');
    expect(titles(screen)).toEqual(['missing item', '#2 Alpha', '#3 Beta', '#1 Zed']);
  });

  it('sorts by a click on the head of a column, and reverses the order after a second click', async () => {
    const screen = await show();

    // By status: the position 0 (Initial and Active) with the newest first, then Draft. The
    // unknown status of the missing item is last.
    await fireEvent.click(screen.getByRole('button', {name: 'Status'}));
    await settle(() => app.item.relationSortKey === 'status');
    expect(titles(screen)).toEqual([
      '#3 Beta',
      '#4 Gamma',
      '#1 Zed',
      '#2 Alpha',
      'missing item'
    ]);
    expect(sortOf(screen, 'Status')).toBe('ascending');
    expect(sortOf(screen, 'Title')).toBeNull();
    expect(screen.getByText('↑').closest('th')!.textContent?.replace(/\s+/g, '')).toBe('Status↑');

    await fireEvent.click(screen.getByRole('button', {name: 'Status'}));
    await settle(() => app.item.relationSortDirection === 'desc');
    expect(titles(screen)).toEqual([
      'missing item',
      '#2 Alpha',
      '#3 Beta',
      '#4 Gamma',
      '#1 Zed'
    ]);
    expect(sortOf(screen, 'Status')).toBe('descending');
    expect(screen.getByText('↓').closest('th')!.textContent?.replace(/\s+/g, '')).toBe('Status↓');

    // A click on the head of the title goes back to the first order.
    await fireEvent.click(screen.getByRole('button', {name: 'Title'}));
    await settle(() => app.item.relationSortKey === 'title');
    expect(titles(screen)).toEqual(['missing item', '#2 Alpha', '#3 Beta', '#4 Gamma', '#1 Zed']);
    expect(sortOf(screen, 'Title')).toBe('ascending');

    // The URL does not change, and the item does not load again.
    expect(window.location.search).toBe('');
    expect(api.item).toHaveBeenCalledTimes(1);
  });

  it('sorts by the time from the newest at the first click on the head Updated', async () => {
    const screen = await show();

    await fireEvent.click(screen.getByRole('button', {name: 'Updated'}));
    await settle(() => app.item.relationSortKey === 'updated');
    expect(titles(screen)).toEqual([
      '#3 Beta',
      '#4 Gamma',
      '#2 Alpha',
      '#1 Zed',
      'missing item'
    ]);
    expect(sortOf(screen, 'Updated')).toBe('descending');

    await fireEvent.click(screen.getByRole('button', {name: 'Updated'}));
    await settle(() => app.item.relationSortDirection === 'asc');
    expect(titles(screen)).toEqual([
      'missing item',
      '#1 Zed',
      '#2 Alpha',
      '#4 Gamma',
      '#3 Beta'
    ]);
    expect(sortOf(screen, 'Updated')).toBe('ascending');
  });

  it('says that no relation is in the filter, and resets the filter', async () => {
    const screen = await show();

    await select(screen, 'Kind', 'memory');
    clickEvent(screen.getByText('Statuses'));
    await settle(() => true);
    await fireEvent.click(screen.getByLabelText('Active'));
    await settle(() => app.item.relationRows.length === 0);
    expect(titles(screen)).toEqual([]);
    expect(screen.getByText('No relation with this filter.')).toBeTruthy();
    expect(screen.getByText('0 of 7 relations')).toBeTruthy();
    expect(screen.container.querySelector('table.relations-table')).toBeNull();

    await fireEvent.click(screen.getByRole('button', {name: 'Reset the filter'}));
    await settle(() => app.item.relationRows.length === 5);
    expect(titles(screen)).toEqual(['missing item', '#2 Alpha', '#3 Beta', '#4 Gamma', '#1 Zed']);
    expect((screen.getByLabelText('Status') as HTMLSelectElement).value).toBe('open');
    expect((screen.getByLabelText('Kind') as HTMLSelectElement).value).toBe('');
    expect(localStorage.getItem('nazarick.relations.kind')).toBe('');
  });

  it('shows one row with the direction both for a relation that is in the two directions', async () => {
    const screen = await show([
      ...RELATIONS,
      relation(1, {}, {direction: 'in'}),
      relation(3, {}, {direction: 'in', type: 'has-plan'}),
      relation(8, {title: 'New'})
    ]);

    const directions = [
      ...screen.container.querySelectorAll('table.relations-table tbody td.direction')
    ].map((cell) => cell.textContent?.trim());
    // The items 1 and 3 have their relation in the two directions. The item 2 has `in` only.
    expect(directions).toEqual(['in', 'in', 'both', 'in', 'out', 'both']);
    expect(screen.getByText('6 of 8 relations')).toBeTruthy();
    expect(screen.getAllByRole('link', {name: '#3 Beta'})).toHaveLength(1);
  });

  it('copies the reference of the id of a relation, and the link still opens the item', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: {writeText},
      configurable: true
    });
    const screen = await show();
    // The API answers with the id of the request: the URL keeps the digits of that id.
    api.item.mockImplementation((id) => Promise.resolve(makeItem({id: Number(id), relations: RELATIONS})));

    // The button is after the link and has no text: the titles do not change before the
    // copy.
    expect(titles(screen)).toEqual(['missing item', '#2 Alpha', '#3 Beta', '#4 Gamma', '#1 Zed']);

    await fireEvent.click(screen.getByRole('button', {name: 'Copy #2'}));
    await settle(() => screen.queryByRole('button', {name: 'Copied'}) !== null);

    expect(writeText).toHaveBeenCalledWith('#2');
    // The copy stays on the page.
    expect(window.location.pathname).toBe('/items/7');

    await fireEvent.click(screen.getByRole('link', {name: '#2 Alpha'}));

    expect(window.location.pathname).toBe('/items/2');
  });

  it('gives a button to each relation that has an item, and none to a missing item', async () => {
    const screen = await show();

    // The four rows of the group `open` that have an item have one button each. The
    // missing item has no button.
    expect(screen.getAllByRole('button', {name: /^Copy #/})).toHaveLength(4);
    expect(screen.queryByRole('button', {name: 'Copy #7'})).toBeNull();
  });

  it('says that the item has no relation, and shows no filter', async () => {
    const screen = await show([]);

    expect(screen.getByText('This item has no relation.')).toBeTruthy();
    expect(screen.container.querySelector('table.relations-table')).toBeNull();
    expect(screen.container.querySelector('div.filters')).toBeNull();
  });

  it('keeps the last choice of the human for a new page', async () => {
    localStorage.setItem('nazarick.relations.statusGroup', 'all');
    localStorage.setItem('nazarick.relations.sortKey', 'updated');
    localStorage.setItem('nazarick.relations.sortDirection', 'desc');
    const screen = await show();

    expect((screen.getByLabelText('Status') as HTMLSelectElement).value).toBe('all');
    expect(sortOf(screen, 'Updated')).toBe('descending');
    expect(titles(screen)).toEqual([
      '#6 Epsilon',
      '#3 Beta',
      '#4 Gamma',
      '#2 Alpha',
      '#5 Delta',
      '#1 Zed',
      'missing item'
    ]);
  });
});
