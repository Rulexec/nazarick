import {describe, it, expect, afterEach, beforeEach} from 'vitest';
import {fireEvent, render, within} from '@testing-library/svelte';

import Sidebar from './Sidebar.svelte';
import {
  appContext,
  clickEvent,
  endTestApp,
  settle,
  startTestApp
} from './componentTestHelpers.js';
import {
  createFalseApi,
  makeChild,
  makeChildren,
  makeItem,
  makeRow,
  makeTreeRoots,
  type FalseApi
} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

/** The row of the tree that has the text `text`. */
function rowOf(container: HTMLElement, text: string): HTMLElement {
  const link = [...container.querySelectorAll('a.link')].find((a) => a.textContent === text);
  if (link === undefined) {
    throw new Error(`No link with the text ${text}.`);
  }
  return link.closest('[role="treeitem"]')!;
}

/** Expands the root `Index` of the tree of the scene, and waits for its children. */
async function expandRoot(scene: Scene): Promise<void> {
  await fireEvent.click(scene.screen.getByRole('button', {name: 'Expand Index'}));
  await settle(() => scene.app.tree.nodes.get('8')?.children !== null);
}

/** `true` when the button is disabled. */
function disabled(button: HTMLElement): boolean {
  return (button as HTMLButtonElement).disabled;
}

/** The button `name` of the three actions on the root. */
function action(scene: Scene, name: string): HTMLElement {
  return within(scene.screen.getByRole('group', {name: 'Root of the tree'})).getByRole('button', {
    name
  });
}

/** The title of each item of the tests, by the text of the request. */
const NAMES: Record<string, string> = {'2': 'Solo', '1': 'Crates'};

/** The result of `open`. */
type Scene = Awaited<ReturnType<typeof open>>;

/**
 * Opens the component on the page `url`. The config has one root, the item 8 `Index`. The
 * root starts collapsed; `expandRoot` expands it for the tests that work on its children.
 */
async function open(url: string, api: FalseApi = createFalseApi()) {
  api.treeRoots.mockResolvedValue(makeTreeRoots({row: {id: 8, title: 'Index'}}));
  api.children.mockImplementation((id) => {
    if (id === 'memory-index' || id === '8') {
      return Promise.resolve(
        makeChildren(makeRow({id: 8, title: 'Index'}), [
          makeChild(makeRow({id: 1, title: 'Crates'}), {relations: ['see-also']}),
          makeChild(makeRow({id: 2, title: 'Solo'}))
        ])
      );
    }
    if (id === '1') {
      return Promise.resolve(
        makeChildren(makeRow({id: 1, title: 'Crates'}), [
          makeChild(makeRow({id: 4, title: 'Four'}))
        ])
      );
    }
    return Promise.resolve(makeChildren(makeRow({id: Number(id), title: NAMES[id] ?? `Item ${id}`})));
  });
  const {app} = startTestApp(url, api);
  const screen = render(Sidebar, {context: appContext(app)});
  await settle(() => app.tree.rootNodes.length === 1 && !app.tree.rootLoading);
  return {app, api, screen};
}

/** Opens the component on the page `url` with the root `Index` expanded. */
async function openExpanded(url: string, api: FalseApi = createFalseApi()) {
  const scene = await open(url, api);
  await expandRoot(scene);
  return scene;
}

