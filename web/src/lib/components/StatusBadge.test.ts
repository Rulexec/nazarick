import {describe, it, expect, afterEach, vi} from 'vitest';
import {render} from '@testing-library/svelte';

import StatusBadge from './StatusBadge.svelte';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {createFalseApi, flush} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

describe('StatusBadge', () => {
  let app: AppStore;

  function start(): void {
    const falseApi = createFalseApi();
    // The answer is set before the start: the load of the description starts with the store.
    falseApi.describe.mockResolvedValue({
      version: '0.1.0',
      kinds: [
        {
          name: 'task',
          statuses: ['Initial', 'Draft', 'Completed', 'Cancelled', 'Closed'],
          terminal: ['Completed', 'Cancelled', 'Closed'],
          fields: []
        },
        {name: 'memory', statuses: ['Active', 'Archived'], terminal: ['Archived'], fields: []}
      ],
      relation_types: [],
      projects: [],
      defaults: {trunks: ['main']},
      tools: [],
      cli: []
    });
    app = startTestApp('/', falseApi).app;
  }

  afterEach(() => {
    endTestApp(app);
    vi.restoreAllMocks();
  });

  /** Renders one badge and waits for the load of the description. */
  async function badge(status: string, kind: 'task' | 'memory' = 'task'): Promise<HTMLElement> {
    const screen = render(StatusBadge, {props: {status, kind}, context: appContext(app)});
    await settle(() => app.describe.output !== null);
    return screen.container.querySelector('.status-badge')!;
  }

  it('shows the name of the status, with an icon that a screen reader does not read', async () => {
    start();
    const element = await badge('Initial');
    expect(element.querySelector('.name')!.textContent).toBe('Initial');
    expect(element.querySelector('svg.icon')!.getAttribute('aria-hidden')).toBe('true');
  });

  it('has the group todo for the first status of a kind', async () => {
    start();
    expect((await badge('Initial')).getAttribute('data-group')).toBe('todo');
    expect((await badge('Active', 'memory')).getAttribute('data-group')).toBe('todo');
  });

  it('has the group doing for a status that is open and that is not the first', async () => {
    start();
    expect((await badge('Draft')).getAttribute('data-group')).toBe('doing');
  });

  it('has the group done for a terminal status of the list of done', async () => {
    start();
    expect((await badge('Completed')).getAttribute('data-group')).toBe('done');
  });

  it('has the group stopped for a terminal status of the list of stopped', async () => {
    start();
    expect((await badge('Cancelled')).getAttribute('data-group')).toBe('stopped');
    expect((await badge('Archived', 'memory')).getAttribute('data-group')).toBe('stopped');
  });

  it('has the group other for a terminal status with another name, and for an unknown status', async () => {
    start();
    expect((await badge('Closed')).getAttribute('data-group')).toBe('other');
    expect((await badge('Rejected')).getAttribute('data-group')).toBe('other');
  });

  it('gives the group other before the load of the description', async () => {
    start();
    const screen = render(StatusBadge, {
      props: {status: 'Initial', kind: 'task'},
      context: appContext(app)
    });

    expect(screen.container.querySelector('.status-badge')!.getAttribute('data-group')).toBe('other');
  });

  it('reads the group again when the status changes', async () => {
    start();
    const screen = render(StatusBadge, {
      props: {status: 'Initial', kind: 'task'},
      context: appContext(app)
    });
    await settle(() => app.describe.output !== null);
    expect(screen.container.querySelector('.status-badge')!.getAttribute('data-group')).toBe('todo');

    await screen.rerender({status: 'Completed', kind: 'task'});
    await flush();
    const element = screen.container.querySelector('.status-badge')!;
    expect(element.getAttribute('data-group')).toBe('done');
    expect(element.querySelector('.name')!.textContent).toBe('Completed');
  });
});
