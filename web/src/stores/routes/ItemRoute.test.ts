import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {ItemRoute, itemHref} from './ItemRoute.js';
import {Router} from '../../lib/router/Router.js';
import type {RouterLocation} from '../../lib/router/types.js';
import {serializeLocation} from '../../lib/router/location.js';
import {setBrowserUrl} from '../testHelpers.js';

/** A location from the part of a URL after the origin. */
function locationOf(url: string): RouterLocation {
  const [pathAndSearch, hash = ''] = url.split('#');
  const [path, search = ''] = pathAndSearch!.split('?');
  return {path: path!, search: new URLSearchParams(search), hash: hash ? `#${hash}` : ''};
}

describe('ItemRoute', () => {
  let route: ItemRoute;
  let pushState: ReturnType<typeof vi.spyOn>;
  let replaceState: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    setBrowserUrl('/');
    pushState = vi.spyOn(window.history, 'pushState');
    replaceState = vi.spyOn(window.history, 'replaceState');
    route = new ItemRoute();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  describe('parseLocation and toUrl agree', () => {
    it.each([
    '/items/7',
    '/items/7?view=page&render=html',
    '/items/7?view=page&render=html&diagrams=rendered',
    '/items/7?diagrams=source',
    '/items/7/versions/3#block-abc',
    '/items/memory-index'
  ])('for %s', (url) => {
        const data = route.parseLocation(locationOf(url));

        expect(data).not.toBeNull();
        expect(serializeLocation(route.toUrl(data!))).toBe(url);
        expect(route.parseLocation(route.toUrl(data!))).toEqual(data);
      }
    );
  });

  describe('parseLocation', () => {
    it('reads the id, the version, the three toggles and the hash', () => {
      expect(
        route.parseLocation(locationOf('/items/7/versions/3?view=page&render=html&diagrams=rendered#block-abc'))
      ).toEqual({
        id: '7',
        version: 3,
        view: 'page',
        render: 'html',
        diagrams: 'rendered',
        hash: 'block-abc'
      });
    });

    it('gives an empty hash when the URL has no hash', () => {
      expect(route.parseLocation(locationOf('/items/7'))).toEqual({id: '7', hash: ''});
    });

    it('refuses the page of the history, the search, and each other path', () => {
      expect(route.parseLocation(locationOf('/items/7/history'))).toBeNull();
      expect(route.parseLocation(locationOf('/search'))).toBeNull();
      expect(route.parseLocation(locationOf('/'))).toBeNull();
      expect(route.parseLocation(locationOf('/items'))).toBeNull();
      expect(route.parseLocation(locationOf('/items/7/versions'))).toBeNull();
      expect(route.parseLocation(locationOf('/items/7/versions/3/other'))).toBeNull();
      expect(route.parseLocation(locationOf('/tasks/7'))).toBeNull();
    });

    it('refuses a version that is not a positive integer', () => {
      expect(route.parseLocation(locationOf('/items/7/versions/0'))).toBeNull();
      expect(route.parseLocation(locationOf('/items/7/versions/-1'))).toBeNull();
      expect(route.parseLocation(locationOf('/items/7/versions/1.5'))).toBeNull();
      expect(route.parseLocation(locationOf('/items/7/versions/abc'))).toBeNull();
    });

    it('ignores an unknown view, an unknown render, an unknown diagrams, and the other keys', () => {
      expect(route.parseLocation(locationOf('/items/7?view=bogus&render=xml&diagrams=nope&other=1'))).toEqual({
        id: '7',
        hash: ''
      });
    });

    it('accepts the methods without a binding of this', () => {
      const {parseLocation, toUrl} = route;

      expect(parseLocation(locationOf('/items/7'))).toEqual({id: '7', hash: ''});
      expect(serializeLocation(toUrl({id: '7'}))).toBe('/items/7');
    });
  });

  describe('toUrl', () => {
    it('writes the keys that have a value only', () => {
      expect(serializeLocation(route.toUrl({id: '7', view: 'page'}))).toBe('/items/7?view=page');
      expect(serializeLocation(route.toUrl({id: '7', render: 'html'}))).toBe('/items/7?render=html');
      expect(serializeLocation(route.toUrl({id: '7', diagrams: 'rendered'}))).toBe('/items/7?diagrams=rendered');
      expect(serializeLocation(route.toUrl({id: '7', view: 'page', render: 'html', diagrams: 'rendered'}))).toBe(
        '/items/7?view=page&render=html&diagrams=rendered'
      );
      expect(serializeLocation(route.toUrl({id: '7', hash: 'block-abc'}))).toBe('/items/7#block-abc');
      expect(serializeLocation(route.toUrl({id: '7', hash: ''}))).toBe('/items/7');
      expect(serializeLocation(route.toUrl({id: '7', version: 3, view: 'page'}))).toBe(
        '/items/7/versions/3?view=page'
      );
    });
  });

  describe('the actions', () => {
    it('open() writes the data of the item with no counter', () => {
      route.open('7');

      expect(route.data).toEqual({id: '7'});
    });

    it('open() takes a version and a hash', () => {
      route.open('7', {version: 3, hash: 'block-abc'});

      expect(route.data).toEqual({id: '7', version: 3, hash: 'block-abc'});
    });

    it('openVersion() keeps the toggles, drops the hash, and grows the counter', () => {
      route.open('7', {hash: 'block-abc'});
      route.setView('page');

      route.openVersion(3);

      expect(route.data).toEqual({id: '7', view: 'page', version: 3, replaceCounter: 2});
    });

    it('openVersion() with no page open needs the id', () => {
      route.openVersion(3);
      expect(route.data).toBeNull();

      route.openVersion(3, '7');
      expect(route.data).toEqual({id: '7', version: 3, replaceCounter: 1});
    });

    it('openCurrent() keeps the toggles and drops the version, the hash and the counter', () => {
      route.open('7', {version: 3, hash: 'block-abc'});
      route.setRender('html');

      route.openCurrent();

      expect(route.data).toEqual({id: '7', render: 'html'});
    });

    it('setView(), setRender(), setDiagrams() and setId() keep the other keys and grow the counter', () => {
      route.open('7', {version: 3});

      route.setView('page');
      expect(route.data).toEqual({id: '7', version: 3, view: 'page', replaceCounter: 1});

      route.setRender('html');
      expect(route.data).toEqual({id: '7', version: 3, view: 'page', render: 'html', replaceCounter: 2});

      route.setDiagrams('rendered');
      expect(route.data).toEqual({
        id: '7',
        version: 3,
        view: 'page',
        render: 'html',
        diagrams: 'rendered',
        replaceCounter: 3
      });

      route.setId('8');
      expect(route.data).toEqual({
        id: '8',
        version: 3,
        view: 'page',
        render: 'html',
        diagrams: 'rendered',
        replaceCounter: 4
      });
    });

    it('openVersion() and openCurrent() keep the toggle of the diagrams', () => {
      route.open('7', {hash: 'block-abc'});
      route.setDiagrams('rendered');

      route.openVersion(3);
      expect(route.data).toEqual({id: '7', diagrams: 'rendered', version: 3, replaceCounter: 2});

      route.openCurrent();
      expect(route.data).toEqual({id: '7', diagrams: 'rendered'});
    });

    it('the actions of a detail do nothing when no page is open', () => {
      route.setView('page');
      route.setRender('html');
      route.setDiagrams('rendered');
      route.setId('8');
      route.openCurrent();

      expect(route.data).toBeNull();
    });

    it('the counter grows over the whole life of the route', () => {
      route.open('7');
      route.setView('page');
      route.open('8');
      route.setView('page');

      expect(route.data).toEqual({id: '8', view: 'page', replaceCounter: 2});
    });
  });

  it('the counters make a router replace the URL for the details, and push for open', () => {
    setBrowserUrl('/');
    pushState.mockClear();
    replaceState.mockClear();
    const router = new Router();
    router.registerRoute(route);

    route.open('7', {version: 2});
    route.setView('page');
    route.openCurrent();

    expect(pushState).toHaveBeenCalledTimes(2);
    expect(urlOf(pushState.mock.calls[1]!)).toBe('/items/7?view=page');
    expect(replaceState).toHaveBeenCalledTimes(1);
    router.dispose();
  });

  it('openCurrent() does nothing when the page already shows the current version', () => {
    setBrowserUrl('/');
    pushState.mockClear();
    replaceState.mockClear();
    const router = new Router();
    router.registerRoute(route);

    route.open('7');
    route.setView('page');
    route.openCurrent();

    expect(pushState).toHaveBeenCalledTimes(1);
    expect(replaceState).toHaveBeenCalledTimes(1);
    router.dispose();
  });

  describe('itemHref', () => {
    it('gives the address of the page of an item, with the version and the block of the options', () => {
      expect(itemHref('7')).toBe('/items/7');
      expect(itemHref('7', {hash: 'block-abc'})).toBe('/items/7#block-abc');
      expect(itemHref('7', {version: 3})).toBe('/items/7/versions/3');
      expect(itemHref('7', {version: 3, hash: 'block-abc'})).toBe('/items/7/versions/3#block-abc');
      expect(itemHref('memory-index')).toBe('/items/memory-index');
    });

    it('gives an address that the route reads as the page of the item', () => {
      const data = route.parseLocation(
        locationOf(itemHref('7', {version: 3, hash: 'block-abc'}))
      );

      expect(data).toEqual({id: '7', version: 3, hash: 'block-abc'});
    });
  });
});

/** The URL that a call of `pushState` or `replaceState` wrote. */
function urlOf(call: unknown[]): string {
  return String(call[2]);
}
