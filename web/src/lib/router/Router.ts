/**
 * The router of the single-page application.
 *
 * It is the class `Router` of the router of `an5wer`, with no React and with the two
 * listeners of the browser (`popstate` and `hashchange`).
 *
 * The router has one location (`_location`) and one active route. A route store is the
 * store of one page. Two reactions make the URL and the page agree:
 *
 * - A write of `route.data` (an action of a route) makes the route the active route, and
 *   the router writes the location of `toUrl(data)` in the history of the browser. The
 *   write is `replaceState` when the data has a `replaceCounter` that changed, and
 *   `pushState` for the other writes.
 * - A change of the location (the button Back, a link, `navigate`) makes the router read
 *   the routes in the order of their registration: the first route whose `parseLocation`
 *   accepts the location gets the data, and the route that was active loses its data.
 *
 * When the browser gives a URL that the route of the page reads with another form (a slash
 * at the end of the path, a key of the query that the page ignores), the location of the
 * data and the URL of the browser differ. The router writes no entry then: the browser
 * shows the URL that the human opened.
 */

import {action, makeAutoObservable, reaction, runInAction} from 'mobx';
import type {AnyRouteStore, RouteData, RouterLocation} from './types.js';
import {isLocationEqual, parseCurrentLocation, serializeLocation} from './location.js';
import {isReplaceLink, locationOfLinkClick} from './linkClick.js';

export class Router {
  /** The routes, in the order of their registration. The router reads this set. */
  _routes = new Set<AnyRouteStore>();
  /** The route of the open page, or `null` when no route accepts the location. */
  _activeRoute: AnyRouteStore | null = null;
  /** The location: the location of the browser, or the location that an action wrote. */
  _location: RouterLocation;

  /** The `replaceCounter` of the data of the active route, after the last write of a route. */
  #activeRouteReplaceCounter: number | undefined;
  /** The route and the `replaceCounter` of the write before the last one. */
  #prevReplaceCounter:
    | {route: AnyRouteStore | null; replaceCounter: number | undefined}
    | undefined;
  #disposers: Array<() => void> = [];
  #onBrowserLocation: (() => void) | null = null;
  #onLinkClick: ((event: MouseEvent) => void) | null = null;
  /** Grows on each navigation that replaces an entry. Its value is negative: see `navigate`. */
  #replaceSerial = 0;

