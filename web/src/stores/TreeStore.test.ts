import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {AppStore} from './AppStore.js';
import {TreeStore, childHint} from './TreeStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {
  createFalseApi,
  deferred,
  makeChild,
  makeChildren,
  makeItem,
  makeRow,
  makeTreeRoots,
  setBrowserUrl,
  waitFor
} from './testHelpers.js';
import type {
  ChildView,
  ChildrenResponse,
  MissingRoot,
  TreeRootsResponse
} from '../lib/api/schemas.js';

/** The row of the item `id` with the title `title`. */
function rowOf(id: number, title: string) {
  return makeRow({id, title, slug: `slug-${id}`});
}

/** A child that is the item `id`, with the title `title`. */
function childOf(id: number, title: string, child: Partial<ChildView> = {}): ChildView {
  return makeChild(rowOf(id, title), child);
}

/**
 * The answers of the tests. The tree is:
 *
 * - 8 `Index` has the children 1 `Crates` and 15 `Todo` (a relation, and a code span).
 * - 1 has the child 4 `Conventions`.
 * - 4 has the child 8: a cycle.
 * - 15 has the children 17 `Task` and 8: a cycle.
 * - 7 has no child.
 */
function answers(): Record<number, ChildrenResponse> {
  return {
    8: makeChildren(rowOf(8, 'Index'), [
      childOf(1, 'Crates', {relations: ['see-also']}),
      childOf(15, 'Todo', {relations: ['see-also'], named: true})
    ]),
    1: makeChildren(rowOf(1, 'Crates'), [childOf(4, 'Conventions', {named: true})]),
    4: makeChildren(rowOf(4, 'Conventions'), [childOf(8, 'Index', {named: true})]),
    15: makeChildren(rowOf(15, 'Todo'), [
      childOf(17, 'Task', {relations: ['see-also']}),
      childOf(8, 'Index', {named: true})
    ]),
    17: makeChildren(rowOf(17, 'Task'))
  };
}

/**
 * Makes the false API answer by the digits of the id of the request. An item with no answer
 * in `table` has no child.
 */
function answerByItem(
  api: ReturnType<typeof createFalseApi>,
  table: Record<number, ChildrenResponse>
) {
  api.children.mockImplementation((id) => {
    const found = table[Number(id)];
    return Promise.resolve(found ?? makeChildren(rowOf(Number(id), `Item ${id}`)));
  });
}

/** Makes the config have the item 8 `Index` as its only root. */
function oneRoot(api: ReturnType<typeof createFalseApi>) {
  api.treeRoots.mockResolvedValue(makeTreeRoots({roots: [rowOf(8, 'Index')]}));
}

/** The keys of the nodes that the tree shows, in the order of the tree. */
function keys(store: TreeStore): (string | null)[] {
  return store.visibleNodes.map((visible) => visible.key);
}

/** Waits until no node of the store loads. */
async function idle(store: TreeStore): Promise<void> {
  await waitFor(() => !store.rootLoading && [...store.nodes.values()].every((node) => !node.loading));
}

/**
 * The store of the tree of the app, with the roots of the config read and the root 8
 * `Index` expanded: its children are there, as in the tests that work on the children.
 */
async function tree(app: AppStore): Promise<TreeStore> {
  const store = app.tree;
  await idle(store);
  store.toggle('8');
  await idle(store);
  return store;
}

describe('childHint', () => {
  it('joins the relations and the name of the page', () => {
    expect(childHint(childOf(1, 'A', {relations: ['see-also', 'has-plan'], named: true}))).toBe(
      'see-also, has-plan, named in the page'
    );
    expect(childHint(childOf(1, 'A', {relations: ['see-also']}))).toBe('see-also');
    expect(childHint(childOf(1, 'A', {named: true}))).toBe('named in the page');
    expect(childHint(childOf(1, 'A'))).toBe('');
  });
});

