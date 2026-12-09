import {describe, it, expect, beforeEach} from 'vitest';
import {
  buildPath,
  isLocationEqual,
  matchPath,
  parseCurrentLocation,
  serializeLocation
} from './location.js';
import type {RouterLocation} from './types.js';

/** A location from the part of a URL after the origin. */
function locationOf(url: string): RouterLocation {
  const [pathAndSearch, hash = ''] = url.split('#');
  const [path, search = ''] = pathAndSearch!.split('?');
  return {path: path!, search: new URLSearchParams(search), hash: hash ? `#${hash}` : ''};
}

beforeEach(() => {
  window.history.replaceState({}, '', '/');
});

describe('parseCurrentLocation', () => {
  it('reads the path, the parameters and the hash of the browser', () => {
    window.history.replaceState({}, '', '/items/7?view=page&render=html#block-abc');

    const location = parseCurrentLocation();

    expect(location.path).toBe('/items/7');
    expect(location.search.toString()).toBe('view=page&render=html');
    expect(location.hash).toBe('#block-abc');
  });

  it('gives the root path and no hash for the root of the origin', () => {
    window.history.replaceState({}, '', '/');

    const location = parseCurrentLocation();

    expect(location.path).toBe('/');
    expect(location.search.size).toBe(0);
    expect(location.hash).toBe('');
  });
});

describe('serializeLocation', () => {
  it('writes the path, the query string and the hash', () => {
    expect(serializeLocation(locationOf('/items/7?view=page#block-abc'))).toBe(
      '/items/7?view=page#block-abc'
    );
  });

  it('writes no question mark and no hash when they are empty', () => {
    expect(serializeLocation(locationOf('/items/7'))).toBe('/items/7');
    expect(serializeLocation(locationOf('/?kind=task'))).toBe('/?kind=task');
  });

  it('writes the root path for an empty path, and no hash for a hash with the sharp only', () => {
    expect(serializeLocation({path: '', search: new URLSearchParams(), hash: ''})).toBe('/');
    expect(serializeLocation({path: '/items/7', search: new URLSearchParams(), hash: '#'})).toBe(
      '/items/7'
    );
  });
});

describe('isLocationEqual', () => {
  it('is true for the same path, the same parameters and the same hash', () => {
    expect(isLocationEqual(locationOf('/items/7?view=page#b'), locationOf('/items/7?view=page#b'))).toBe(
      true
    );
  });

  it('is false for another path, another hash, or another value of a key', () => {
    expect(isLocationEqual(locationOf('/items/7'), locationOf('/items/8'))).toBe(false);
    expect(isLocationEqual(locationOf('/items/7#a'), locationOf('/items/7#b'))).toBe(false);
    expect(isLocationEqual(locationOf('/items/7?view=page'), locationOf('/items/7?view=blocks'))).toBe(
      false
    );
  });

  it('compares the list of values of each key, in the order of the values', () => {
    const a = new URLSearchParams();
    a.append('k', '1');
    a.append('k', '2');
    const b = new URLSearchParams();
    b.append('k', '2');
    b.append('k', '1');
    expect(isLocationEqual({path: '/', search: a, hash: ''}, {path: '/', search: b, hash: ''})).toBe(
      false
    );
    b.delete('k');
    b.append('k', '1');
    b.append('k', '2');
    expect(isLocationEqual({path: '/', search: a, hash: ''}, {path: '/', search: b, hash: ''})).toBe(
      true
    );
  });

  it('is false when a key is in one location only, even with an empty value', () => {
    const a = new URLSearchParams();
    a.set('k', '');
    expect(isLocationEqual({path: '/', search: a, hash: ''}, {path: '/', search: new URLSearchParams(), hash: ''})).toBe(
      false
    );
  });

  it('ignores a slash at the end of the path, and an empty path is the root path', () => {
    expect(isLocationEqual(locationOf('/items/7/'), locationOf('/items/7'))).toBe(true);
    expect(isLocationEqual(locationOf(''), locationOf('/'))).toBe(true);
    expect(isLocationEqual(locationOf('/'), locationOf('/items/7/'))).toBe(false);
  });
});

describe('matchPath', () => {
  it('gives the parameters of the segments that start with a colon', () => {
    expect(matchPath('/items/:id', '/items/7')).toEqual({id: '7'});
    expect(matchPath('/items/:id/versions/:version', '/items/7/versions/3')).toEqual({
      id: '7',
      version: '3'
    });
  });

  it('gives an empty object for a pattern with no parameter', () => {
    expect(matchPath('/search', '/search')).toEqual({});
    expect(matchPath('/', '/')).toEqual({});
  });

  it('gives null when the number of segments differs, or when a literal segment differs', () => {
    expect(matchPath('/items/:id', '/items/7/history')).toBeNull();
    expect(matchPath('/items/:id', '/search')).toBeNull();
    expect(matchPath('/items/:id', '/tasks/7')).toBeNull();
    expect(matchPath('/search', '/')).toBeNull();
    expect(matchPath('/', '/items')).toBeNull();
  });

  it('ignores a slash at the end of the pattern and of the path, and reads an empty path as /', () => {
    expect(matchPath('/items/:id/', '/items/7/')).toEqual({id: '7'});
    expect(matchPath('/items/:id', '/items/7/')).toEqual({id: '7'});
    expect(matchPath('/', '')).toEqual({});
  });

  it('gives null when a parameter has no segment', () => {
    expect(matchPath('/items/:id', '/items/')).toBeNull();
    expect(matchPath('/items/:id', '/items')).toBeNull();
  });

  it('reads a slug and a value with a character that the URL escapes', () => {
    expect(matchPath('/items/:id', '/items/memory-index')).toEqual({id: 'memory-index'});
    expect(matchPath('/items/:id', '/items/a%20b')).toEqual({id: 'a b'});
  });
});

describe('buildPath', () => {
  it('puts each value in the segment of its parameter', () => {
    expect(buildPath('/items/:id', {id: '7'})).toBe('/items/7');
    expect(buildPath('/items/:id/versions/:version', {id: '7', version: '3'})).toBe(
      '/items/7/versions/3'
    );
  });

  it('escapes a value that has a character of a URL', () => {
    expect(buildPath('/items/:id', {id: 'a b'})).toBe('/items/a%20b');
    expect(buildPath('/items/:id', {id: 'a/b'})).toBe('/items/a%2Fb');
  });

  it('gives the pattern alone when it has no parameter', () => {
    expect(buildPath('/search', {})).toBe('/search');
    expect(buildPath('/', {})).toBe('/');
  });

  it('throws when a parameter has no value', () => {
    expect(() => buildPath('/items/:id', {})).toThrow(/id/);
    expect(() => buildPath('/items/:id', {id: ''})).toThrow(/id/);
  });
});
