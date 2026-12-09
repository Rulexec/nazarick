import {makeAutoObservable} from 'mobx';
import type {ItemsFilters, ItemsSort} from '../../lib/api/nazarickApi.js';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import {isPath, locationOf, readText, setText} from './query.js';

/** The status filter of the list of the items. */
export type ItemsStatus = 'active' | 'all' | 'archived';

/** The keys of the query string of the list that a filter changes. */
export type ItemsFilterName = 'kind' | 'project' | 'status' | 'sort';

/** The page of the list of the items (`/`). The keys of the query string are the filters. */
export type ItemsRouteData = RouteData & ItemsFilters;

/** The values that the status of the list can have. */
const STATUSES: readonly ItemsStatus[] = ['active', 'all', 'archived'];

/** The values that the sort of the list can have. */
const SORTS: readonly ItemsSort[] = ['updated_desc', 'tokens_desc', 'tokens_asc'];

/**
 * The route of the list of the items: `/`, with the filters `kind`, `project`, `status` and
 * `sort`.
 *
 * `setFilter` changes a detail of the page: it replaces the URL in the history of the
 * browser. `open` opens the list: it adds an entry.
 */
export class ItemsRoute implements IRouteStore<ItemsRouteData> {
  data: ItemsRouteData | null = null;

  #replaceCounter = 0;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): ItemsRouteData | null {
    if (!isPath('/', location.path)) {
      return null;
    }
    const {search} = location;
    const data: ItemsRouteData = {};
    const kind = readText(search, 'kind');
    if (kind !== undefined) {
      data.kind = kind;
    }
    const project = readText(search, 'project');
    if (project !== undefined) {
      data.project = project;
    }
    const status = readText(search, 'status');
    if (status !== undefined) {
      const known = STATUSES.find((candidate) => candidate === status);
      if (known === undefined) {
        return null;
      }
      data.status = known;
    }
    const sort = readText(search, 'sort');
    if (sort !== undefined) {
      const known = SORTS.find((candidate) => candidate === sort);
      if (known === undefined) {
        return null;
      }
      data.sort = known;
    }
    return data;
  }

  toUrl(data: ItemsRouteData): RouterLocation {
    const search = new URLSearchParams();
    setText(search, 'kind', data.kind);
    setText(search, 'project', data.project);
    setText(search, 'status', data.status);
    setText(search, 'sort', data.sort);
    return locationOf('/', search);
  }

  /** Opens the list with no filter. */
  open(): void {
    this.data = {};
  }

  /**
   * Sets a filter of the list. An empty value removes the filter.
   *
   * @param name - The filter: `kind`, `project`, `status` or `sort`.
   * @param value - The value of the filter, or an empty text to remove the filter.
   */
  setFilter(name: ItemsFilterName, value: string): void {
    const data: ItemsRouteData = {...this.data};
    if (name === 'status') {
      delete data.status;
      if (value !== '') {
        const known = STATUSES.find((candidate) => candidate === value);
        if (known !== undefined) {
          data.status = known;
        }
      }
    } else if (name === 'sort') {
      delete data.sort;
      if (value !== '') {
        const known = SORTS.find((candidate) => candidate === value);
        if (known !== undefined) {
          data.sort = known;
        }
      }
    } else if (value === '') {
      delete data[name];
    } else {
      data[name] = value;
    }
    data.replaceCounter = ++this.#replaceCounter;
    this.data = data;
  }
}
