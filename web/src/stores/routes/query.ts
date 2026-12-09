/**
 * The helpers that the route stores use to read and to write the query string.
 *
 * A list in the query string is one key with its values joined by commas (`kinds=task,plan`).
 */

import {matchPath} from '../../lib/router/location.js';
import type {RouterLocation} from '../../lib/router/types.js';

/** `true` when the path is the page of the pattern. */
export function isPath(pattern: string, path: string): boolean {
  return matchPath(pattern, path) !== null;
}

/** Puts a key in the parameters when its value is not empty. */
export function setText(search: URLSearchParams, key: string, value: string | undefined): void {
  if (value !== undefined && value !== '') {
    search.set(key, value);
  }
}

/** Reads a key as a text. An empty value is absent. */
export function readText(search: URLSearchParams, key: string): string | undefined {
  const value = search.get(key);
  return value === null || value === '' ? undefined : value;
}

/** Reads a key as a list of names. An empty list is absent. */
export function readList(search: URLSearchParams, key: string): string[] | undefined {
  const value = search.get(key);
  if (value === null) {
    return undefined;
  }
  const list = value
    .split(',')
    .map((name) => name.trim())
    .filter((name) => name !== '');
  return list.length === 0 ? undefined : list;
}

/** Reads a key as a positive integer (`1`, `2`, ...). Another value is absent. */
export function readPositiveInteger(search: URLSearchParams, key: string): number | undefined {
  const value = readText(search, key);
  if (value === undefined) {
    return undefined;
  }
  return isPositiveIntegerText(value) ? Number(value) : undefined;
}

/** `true` when the text is the digits of a positive integer. */
export function isPositiveIntegerText(text: string): boolean {
  return /^[1-9][0-9]*$/.test(text);
}

/** The location of a path with a query string. */
export function locationOf(path: string, search: URLSearchParams, hash = ''): RouterLocation {
  return {path, search, hash};
}
