import {action, makeAutoObservable, ObservableMap, reaction} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {ChildView, MissingRoot} from '../lib/api/schemas.js';
import {yieldPromise} from '../util/async.js';
import {readPref, writePref} from '../util/prefs.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';

/**
 * The preference of the root: an id or a slug. An empty text, or no preference, means the
 * roots of the config (`root_items` of each project).
 */
const PREF_ROOT = 'tree.root';

/** The preference of the sidebar: `1` when the sidebar is hidden. */
const PREF_HIDDEN = 'sidebar.hidden';

/**
 * How a child is a child of its parent: the types of its relations, then `named in the page`
 * when a code span of the page is its slug. The text is empty when the child has no source.
 */
export function childHint(child: ChildView): string {
  const parts = [...child.relations];
  if (child.named) {
    parts.push('named in the page');
  }
  return parts.join(', ');
}

/**
 * The message of the row of a value of the config that names no item.
 */
export function missingRootText(missing: MissingRoot): string {
  return (
    `The config of the project '${missing.project}' names the root '${missing.value}': ` +
    'no item has that id or slug, or the item is deleted.'
  );
}

/**
 * The children of the node that pass the cycle rule: a child is hidden when its id is on
 * the path of the node. An entry is one time in each path from the root.
 */
export function childrenShown(node: TreeNode): ChildView[] {
  if (node.children === null) {
    return [];
  }
  return node.children.filter((child) => !node.path.includes(child.item.id));
}

/** The key of the child `id` of the node. */
export function keyOf(node: TreeNode, id: number): string {
  return [...node.path, id].join('/');
}

/** One node of the tree: one entry on one path from the root. */
export class TreeNode {
  /** The ids from the root to the node. The root is in the list. */
  readonly path: number[];
  /** The id of the item. */
  readonly id: number;
  /** The title of the item. */
  title: string;
  /** How the node is a child of its parent, or `null` for the root. */
  readonly hint: string | null;
  /** The children of the answer, or `null` before the load. */
  children: ChildView[] | null = null;
  expanded: boolean = false;
  loading: boolean = false;
  /** The message of the error of the last load. */
  error: string | null = null;
  /** The error of the API when the last load failed with an `ApiError`. */
  apiError: ApiError | null = null;

  constructor(init: {
    path: number[];
    id: number;
    title: string;
    hint: string | null;
  }) {
    this.path = init.path;
    this.id = init.id;
    this.title = init.title;
    this.hint = init.hint;
    makeAutoObservable(this);
  }

  /** The key of the node in the map `nodes` of the store: the path joined by `/`. */
  get key(): string {
    return this.path.join('/');
  }
}

/**
 * One node of the flat list that the tree shows, with the values that a row of the tree
 * reads. The values are plain: a component reads the list, and not the node.
 */
export interface VisibleNode {
  /** The key of the node: its path joined by `/`, or `missing/<project>/<value>`. */
  key: string;
  /** The id of the item, or `null` for the row of a missing root. */
  id: number | null;
  /** The title of the item, or the value of the config for a missing root. */
  title: string;
  /** How the node is a child of its parent, the project of a root, or `null`. */
  hint: string | null;
  /** 0 for a root. */
  depth: number;
  /** `true` when the node has no answer, or when at least one child passes the cycle rule. */
  hasChildren: boolean;
  /** `true` when the node shows its children. */
  expanded: boolean;
  /** `true` while the children of the node load. */
  loading: boolean;
  /** The message of the error of the last load of the node, or `null`. */
  error: string | null;
  /** The value of the config that names no item for the row of a missing root, or `null`. */
  missing: MissingRoot | null;
}

/** The root in the preferences: an empty text gives the roots of the config. */
function readRoot(): string | null {
  const value = readPref(PREF_ROOT, '').trim();
  return value === '' ? null : value;
}

/** `true` when the preference says that the sidebar is hidden. */
function readHidden(): boolean {
  return readPref(PREF_HIDDEN, '') === '1';
}

/**
 * The store of the tree of the sidebar.
 *
 * By default the tree is a forest: one root for each item of `root_items` in the config, and
 * one row with an error for each value that names no item. Each root starts collapsed: the
 * store loads its children when the human expands the root. When the human sets a root with
 * `useCurrentAsRoot`, the tree has that entry as its only root, expanded, and
 * `useDefaultRoot` goes back to the forest.
 *
 * Each node is one path from a root: the same entry in two paths is two nodes. The store
 * loads the children of a node when the human expands the node. A child that is on the path
 * of its node is hidden (the cycle rule).
 *
 * `useCurrentAsRoot` keeps the path from the root to the node that becomes the root, and
 * `useParent` goes up in that path.
 *
 * A change of the root makes the tree empty and makes an epoch grow: the answers of the loads
 * that started before the change are dropped.
 *
 * The order of the rows is the order of the answer of the daemon: the entry that changed last
 * is first, at each level. The store sorts nothing.
 */
