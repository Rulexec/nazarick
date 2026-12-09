import {describe, it, expect, afterEach, vi} from 'vitest';
import {cleanup, fireEvent, render, waitFor, within} from '@testing-library/svelte';
import App from './App.svelte';
import {clickEvent} from './lib/components/componentTestHelpers.js';
import {setBrowserUrl} from './stores/testHelpers.js';

/** The JSON that the false `fetch` answers for a path, or a status for an error. */
type Answer = {status?: number; body: unknown};

/**
 * Replaces `fetch` with a function that answers by the path of the URL. A path with no
 * answer gives 404 with the shape of an error of the daemon.
 */
function stubFetch(answers: Record<string, Answer>): void {
  vi.stubGlobal(
    'fetch',
    vi.fn().mockImplementation((url: string) => {
      const path = new URL(String(url), 'http://127.0.0.1').pathname;
      const answer = answers[path] ?? {status: 404, body: {error: {code: 'not_found', message: 'No route.', details: {}}}};
      return Promise.resolve({
        status: answer.status ?? 200,
        json: () => Promise.resolve(answer.body)
      });
    })
  );
}

const DESCRIBE = {
  version: '0',
  kinds: [],
  relation_types: [],
  projects: [],
  defaults: {trunks: []},
  tools: [],
  cli: []
};

/** The row of the item 8, the root of the tree of the sidebar. */
const ROW = {
  id: 8,
  kind: 'memory',
  slug: 'memory-index',
  title: 'The memory index',
  status: 'active',
  project: null,
  priority: null,
  updated_at: '2026-12-02T10:00:00Z',
  deleted: false
};

/** The answer of the roots of the tree of the sidebar: the config has one root, the item 8. */
const ROOTS = {roots: [ROW], missing: [] as unknown[]};

/** One comment on the item 8, in the form of the storage of the browser. */
const COMMENT = {
  id: 'c1',
  itemId: 8,
  blockId: 'block-1',
  quote: 'The quote',
  before: '',
  after: '',
  text: 'Good!',
  createdAt: '2026-12-05T20:00:00.000Z'
};

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.unstubAllGlobals();
});

