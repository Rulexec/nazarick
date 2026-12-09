import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';

/**
 * The page for a location that no other route accepts.
 *
 * The data is the location that the human opened. Thus `toUrl` gives that location back,
 * and the router does not change the URL of the browser. The page can show the path.
 */
export type NotFoundRouteData = RouteData & {
  /** The path of the location, for example `/nope`. */
  path: string;
  /** The query string, with `?` or empty. */
  search: string;
  /** The hash, with `#` or empty. */
  hash: string;
};

/** The route of the page that says that no page has this location. `AppStore` registers it last. */
export class NotFoundRoute implements IRouteStore<NotFoundRouteData> {
  data: NotFoundRouteData | null = null;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): NotFoundRouteData | null {
    return {
      path: location.path,
      search: location.search.toString(),
      hash: location.hash
    };
  }

  toUrl(data: NotFoundRouteData): RouterLocation {
    return {
      path: data.path,
      search: new URLSearchParams(data.search),
      hash: data.hash
    };
  }

  /** The location of the page as one text, for example `/nope?kind=task#x`. */
  get url(): string {
    const data = this.data;
    if (data === null) {
      return '';
    }
    return `${data.path}${data.search ? '?' : ''}${data.search}${data.hash}`;
  }
}