export class TreeStore {
  /** The id or the slug of the root, or `null` for the roots of the config. */
  root: string | null = readRoot();
  /**
   * The paths from the previous roots to the nodes that became the roots. A path is the list
   * of the ids from the root of that time to the node, the node included. `useParent` goes up
   * one step in the last path on each call. The list is in memory only.
   */
  history: number[][] = [];
  rootLoading: boolean = false;
  /** The message of the error of the last load of the root. */
  rootError: string | null = null;
  /** The error of the API when the last load of the root failed with an `ApiError`. */
  rootApiError: ApiError | null = null;
  /** The values of `root_items` of the config that name no item. Empty for one root. */
  missingRoots: MissingRoot[] = [];
  /** `true` when the sidebar is hidden. */
  hidden: boolean = readHidden();
  /** One node for each path that the tree knows. The key is `TreeNode.key`. */
  nodes: ObservableMap<string, TreeNode> = new ObservableMap();

  #app: AppStore;
  #api: NazarickApi;
  /** Grows on each change of the root. A load drops its answer when the epoch changed. */
  #epoch = 0;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore; api: NazarickApi}) {
    this.#app = options.app;
    this.#api = options.api;
    makeAutoObservable(this);

    // The reaction runs immediately: the store loads the roots when a component makes it.
    this.#disposeReaction = reaction(
      () => this.root,
      action(() => {
        this.#reset();
        if (this.root === null) {
          void this.loadRoots();
        } else {
          void this.loadRoot();
        }
      }),
      {fireImmediately: true}
    );
  }

  /** The root nodes, in the order of the map `nodes`. Empty before the answer and on an error. */
  get rootNodes(): TreeNode[] {
    return [...this.nodes.values()].filter((node) => node.path.length === 1);
  }

  /** The flat list of the nodes that the tree shows: the missing roots, then the roots. */
  get visibleNodes(): VisibleNode[] {
    const list: VisibleNode[] = [];
    for (const missing of this.missingRoots) {
      list.push({
        key: `missing/${missing.project}/${missing.value}`,
        id: null,
        title: missing.value,
        hint: null,
        depth: 0,
        hasChildren: false,
        expanded: false,
        loading: false,
        error: null,
        missing
      });
    }
    const walk = (node: TreeNode, depth: number): void => {
      const shown = childrenShown(node);
      list.push({
        key: node.key,
        id: node.id,
        title: node.title,
        hint: node.hint,
        depth,
        hasChildren: node.children === null || shown.length > 0,
        expanded: node.expanded,
        loading: node.loading,
        error: node.error,
        missing: null
      });
      if (!node.expanded) {
        return;
      }
      for (const child of shown) {
        const next = this.nodes.get(keyOf(node, child.item.id));
        if (next !== undefined) {
          walk(next, depth + 1);
        }
      }
    };
    for (const root of this.rootNodes) {
      walk(root, 0);
    }
    return list;
  }

  /** The id of the item of the open page: an item, an old version, or the history of an item. */
  get currentItemId(): number | null {
    return this.#app.item.item?.id ?? this.#app.itemHistory.item?.id ?? null;
  }

  /**
   * The current node: the first node that the tree shows whose item is the item of the open
   * page, or `null` when that item is not in the tree.
   */
  get currentNode(): TreeNode | null {
    const id = this.currentItemId;
    const visible = id === null ? undefined : this.visibleNodes.find((row) => row.id === id);
    return visible === undefined ? null : (this.nodes.get(visible.key) ?? null);
  }

  /** `true` when the current node can become the root: it is there, and it is not the root. */
  get canUseCurrent(): boolean {
    const node = this.currentNode;
    return node !== null && node.path.length > 1;
  }

  /** `true` when `useParent` has a path to go up: a node became the root before. */
  get hasParent(): boolean {
    return this.history.length > 0;
  }

  /** `true` when the root is the roots of the config. */
  get isDefaultRoot(): boolean {
    return this.root === null;
  }

  /** Drops the reaction on the root. The answers of the loads that run are dropped. */
  dispose(): void {
    this.#disposeReaction?.();
    this.#disposeReaction = null;
    ++this.#epoch;
  }

  /**
   * Makes the current node the new root. The store keeps the path from the root to that node:
   * `useParent` goes up in that path. The call does nothing when the current node is the root
   * or is not in the tree.
   */
  useCurrentAsRoot(): void {
    const node = this.currentNode;
    if (node === null || node.path.length < 2) {
      return;
    }
    this.history.push([...node.path]);
    this.#setRoot(String(node.id));
  }

  /**
   * Makes the parent of the last node that became the root the new root, and goes up one step
   * in the remembered path on each call. The call does nothing when no node became the root.
   */
  useParent(): void {
    const path = this.history[this.history.length - 1];
    // The last id is the node that became the root. The id before it is its parent.
    if (path === undefined || path.length < 2) {
      return;
    }
    const parent = path[path.length - 2]!;
    const rest = path.slice(0, -1);
    // A path with one id has no parent left to go to.
    if (rest.length < 2) {
      this.history.pop();
    } else {
      this.history[this.history.length - 1] = rest;
    }
    this.#setRoot(String(parent));
  }

  /** Goes back to the roots of the config, and forgets each remembered path. */
  useDefaultRoot(): void {
    this.history = [];
    this.#setRoot(null);
  }

  /** Shows or hides the sidebar, and keeps the choice of the human. */
  toggleHidden(): void {
    this.hidden = !this.hidden;
    writePref(PREF_HIDDEN, this.hidden ? '1' : '');
  }

  /**
   * Expands or collapses a node. The expansion of a node with no answer starts the load of
   * the node.
   */
  toggle(key: string): void {
    const node = this.nodes.get(key);
    if (node === undefined) {
      return;
    }
    if (node.expanded) {
      node.expanded = false;
      return;
    }
    node.expanded = true;
    if (node.children === null && !node.loading) {
      void this.load(node);
    }
  }

  /** Starts the load of a node again, after an error. */
  retry(key: string): void {
    const node = this.nodes.get(key);
    if (node !== undefined && !node.loading) {
      void this.load(node);
    }
  }

  /**
   * Loads the roots of the config: the rows of the missing values, then one collapsed node
   * for each root. A root loads its children when the human expands it (`toggle`).
   */
  *loadRoots(): Generator<unknown, void, unknown> {
    const epoch = this.#epoch;
    this.rootLoading = true;
    this.rootError = null;
    this.rootApiError = null;

    try {
      const answer = yield* yieldPromise(this.#api.treeRoots());
      if (epoch !== this.#epoch) {
        return;
      }
      this.nodes.clear();
      this.missingRoots = answer.missing;
      const roots = answer.roots.map(
        (row): TreeNode =>
          new TreeNode({
            path: [row.id],
            id: row.id,
            title: row.title,
            // The tooltip of a root names its project.
            hint: row.project
          })
      );
      for (const root of roots) {
        this.nodes.set(root.key, root);
      }
    } catch (error) {
      if (epoch !== this.#epoch) {
        return;
      }
      this.rootError = errorMessage(error);
      this.rootApiError = apiErrorOf(error);
    } finally {
      if (epoch === this.#epoch) {
        this.rootLoading = false;
      }
    }
  }

  /** Loads the single root: its node, expanded, and one node for each child that passes the
   * cycle rule. */
  *loadRoot(): Generator<unknown, void, unknown> {
    // The forest is not a single root: `loadRoots` loads it.
    const text = this.root;
    if (text === null) {
      return;
    }
    const epoch = this.#epoch;
    this.rootLoading = true;
    this.rootError = null;
    this.rootApiError = null;

    try {
      const answer = yield* yieldPromise(this.#api.children(text));
      if (epoch !== this.#epoch) {
        return;
      }
      const root = new TreeNode({
        path: [answer.item.id],
        id: answer.item.id,
        title: answer.item.title,
        hint: null
      });
      root.expanded = true;
      root.children = answer.children;
      this.nodes.clear();
      this.nodes.set(root.key, root);
      this.#addNodes(root);
    } catch (error) {
      if (epoch !== this.#epoch) {
        return;
      }
      this.rootError = errorMessage(error);
      this.rootApiError = apiErrorOf(error);
    } finally {
      if (epoch === this.#epoch) {
        this.rootLoading = false;
      }
    }
  }

  /** Loads the children of a node that has no answer, or that failed. */
  *load(node: TreeNode): Generator<unknown, void, unknown> {
    const epoch = this.#epoch;
    node.loading = true;
    node.error = null;
    node.apiError = null;

    try {
      const answer = yield* yieldPromise(this.#api.children(String(node.id)));
      // The root changed, or the node is no longer in the tree.
      if (epoch !== this.#epoch || !this.nodes.has(node.key)) {
        return;
      }
      node.title = answer.item.title;
      node.children = answer.children;
      this.#addNodes(node);
    } catch (error) {
      if (epoch !== this.#epoch) {
        return;
      }
      node.error = errorMessage(error);
      node.apiError = apiErrorOf(error);
    } finally {
      if (epoch === this.#epoch) {
        node.loading = false;
      }
    }
  }

  /** Makes the tree empty, and drops the answers of the loads that run. */
  #reset(): void {
    ++this.#epoch;
    this.nodes.clear();
    this.missingRoots = [];
    this.rootLoading = false;
    this.rootError = null;
    this.rootApiError = null;
  }

  /** Sets the root to `text`, or to the roots of the config for `null`, in the store and in
   * the preferences. */
  #setRoot(text: string | null): void {
    writePref(PREF_ROOT, text ?? '');
    this.root = text;
  }

  /** Makes one collapsed node for each child of `node` that passes the cycle rule and that has
   * no node. A child with no source has no hint. */
  #addNodes(node: TreeNode): void {
    for (const child of childrenShown(node)) {
      const key = keyOf(node, child.item.id);
      if (!this.nodes.has(key)) {
        const hint = childHint(child);
        this.nodes.set(
          key,
          new TreeNode({
            path: [...node.path, child.item.id],
            id: child.item.id,
            title: child.item.title,
            hint: hint === '' ? null : hint
          })
        );
      }
    }
  }
}