describe('Sidebar', () => {
  let app: AppStore | null = null;

  beforeEach(() => {
    // The root and the sidebar are in the preferences: each test starts with the defaults.
    localStorage.clear();
  });

  afterEach(() => {
    if (app !== null) {
      endTestApp(app);
      app = null;
    }
  });

  it('shows the root collapsed with a link, and the three actions on the root', async () => {
    const scene = await open('/');
    app = scene.app;

    // The root starts collapsed: no child, no call of the children, and the button of the
    // expansion.
    const root = scene.screen.getByRole('link', {name: 'Index'});
    expect(root.getAttribute('href')).toBe('/items/8');
    expect(scene.screen.getByRole('tree', {name: 'Entries'})).toBeTruthy();
    expect(scene.screen.queryByRole('link', {name: 'Crates'})).toBeNull();
    expect(scene.api.children).not.toHaveBeenCalled();
    expect(scene.screen.getByRole('button', {name: 'Expand Index'}).getAttribute('aria-expanded')).toBe('false');
    expect(rowOf(scene.screen.container, 'Index').getAttribute('aria-level')).toBe('1');

    // The text fits: the tooltip has the hint only, and no tooltip when there is no hint.
    expect(root.getAttribute('title')).toBeNull();

    await expandRoot(scene);

    // The root is expanded: its two children are there.
    const crates = scene.screen.getByRole('link', {name: 'Crates'});
    expect(crates.getAttribute('href')).toBe('/items/1');
    expect(crates.getAttribute('title')).toBe('see-also');
    expect(rowOf(scene.screen.container, 'Index').getAttribute('aria-level')).toBe('1');
    expect(rowOf(scene.screen.container, 'Crates').getAttribute('aria-level')).toBe('2');
    // The root has the button of the collapse.
    expect(scene.screen.getByRole('button', {name: 'Collapse Index'}).getAttribute('aria-expanded')).toBe('true');

    // The root is the default root, no node became the root, and no item is open.
    expect(disabled(action(scene, 'Root'))).toBe(true);
    expect(disabled(action(scene, 'Parent'))).toBe(true);
    expect(disabled(action(scene, 'Use as root'))).toBe(true);
  });

  it('has the full title in the tooltip when the title does not fit', async () => {
    const scene = await openExpanded('/');
    app = scene.app;
    const crates = scene.screen.getByRole('link', {name: 'Crates'});
    const solo = scene.screen.getByRole('link', {name: 'Solo'});
    Object.defineProperty(crates, 'scrollWidth', {value: 200, configurable: true});
    Object.defineProperty(crates, 'clientWidth', {value: 100, configurable: true});
    Object.defineProperty(solo, 'scrollWidth', {value: 200, configurable: true});
    Object.defineProperty(solo, 'clientWidth', {value: 100, configurable: true});

    // A change in the tree reads the size of each link again.
    await fireEvent.click(scene.screen.getByRole('button', {name: 'Expand Solo'}));
    await settle(() => scene.app.tree.nodes.get('8/2')?.children !== null);

    // The full title, and the hint below it. With no hint, the title only.
    expect(crates.getAttribute('title')).toBe('Crates\nsee-also');
    expect(solo.getAttribute('title')).toBe('Solo');
    // A link that fits keeps the hint only.
    expect(scene.screen.getByRole('link', {name: 'Index'}).getAttribute('title')).toBeNull();
  });

  it('loads the children of a node on a click on its toggle', async () => {
    const scene = await openExpanded('/');
    app = scene.app;

    await fireEvent.click(scene.screen.getByRole('button', {name: 'Expand Crates'}));
    await settle(() => scene.app.tree.nodes.get('8/1')?.children !== null);

    expect(scene.api.children).toHaveBeenLastCalledWith('1');
    const four = scene.screen.getByRole('link', {name: 'Four'});
    expect(four.getAttribute('href')).toBe('/items/4');
    expect(rowOf(scene.screen.container, 'Four').getAttribute('aria-level')).toBe('3');
    expect(scene.screen.getByRole('button', {name: 'Collapse Crates'}).getAttribute('aria-expanded')).toBe('true');

    // A second click hides the children.
    await fireEvent.click(scene.screen.getByRole('button', {name: 'Collapse Crates'}));
    expect(scene.screen.queryByRole('link', {name: 'Four'})).toBeNull();
  });

  it('gives a node with no child a spacer and no button', async () => {
    const scene = await openExpanded('/');
    app = scene.app;

    await fireEvent.click(scene.screen.getByRole('button', {name: 'Expand Solo'}));
    await settle(() => scene.app.tree.nodes.get('8/2')?.children !== null);

    const row = rowOf(scene.screen.container, 'Solo');
    expect(row.querySelector('.tree-spacer')).toBeTruthy();
    expect(row.querySelector('button')).toBeNull();
    expect(scene.screen.queryByRole('button', {name: 'Collapse Solo'})).toBeNull();
    expect(scene.screen.queryByRole('button', {name: 'Expand Solo'})).toBeNull();
  });

  it('marks the item that is open in the page', async () => {
    const scene = await openExpanded('/items/1');
    app = scene.app;
    scene.api.item.mockResolvedValue(makeItem({id: 1, title: 'Crates'}));
    await settle(() => scene.app.item.item?.id === 1);

    expect(scene.screen.getByRole('link', {name: 'Crates'}).getAttribute('aria-current')).toBe('page');
    expect(rowOf(scene.screen.container, 'Crates').getAttribute('aria-selected')).toBe('true');
    expect(scene.screen.getByRole('link', {name: 'Index'}).getAttribute('aria-current')).toBeNull();
  });

  it('makes the node of the item that is open the root, and the parent comes back', async () => {
    const scene = await openExpanded('/items/1');
    app = scene.app;
    scene.api.item.mockResolvedValue(makeItem({id: 1, title: 'Crates'}));
    await settle(() => scene.app.item.item?.id === 1);

    const actions = scene.screen.getByRole('group', {name: 'Root of the tree'});
    const useAsRoot = action(scene, 'Use as root');
    const parent = action(scene, 'Parent');
    expect(disabled(useAsRoot)).toBe(false);
    expect(disabled(parent)).toBe(true);

    await fireEvent.click(useAsRoot);
    await settle(() => scene.app.tree.root === '1' && !scene.app.tree.rootLoading);

    expect(scene.api.children).toHaveBeenLastCalledWith('1');
    expect(scene.screen.getByRole('link', {name: 'Crates'}).getAttribute('href')).toBe('/items/1');
    // The new root is the open item, and it is the root: nothing can become the root.
    expect(disabled(within(actions).getByRole('button', {name: 'Use as root'}))).toBe(true);
    expect(disabled(within(actions).getByRole('button', {name: 'Root'}))).toBe(false);

    await fireEvent.click(parent);
    await settle(() => scene.app.tree.root === '8' && !scene.app.tree.rootLoading);

    // The path was 8 / 1: the parent is 8, the item of the default root. The root is `8`
    // by its digits, thus `Root` can still put the default text.
    expect(scene.screen.getByRole('link', {name: 'Index'})).toBeTruthy();
    expect(disabled(within(actions).getByRole('button', {name: 'Parent'}))).toBe(true);
    expect(disabled(within(actions).getByRole('button', {name: 'Root'}))).toBe(false);

    await fireEvent.click(within(actions).getByRole('button', {name: 'Root'}));
    // `Root` goes back to the roots of the config. The root starts collapsed.
    await settle(() => scene.app.tree.root === null && !scene.app.tree.rootLoading);
    expect(disabled(within(actions).getByRole('button', {name: 'Root'}))).toBe(true);
    expect(scene.api.treeRoots).toHaveBeenCalledTimes(2);
    await expandRoot(scene);
    expect(scene.screen.getByRole('link', {name: 'Crates'})).toBeTruthy();
  });

  it('keeps the click with the meta key for the browser, and takes the plain click', async () => {
    const scene = await openExpanded('/');
    app = scene.app;

    const withMeta = clickEvent(scene.screen.getByRole('link', {name: 'Crates'}), {metaKey: true});
    expect(withMeta.defaultPrevented).toBe(false);
    expect(window.location.pathname).toBe('/');

    const plain = clickEvent(scene.screen.getByRole('link', {name: 'Crates'}));
    expect(plain.defaultPrevented).toBe(true);
  });

  it('shows the loading of a node, the error, and loads again on Retry', async () => {
    const scene = await openExpanded('/');
    app = scene.app;

    scene.api.children.mockImplementationOnce(() => Promise.reject(new Error('The daemon is silent.')));
    await fireEvent.click(scene.screen.getByRole('button', {name: 'Expand Crates'}));
    await settle(() => scene.app.tree.nodes.get('8/1')?.error !== null);

    expect(scene.screen.getByRole('alert').textContent).toContain('The daemon is silent.');
    expect(scene.screen.queryByRole('link', {name: 'Four'})).toBeNull();

    await fireEvent.click(scene.screen.getByRole('button', {name: 'Retry'}));
    await settle(() => scene.app.tree.nodes.get('8/1')?.children !== null);

    expect(scene.screen.queryByRole('alert')).toBeNull();
    expect(scene.screen.getByRole('link', {name: 'Four'})).toBeTruthy();
  });

  it('shows the error of a load of the roots of the config', async () => {
    const api = createFalseApi();
    api.treeRoots.mockImplementation(() => Promise.reject(new Error('The daemon is silent.')));
    const {app: started} = startTestApp('/', api);
    app = started;
    const screen = render(Sidebar, {context: appContext(app)});

    await settle(() => app!.tree.rootError !== null);

    expect(screen.getByRole('alert').textContent).toContain('The daemon is silent.');
    expect(screen.queryByRole('tree')).toBeNull();
  });

  it('shows a value of the config that names no item as a row with an error and no link', async () => {
    const api = createFalseApi();
    api.treeRoots.mockResolvedValue(
      makeTreeRoots({
        row: {id: 8, title: 'Index'},
        missing: [{project: 'nazarick', value: '99999'}]
      })
    );
    api.children.mockImplementation(() => Promise.resolve(makeChildren(makeRow({id: 8, title: 'Index'}))));
    const {app: started} = startTestApp('/', api);
    app = started;
    const screen = render(Sidebar, {context: appContext(app)});

    await settle(() => app!.tree.rootNodes.length === 1 && !app!.tree.rootLoading);

    const row = screen.getByRole('treeitem', {name: /99999/});
    expect(row.getAttribute('aria-level')).toBe('1');
    expect(row.getAttribute('aria-selected')).toBe('false');
    expect(row.querySelector('a')).toBeNull();
    expect(row.querySelector('button')).toBeNull();
    const alert = within(row).getByRole('alert');
    expect(alert.textContent).toContain("The config of the project 'nazarick' names the root '99999':");
    expect(alert.textContent).toContain('no item has that id or slug, or the item is deleted.');
    // The missing root is first, then the root of the config.
    const rows = screen.getAllByRole('treeitem');
    expect(rows[0]).toBe(row);
    expect(within(rows[1]!).getByRole('link', {name: 'Index'})).toBeTruthy();
  });

  it('shows one row at the level 1 for each root of the config', async () => {
    const api = createFalseApi();
    api.treeRoots.mockResolvedValue(
      makeTreeRoots({
        roots: [
          makeRow({id: 8, title: 'Index of Nazarick', project: 'nazarick'}),
          makeRow({id: 61, title: 'Index of sample_app', project: 'sample_app'})
        ]
      })
    );
    const titles: Record<string, string> = {'8': 'Index of Nazarick', '61': 'Index of sample_app'};
    api.children.mockImplementation((id) =>
      Promise.resolve(makeChildren(makeRow({id: Number(id), title: titles[id] ?? `Item ${id}`})))
    );
    const {app: started} = startTestApp('/', api);
    app = started;
    const screen = render(Sidebar, {context: appContext(app)});

    await settle(() => app!.tree.rootNodes.length === 2 && !app!.tree.rootLoading);

    // Each root starts collapsed: no call of the children until the human expands a root.
    expect(api.children).not.toHaveBeenCalled();
    const nazarick = screen.getByRole('link', {name: 'Index of Nazarick'});
    const sample_app = screen.getByRole('link', {name: 'Index of sample_app'});
    expect(nazarick.getAttribute('href')).toBe('/items/8');
    expect(sample_app.getAttribute('href')).toBe('/items/61');
    expect(rowOf(screen.container, 'Index of Nazarick').getAttribute('aria-level')).toBe('1');
    expect(rowOf(screen.container, 'Index of sample_app').getAttribute('aria-level')).toBe('1');
    // The tooltip of a root names its project.
    expect(nazarick.getAttribute('title')).toBe('nazarick');

    await fireEvent.click(screen.getByRole('button', {name: 'Expand Index of sample_app'}));
    await settle(() => app!.tree.nodes.get('61')?.children !== null);

    expect(api.children.mock.calls.map((call) => call[0])).toEqual(['61']);
  });

  it('says that the key of the config gives the roots when the config has no root', async () => {
    const api = createFalseApi();
    api.treeRoots.mockResolvedValue(makeTreeRoots({roots: []}));
    const {app: started} = startTestApp('/', api);
    app = started;
    const screen = render(Sidebar, {context: appContext(app)});

    await settle(() => !app!.tree.rootLoading);

    expect(screen.getByText("No entry. The key 'root_items' of a project in the config gives the roots of the tree.")).toBeTruthy();
    expect(screen.queryByRole('tree')).toBeNull();
    expect(api.children).not.toHaveBeenCalled();
  });

  it('has the tooltip of the button Root on the roots of the config', async () => {
    const scene = await open('/');
    app = scene.app;

    expect(action(scene, 'Root').getAttribute('title')).toBe(
      "The roots of the config: the key 'root_items' of each project."
    );
  });
});
