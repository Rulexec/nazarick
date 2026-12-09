/**
 * The group of a status, for the badge of a status and for the filter of the relations.
 *
 * `describe` gives the statuses of each kind in order, and the terminal statuses. A
 * terminal status ends the work of an item. The group of a status comes from that answer
 * and from the name of the status:
 *
 * - `todo`: a status that is not terminal and that is the first status of its kind.
 * - `doing`: a status that is not terminal and that is not the first status of its kind.
 * - `done`: a terminal status whose name is in `DONE_STATUSES`.
 * - `stopped`: a terminal status whose name is in `STOPPED_STATUSES`.
 * - `other`: each other status: a terminal status with another name, or a status or a kind
 *   that `describe` does not know.
 *
 * The functions read no store. The components and the stores call them with the answer of
 * `describe`.
 */

import type {DescribeOutput, Kind} from '../api/schemas.js';

/** The five groups of the statuses. */
export type StatusGroup = 'todo' | 'doing' | 'done' | 'stopped' | 'other';

/** The names of the terminal statuses of the group `done`. The comparison is without case. */
export const DONE_STATUSES: readonly string[] = ['Completed', 'Merged', 'Implemented'];

/** The names of the terminal statuses of the group `stopped`. The comparison is without case. */
export const STOPPED_STATUSES: readonly string[] = ['Cancelled', 'Archived', 'Rejected'];

/** `true` when the two names of statuses are equal, without case. */
function sameStatus(left: string, right: string): boolean {
  return left.toLowerCase() === right.toLowerCase();
}

/** The description of a kind in the answer of `describe`, or `null` for an unknown kind. */
function kindOf(kind: Kind, describe: DescribeOutput | null) {
  return describe?.kinds.find((candidate) => candidate.name === kind) ?? null;
}

/**
 * `true` when `describe` knows the status of the kind: the status is in the list of the
 * statuses of the kind.
 */
export function isKnownStatus(status: string, kind: Kind, describe: DescribeOutput | null): boolean {
  return kindOf(kind, describe)?.statuses.some((name) => sameStatus(name, status)) ?? false;
}

/**
 * `true` when the status is terminal for its kind. A status or a kind that `describe` does
 * not know is not terminal.
 */
export function isTerminalStatus(
  status: string,
  kind: Kind,
  describe: DescribeOutput | null
): boolean {
  return kindOf(kind, describe)?.terminal.some((name) => sameStatus(name, status)) ?? false;
}

/**
 * The position of the status in the list of the statuses of its kind, from 0. An unknown
 * status is after each known status: the answer is the largest safe integer.
 */
export function statusIndex(status: string, kind: Kind, describe: DescribeOutput | null): number {
  const statuses = kindOf(kind, describe)?.statuses;
  if (statuses === undefined) {
    return Number.MAX_SAFE_INTEGER;
  }
  const index = statuses.findIndex((name) => sameStatus(name, status));
  return index === -1 ? Number.MAX_SAFE_INTEGER : index;
}

/**
 * The position of the kind in the answer of `describe`, from 0. An unknown kind is after
 * each known kind: the answer is the largest safe integer.
 */
export function kindIndex(kind: Kind, describe: DescribeOutput | null): number {
  const index = describe?.kinds.findIndex((candidate) => candidate.name === kind) ?? -1;
  return index === -1 ? Number.MAX_SAFE_INTEGER : index;
}

/**
 * The group of a status of a kind.
 *
 * @param status - The name of the status.
 * @param kind - The kind of the item.
 * @param describe - The answer of `describe`, or `null` before its load.
 * @returns The group of the status.
 */
export function statusGroupOf(status: string, kind: Kind, describe: DescribeOutput | null): StatusGroup {
  const description = kindOf(kind, describe);
  if (description === null || !isKnownStatus(status, kind, describe)) {
    return 'other';
  }
  if (description.terminal.some((name) => sameStatus(name, status))) {
    if (DONE_STATUSES.some((name) => sameStatus(name, status))) {
      return 'done';
    }
    return STOPPED_STATUSES.some((name) => sameStatus(name, status)) ? 'stopped' : 'other';
  }
  return sameStatus(description.statuses[0] ?? '', status) ? 'todo' : 'doing';
}
