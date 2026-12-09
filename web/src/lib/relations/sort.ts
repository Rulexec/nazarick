/**
 * The sort of the rows of the relations of an item.
 *
 * The human sorts the table by a click on the head of a column. When the first key is not
 * `updated`, the rows that have the same value for the first key are in the order of the
 * time of their last change, from the newest to the oldest. Thus a sort by status shows
 * the newest item first in each status.
 *
 * The functions change no array: `sortRows` gives a new array.
 */

import type {DescribeOutput} from '../api/schemas.js';
import {kindIndex, statusIndex} from '../status/statusGroup.js';
import type {RelationDirection, RelationRow} from './merge.js';

/** The keys of the sort of the table of the relations: one for each column. */
export type RelationSortKey = 'title' | 'status' | 'kind' | 'direction' | 'type' | 'updated';

/** The direction of the sort of the table of the relations. */
export type RelationSortDirection = 'asc' | 'desc';

/** The sort of the table of the relations: the key and the direction. */
export interface RelationSort {
  key: RelationSortKey;
  direction: RelationSortDirection;
}

/** The sort by default: by title, in ascending order. */
export const DEFAULT_RELATION_SORT: RelationSort = {key: 'title', direction: 'asc'};

/**
 * Compares two texts, without case. The characters `0` to `9` and `A` to `Z` come before
 * each other character, by their code. A text that is the start of the other comes first.
 *
 * @returns A negative number when `left` comes first, a positive number when `right` comes
 *   first, and `0` when the two texts are equal for the sort.
 */
export function compareText(left: string, right: string): number {
  const a = left.toLowerCase();
  const b = right.toLowerCase();
  const length = Math.min(a.length, b.length);
  for (let i = 0; i < length; i++) {
    const x = a.charCodeAt(i);
    const y = b.charCodeAt(i);
    if (x === y) {
      continue;
    }
    const difference = rank(x) - rank(y);
    return difference !== 0 ? difference : x - y;
  }
  return a.length - b.length;
}

/** `0` for a letter or a digit, `1` for each other character. */
function rank(code: number): number {
  const isDigit = code >= 48 && code <= 57;
  const isLetter = code >= 97 && code <= 122;
  return isDigit || isLetter ? 0 : 1;
}

/** The time of an RFC 3339 text in milliseconds. A text that is not a date is the oldest time. */
function timeOf(iso: string): number {
  const time = Date.parse(iso);
  return Number.isNaN(time) ? Number.NEGATIVE_INFINITY : time;
}

/**
 * Compares two times for the order from the newest to the oldest.
 *
 * @returns A negative number when `left` is newer, a positive number when `right` is newer,
 *   and `0` when the two times are equal.
 */
export function compareNewestFirst(left: string, right: string): number {
  const a = timeOf(left);
  const b = timeOf(right);
  return a === b ? 0 : b > a ? 1 : -1;
}

/**
 * Compares two rows for the key of the sort, in ascending order.
 *
 * - `title` and `type`: the text, without case.
 * - `status`: the position of the status in the order of its kind. An unknown status is last.
 * - `kind`: the position of the kind in `describe`. An unknown kind is last.
 * - `direction`: `out` before `both` before `in`.
 * - `updated`: the oldest time first.
 */
export function compareByKey(
  left: RelationRow,
  right: RelationRow,
  key: RelationSortKey,
  describe: DescribeOutput | null
): number {
  switch (key) {
    case 'title':
      return compareText(left.other.title, right.other.title);
    case 'type':
      return compareText(left.type, right.type);
    case 'status':
      return (
        statusIndex(left.other.status, left.other.kind, describe) -
        statusIndex(right.other.status, right.other.kind, describe)
      );
    case 'kind':
      return kindIndex(left.other.kind, describe) - kindIndex(right.other.kind, describe);
    case 'direction':
      return directionRank(left.direction) - directionRank(right.direction);
    case 'updated':
      return compareNewestFirst(right.other.updated_at, left.other.updated_at);
  }
}

/** The position of a direction for the sort: `out`, then `both`, then `in`. */
function directionRank(direction: RelationDirection): number {
  return direction === 'out' ? 0 : direction === 'both' ? 1 : 2;
}

/**
 * Compares two rows for the sort of the table. The first key follows the direction of the
 * sort. When the first key is not `updated`, the second key is the time of the last change,
 * from the newest to the oldest, in the two directions.
 */
export function compareRows(
  left: RelationRow,
  right: RelationRow,
  sort: RelationSort,
  describe: DescribeOutput | null
): number {
  const first = compareByKey(left, right, sort.key, describe);
  if (first !== 0) {
    return sort.direction === 'asc' ? first : -first;
  }
  if (sort.key === 'updated') {
    return 0;
  }
  return compareNewestFirst(left.other.updated_at, right.other.updated_at);
}

/**
 * The rows in the order of the sort. The sort is stable: two rows that are equal for the
 * sort keep the order of the answer of the API.
 */
export function sortRows(
  rows: readonly RelationRow[],
  sort: RelationSort,
  describe: DescribeOutput | null
): RelationRow[] {
  return [...rows].sort((left, right) => compareRows(left, right, sort, describe));
}

/**
 * The sort after a click on the head of the column `key`.
 *
 * A second click on the same column reverses the order. A click on a new column starts in
 * ascending order, except `updated`: its first order is from the newest to the oldest.
 */
export function sortAfterClick(current: RelationSort, key: RelationSortKey): RelationSort {
  if (current.key === key) {
    return {key, direction: current.direction === 'asc' ? 'desc' : 'asc'};
  }
  return {key, direction: key === 'updated' ? 'desc' : 'asc'};
}

/** The keys of the sort, in the order of the columns of the table. */
export const RELATION_SORT_KEYS: readonly RelationSortKey[] = [
  'title',
  'status',
  'kind',
  'direction',
  'type',
  'updated'
];

/** `true` when the text is a key of the sort. */
export function isRelationSortKey(value: string): value is RelationSortKey {
  return (RELATION_SORT_KEYS as readonly string[]).includes(value);
}
