import {describe, it, expect} from 'vitest';
import {mergeRelations} from './merge.js';
import {makeRow} from '../../stores/testHelpers.js';
import type {RelationView} from '../api/schemas.js';

/** A relation of the item 7 to or from the item `id`. */
function relation(id: number, direction: 'out' | 'in', type = 'see-also'): RelationView {
  return {type, direction, other: makeRow({id, title: `Item ${id}`}), dangling: false};
}

/** The other item and the direction of each row, for example `3:both`. */
function labels(relations: RelationView[]): string[] {
  return mergeRelations(relations).map((row) => `${row.other.id}:${row.direction}`);
}

describe('mergeRelations', () => {
  it('keeps one row for a relation that is in one direction', () => {
    expect(labels([relation(1, 'out'), relation(2, 'in'), relation(3, 'out')])).toEqual([
      '1:out',
      '2:in',
      '3:out'
    ]);
  });

  it('joins a relation that is in the two directions in one row with the direction both', () => {
    expect(labels([relation(1, 'out'), relation(2, 'out'), relation(1, 'in')])).toEqual([
      '1:both',
      '2:out'
    ]);
    expect(labels([relation(1, 'in'), relation(2, 'out'), relation(1, 'out')])).toEqual([
      '1:both',
      '2:out'
    ]);
  });

  it('keeps one row for two relations of the same direction', () => {
    expect(labels([relation(1, 'out'), relation(1, 'out')])).toEqual(['1:out']);
  });

  it('keeps two rows for two types, and joins each type in its row', () => {
    expect(
      labels([relation(1, 'out', 'see-also'), relation(1, 'in', 'has-plan'), relation(1, 'in', 'see-also')])
    ).toEqual(['1:both', '1:in']);
  });

  it('keeps the order of the first relation of each pair', () => {
    expect(
      labels([relation(3, 'out'), relation(1, 'in'), relation(2, 'out'), relation(3, 'in'), relation(1, 'out')])
    ).toEqual(['3:both', '1:both', '2:out']);
  });

  it('gives a row with the other item of the first relation, and changes no relation', () => {
    const first = relation(1, 'out');
    const second = relation(1, 'in');
    const rows = mergeRelations([first, second]);
    expect(rows[0]!.other).toBe(first.other);
    expect(rows[0]!.type).toBe('see-also');
    expect(rows[0]!.dangling).toBe(false);
    expect(rows).not.toContain(first);
    expect(first.direction).toBe('out');
    expect(second.direction).toBe('in');
  });

  it('joins a dangling relation in the two directions', () => {
    const dangling = (direction: 'out' | 'in'): RelationView => ({
      ...relation(9, direction),
      other: makeRow({id: 9, title: '', status: '', deleted: true}),
      dangling: true
    });
    const rows = mergeRelations([dangling('in'), dangling('out')]);
    expect(rows).toHaveLength(1);
    expect(rows[0]!.direction).toBe('both');
    expect(rows[0]!.dangling).toBe(true);
  });

  it('gives no row for no relation', () => {
    expect(mergeRelations([])).toEqual([]);
  });
});
