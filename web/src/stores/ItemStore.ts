import {makeAutoObservable, ObservableSet} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {DescribeOutput, ItemFull, Kind, RelationView} from '../lib/api/schemas.js';
import {
  renderGroups,
  pageTextWithMarks,
  renderBlocks,
  renderSegments,
  blocksOfIds,
  renderPieces,
  type Group,
  type Piece,
  type Segment
} from '../lib/markdown/renderPage.js';
import {hasMermaidBlock, mermaidSource} from '../lib/mermaid/detect.js';
import {
  DEFAULT_RELATION_SORT,
  isRelationSortKey,
  sortAfterClick,
  sortRows,
  type RelationSort,
  type RelationSortDirection,
  type RelationSortKey
} from '../lib/relations/sort.js';
import {mergeRelations, type RelationRow} from '../lib/relations/merge.js';
import {isKnownStatus, isTerminalStatus} from '../lib/status/statusGroup.js';
import {yieldPromise} from '../util/async.js';
import {readPref, writePref} from '../util/prefs.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {
  ItemDiagrams,
  ItemOpenOptions,
  ItemRender,
  ItemRouteData,
  ItemView
} from './routes/ItemRoute.js';

export type {RelationSort, RelationSortDirection, RelationSortKey};

/**
 * The group of the statuses of the filter of the relations: `open` is the statuses that are
 * not terminal, `done` the terminal statuses, and `all` each status.
 */
export type RelationStatusGroup = 'open' | 'done' | 'all';

/** One status of the popup of the relations: the status, and a kind of the table that has it. */
export interface RelationStatusOption {
  status: string;
  kind: Kind;
}

/** The groups of the filter of the relations. */
const STATUS_GROUPS: readonly RelationStatusGroup[] = ['open', 'done', 'all'];

/** The preferences of the filter and of the sort of the relations. */
const PREF_STATUS_GROUP = 'relations.statusGroup';
const PREF_HIDDEN_STATUSES = 'relations.hiddenStatuses';
const PREF_KIND = 'relations.kind';
const PREF_SORT_KEY = 'relations.sortKey';
const PREF_SORT_DIRECTION = 'relations.sortDirection';

/** The version of the current item, when the store knows it. */
interface CurrentVersion {
  id: number;
  version: number;
}

/**
 * The store of the item of the page `/items/:id`.
 *
 * The link between the item that is open and the URL is `app.itemRoute.data`. The store
 * loads the item when the id or the version of the data changes: a change of the two
 * toggles or of the hash does not load the item again. When the human opens a slug, the
 * store sets the digits of the id in the URL after the load.
 *
 * A load that is not the last does not replace the answer of the last load.
 */
export class ItemStore {
  /** The item of the open page, or `null` when no item is open. */
  item: ItemFull | null = null;
  loading: boolean = false;
  /** The message of the error of the last load, or `null`. */
  error: string | null = null;
  /** The error of the API when the last load failed with an `ApiError`, or `null`. */
  apiError: ApiError | null = null;
  /**
   * The version of the current item, when the store loaded the item at its current version.
   * The store keeps it when the page shows an old version of the same item.
   */
  currentVersion: CurrentVersion | null = null;

  /** The group of the statuses of the filter of the relations. */
  relationStatusGroup: RelationStatusGroup = readStatusGroup();
  /** The statuses that the human hides in the table of the relations. */
  relationHiddenStatuses: ObservableSet<string> = new ObservableSet<string>(readHiddenStatuses());
  /**
   * The kind of the filter of the relations: `''` for each kind. `relationKindFilter` gives
   * the value that `describe` knows.
   */
  relationKind: string = readPref(PREF_KIND, '');
  /** The key of the sort of the table of the relations. */
  relationSortKey: RelationSortKey = readRelationSort().key;
  /** The direction of the sort of the table of the relations. */
  relationSortDirection: RelationSortDirection = readRelationSort().direction;

