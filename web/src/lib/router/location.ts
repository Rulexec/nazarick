/**
 * The functions that read, write and compare the locations of the browser.
 *
 * They are the port of `util.ts` of the router of `an5wer`, with one rule more: a path with
 * a slash at its end is the same path as the path without it (`/items/7/` is `/items/7`).
 * Thus the URL that a human types or that a link of another page gives does not make the
 * router write a second entry in the history of the browser for the same page.
 */

import type {RouterLocation} from './types.js';

/**
 * Reads the location of the browser.
 *
 * @returns The path, the query string as parameters, and the hash with `#`.
 */
export function parseCurrentLocation(): RouterLocation {
  const {pathname: path, hash, search: rawSearch} = window.location;
  return {
    path,
    hash,
    search: new URLSearchParams(rawSearch)
  };
}

/**
 * Writes a location as the part of a URL after the origin.
 *
 * @param location - The location.
 * @returns The text for `pushState` and `replaceState`, for example `/items/7?view=page#b`.
 */
export function serializeLocation(location: RouterLocation): string {
  const search = location.search.toString();
  return `${normalizePath(location.path)}${search ? '?' : ''}${search}${normalizeHash(location.hash)}`;
}

/**
 * `true` when the two locations are the same page: the same path, the same hash, and for
 * each key of the query the same list of values.
 *
 * @param a - A location.
 * @param b - A location.
 * @returns `true` when the two locations are equal.
 */
export function isLocationEqual(a: RouterLocation, b: RouterLocation): boolean {
  if (
    normalizePath(a.path) !== normalizePath(b.path) ||
    normalizeHash(a.hash) !== normalizeHash(b.hash) ||
    a.search.size !== b.search.size
  ) {
    return false;
  }
  for (const key of a.search.keys()) {
    if (!isEqualLists(a.search.getAll(key), b.search.getAll(key))) {
      return false;
    }
  }
  return true;
}

/**
 * Makes the path of a pattern with its parameters.
 *
 * @param pattern - The pattern, with `:name` for a segment.
 * @param params - The value of each parameter of the pattern.
 * @returns The path. Each value goes in the path as one segment.
 * @throws An error when a parameter of the pattern has no value.
 */
export function buildPath(pattern: string, params: Record<string, string>): string {
  return normalizePath(pattern)
    .split('/')
    .map((segment) => {
      if (!segment.startsWith(':')) {
        return segment;
      }
      const name = segment.slice(1);
      const value = params[name];
      if (value === undefined || value === '') {
        throw new Error(`buildPath: the parameter "${name}" of "${pattern}" has no value.`);
      }
      return encodeURIComponent(value);
    })
    .join('/');
}

/**
 * Reads the parameters of a pattern in a path.
 *
 * A segment `:name` of the pattern takes one segment of the path. The pattern and the path
 * are normalized: a slash at the end is ignored, and an empty path is `/`.
 *
 * @param pattern - The pattern, with `:name` for a segment.
 * @param path - The path.
 * @returns The value of each parameter, or `null` when the path does not match the pattern.
 */
export function matchPath(pattern: string, path: string): Record<string, string> | null {
  const patternSegments = normalizePath(pattern).split('/');
  const pathSegments = normalizePath(path).split('/');
  if (patternSegments.length !== pathSegments.length) {
    return null;
  }
  const params: Record<string, string> = {};
  for (let i = 0; i < patternSegments.length; i++) {
    const expected = patternSegments[i]!;
    const actual = pathSegments[i]!;
    if (expected.startsWith(':')) {
      if (actual === '') {
        return null;
      }
      params[expected.slice(1)] = decodeSegment(actual);
    } else if (expected !== actual) {
      return null;
    }
  }
  return params;
}

/** The path without the slash at its end. An empty path is `/`. */
export function normalizePath(path: string): string {
  if (path === '' || path === '/') {
    return '/';
  }
  return path.endsWith('/') ? path.slice(0, -1) : path;
}

/** The hash without the `#` when the hash is `#` only. */
function normalizeHash(hash: string): string {
  return hash === '#' ? '' : hash;
}

/** `true` when the two lists have the same values in the same order. */
function isEqualLists(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((value, index) => value === b[index]);
}

/** Reads one segment of a path. A segment that is not UTF-8 stays as it is. */
function decodeSegment(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}
