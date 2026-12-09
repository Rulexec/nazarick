import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import type {HistoryFilters} from '../../lib/api/nazarickApi.js';
import {isPath, locationOf, readPositiveInteger, readText, setText} from './query.js';

/** The path of the page of the global history. */
export const GLOBAL_HISTORY_PATH = '/history';

/** The keys of the query string of the global history that a filter changes. */
export type GlobalHistoryFilterName = 'item' | 'identity' | 'since' | 'limit';

/** The page of the global history: `/history`, with the filters in the query string. */
export type GlobalHistoryRouteData = RouteData & HistoryFilters;

/** The value of a filter: a text, a number, or an empty value that removes the filter. */
export type GlobalHistoryFilterValue = string | number | null | undefined;

/**
 * The route of the page of the global history: `/history`.
 *
 * `open` adds an entry in the history of the browser. `setFilter` replaces the URL.
 */
export class GlobalHistoryRoute implements IRouteStore<GlobalHistoryRouteData> {
  data: GlobalHistoryRouteData | null = null;

  #replaceCounter = 0;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): GlobalHistoryRouteData | null {
    if (!isPath(GLOBAL_HISTORY_PATH, location.path)) {
      return null;
    }
    const {search} = location;
    const data: GlobalHistoryRouteData = {};
    const item = readPositiveInteger(search, 'item');
    if (item !== undefined) {
      data.item = item;
    }
    const identity = readText(search, 'identity');
    if (identity !== undefined) {
      data.identity = identity;
    }
    const since = readText(search, 'since');
    if (since !== undefined) {
      data.since = since;
    }
    const limit = readPositiveInteger(search, 'limit');
    if (limit !== undefined) {
      data.limit = limit;
    }
    return data;
  }

  toUrl(data: GlobalHistoryRouteData): RouterLocation {
    const search = new URLSearchParams();
    if (data.item !== undefined) {
      search.set('item', String(data.item));
    }
    setText(search, 'identity', data.identity);
    setText(search, 'since', data.since);
    if (data.limit !== undefined) {
      search.set('limit', String(data.limit));
    }
    return locationOf(GLOBAL_HISTORY_PATH, search);
  }

  /** Opens the global history with no filter. */
  open(): void {
    this.data = {};
  }

  /**
   * Sets a filter of the global history. An empty value removes the filter.
   *
   * @param name - The filter: `item`, `identity`, `since` or `limit`.
   * @param value - The value of the filter: a text, or a number for `item` and `limit`. An
   *   empty text, `null` or `undefined` removes the filter. A text that is not a positive
   *   integer removes the filter `item` or `limit`.
   */
  setFilter(name: GlobalHistoryFilterName, value: GlobalHistoryFilterValue): void {
    const data: GlobalHistoryRouteData = {...this.data};
    delete data[name];
    const text = value === null || value === undefined ? '' : String(value).trim();
    if (text !== '') {
      if (name === 'item' || name === 'limit') {
        if (isIntegerText(text)) {
          data[name] = Number(text);
        }
      } else {
        data[name] = text;
      }
    }
    data.replaceCounter = ++this.#replaceCounter;
    this.data = data;
  }
}

/** `true` when the text is the digits of a positive integer. */
function isIntegerText(text: string): boolean {
  return /^[1-9][0-9]*$/.test(text);
}