  constructor() {
    this._location = parseCurrentLocation();

    makeAutoObservable(this);

    this.#disposers.push(
      reaction(
        () => this._location,
        (location: RouterLocation) => {
          this.#onLocation(location);
        }
      )
    );
  }

  /** The route of the open page. */
  get activeRoute(): AnyRouteStore | null {
    return this._activeRoute;
  }

  /** The location: the location of the browser, or the location that an action wrote. */
  get location(): RouterLocation {
    return this._location;
  }

  /**
   * Adds a route, and reads the current location for it.
   *
   * The router must get each route before `start()`. The route that accepts the location
   * becomes the active route; a route that comes after it does not read the location.
   */
  registerRoute(route: AnyRouteStore): void {
    this._routes.add(route);

    this.#disposers.push(
      reaction(
        () => route.data,
        action((data) => {
          if (!data) {
            if (this._activeRoute === route) {
              this._activeRoute = null;
            }
            return;
          }

          if (this._activeRoute && this._activeRoute !== route) {
            this._activeRoute.data = null;
          }

          if (this._activeRoute !== route) {
            this._activeRoute = route;
          }

          // Here `route` is the active route.
          const location = route.toUrl(data);
          if (!isLocationEqual(location, this._location)) {
            this._location = location;
            this.#activeRouteReplaceCounter = data.replaceCounter;
          }
        }),
        {fireImmediately: true}
      )
    );

    if (this._activeRoute !== null) {
      return;
    }
    const data = route.parseLocation(this._location);
    if (data) {
      runInAction(() => {
        route.data = data;
      });
    }
  }

  /**
   * Listens to the browser: the button Back and the changes of the hash set the location, and
   * a plain click on a link is a navigation of the application.
   *
   * The listener of the click is on `window`, after the handlers of the components. A handler
   * that calls `preventDefault()` keeps the click: the router does nothing then. A handler must
   * not call `stopPropagation()` on the click of a link: the event does not reach `window`, and
   * the browser loads the full page.
   */
  start(): void {
    if (this.#onBrowserLocation !== null) {
      return;
    }
    this.#onBrowserLocation = () => {
      runInAction(() => {
        this._location = parseCurrentLocation();
      });
    };
    window.addEventListener('popstate', this.#onBrowserLocation);
    window.addEventListener('hashchange', this.#onBrowserLocation);

    this.#onLinkClick = (event: MouseEvent) => {
      const location = locationOfLinkClick(event);
      if (location === null) {
        return;
      }
      // Read the mode before `preventDefault()`: the functions refuse a prevented event.
      const replace = isReplaceLink(event);
      event.preventDefault();
      this.navigate(location, {replace});
    };
    window.addEventListener('click', this.#onLinkClick);
  }

  /** Removes the listeners of the browser and the reactions of the routes. */
  dispose(): void {
    if (this.#onBrowserLocation !== null) {
      window.removeEventListener('popstate', this.#onBrowserLocation);
      window.removeEventListener('hashchange', this.#onBrowserLocation);
      this.#onBrowserLocation = null;
    }
    if (this.#onLinkClick !== null) {
      window.removeEventListener('click', this.#onLinkClick);
      this.#onLinkClick = null;
    }
    this.#disposers.forEach((dispose) => dispose());
    this.#disposers = [];
  }

  /**
   * Goes to a location: the router reads the routes for it, and it writes the location in the
   * history of the browser. It is the navigation of a plain click on a link, and the way to a
   * location that the route stores do not cover.
   *
   * @param location - The location.
   * @param options - `replace` is `true` when the write must replace the current entry (a link
   *   with `data-router="replace"`). The default adds an entry.
   */
  navigate(location: RouterLocation, options: {replace?: boolean} = {}): void {
    // The counters of the routes are positive. A negative counter comes from a link that
    // replaces: the next action of a route sees a change, thus it replaces again. With no
    // replace, the counter is unknown, as after a change of the location by the browser.
    this.#activeRouteReplaceCounter = options.replace ? -(++this.#replaceSerial) : undefined;
    this.#prevReplaceCounter = undefined;
    this._location = location;
  }

  /** The reaction to a change of the location. */
  #onLocation(location: RouterLocation): void {
    const fromBrowser = this.#isFromBrowser(location);

    const active = this._activeRoute;
    const data = active === null ? null : active.data;
    if (active === null || data === null || !isLocationEqual(active.toUrl(data), location)) {
      // The location does not come from the data of the active route: a route reads it.
      this.#applyLocation(location);
    }

    if (fromBrowser) {
      // The browser shows the URL: no entry to write.
      this.#activeRouteReplaceCounter = undefined;
      this.#prevReplaceCounter =
        this._activeRoute === null
          ? undefined
          : {route: this._activeRoute, replaceCounter: undefined};
      return;
    }

    const needReplace = this.#isNeedReplace();
    this.#prevReplaceCounter =
      this._activeRoute === null
        ? undefined
        : {route: this._activeRoute, replaceCounter: this.#activeRouteReplaceCounter};

    const url = serializeLocation(location);
    if (needReplace) {
      window.history.replaceState({}, '', url);
    } else {
      window.history.pushState({}, '', url);
    }
  }

  /**
   * `true` when the browser is the origin of the location: its URL is the location, or its
   * URL is another form of the location that the active route reads as the same page.
   */
  #isFromBrowser(location: RouterLocation): boolean {
    const browser = parseCurrentLocation();
    if (isLocationEqual(browser, location)) {
      return true;
    }
    const active = this._activeRoute;
    if (active === null) {
      return false;
    }
    const data = active.parseLocation(browser);
    return data !== null && isLocationEqual(active.toUrl(data), location);
  }

  /** Reads the routes for a location and gives the location to the route that accepts it. */
  #applyLocation(location: RouterLocation): void {
    // An action: the routes and their data are observables.
    runInAction(() => {
      const found = this.#findRouteForLocation(location);
      if (found === null) {
        if (this._activeRoute !== null) {
          this._activeRoute.data = null;
          this._activeRoute = null;
        }
        return;
      }

      if (this._activeRoute !== null && this._activeRoute !== found.route) {
        this._activeRoute.data = null;
      }
      this._activeRoute = found.route;
      found.route.data = found.data;
    });
  }

  /** The first route, in the order of the registration, that accepts the location. */
  #findRouteForLocation(
    location: RouterLocation
  ): {route: AnyRouteStore; data: RouteData} | null {
    for (const route of this._routes) {
      const data = route.parseLocation(location);
      if (data) {
        return {route, data};
      }
    }
    return null;
  }

  /**
   * `true` when the write of the URL must replace the current entry.
   *
   * The data of the active route has a `replaceCounter` that changed: the write before
   * had no counter, or another counter, or it was the write of another route.
   */
  #isNeedReplace(): boolean {
    if (typeof this.#activeRouteReplaceCounter !== 'number') {
      return false;
    }
    const previous = this.#prevReplaceCounter;
    if (!previous) {
      return true;
    }
    if (previous.route !== this._activeRoute) {
      return true;
    }
    return previous.replaceCounter !== this.#activeRouteReplaceCounter;
  }
}
