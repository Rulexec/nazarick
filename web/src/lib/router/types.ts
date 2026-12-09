/**
 * The types of the router.
 *
 * The router has no knowledge of the pages. A page is one route store: it reads a location
 * (`parseLocation`) and it makes the location of its data (`toUrl`). The entity that a page
 * shows is in the data of its route, so the URL and the page agree in the two directions.
 */

/** A location of the browser, without the origin. */
export type RouterLocation = {
  /** The path, for example `/items/7`. Empty is `/`. */
  path: string;
  /** The query string, read as parameters. */
  search: URLSearchParams;
  /** The hash, with `#`, or empty. */
  hash: string;
};

/** The keys that each data of a route can have. */
export type RouteData = {
  /**
   * A number that the actions of the route make grow. When it changes, the router replaces
   * the URL in the history of the browser, in place of an entry.
   */
  replaceCounter?: number;
};

/** A route store: one page of the application. */
export interface IRouteStore<Data extends RouteData> {
  /** The data that this location shows, or `null` when the location is not the page. */
  parseLocation: (location: RouterLocation) => Data | null;
  /** The location of the data. */
  toUrl: (data: Data) => RouterLocation;

  /** The data of the open page, or `null` when the page is not open. */
  get data(): Data | null;
  set data(data: Data | null);
}

/** A route store of any data. The router keeps its routes in one set. */
export type AnyRouteStore = IRouteStore<any>;