describe('App', () => {
  it('shows the header and the navigation', async () => {
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}}
    });

    const screen = render(App);

    // `getBy*` throws when the element is absent.
    screen.getByRole('heading', {name: 'Nazarick'});
    expect(screen.getByRole('link', {name: 'Items'}).getAttribute('href')).toBe('/');
    expect(screen.getByRole('link', {name: 'Search'}).getAttribute('href')).toBe('/search');
    expect(screen.getByRole('link', {name: 'History'}).getAttribute('href')).toBe('/history');
    expect(screen.getByRole('link', {name: 'Comments'}).getAttribute('href')).toBe('/comments');
    // Four separators between the five links. They are not for the screen readers.
    expect(screen.container.querySelectorAll('nav .sep')).toHaveLength(4);
    expect(screen.getByRole('link', {name: 'Graph'}).getAttribute('href')).toBe('/graph');
    expect(screen.container.querySelector('nav .sep')!.getAttribute('aria-hidden')).toBe('true');
    // The link of the open page.
    expect(screen.getByRole('link', {name: 'Items'}).getAttribute('aria-current')).toBe('page');
    expect(screen.getByRole('link', {name: 'Search'}).getAttribute('aria-current')).toBeNull();

    await waitFor(() => screen.getByRole('heading', {name: 'Items', level: 1}));
    await waitFor(() => screen.getByText('No item.'));
    // The description, the list, and the roots of the tree. The root starts collapsed: the
    // frontend does not ask for its children.
    expect(fetch).toHaveBeenCalledTimes(3);
  })

  it('shows the page of the graph for the URL of the graph', async () => {
    setBrowserUrl('/graph');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/graph': {
        body: {
          nodes: [ROW, {...ROW, id: 7, kind: 'task', slug: 'a-task', title: 'A task', status: 'todo'}],
          edges: [{from: 7, type: 'has-plan', to: 8}]
        }
      }
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('heading', {name: 'Graph', level: 1}));
    await waitFor(() => screen.getByText('2 nodes, 1 arrows'));
    await waitFor(() => screen.getByText('A task'));

    // The two nodes are links to their pages, in the order of the answer, and the arrow is
    // there with its type.
    const links = screen.container.querySelectorAll('a.graph-node');
    expect([...links].map((link) => link.getAttribute('href'))).toEqual(['/items/8', '/items/7']);
    expect(screen.container.querySelector('path.graph-edge')!.getAttribute('data-type')).toBe(
      'has-plan'
    );
    expect(screen.getByRole('link', {name: 'Graph'}).getAttribute('aria-current')).toBe('page');
  });

  it('shows the page of an unknown URL', async () => {
    setBrowserUrl('/nope?kind=task');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
    });

    const screen = render(App);
    await waitFor(() => screen.getByText('This page does not exist.'));
    expect(screen.getByText('/nope?kind=task')).toBeTruthy();
    expect(screen.getByRole('heading', {level: 1, name: 'Nazarick'})).toBeTruthy();
  });

  it('shows the page of the comments after a click on the navigation', async () => {
    localStorage.setItem('nazarick.comments.8', JSON.stringify([COMMENT]));
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}},
      '/api/items/rows': {body: {items: [ROW]}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('heading', {name: 'Items', level: 1}));

    await fireEvent.click(screen.getByRole('link', {name: 'Comments'}));
    await waitFor(() => screen.getByRole('heading', {name: 'Comments', level: 1}));
    expect(window.location.pathname).toBe('/comments');

    // One group, with a link to the page of its item. The row of the item came: the title
    // of the group is the title of the item. The sidebar has a link with the same name.
    const comments = screen.container.querySelector('#comments-8') as HTMLElement;
    await waitFor(() => within(comments).getByRole('link', {name: 'The memory index'}));
    expect(within(comments).getByRole('link', {name: 'The memory index'}).getAttribute('href')).toBe(
      '/items/8'
    );
    expect(screen.getByText('1 comment on 1 page')).toBeTruthy();
    expect(screen.getByRole('link', {name: 'Comments'}).getAttribute('aria-current')).toBe('page');
    // The page of the list is gone.
    expect(screen.queryByRole('heading', {name: 'Items', level: 1})).toBeNull();
    // The page asked for the row of the item 8 in one call.
    const paths = vi.mocked(fetch).mock.calls.map(([url]) => String(url));
    expect(paths.filter((path) => path.startsWith('/api/items/rows'))).toEqual([
      '/api/items/rows?ids=8'
    ]);
  });

  it('shows the page of an item for the URL of an item', async () => {
    setBrowserUrl('/items/7');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items/7': {
        body: {
          id: 7,
          kind: 'memory',
          slug: 'memory-index',
          title: 'The memory index',
          project: null,
          status: 'active',
          tags: [],
          fields: {},
          source: null,
          version: 3,
          created_at: '2026-12-01T10:00:00Z',
          updated_at: '2026-12-02T10:00:00Z',
          deleted_at: null,
          relations: [],
          blocks: [
            {
              id: 'abcd1234',
              position: 0,
              kind: 'paragraph',
              gap_before: 'newline',
              markdown: 'The text.',
              gate: null,
              origin: {human: true},
              phantom: false,
              phantom_for_you: false,
              created_at: '2026-12-02T10:00:00Z',
              updated_at: '2026-12-02T10:00:00Z'
            }
          ],
          history: null
        }
      }
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('heading', {level: 1, name: 'The memory index'}));

    expect(screen.container.querySelector('#block-abcd1234')).toBeTruthy();
    expect(within(screen.container.querySelector('main')!).getByRole('link', {name: 'History'})).toBeTruthy();
    expect(screen.getByText('The text.')).toBeTruthy();
  });

  it('shows the page of the search after a click on the navigation, and the page of the history', async () => {
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}},
      '/api/history': {body: {entries: []}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('heading', {name: 'Items', level: 1}));

    const search = screen.getByRole('link', {name: 'Search'});
    await fireEvent.click(search);
    await waitFor(() => screen.getByRole('heading', {name: 'Search', level: 1}));
    expect(window.location.pathname).toBe('/search');
    expect(screen.getByLabelText('Query')).toBeTruthy();
    // The page of the list is gone.
    expect(screen.queryByRole('heading', {name: 'Items', level: 1})).toBeNull();
    expect(search.getAttribute('aria-current')).toBe('page');
    expect(screen.getByRole('link', {name: 'Items'}).getAttribute('aria-current')).toBeNull();

    await fireEvent.click(screen.getByRole('link', {name: 'History'}));
    await waitFor(() => screen.getByRole('heading', {name: 'History', level: 1}));
    expect(window.location.pathname).toBe('/history');
    expect(screen.getByLabelText('Identity')).toBeTruthy();
    expect(screen.getByText('No entry.')).toBeTruthy();
  });

  it('the browser keeps the click with the meta key on a link of the navigation', async () => {
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('heading', {name: 'Items', level: 1}));

    // The event is not prevented: the browser opens the page in a new tab. This tab stays.
    const event = clickEvent(screen.getByRole('link', {name: 'Search'}), {metaKey: true});
    expect(event.defaultPrevented).toBe(false);
    expect(window.location.pathname).toBe('/');
  });

  it('shows the error of the description on each page', async () => {
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {
        status: 500,
        body: {error: {code: 'internal', message: 'The base is not open.', details: {}}}
      },
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('alert'));

    expect(screen.getByRole('alert').textContent).toContain('The base is not open.');
  });

  it('shows the sidebar with the root of the tree on each page', async () => {
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('link', {name: 'The memory index'}));

    const sidebar = screen.getByRole('complementary', {name: 'Tree of the entries'});
    expect(within(sidebar).getByRole('link', {name: 'The memory index'}).getAttribute('href')).toBe(
      '/items/8'
    );
    expect(screen.container.querySelector('.layout')!.getAttribute('data-sidebar')).toBe('shown');
    // The description, the list, and the roots of the tree. The root starts collapsed: the
    // frontend does not ask for its children.
    expect(fetch).toHaveBeenCalledTimes(3);
  });

  it('the button Sidebar hides the sidebar and shows it again', async () => {
    localStorage.clear();
    setBrowserUrl('/');
    stubFetch({
      '/api/describe': {body: DESCRIBE},
      '/api/tree/roots': {body: ROOTS},
      '/api/items': {body: {items: []}}
    });

    const screen = render(App);
    await waitFor(() => screen.getByRole('complementary', {name: 'Tree of the entries'}));
    const button = screen.getByRole('button', {name: 'Sidebar'});
    expect(button.getAttribute('aria-pressed')).toBe('true');

    await fireEvent.click(button);

    expect(screen.queryByRole('complementary')).toBeNull();
    expect(screen.container.querySelector('.layout')!.getAttribute('data-sidebar')).toBe('hidden');
    expect(button.getAttribute('aria-pressed')).toBe('false');
    expect(localStorage.getItem('nazarick.sidebar.hidden')).toBe('1');
    // The page stays.
    expect(screen.getByRole('heading', {name: 'Items', level: 1})).toBeTruthy();

    await fireEvent.click(button);

    expect(screen.getByRole('complementary', {name: 'Tree of the entries'})).toBeTruthy();
    expect(localStorage.getItem('nazarick.sidebar.hidden')).toBe('');
  });
});