describe('TreeStore', () => {
  let api: ReturnType<typeof createFalseApi>;
  let app: AppStore;

  beforeEach(() => {
    setBrowserUrl('/');
    localStorage.clear();
    api = createFalseApi();
    oneRoot(api);
    app = new AppStore({api});
    app.router.start();
  });

  afterEach(() => {
    app.dispose();
  });

  it('loads the roots of the config when a component makes the store, and each root is collapsed', async () => {
    answerByItem(api, answers());

    const store = app.tree;
    await idle(store);

    // The roots of the config only: a root loads its children when the human expands it.
    expect(api.treeRoots).toHaveBeenCalledTimes(1);
    expect(api.children).not.toHaveBeenCalled();
    expect(store.root).toBeNull();
    expect(store.rootError).toBeNull();
    expect(store.missingRoots).toEqual([]);
    expect(store.rootNodes.map((node) => node.key)).toEqual(['8']);
    expect(store.rootNodes[0]?.title).toBe('Index');
    expect(store.rootNodes[0]?.expanded).toBe(false);
    expect(store.rootNodes[0]?.hint).toBeNull();
    expect(keys(store)).toEqual(['8']);
    // A root has no answer, thus it can have children.
    expect(store.visibleNodes.map((visible) => visible.hasChildren)).toEqual([true]);
    expect(store.visibleNodes.map((visible) => visible.missing)).toEqual([null]);

    store.toggle('8');
    await idle(store);

    // The root, then its two children at the depth 1.
    expect(api.children).toHaveBeenCalledTimes(1);
    expect(api.children).toHaveBeenCalledWith('8');
    expect(keys(store)).toEqual(['8', '8/1', '8/15']);
    expect(store.visibleNodes.map((visible) => visible.depth)).toEqual([0, 1, 1]);
    // A child that is not expanded has no answer, thus it can have children.
    expect(store.visibleNodes.map((visible) => visible.hasChildren)).toEqual([true, true, true]);
  });

  it('has two roots when the config has two, and a root loads its children on its expansion', async () => {
    api.treeRoots.mockResolvedValue(
      makeTreeRoots({
        roots: [rowOf(8, 'Index'), makeRow({id: 61, title: 'Other index', project: 'sample_app'})]
      })
    );
    answerByItem(api, {...answers(), 61: makeChildren(rowOf(61, 'Other index'), [childOf(70, 'A')])});

    const store = app.tree;
    await idle(store);

    expect(store.rootNodes.map((node) => node.key)).toEqual(['8', '61']);
    expect(store.rootNodes.every((node) => !node.expanded)).toBe(true);
    expect(api.children).not.toHaveBeenCalled();
    // The tooltip of a root names its project.
    expect(store.rootNodes[1]?.hint).toBe('sample_app');

    store.toggle('61');
    await idle(store);

    expect(api.children.mock.calls.map((call) => call[0])).toEqual(['61']);
    expect(keys(store)).toEqual(['8', '61', '61/70']);
  });

  it('puts the values of the config that name no item first, with no id and no toggle', async () => {
    const missing: MissingRoot[] = [
      {project: 'nazarick', value: '99999'},
      {project: 'sample_app', value: 'no-such-slug'}
    ];
    api.treeRoots.mockResolvedValue(makeTreeRoots({roots: [rowOf(8, 'Index')], missing}));
    answerByItem(api, answers());

    const store = app.tree;
    await idle(store);

    expect(store.missingRoots).toEqual(missing);
    expect(keys(store)).toEqual(['missing/nazarick/99999', 'missing/sample_app/no-such-slug', '8']);
    const first = store.visibleNodes[0]!;
    expect(first.id).toBeNull();
    expect(first.title).toBe('99999');
    expect(first.hasChildren).toBe(false);
    expect(first.expanded).toBe(false);
    expect(first.missing).toEqual(missing[0]);
    expect(first.depth).toBe(0);
    // No node of the map for a missing root, and `currentNode` is never a missing root.
    expect(store.nodes.size).toBe(1);
  });

  it('has an empty tree when the config has no root', async () => {
    api.treeRoots.mockResolvedValue(makeTreeRoots({roots: []}));

    const store = app.tree;
    await idle(store);

    expect(store.rootNodes).toEqual([]);
    expect(store.visibleNodes).toEqual([]);
    expect(api.children).not.toHaveBeenCalled();
    expect(store.rootError).toBeNull();
    expect(store.isDefaultRoot).toBe(true);
  });

  it('has no node before the answer of the roots', async () => {
    answerByItem(api, answers());
    const d = deferred<TreeRootsResponse>();
    api.treeRoots.mockImplementation(() => d.promise);

    const store = app.tree;

    expect(store.rootLoading).toBe(true);
    expect(store.rootNodes).toEqual([]);
    expect(store.visibleNodes).toEqual([]);

    d.resolve(makeTreeRoots({roots: [rowOf(8, 'Index')]}));
    await idle(store);

    expect(store.rootLoading).toBe(false);
    // The root is there, collapsed.
    expect(keys(store)).toEqual(['8']);
  });

  it('keeps the error of a root that fails to load, and loads it again on retry', async () => {
    api.children.mockImplementation(() =>
      Promise.reject(new ApiError('not_found', 'No such item.'))
    );

    const store = app.tree;
    await idle(store);
    store.toggle('8');
    await idle(store);

    // The error is on the node of the root, not on the roots of the config.
    const root = store.nodes.get('8')!;
    expect(store.rootError).toBeNull();
    expect(root.error).toBe('No such item.');
    expect(root.apiError?.code).toBe('not_found');
    expect(root.expanded).toBe(true);
    expect(store.rootNodes).toHaveLength(1);

    answerByItem(api, answers());
    store.retry('8');
    await idle(store);

    expect(root.error).toBeNull();
    expect(root.children).toHaveLength(2);
    expect(api.children).toHaveBeenCalledTimes(2);
  });

  it('loads a node on its expansion only, and a collapse makes no call', async () => {
    answerByItem(api, answers());
    const store = await tree(app);

    store.toggle('8/1');
    expect(api.children).toHaveBeenLastCalledWith('1');
    await idle(store);

    // The child of 1 is under 1, before the sibling 15.
    expect(keys(store)).toEqual(['8', '8/1', '8/1/4', '8/15']);
    expect(api.children).toHaveBeenCalledTimes(2);
    expect(store.nodes.get('8/1')?.hint).toBe('see-also');
    expect(store.nodes.get('8/1/4')?.hint).toBe('named in the page');

    // A collapse hides the children and asks nothing.
    store.toggle('8/1');
    expect(keys(store)).toEqual(['8', '8/1', '8/15']);
    expect(api.children).toHaveBeenCalledTimes(2);
    // The answer is kept: a new expansion asks nothing.
    store.toggle('8/1');
    expect(keys(store)).toEqual(['8', '8/1', '8/1/4', '8/15']);
    expect(api.children).toHaveBeenCalledTimes(2);
  });

  it('hides a child that is on the path of its node: the cycle rule', async () => {
    answerByItem(api, answers());
    const store = await tree(app);

    // 8 -> 1 -> 4 -> 8. The root is on the path of 4, thus it is not a child of 4.
    store.toggle('8/1');
    await idle(store);
    store.toggle('8/1/4');
    await idle(store);

    expect(api.children).toHaveBeenLastCalledWith('4');
    expect(store.nodes.has('8/1/4/8')).toBe(false);
    expect(keys(store)).toEqual(['8', '8/1', '8/1/4', '8/15']);
    const four = store.visibleNodes.find((visible) => visible.key === '8/1/4');
    expect(four?.hasChildren).toBe(false);
    expect(store.nodes.get('8/1/4')?.children).toHaveLength(1);

    // 8 -> 15 -> 8 is hidden too, and the other child of 15 is there.
    store.toggle('8/15');
    await idle(store);
    expect(store.nodes.has('8/15/8')).toBe(false);
    expect(keys(store)).toEqual(['8', '8/1', '8/1/4', '8/15', '8/15/17']);
  });

  it('shows the same item in two paths as two nodes, and each node loads alone', async () => {
    answerByItem(api, {
      8: makeChildren(rowOf(8, 'Index'), [childOf(1, 'One'), childOf(2, 'Two')]),
      1: makeChildren(rowOf(1, 'One'), [childOf(4, 'Four')]),
      2: makeChildren(rowOf(2, 'Two'), [childOf(4, 'Four')])
    });
    const store = await tree(app);

    store.toggle('8/1');
    store.toggle('8/2');
    await idle(store);
    expect(keys(store)).toEqual(['8', '8/1', '8/1/4', '8/2', '8/2/4']);

    store.toggle('8/1/4');
    await idle(store);
    expect(store.nodes.get('8/1/4')?.children).toEqual([]);
    expect(store.nodes.get('8/2/4')?.children).toBeNull();

    store.toggle('8/2/4');
    await idle(store);
    expect(api.children.mock.calls.map((call) => call[0])).toEqual([
      '8',
      '1',
      '2',
      '4',
      '4'
    ]);
  });

  it('says that a node has no children when its answer is empty', async () => {
    api.children.mockImplementation((id) =>
      Promise.resolve(
        id === '8'
          ? makeChildren(rowOf(8, 'Index'), [childOf(1, 'One')])
          : makeChildren(rowOf(Number(id), 'One'))
      )
    );
    const store = await tree(app);
    expect(store.visibleNodes[1]?.hasChildren).toBe(true);

    store.toggle('8/1');
    await idle(store);

    expect(store.visibleNodes[1]?.hasChildren).toBe(false);
    expect(store.rootNodes[0]?.children).toHaveLength(1);
  });

  it('keeps the error of a node and loads the node again on retry', async () => {
    answerByItem(api, answers());
    const store = await tree(app);
    api.children.mockImplementationOnce(() => Promise.reject(new Error('The daemon is silent.')));

    store.toggle('8/1');
    await idle(store);

    const node = store.nodes.get('8/1')!;
    expect(node.error).toBe('The daemon is silent.');
    expect(node.apiError).toBeNull();
    expect(node.loading).toBe(false);
    expect(node.children).toBeNull();
    expect(node.expanded).toBe(true);

    store.retry('8/1');
    await idle(store);

    expect(api.children).toHaveBeenCalledTimes(3);
    expect(node.error).toBeNull();
    expect(node.children).toHaveLength(1);
  });

  it('keeps the error of the roots when the read of the config fails, and the tree stays empty', async () => {
    api.treeRoots.mockImplementation(() =>
      Promise.reject(new ApiError('not_found', 'No such item.'))
    );
    const store = await tree(app);

    expect(store.rootError).toBe('No such item.');
    expect(store.rootApiError?.code).toBe('not_found');
    expect(store.rootLoading).toBe(false);
    expect(store.rootNodes).toEqual([]);
    expect(store.missingRoots).toEqual([]);
    expect(store.visibleNodes).toEqual([]);
  });

  it('makes the current node the root, keeps its path, and the parent goes up in it', async () => {
    answerByItem(api, answers());
    api.item.mockImplementation((id) => Promise.resolve(makeItem({id: Number(id)})));
    const store = await tree(app);

    // No item is open on the page of the list: there is no current node.
    expect(store.canUseCurrent).toBe(false);
    expect(store.hasParent).toBe(false);
    expect(store.isDefaultRoot).toBe(true);
    store.useCurrentAsRoot();
    expect(store.root).toBeNull();
    // A call with no remembered path changes nothing.
    store.useParent();
    expect(store.root).toBeNull();

    // The item 4 is open, but its node is not in the tree: 8/1 is collapsed.
    app.itemRoute.open('4');
    await waitFor(() => app.item.item?.id === 4);
    expect(store.currentNode).toBeNull();

    store.toggle('8/1');
    await idle(store);
    expect(store.currentNode?.key).toBe('8/1/4');
    expect(store.canUseCurrent).toBe(true);

    store.useCurrentAsRoot();
    await idle(store);

    expect(store.root).toBe('4');
    expect(localStorage.getItem('nazarick.tree.root')).toBe('4');
    expect(api.children).toHaveBeenLastCalledWith('4');
    expect(store.history).toEqual([[8, 1, 4]]);
    expect(store.hasParent).toBe(true);
    expect(store.isDefaultRoot).toBe(false);
    // The new root is the current node, and a root cannot become the root.
    expect(store.currentNode?.key).toBe('4');
    expect(store.canUseCurrent).toBe(false);

    // The path was 8 / 1 / 4: the parent of 4 is 1, then 8.
    store.useParent();
    await idle(store);
    expect(store.root).toBe('1');
    expect(store.history).toEqual([[8, 1]]);
    expect(localStorage.getItem('nazarick.tree.root')).toBe('1');

    store.useParent();
    await idle(store);
    expect(store.root).toBe('8');
    expect(store.history).toEqual([]);
    expect(store.hasParent).toBe(false);

    store.useParent();
    expect(store.root).toBe('8');
  });

  it('makes the tree empty when the root changes', async () => {
    answerByItem(api, answers());
    api.item.mockImplementation((id) => Promise.resolve(makeItem({id: Number(id)})));
    const store = await tree(app);
    store.toggle('8/1');
    await idle(store);
    // The root, its two children, and the child of 8/1.
    expect(store.nodes.size).toBe(4);

    // The item 17 is the child of 15: open its page, then make it the root.
    store.toggle('8/15');
    await idle(store);
    app.itemRoute.open('17');
    await waitFor(() => app.item.item?.id === 17);
    store.useCurrentAsRoot();
    await idle(store);

    expect([...store.nodes.keys()]).toEqual(['17']);
    expect(store.rootNodes[0]?.title).toBe('Task');
    expect(store.rootNodes[0]?.expanded).toBe(true);
    expect(store.history).toEqual([[8, 15, 17]]);
    // A single root hides the values that name no item.
    expect(store.missingRoots).toEqual([]);
  });

  it('comes back to the roots of the config and forgets each remembered path', async () => {
    answerByItem(api, answers());
    api.item.mockImplementation((id) => Promise.resolve(makeItem({id: Number(id)})));
    const store = await tree(app);
    app.itemRoute.open('15');
    await waitFor(() => app.item.item?.id === 15);
    store.useCurrentAsRoot();
    await idle(store);
    expect(store.hasParent).toBe(true);

    store.useDefaultRoot();
    await idle(store);

    expect(store.root).toBeNull();
    expect(store.isDefaultRoot).toBe(true);
    expect(store.history).toEqual([]);
    expect(store.hasParent).toBe(false);
    expect(localStorage.getItem('nazarick.tree.root')).toBe('');
    // The roots of the config are read again, and the root is collapsed until the human
    // expands it.
    expect(api.treeRoots).toHaveBeenCalledTimes(2);
    expect(keys(store)).toEqual(['8']);

    store.toggle('8');
    await idle(store);

    expect(api.children).toHaveBeenLastCalledWith('8');
    expect(keys(store)).toEqual(['8', '8/1', '8/15']);
  });

  it('reads the root of the preferences, and an empty text gives the roots of the config', () => {
    app.dispose();
    localStorage.setItem('nazarick.tree.root', 'conventions');
    app = new AppStore({api});
    expect(app.tree.root).toBe('conventions');

    app.dispose();
    localStorage.setItem('nazarick.tree.root', ' ');
    app = new AppStore({api});
    expect(app.tree.root).toBeNull();
  });

  it('drops the answer of a load of the root that started before a change of the root', async () => {
    app.dispose();
    oneRoot(api);
    // The root of the preferences is 17: its load waits for the first answer.
    localStorage.setItem('nazarick.tree.root', '17');
    const first = deferred<ChildrenResponse>();
    const second = deferred<ChildrenResponse>();
    api.children.mockImplementationOnce(() => first.promise);
    api.children.mockImplementationOnce(() => second.promise);
    app = new AppStore({api});
    const store = app.tree;
    expect(store.rootLoading).toBe(true);

    store.useDefaultRoot();
    expect(store.rootLoading).toBe(true);

    first.resolve(answers()[17]!);
    await new Promise((resolve) => setTimeout(resolve, 0));

    // The old answer changes nothing. The roots of the config are there, collapsed.
    expect(keys(store)).toEqual(['8']);
    expect(store.rootLoading).toBe(false);

    store.toggle('8');
    second.resolve(answers()[8]!);
    await idle(store);

    // The new root is there, expanded with its two children.
    expect([...store.nodes.keys()]).toEqual(['8', '8/1', '8/15']);
    expect(store.rootLoading).toBe(false);
  });

  it('shows and hides the sidebar, and keeps the choice', () => {
    const store = app.tree;

    expect(store.hidden).toBe(false);
    store.toggleHidden();
    expect(store.hidden).toBe(true);
    expect(localStorage.getItem('nazarick.sidebar.hidden')).toBe('1');
    store.toggleHidden();
    expect(store.hidden).toBe(false);
    expect(localStorage.getItem('nazarick.sidebar.hidden')).toBe('');

    app.dispose();
    localStorage.setItem('nazarick.sidebar.hidden', '1');
    app = new AppStore({api});
    expect(app.tree.hidden).toBe(true);
  });
});
