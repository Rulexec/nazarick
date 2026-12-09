import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import {buildPath, matchPath, serializeLocation} from '../../lib/router/location.js';
import {locationOf} from './query.js';

/** The path of the page of the history of an item. */
export const HISTORY_PATH = '/items/:id/history';

/** The page of the history of an item: `/items/:id/history`. */
export type HistoryRouteData = RouteData & {
  id: string;
};

/** The location of the page of the history of an item, for the data of the route. */
export function historyLocation(data: HistoryRouteData): RouterLocation {
  return locationOf(buildPath(HISTORY_PATH, {id: data.id}), new URLSearchParams());
}

/**
 * The address of the history of an item, for the `href` of a link.
 *
 * @param id - The digits of the id of the item, or its slug.
 * @returns The part of the URL after the origin, for example `/items/7/history`.
 */
export function historyHref(id: string): string {
  return serializeLocation(historyLocation({id}));
}

/** The route of the page of the history of an item. `open` adds an entry in the history of the browser. */
export class HistoryRoute implements IRouteStore<HistoryRouteData> {
  data: HistoryRouteData | null = null;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): HistoryRouteData | null {
    const params = matchPath(HISTORY_PATH, location.path);
    if (params === null) {
      return null;
    }
    return {id: params['id']!};
  }

  toUrl(data: HistoryRouteData): RouterLocation {
    return historyLocation(data);
  }

  /**
   * Opens the history of an item.
   *
   * @param id - The digits of the id of the item, or its slug.
   */
  open(id: string): void {
    this.data = {id};
  }
}
