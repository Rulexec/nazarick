import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import {buildPath, matchPath, serializeLocation} from '../../lib/router/location.js';
import {isPositiveIntegerText, locationOf, readText} from './query.js';

/** The path of the page of an item. */
export const ITEM_PATH = '/items/:id';

/** The path of the page of an item at an old version. */
export const ITEM_VERSION_PATH = '/items/:id/versions/:version';

/** The two views of the page of an item: one box per block, or the page as a whole. */
export type ItemView = 'blocks' | 'page';

/** The two forms of the whole-page view: the Markdown as text, or as rendered HTML. */
export type ItemRender = 'text' | 'html';

/** The two forms of the Mermaid blocks of a page: the Mermaid text, or the diagram. */
export type ItemDiagrams = 'source' | 'rendered';

/** The options of `ItemRoute.open`. */
export interface ItemOpenOptions {
  /** The version to show. The current version when absent. */
  version?: number;
  /** The id of the block that the page shows at its top, without `#`. */
  hash?: string;
}

/**
 * The page of an item: `/items/:id` and `/items/:id/versions/:version`.
 *
 * `id` is the digits of the id of the item, or its slug. `view` and `render` are the two
 * toggles of the form of the page, `diagrams` is the toggle of its Mermaid blocks, and
 * `hash` is the id of a block of the page, without `#`.
 */
export type ItemRouteData = RouteData & {
  id: string;
  version?: number;
  view?: ItemView;
  render?: ItemRender;
  diagrams?: ItemDiagrams;
  hash?: string;
};

/**
 * The route of the page of an item.
 *
 * `open` and `openCurrent` change the page of the human: they add an entry in the history
 * of the browser. `openVersion`, `setView`, `setRender`, `setDiagrams` and `setId` change a
 * page: they replace the URL.
 */
export class ItemRoute implements IRouteStore<ItemRouteData> {
  data: ItemRouteData | null = null;

  #replaceCounter = 0;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): ItemRouteData | null {
    const params = matchPath(ITEM_PATH, location.path);
    const versionParams = params === null ? matchPath(ITEM_VERSION_PATH, location.path) : null;
    if (params === null && versionParams === null) {
      return null;
    }
    const data: ItemRouteData = {id: (params ?? versionParams!)['id']!};
    if (versionParams !== null) {
      const version = versionParams['version']!;
      if (!isPositiveIntegerText(version)) {
        return null;
      }
      data.version = Number(version);
    }
    const {search} = location;
    const view = readText(search, 'view');
    if (view === 'blocks' || view === 'page') {
      data.view = view;
    }
    const render = readText(search, 'render');
    if (render === 'text' || render === 'html') {
      data.render = render;
    }
    const diagrams = readText(search, 'diagrams');
    if (diagrams === 'source' || diagrams === 'rendered') {
      data.diagrams = diagrams;
    }
    data.hash = location.hash === '' || location.hash === '#' ? '' : location.hash.slice(1);
    return data;
  }

  toUrl(data: ItemRouteData): RouterLocation {
    return itemLocation(data);
  }

  /**
   * Opens an item. It adds an entry in the history of the browser.
   *
   * @param id - The digits of the id of the item, or its slug.
   * @param options - The version to show, and the block to show at the top of the page.
   */
  open(id: string, options: ItemOpenOptions = {}): void {
    this.data = compact({id, version: options.version, hash: options.hash});
  }

  /**
   * Opens an old version of the item. It replaces the URL: the history of the browser
   * gets no entry. The two toggles stay, and the hash goes.
   *
   * When the page of an item is not open (for example the page of the history of the item is
   * open), `id` gives the item, and the route replaces the entry of that page.
   *
   * @param version - The version to show.
   * @param id - The item, when the page of an item is not open.
   */
  openVersion(version: number, id?: string): void {
    const current = this.data;
    if (current === null) {
      if (id === undefined) {
        return;
      }
      this.data = {id, version, replaceCounter: ++this.#replaceCounter};
      return;
    }
    this.data = compact({...current, hash: undefined, version, replaceCounter: ++this.#replaceCounter});
  }

  /**
   * Opens the current version of the item. It adds an entry in the history of the browser.
   * The two toggles stay, and the hash goes.
   */
  openCurrent(): void {
    const current = this.data;
    if (current === null) {
      return;
    }
    this.data = compact({...current, hash: undefined, version: undefined, replaceCounter: undefined});
  }

  /**
   * Sets the view of the page. It replaces the URL.
   *
   * @param view - `blocks` or `page`.
   */
  setView(view: ItemView): void {
    this.#replace({view});
  }

  /**
   * Sets the form of the whole-page view. It replaces the URL.
   *
   * @param render - `text` or `html`.
   */
  setRender(render: ItemRender): void {
    this.#replace({render});
  }

  /**
   * Sets the form of the Mermaid blocks of the page. It replaces the URL.
   *
   * @param diagrams - `source` or `rendered`.
   */
  setDiagrams(diagrams: ItemDiagrams): void {
    this.#replace({diagrams});
  }

  /**
   * Sets the id in the URL. It replaces the URL: the history of the browser gets no entry.
   * The store calls it after a load of a slug, with the digits of the id.
   *
   * @param id - The new id: the digits of the id of the item.
   */
  setId(id: string): void {
    this.#replace({id});
  }

  /** Writes the data of the page with the changes, and a `replaceCounter` that grew. */
  #replace(changes: Partial<ItemRouteData>): void {
    const current = this.data;
    if (current === null) {
      return;
    }
    this.data = compact({...current, ...changes, replaceCounter: ++this.#replaceCounter});
  }
}

/** The data without the keys that have no value. */
function compact(data: ItemRouteData): ItemRouteData {
  const result: ItemRouteData = {id: data.id};
  if (data.version !== undefined) {
    result.version = data.version;
  }
  if (data.view !== undefined) {
    result.view = data.view;
  }
  if (data.render !== undefined) {
    result.render = data.render;
  }
  if (data.diagrams !== undefined) {
    result.diagrams = data.diagrams;
  }
  if (data.hash !== undefined) {
    result.hash = data.hash;
  }
  if (data.replaceCounter !== undefined) {
    result.replaceCounter = data.replaceCounter;
  }
  return result;
}

/** The location of the page of an item, for the data of the route. */
export function itemLocation(data: ItemRouteData): RouterLocation {
  const search = new URLSearchParams();
  if (data.view !== undefined) {
    search.set('view', data.view);
  }
  if (data.render !== undefined) {
    search.set('render', data.render);
  }
  if (data.diagrams !== undefined) {
    search.set('diagrams', data.diagrams);
  }
  const path =
    data.version === undefined
      ? buildPath(ITEM_PATH, {id: data.id})
      : buildPath(ITEM_VERSION_PATH, {id: data.id, version: String(data.version)});
  return locationOf(path, search, data.hash ? `#${data.hash}` : '');
}

/**
 * The address of an item, for the `href` of a link. A new tab loads the item at that address.
 *
 * @param id - The digits of the id of the item, or its slug.
 * @param options - The version to show, and the block to show at the top of the page.
 * @returns The part of the URL after the origin, for example `/items/7#block-abc`.
 */
export function itemHref(id: string, options: ItemOpenOptions = {}): string {
  const data = compact({id, version: options.version, hash: options.hash});
  return serializeLocation(itemLocation(data));
}