  #app: AppStore;
  #api: NazarickApi;
  /** Grows on each load: the store drops the answer of a load that is not the last. */
  #loadCounter = 0;
  /** The key of the item that the store loaded or that it loads: `<id>` or `<id>@<version>`. */
  #loadedKey: string | null = null;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore; api: NazarickApi}) {
    this.#app = options.app;
    this.#api = options.api;
    makeAutoObservable(this);

    this.#disposeReaction = routeDataReaction<ItemRouteData>(
      this.#app.itemRoute,
      (data) => {
        const key = loadKey(data.id, data.version);
        if (key === this.#loadedKey) {
          // Only a toggle or the hash changed: the item is the same.
          return;
        }
        this.#loadedKey = key;
        void this.load(data.id, data.version);
      },
      () => this.#clear()
    );
  }

  /** Drops the reaction on the route. */
  dispose(): void {
    this.#disposeReaction?.();
    this.#disposeReaction = null;
    ++this.#loadCounter;
  }

  /** The view of the page: the data of the route, then the last choice of the human, then `blocks`. */
  get view(): ItemView {
    const fromRoute = this.#app.itemRoute.data?.view;
    if (fromRoute !== undefined) {
      return fromRoute;
    }
    return readPref('view', 'blocks') === 'page' ? 'page' : 'blocks';
  }

  /** The form of the whole page: the data of the route, then the last choice, then `text`. */
  get render(): ItemRender {
    const fromRoute = this.#app.itemRoute.data?.render;
    if (fromRoute !== undefined) {
      return fromRoute;
    }
    return readPref('render', 'text') === 'html' ? 'html' : 'text';
  }

  /** The toggle of the form applies to the whole-page view only. */
  get renderEnabled(): boolean {
    return this.view === 'page';
  }

  /** The form of the Mermaid blocks: the data of the route, then the last choice, then `source`. */
  get diagrams(): ItemDiagrams {
    const fromRoute = this.#app.itemRoute.data?.diagrams;
    if (fromRoute !== undefined) {
      return fromRoute;
    }
    return readPref('diagrams', 'source') === 'rendered' ? 'rendered' : 'source';
  }

  /** `true` when the page has a Mermaid block: the page shows the toggle of the diagrams then. */
  get hasDiagrams(): boolean {
    return hasMermaidBlock(this.blocks);
  }

  /** The Mermaid text of each Mermaid block of the page, by the id of the block. */
  get mermaidSources(): ReadonlyMap<string, string> {
    const sources = new Map<string, string>();
    for (const block of this.blocks) {
      const source = mermaidSource(block);
      if (source !== null) {
        sources.set(block.id, source);
      }
    }
    return sources;
  }

  /** The id of the block that the page shows at its top (the hash of the URL), or `null`. */
  get anchor(): string | null {
    const hash = this.#app.itemRoute.data?.hash;
    return hash ? hash : null;
  }

  /** The version that the page shows: the version of the URL, or the version of the item. */
  get version(): number | null {
    return this.#app.itemRoute.data?.version ?? this.item?.version ?? null;
  }

  /**
   * `true` when the page shows the version of the URL and not the live item. Such a page
   * has no relations and no flags of the gates.
   */
  get isOldVersion(): boolean {
    return this.#app.itemRoute.data?.version !== undefined;
  }

  /** The current version of the item when the store knows it, or `null`. */
  get latestVersion(): number | null {
    const current = this.currentVersion;
    return current !== null && this.item !== null && current.id === this.item.id
      ? current.version
      : null;
  }

  /** The blocks of the item, in the order of the positions. */
  get blocks(): ItemFull['blocks'] {
    return this.item?.blocks ?? [];
  }

  /** The page as one Markdown text. */
  get pageText(): string {
    return this.item === null ? '' : renderBlocks(this.item.blocks);
  }

  /** The page as one Markdown text, with the line `<!-- gate: <label> -->` after each phantom block. */
  get pageTextWithMarks(): string {
    return this.item === null ? '' : pageTextWithMarks(this.item.blocks);
  }

  /** The groups of the page for the rendered view. */
  get pageGroups(): Group[] {
    return this.item === null ? [] : renderGroups(this.item.blocks);
  }

  /** The segments of the page for the view as text: each Mermaid block is one segment, with the marks of the gates. */
  get pageSegments(): Segment[] {
    return this.item === null ? [] : renderSegments(this.item.blocks, true);
  }

  /**
   * The pieces of the blocks of each segment of text of the view as text, in the order of
   * `pageSegments`. A diagram has no piece: the segment has an empty list. Each block keeps
   * its own element in the `<pre>` of the segment (the root of the comments).
   */
  get pageSegmentPieces(): Piece[][] {
    return this.pageSegments.map((segment) =>
      segment.type === 'text' ? renderPieces(blocksOfIds(this.blocks, segment.blockIds), true) : []
    );
  }

  /**
   * The pieces of the blocks of each group of the rendered view, in the order of
   * `pageGroups`, with no mark of a gate: for each group, the pieces of each of its
   * segments, in the order of the segments. A diagram gives an empty list.
   * `renderMarkdownWithBlocks` uses the lines of the pieces to put the ids of the blocks on
   * the elements of the blocks.
   */
  get pageGroupPieces(): Piece[][][] {
    return this.pageGroups.map((group) =>
      group.segments.map((segment) =>
        segment.type === 'text' ? renderPieces(blocksOfIds(this.blocks, segment.blockIds), false) : []
      )
    );
  }

  /**
   * The relations of the item in one row each. A relation that is in the two directions is
   * one row, with the direction `both`.
   */
  get relationMerged(): RelationRow[] {
    return mergeRelations(this.item?.relations ?? []);
  }

  /**
   * The rows of the table of the relations: the merged relations after the filter, in the
   * order of the sort. A row is in the table when its status is in the group of the filter,
   * when the human does not hide its status, and when its kind is the kind of the filter.
   */
  get relationRows(): RelationRow[] {
    const describe = this.#app.describe.output;
    const filter = {
      group: this.relationStatusGroup,
      hidden: this.relationHiddenStatuses,
      kind: this.relationKindFilter
    };
    return sortRows(
      this.relationMerged.filter((row) => matchesRelationFilter(row, filter, describe)),
      {key: this.relationSortKey, direction: this.relationSortDirection},
      describe
    );
  }

  /**
   * The statuses of the popup of the relations: the statuses that are in the table and in
   * the group of the filter, in the order of `describe`. A dangling relation has no status.
   */
  get relationStatusOptions(): RelationStatusOption[] {
    const describe = this.#app.describe.output;
    const rows = relationsWithItem(this.item);
    const done = this.relationStatusGroup === 'done';
    const options: RelationStatusOption[] = [];
    for (const kind of describe?.kinds ?? []) {
      for (const status of kind.statuses) {
        const present = rows.some(
          (row) => row.other.kind === kind.name && row.other.status === status
        );
        const inGroup =
          this.relationStatusGroup === 'all' || isTerminalStatus(status, kind.name, describe) === done;
        if (present && inGroup) {
          options.push({status, kind: kind.name});
        }
      }
    }
    return options;
  }

  /** The kinds of the table of the relations: the kinds of `describe` in its order, then an unknown kind. */
  get relationKinds(): Kind[] {
    const present = new Set(relationsWithItem(this.item).map((row) => row.other.kind));
    const kinds = this.#app.describe.kinds.filter((kind) => present.has(kind));
    for (const kind of present) {
      if (!kinds.includes(kind)) {
        kinds.push(kind);
      }
    }
    return kinds;
  }

  /** The kind of the filter: `relationKind`, or `''` when `describe` does not know that kind. */
  get relationKindFilter(): string {
    const kind = this.relationKind;
    return this.#app.describe.kinds.includes(kind as Kind) ? kind : '';
  }

  /** The hidden statuses as a list: a new list on each change of the set. */
  get relationHiddenList(): string[] {
    return [...this.relationHiddenStatuses];
  }

  /**
   * Loads the item, or the item at an old version.
   *
   * @param id - The digits of the id, or the slug.
   * @param version - The version to show. The current version when absent.
   */
  *load(id: string, version?: number): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const item =
        version === undefined
          ? yield* yieldPromise(this.#api.item(id, false))
          : yield* yieldPromise(this.#api.itemVersion(id, version));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.item = item;
      if (version === undefined) {
        this.currentVersion = {id: item.id, version: item.version};
      }
      this.#setDigitsOfId(item, version);
    } catch (error) {
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.error = errorMessage(error);
      this.apiError = apiErrorOf(error);
    } finally {
      if (loadId === this.#loadCounter) {
        this.loading = false;
      }
    }
  }

  /**
   * Opens an item. It adds an entry in the history of the browser.
   *
   * @param id - The digits of the id of the item, or its slug.
   * @param options - The version to show, and the block to show at the top of the page.
   */
  open(id: string, options?: ItemOpenOptions): void {
    this.#app.itemRoute.open(id, options);
  }

  /**
   * Sets the view of the page in the URL, and the last choice of the human.
   *
   * @param view - `blocks` or `page`.
   */
  setView(view: ItemView): void {
    writePref('view', view);
    this.#app.itemRoute.setView(view);
  }

  /**
   * Sets the form of the whole-page view in the URL, and the last choice of the human.
   *
   * @param render - `text` or `html`.
   */
  setRender(render: ItemRender): void {
    writePref('render', render);
    this.#app.itemRoute.setRender(render);
  }

  /**
   * Sets the form of the Mermaid blocks of the page in the URL, and the last choice of the
   * human. It applies to each diagram of the page that has no local change.
   *
   * @param diagrams - `source` or `rendered`.
   */
  setDiagrams(diagrams: ItemDiagrams): void {
    writePref('diagrams', diagrams);
    this.#app.itemRoute.setDiagrams(diagrams);
  }

  /**
   * Sets the group of the statuses of the filter of the relations, and the preference.
   * Each checkbox of the statuses is checked again: no status is hidden.
   *
   * @param group - `open`, `done` or `all`.
   */
  setRelationStatusGroup(group: RelationStatusGroup): void {
    if (group === this.relationStatusGroup) {
      return;
    }
    this.relationStatusGroup = group;
    this.relationHiddenStatuses.clear();
    writePref(PREF_STATUS_GROUP, group);
    writePref(PREF_HIDDEN_STATUSES, '[]');
  }

  /**
   * Hides or shows the status in the table of the relations, and writes the preference.
   *
   * @param status - The status to hide or to show.
   */
  toggleRelationStatus(status: string): void {
    if (this.relationHiddenStatuses.has(status)) {
      this.relationHiddenStatuses.delete(status);
    } else {
      this.relationHiddenStatuses.add(status);
    }
    writePref(PREF_HIDDEN_STATUSES, JSON.stringify(this.relationHiddenList));
  }

  /**
   * Sets the kind of the filter of the relations, and the preference.
   *
   * @param kind - The kind, or `''` for each kind.
   */
  setRelationKind(kind: string): void {
    this.relationKind = kind;
    writePref(PREF_KIND, kind);
  }

  /**
   * Sorts the table of the relations as a click on the head of the column does: a second
   * click on the same column reverses the order. The preference keeps the sort.
   *
   * @param key - The key of the sort: the column of the table.
   */
  setRelationSort(key: RelationSortKey): void {
    const sort = sortAfterClick(
      {key: this.relationSortKey, direction: this.relationSortDirection},
      key
    );
    this.relationSortKey = sort.key;
    this.relationSortDirection = sort.direction;
    writePref(PREF_SORT_KEY, sort.key);
    writePref(PREF_SORT_DIRECTION, sort.direction);
  }

  /** Sets the filter and the sort of the relations to their default values, and the preferences. */
  resetRelationFilter(): void {
    this.relationStatusGroup = 'open';
    this.relationHiddenStatuses.clear();
    this.relationKind = '';
    this.relationSortKey = DEFAULT_RELATION_SORT.key;
    this.relationSortDirection = DEFAULT_RELATION_SORT.direction;
    writePref(PREF_STATUS_GROUP, 'open');
    writePref(PREF_HIDDEN_STATUSES, '[]');
    writePref(PREF_KIND, '');
    writePref(PREF_SORT_KEY, DEFAULT_RELATION_SORT.key);
    writePref(PREF_SORT_DIRECTION, DEFAULT_RELATION_SORT.direction);
  }

  /**
   * After a load of a slug, the URL gets the digits of the id and the history of the browser
   * gets no entry. The store already has the item: it does not load it again.
   */
  #setDigitsOfId(item: ItemFull, version: number | undefined): void {
    const data = this.#app.itemRoute.data;
    if (data === null || data.id === String(item.id)) {
      return;
    }
    this.#loadedKey = loadKey(String(item.id), version);
    this.#app.itemRoute.setId(String(item.id));
  }

  /** Clears the item: the page of an item is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.#loadedKey = null;
    this.item = null;
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}

/** The key of a load: `<id>` for the current version, `<id>@<version>` for an old version. */
function loadKey(id: string, version: number | undefined): string {
  return version === undefined ? id : `${id}@${version}`;
}

