import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {Router} from './Router.js';
import {ItemRoute, NotFoundRoute} from '../../stores/routes/index.js';
import {HistoryRoute} from '../../stores/routes/HistoryRoute.js';
import {ItemsRoute} from '../../stores/routes/ItemsRoute.js';
import type {RouterLocation} from './types.js';
import {browserNavigatesTo, setBrowserUrl} from '../../stores/testHelpers.js';

/** The URL that a call of `pushState` or `replaceState` wrote. */
function urlOfCall(call: unknown[]): string {
  return String(call[2]);
}

/** Forgets the calls that the test itself made when it wrote the URL of the browser. */
function forgetWritesOfTest(
  pushState: ReturnType<typeof vi.spyOn>,
  replaceState: ReturnType<typeof vi.spyOn>
): void {
  pushState.mockClear();
  replaceState.mockClear();
}

describe('Router', () => {
  let router: Router;
  let itemsRoute: ItemsRoute;
  let itemRoute: ItemRoute;
  let notFoundRoute: NotFoundRoute;
  let pushState: ReturnType<typeof vi.spyOn>;
  let replaceState: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    setBrowserUrl('/');
    pushState = vi.spyOn(window.history, 'pushState');
    replaceState = vi.spyOn(window.history, 'replaceState');
    router = new Router();
    itemsRoute = new ItemsRoute();
    itemRoute = new ItemRoute();
    notFoundRoute = new NotFoundRoute();
    router.registerRoute(itemsRoute);
    router.registerRoute(itemRoute);
    router.registerRoute(notFoundRoute);
  });

  afterEach(() => {
    router.dispose();
    vi.restoreAllMocks();
  });

  it('reads the current location when a route is registered, and writes no history', () => {
    setBrowserUrl('/?kind=task');
    forgetWritesOfTest(pushState, replaceState);
    const other = new Router();

    other.registerRoute(new ItemsRoute());

    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).not.toHaveBeenCalled();
    expect(other.activeRoute).toBeInstanceOf(ItemsRoute);
    other.dispose();
  });

  it('does not write the history when the URL of the browser has a slash at its end', () => {
    setBrowserUrl('/items/7/');
    forgetWritesOfTest(pushState, replaceState);
    const other = new Router();

    other.registerRoute(new ItemRoute());

    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).not.toHaveBeenCalled();
    expect(window.location.pathname).toBe('/items/7/');
    other.dispose();
  });

  it('gives the location to the first route that accepts it, in the order of the registration', () => {
    setBrowserUrl('/items/7/history');
    const other = new Router();
    const item = new ItemRoute();
    const history = new HistoryRoute();
    const notFound = new NotFoundRoute();

    other.registerRoute(item);
    other.registerRoute(history);
    other.registerRoute(notFound);

    // The route of the item refuses `/items/7/history`: the route of the history gets it.
    expect(other.activeRoute).toBe(history);
    expect(item.data).toBeNull();
    expect(notFound.data).toBeNull();
    expect(history.data).toEqual({id: '7'});
    other.dispose();
  });

  it('a write of route.data gives pushState with the URL of toUrl', () => {
    itemRoute.open('7');

    expect(pushState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(pushState.mock.calls[0]!)).toBe('/items/7');
    expect(window.location.pathname).toBe('/items/7');
    expect(replaceState).not.toHaveBeenCalled();
  });

  it('the route whose data is written becomes the active route, and the other route loses its data', () => {
    expect(router.activeRoute).toBe(itemsRoute);
    expect(itemsRoute.data).toEqual({});

    itemRoute.open('7');

    expect(router.activeRoute).toBe(itemRoute);
    expect(itemsRoute.data).toBeNull();
    expect(itemRoute.data).toEqual({id: '7'});
  });

  it('a replaceCounter that changed gives replaceState', () => {
    itemRoute.open('7');
    itemRoute.setView('page');

    expect(pushState).toHaveBeenCalledTimes(1);
    expect(replaceState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/7?view=page');
    expect(window.location.search).toBe('?view=page');
  });

  it('each new value of the replaceCounter gives replaceState again', () => {
    itemRoute.open('7');
    itemRoute.setView('page');
    itemRoute.setRender('html');

    expect(pushState).toHaveBeenCalledTimes(1);
    expect(replaceState).toHaveBeenCalledTimes(2);
    expect(urlOfCall(replaceState.mock.calls[1]!)).toBe('/items/7?view=page&render=html');
  });

  it('a write with no replaceCounter after a replace gives pushState again', () => {
    itemRoute.open('7');
    itemRoute.setView('page');
    itemRoute.open('8');

    expect(pushState).toHaveBeenCalledTimes(2);
    expect(urlOfCall(pushState.mock.calls[1]!)).toBe('/items/8');
  });

  it('a write that gives the location of the browser writes no history', () => {
    setBrowserUrl('/items/7?view=blocks');
    forgetWritesOfTest(pushState, replaceState);
    const other = new Router();
    const route = new ItemRoute();
    other.registerRoute(route);

    route.setView('blocks');

    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).not.toHaveBeenCalled();
    other.dispose();
  });

  it('a change of the location sets the data of the route that accepts it, and null on the route that was active', () => {
    router.start();

    browserNavigatesTo('/items/7?view=page');
    forgetWritesOfTest(pushState, replaceState);

    expect(router.activeRoute).toBe(itemRoute);
    expect(itemRoute.data).toEqual({id: '7', view: 'page', hash: ''});
    expect(itemsRoute.data).toBeNull();
    // The browser shows the URL already: the router writes no entry.
    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).not.toHaveBeenCalled();
  });

  it('the button Back to the page that was open before sets its data again', () => {
    router.start();
    itemRoute.open('7');
    expect(itemsRoute.data).toBeNull();

    browserNavigatesTo('/');

    expect(router.activeRoute).toBe(itemsRoute);
    expect(itemsRoute.data).toEqual({});
    expect(itemRoute.data).toBeNull();
    expect(pushState).toHaveBeenCalledTimes(1);
  });

  it('a location with a value that the route ignores does not make the router write the URL', () => {
    router.start();

    browserNavigatesTo('/items/7?view=bogus');
    forgetWritesOfTest(pushState, replaceState);

    expect(itemRoute.data).toEqual({id: '7', hash: ''});
    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).not.toHaveBeenCalled();
    expect(window.location.search).toBe('?view=bogus');
  });

  it('after the browser changed the location, an action of the route replaces the URL', () => {
    router.start();
    itemRoute.open('7');
    itemRoute.setView('page');
    browserNavigatesTo('/items/7');
    forgetWritesOfTest(pushState, replaceState);

    itemRoute.openVersion(3);

    expect(pushState).not.toHaveBeenCalled();
    expect(replaceState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/7/versions/3');
  });

  it('navigate() reads the routes for the location and adds an entry', () => {
    const location: RouterLocation = {
      path: '/nope',
      search: new URLSearchParams('kind=task'),
      hash: '#x'
    };

    router.navigate(location);

    expect(router.activeRoute).toBe(notFoundRoute);
    expect(notFoundRoute.data).toEqual({path: '/nope', search: 'kind=task', hash: '#x'});
    expect(itemsRoute.data).toBeNull();
    expect(pushState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(pushState.mock.calls[0]!)).toBe('/nope?kind=task#x');
  });

  it('navigate() with replace replaces the entry, and the next write adds an entry', () => {
    itemRoute.open('7');
    forgetWritesOfTest(pushState, replaceState);

    router.navigate({path: '/items/8', search: new URLSearchParams(), hash: ''}, {replace: true});
    expect(replaceState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/8');
    expect(pushState).not.toHaveBeenCalled();
    expect(itemRoute.data).toEqual({id: '8', hash: ''});

    router.navigate({path: '/items/9', search: new URLSearchParams(), hash: ''});
    expect(pushState).toHaveBeenCalledTimes(1);
    expect(urlOfCall(pushState.mock.calls[0]!)).toBe('/items/9');
  });

  it('a location that no route accepts clears the active route', () => {
    const other = new Router();
    const route = new ItemsRoute();
    other.registerRoute(route);
    expect(other.activeRoute).toBe(route);

    other.navigate({path: '/nope', search: new URLSearchParams(), hash: ''});

    expect(other.activeRoute).toBeNull();
    expect(route.data).toBeNull();
    other.dispose();
  });

  it('dispose() removes the listeners of the browser and the reactions', () => {
    router.start();
    router.dispose();

    browserNavigatesTo('/items/7');

    expect(router.activeRoute).toBe(itemsRoute);
    expect(itemsRoute.data).toEqual({});
  });

  it('hashchange sets the location too', () => {
    router.start();
    itemRoute.open('7');

    setBrowserUrl('/items/7#block-abc');
    window.dispatchEvent(new HashChangeEvent('hashchange'));

    expect(itemRoute.data).toEqual({id: '7', hash: 'block-abc'});
  });

  describe('the click on a link', () => {
    /** A link in the page. `attrs` replace the attributes of the test. */
    function link(attrs: Record<string, string> = {}): HTMLAnchorElement {
      const element = document.createElement('a');
      element.setAttribute('href', '/items/7');
      for (const [name, value] of Object.entries(attrs)) {
        element.setAttribute(name, value);
      }
      element.textContent = 'The item';
      document.body.append(element);
      return element;
    }

    /** Clicks on the element. The event bubbles and can be prevented. */
    function click(target: Element, init: MouseEventInit = {}): MouseEvent {
      const event = new MouseEvent('click', {bubbles: true, cancelable: true, button: 0, ...init});
      target.dispatchEvent(event);
      return event;
    }

    beforeEach(() => {
      router.start();
    });

    afterEach(() => {
      document.body.innerHTML = '';
    });

    it('a plain click prevents the default, adds an entry and makes the route of the link active', () => {
      const event = click(link());

      expect(event.defaultPrevented).toBe(true);
      expect(pushState).toHaveBeenCalledTimes(1);
      expect(urlOfCall(pushState.mock.calls[0]!)).toBe('/items/7');
      expect(window.location.pathname).toBe('/items/7');
      expect(router.activeRoute).toBe(itemRoute);
      expect(itemRoute.data).toEqual({id: '7', hash: ''});
      expect(replaceState).not.toHaveBeenCalled();
    });

    it('a plain click on a link with data-router="replace" replaces the entry', () => {
      const event = click(link({href: '/items/7/versions/3', 'data-router': 'replace'}));

      expect(event.defaultPrevented).toBe(true);
      expect(replaceState).toHaveBeenCalledTimes(1);
      expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/7/versions/3');
      expect(pushState).not.toHaveBeenCalled();
      expect(itemRoute.data).toEqual({id: '7', version: 3, hash: ''});
    });

    it('after a link that replaces, an action of the route replaces again', () => {
      click(link({'data-router': 'replace'}));
      forgetWritesOfTest(pushState, replaceState);

      itemRoute.setView('page');

      expect(replaceState).toHaveBeenCalledTimes(1);
      expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/7?view=page');
      expect(pushState).not.toHaveBeenCalled();
    });

    it('after a plain link, an action of the route replaces the URL, as after the button Back', () => {
      click(link());
      forgetWritesOfTest(pushState, replaceState);

      itemRoute.setView('page');

      expect(replaceState).toHaveBeenCalledTimes(1);
      expect(urlOfCall(replaceState.mock.calls[0]!)).toBe('/items/7?view=page');
    });

    it.each([
      {metaKey: true},
      {ctrlKey: true},
      {shiftKey: true},
      {altKey: true},
      {button: 1},
      {button: 2}
    ])('the browser keeps the click %j: no entry, and the event is not prevented', (init) => {
      const event = click(link(), init);

      expect(event.defaultPrevented).toBe(false);
      expect(pushState).not.toHaveBeenCalled();
      expect(replaceState).not.toHaveBeenCalled();
      expect(router.activeRoute).toBe(itemsRoute);
    });

    it('the browser keeps the click on a link of another origin', () => {
      const event = click(link({href: 'https://example.com/'}));

      expect(event.defaultPrevented).toBe(false);
      expect(pushState).not.toHaveBeenCalled();
    });

    it('after dispose(), the router does not intercept the click', () => {
      router.dispose();

      const event = click(link());

      expect(event.defaultPrevented).toBe(false);
      expect(pushState).not.toHaveBeenCalled();
    });
  });
});
