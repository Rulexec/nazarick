import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import {isPath, locationOf} from './query.js';

/** The path of the page of the comments of all the pages. */
export const COMMENTS_PATH = '/comments';

/** The data of the page `/comments`: the keys that each data of a route can have. */
export type CommentsRouteData = RouteData;

/**
 * The route of the page of the comments: `/comments`. The page has no parameter.
 *
 * `open` adds an entry in the history of the browser.
 */
export class CommentsRoute implements IRouteStore<CommentsRouteData> {
  data: CommentsRouteData | null = null;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): CommentsRouteData | null {
    return isPath(COMMENTS_PATH, location.path) ? {} : null;
  }

  toUrl(): RouterLocation {
    return locationOf(COMMENTS_PATH, new URLSearchParams());
  }

  /** Opens the page of the comments. */
  open(): void {
    this.data = {};
  }
}