/** The filter of the relations, as the store reads it for one computation of the rows. */
interface RelationFilter {
  group: RelationStatusGroup;
  hidden: ReadonlySet<string>;
  kind: string;
}

/**
 * `true` when the relation is in the table of the relations for the filter. A status that
 * `describe` does not know is never hidden, and it is in the group `open`.
 */
function matchesRelationFilter(
  row: RelationRow,
  filter: RelationFilter,
  describe: DescribeOutput | null
): boolean {
  const {kind, status} = row.other;
  if (filter.kind !== '' && kind !== filter.kind) {
    return false;
  }
  if (filter.hidden.has(status) && isKnownStatus(status, kind, describe)) {
    return false;
  }
  if (filter.group === 'all') {
    return true;
  }
  return isTerminalStatus(status, kind, describe) === (filter.group === 'done');
}

/** The relations of the item that have their item: a dangling relation has no status and no kind. */
function relationsWithItem(item: ItemFull | null): RelationView[] {
  return item?.relations.filter((row) => !row.dangling) ?? [];
}

/** `true` when the text is a group of the filter of the relations. */
function isStatusGroup(value: string): value is RelationStatusGroup {
  return (STATUS_GROUPS as readonly string[]).includes(value);
}

/** The group of the statuses in the preferences. A text that is not a group gives `open`. */
function readStatusGroup(): RelationStatusGroup {
  const value = readPref(PREF_STATUS_GROUP, 'open');
  return isStatusGroup(value) ? value : 'open';
}

/** The hidden statuses in the preferences: a JSON list of texts. A bad text gives no status. */
function readHiddenStatuses(): string[] {
  try {
    const value: unknown = JSON.parse(readPref(PREF_HIDDEN_STATUSES, '[]'));
    return Array.isArray(value) ? value.filter((name): name is string => typeof name === 'string') : [];
  } catch {
    return [];
  }
}

/** The sort of the relations in the preferences. A bad key or direction gives the default sort. */
function readRelationSort(): RelationSort {
  const key = readPref(PREF_SORT_KEY, DEFAULT_RELATION_SORT.key);
  const direction = readPref(PREF_SORT_DIRECTION, DEFAULT_RELATION_SORT.direction);
  if (
    !isRelationSortKey(key) ||
    (direction !== 'asc' && direction !== 'desc')
  ) {
    return DEFAULT_RELATION_SORT;
  }
  return {key, direction};
}
