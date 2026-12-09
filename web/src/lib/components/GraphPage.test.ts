import {describe, it, expect, afterEach, beforeEach} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';
import GraphPage from './GraphPage.svelte';
import {ApiError} from '../api/nazarickApi.js';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {makeGraph, makeRow} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';

describe('GraphPage', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    ({app, api} = startTestApp('/graph'));
  });

  afterEach(() => {
    endTestApp(app);
  });

  /** Renders the page and waits for the description and the end of the first load of the graph. */
  async function openPage(): Promise<HTMLElement> {
    const screen = render(GraphPage, {context: appContext(app)});
    await settle(() => app.describe.output !== null && !app.graph.loading);
    return screen.container;
  }

  it('loads the graph with no filter, and shows the count and the drawing', async () => {
    api.graph.mockResolvedValue(
      makeGraph(
        [
          makeRow({id: 7, kind: 'task', slug: 'a-task', title: 'A task', status: 'todo'}),
          makeRow({id: 8, kind: 'memory', slug: 'a-note', title: 'A note'})
        ],
        [{from: 7, type: 'has-plan', to: 8}]
      )
    );

    const container = await openPage();

    expect(api.graph).toHaveBeenCalledTimes(1);
    expect(api.graph).toHaveBeenCalledWith({});
    expect(container.querySelector('h1')!.textContent).toBe('Graph');
    expect(container.textContent).toContain('2 nodes, 1 arrows');
    await settle(() => container.querySelectorAll('a.graph-node').length === 2);
    expect(container.querySelector('path.graph-edge')).toBeTruthy();
  });

  it('says that the graph has no node when the answer is empty', async () => {
    const container = await openPage();

    expect(container.textContent).toContain('0 nodes, 0 arrows');
    expect(container.textContent).toContain('No node.');
    expect(container.querySelector('.graph-viewport')).toBeNull();
  });

  it('shows the error of the API, with the field of a bad filter', async () => {
    api.graph.mockRejectedValue(new ApiError('invalid_argument', 'No such kind.', {field: 'kind'}));

    const container = await openPage();

    expect(container.textContent).toContain('No such kind.');
    expect(app.graph.fieldError).toBe('kind');
    expect(container.querySelector('.graph-viewport')).toBeNull();
  });

  it('gives the filter of each control to the API and to the URL', async () => {
    api.graph.mockResolvedValue(makeGraph([makeRow()]));
    const container = await openPage();

    // The kinds come from the description.
    const task = container.querySelector<HTMLInputElement>('input[name="kind"][value="task"]')!;
    task.checked = true;
    await fireEvent.change(task);
    expect(api.graph).toHaveBeenLastCalledWith({kinds: ['task']});
    expect(app.graphRoute.data).toEqual({kinds: ['task'], replaceCounter: 1});
    expect(window.location.search).toBe('?kind=task');

    // The status: a select with the statuses of each kind.
    const status = container.querySelector<HTMLSelectElement>('#graph-status')!;
    expect([...status.options].map((option) => option.textContent)).toEqual([
      'All statuses',
      'Active',
      'task: todo',
      'task: doing',
      'task: done',
      'memory: active',
      'memory: archived'
    ]);
    status.value = 'doing';
    await fireEvent.change(status);
    expect(api.graph).toHaveBeenLastCalledWith({kinds: ['task'], status: ['doing']});
    expect(window.location.search).toBe('?kind=task&status=doing');

    // The project and the relation types.
    const project = container.querySelector<HTMLSelectElement>('#graph-project')!;
    project.value = 'nazarick';
    await fireEvent.change(project);
    expect(api.graph).toHaveBeenLastCalledWith({
      kinds: ['task'],
      status: ['doing'],
      project: 'nazarick'
    });

    const type = container.querySelector<HTMLInputElement>('input[name="type"][value="see-also"]')!;
    type.checked = true;
    await fireEvent.change(type);
    expect(api.graph).toHaveBeenLastCalledWith({
      kinds: ['task'],
      status: ['doing'],
      project: 'nazarick',
      types: ['see-also']
    });
    expect(decodeURIComponent(window.location.search)).toBe(
      '?kind=task&status=doing&project=nazarick&type=see-also'
    );

    // `Active` is the simple form of the status.
    status.value = 'active';
    await fireEvent.change(status);
    expect(api.graph).toHaveBeenLastCalledWith({
      kinds: ['task'],
      status: 'active',
      project: 'nazarick',
      types: ['see-also']
    });
  });

  it('reads the filters of the URL when the page opens, and Reset removes them', async () => {
    api.graph.mockResolvedValue(makeGraph([makeRow()]));
    endTestApp(app);
    ({app, api} = startTestApp('/graph?kind=task&status=doing&project=nazarick&type=see-also'));
    const container = await openPage();

    expect(api.graph).toHaveBeenLastCalledWith({
      kinds: ['task'],
      status: ['doing'],
      project: 'nazarick',
      types: ['see-also']
    });
    expect(
      container.querySelector<HTMLInputElement>('input[name="kind"][value="task"]')!.checked
    ).toBe(true);
    expect(container.querySelector<HTMLInputElement>('input[name="kind"][value="memory"]')!.checked).toBe(false);
    expect(container.querySelector<HTMLSelectElement>('#graph-status')!.value).toBe('doing');

    await fireEvent.click(container.querySelector<HTMLButtonElement>('button[type="button"]')!);

    expect(api.graph).toHaveBeenLastCalledWith({});
    expect(window.location.pathname).toBe('/graph');
    expect(window.location.search).toBe('');
    expect(app.graphRoute.data).toEqual({replaceCounter: 1});
  });

  it('has the legend with the eight kinds and the five groups of the statuses', async () => {
    const container = await openPage();

    const legend = container.querySelector('.graph-legend')!;
    expect(
      [...legend.querySelectorAll('.graph-swatch')].map((swatch) => swatch.getAttribute('data-kind'))
    ).toEqual(['task', 'plan', 'ticket', 'branch', 'pr', 'memory', 'skill', 'doc']);
    expect(
      [...legend.querySelectorAll('.graph-swatch-ring')].map((ring) =>
        ring.getAttribute('data-group')
      )
    ).toEqual(['todo', 'doing', 'done', 'stopped', 'other']);
    // The kinds of the description are the checkboxes of the filter.
    expect(
      [...container.querySelectorAll<HTMLInputElement>('input[name="kind"]')].map((input) => input.value)
    ).toEqual(['task', 'memory']);
  });
});
