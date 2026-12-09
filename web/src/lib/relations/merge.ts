/**
 * The rows of the table of the relations of an item.
 *
 * A relation can be in the two directions: the item points to the other item, and the other
 * item points to the item, with the same type. The table shows that relation as one row,
 * with the direction `both`. The two relations are one for the filter and for the sort.
 */

import type {RelationView} from '../api/schemas.js';

/**
 * The direction of a row of the table: `out`, `in`, or `both` when the relation is in the two
 * directions.
 */
export type RelationDirection = RelationView['direction'] | 'both';

/** One row of the table of the relations. */
export type RelationRow = Omit<RelationView, 'direction'> & {direction: RelationDirection};

/**
 * Joins the relations of the item in one row for each type and each other item.
 *
 * The rows keep the order of the first relation of each pair. A relation that is in one
 * direction only is one row with its direction.
 *
 * @param relations - The relations of the item, in the order of the answer of the API.
 * @returns The rows of the table.
 */
export function mergeRelations(relations: readonly RelationView[]): RelationRow[] {
  const rows: RelationRow[] = [];
  const position = new Map<string, number>();
  for (const relation of relations) {
    const key = `${relation.type}\u0000${relation.other.id}`;
    const at = position.get(key);
    if (at === undefined) {
      position.set(key, rows.length);
      rows.push({...relation});
    } else if (rows[at]!.direction !== relation.direction) {
      rows[at]!.direction = 'both';
    }
  }
  return rows;
}
