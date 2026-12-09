import {describe, it, expect} from 'vitest';
import {
  DEFAULT_RELATION_SORT,
  compareByKey,
  compareNewestFirst,
  compareRows,
  compareText,
  isRelationSortKey,
  sortAfterClick,
  sortRows
} from './sort.js';
import {makeDescribe, makeRow} from '../../stores/testHelpers.js';
import type {DescribeOutput, RelationView} from '../api/schemas.js';
import type {RelationRow} from './merge.js';

/** The description with the built-in statuses of `task`. */
const DESCRIBE: DescribeOutput = {
  ...makeDescribe(),
  kinds: [
    {
      name: 'task',
      statuses: ['Initial', 'Draft', 'Implementation', 'PR', 'Merged', 'Completed', 'Cancelled'],
      terminal: ['Merged', 'Completed', 'Cancelled'],
      fields: []
    },
    {name: 'memory', statuses: ['Active', 'Archived'], terminal: ['Archived'], fields: []}
  ]
};

/** A relation that points to an item of the kind `task`. */
function row(
  id: number,
  overrides: Partial<RelationView['other']> = {},
  relation: Partial<RelationView> = {}
): RelationView {
  return {
    type: 'see-also',
    direction: 'out',
    other: makeRow({id, kind: 'task', title: `Item ${id}`, status: 'Initial', ...overrides}),
    dangling: false,
    ...relation
  };
}

/** The ids of the rows, in their order. */
function ids(rows: RelationRow[]): number[] {
  return rows.map((item) => item.other.id);
}

describe('compareText', () => {
  it('compares without case', () => {
    expect(compareText('abc', 'ABD')).toBeLessThan(0);
    expect(compareText('Zebra', 'apple')).toBeGreaterThan(0);
    expect(compareText('Same', 'same')).toBe(0);
  });

  it('puts the digits first, then the letters, then the other characters', () => {
    expect(compareText('9 a', 'a')).toBeLessThan(0);
    expect(compareText('a', 'zebra')).toBeLessThan(0);
    expect(compareText('z', 'à')).toBeLessThan(0);
    expect(compareText('a', 'a b')).toBeLessThan(0);
    expect(compareText('', 'a')).toBeLessThan(0);
  });

  it('puts a word before a mark, and two marks in the order of their code', () => {
    expect(compareText('a_b', 'ab')).toBeGreaterThan(0);
    expect(compareText('a-b', 'a b')).toBeGreaterThan(0);
  });
});

describe('compareNewestFirst', () => {
  it('puts the newest first', () => {
    expect(compareNewestFirst('2026-12-02T10:00:01Z', '2026-12-02T10:00:00Z')).toBeLessThan(0);
    expect(compareNewestFirst('2026-12-02T10:00:00Z', '2026-12-02T10:00:01Z')).toBeGreaterThan(0);
    expect(compareNewestFirst('2026-12-02T10:00:00Z', '2026-12-02T10:00:00Z')).toBe(0);
  });

  it('reads the fraction of a second, and puts a text that is not a date last', () => {
    expect(compareNewestFirst('2026-12-02T10:00:00.500Z', '2026-12-02T10:00:00Z')).toBeLessThan(0);
    expect(compareNewestFirst('', '2026-12-02T10:00:00Z')).toBeGreaterThan(0);
    expect(compareNewestFirst('', '')).toBe(0);
  });
});

describe('compareByKey', () => {
  it('sorts by the position of the status in the order of its kind', () => {
    const initial = row(1);
    const draft = row(2, {status: 'Draft'});
    const completed = row(3, {status: 'Completed'});
    expect(compareByKey(initial, draft, 'status', DESCRIBE)).toBeLessThan(0);
    expect(compareByKey(draft, completed, 'status', DESCRIBE)).toBeLessThan(0);
  });

  it('puts an unknown status and an unknown kind last', () => {
    const cancelled = row(1, {status: 'Cancelled'});
    const rejected = row(2, {status: 'Rejected'});
    expect(compareByKey(cancelled, rejected, 'status', DESCRIBE)).toBeLessThan(0);
    expect(compareByKey(cancelled, rejected, 'status', null)).toBe(0);

    const task = row(3);
    const ticket = row(4, {kind: 'ticket'});
    expect(compareByKey(task, ticket, 'kind', DESCRIBE)).toBeLessThan(0);
    expect(compareByKey(ticket, task, 'kind', DESCRIBE)).toBeGreaterThan(0);
  });

  it('sorts by the kind in the order of describe, by the direction and by the type', () => {
    const task = row(1);
    const memory = row(2, {kind: 'memory', status: 'Active'});
    expect(compareByKey(task, memory, 'kind', DESCRIBE)).toBeLessThan(0);

    const out = row(3);
    const incoming = row(4, {}, {direction: 'in'});
    expect(compareByKey(out, incoming, 'direction', DESCRIBE)).toBeLessThan(0);
    expect(compareByKey(incoming, out, 'direction', DESCRIBE)).toBeGreaterThan(0);

    const hasPlan = row(5, {}, {type: 'has-plan'});
    const seeAlso = row(6, {}, {type: 'see-also'});
    expect(compareByKey(hasPlan, seeAlso, 'type', DESCRIBE)).toBeLessThan(0);
  });

  it('sorts by the time of the last change, the oldest first', () => {
    const older = row(1, {updated_at: '2026-12-01T10:00:00Z'});
    const newer = row(2, {updated_at: '2026-12-02T10:00:00Z'});
    expect(compareByKey(older, newer, 'updated', DESCRIBE)).toBeLessThan(0);
    expect(compareByKey(newer, older, 'updated', DESCRIBE)).toBeGreaterThan(0);
  });
});

describe('compareRows', () => {
  it('follows the direction for the first key', () => {
    const alpha = row(1, {title: 'Alpha'});
    const zed = row(2, {title: 'Zed'});
    expect(compareRows(alpha, zed, {key: 'title', direction: 'asc'}, DESCRIBE)).toBeLessThan(0);
    expect(compareRows(alpha, zed, {key: 'title', direction: 'desc'}, DESCRIBE)).toBeGreaterThan(0);
  });

  it('orders the rows that are equal for the first key by the newest first, in the two directions', () => {
    const newer = row(1, {title: 'Same', updated_at: '2026-12-02T10:00:00Z'});
    const older = row(2, {title: 'Same', updated_at: '2026-12-01T10:00:00Z'});
    for (const direction of ['asc', 'desc'] as const) {
      expect(compareRows(newer, older, {key: 'title', direction}, DESCRIBE)).toBeLessThan(0);
      expect(compareRows(older, newer, {key: 'title', direction}, DESCRIBE)).toBeGreaterThan(0);
    }
  });

  it('has no second key for the sort by the time', () => {
    const newer = row(1, {title: 'Same', updated_at: '2026-12-02T10:00:00Z'});
    const older = row(2, {title: 'Same', updated_at: '2026-12-01T10:00:00Z'});
    expect(compareRows(newer, older, {key: 'updated', direction: 'desc'}, DESCRIBE)).toBeLessThan(0);
    expect(compareRows(newer, older, {key: 'updated', direction: 'asc'}, DESCRIBE)).toBeGreaterThan(0);
  });
});

describe('sortRows', () => {
  const ROWS = [
    row(1, {title: 'Zed', updated_at: '2026-12-01T10:00:00Z'}),
    row(2, {title: 'Alpha', status: 'Draft', updated_at: '2026-12-03T10:00:00Z'}),
    row(3, {title: 'Beta', updated_at: '2026-12-05T10:00:00Z'}),
    row(4, {title: 'Gamma', updated_at: '2026-12-04T10:00:00Z'}),
    row(5, {title: 'Delta', updated_at: '2026-12-02T10:00:00Z'})
  ];

  it('sorts by the title, and gives a new array', () => {
    const sorted = sortRows(ROWS, DEFAULT_RELATION_SORT, DESCRIBE);
    expect(ids(sorted)).toEqual([2, 3, 5, 4, 1]);
    expect(ids(ROWS)).toEqual([1, 2, 3, 4, 5]);
    expect(sorted).not.toBe(ROWS);
  });

  it('sorts by the status, then the newest first in each status', () => {
    // The rows 1, 3, 4 and 5 have the status Initial: the newest is first among them.
    const sorted = sortRows(ROWS, {key: 'status', direction: 'asc'}, DESCRIBE);
    expect(ids(sorted)).toEqual([3, 4, 5, 1, 2]);
  });

  it('reverses the first key only: the newest stays first in each status', () => {
    const sorted = sortRows(ROWS, {key: 'status', direction: 'desc'}, DESCRIBE);
    expect(ids(sorted)).toEqual([2, 3, 4, 5, 1]);
  });

  it('sorts by the time, and has no second key', () => {
    expect(ids(sortRows(ROWS, {key: 'updated', direction: 'desc'}, DESCRIBE))).toEqual([
      3, 4, 2, 5, 1
    ]);
    expect(ids(sortRows(ROWS, {key: 'updated', direction: 'asc'}, DESCRIBE))).toEqual([1, 5, 2, 4, 3]);
  });

  it('is stable for two rows that are equal for the sort', () => {
    const same = [
      row(1, {updated_at: '2026-12-02T10:00:00Z'}),
      row(2, {updated_at: '2026-12-02T10:00:00Z'}),
      row(3, {updated_at: '2026-12-02T10:00:00Z'})
    ];
    expect(ids(sortRows(same, {key: 'updated', direction: 'asc'}, DESCRIBE))).toEqual([1, 2, 3]);
  });

  it('sorts a dangling row as the oldest, with an unknown status', () => {
    const dangling = row(9, {title: '', status: '', updated_at: ''}, {dangling: true});
    expect(ids(sortRows([ROWS[0]!, dangling], {key: 'status', direction: 'asc'}, DESCRIBE))).toEqual([
      1, 9
    ]);
    expect(ids(sortRows([dangling, ROWS[0]!], {key: 'title', direction: 'desc'}, DESCRIBE))).toEqual([
      1, 9
    ]);
  });

  it('applies the direction to the kind, the direction and the type', () => {
    const rows = [
      row(1, {kind: 'memory', status: 'Active'}),
      row(2, {}, {direction: 'in'}),
      row(3, {}, {type: 'has-plan'})
    ];
    // The two rows of `task` have the same time: they keep the order of the answer.
    expect(ids(sortRows(rows, {key: 'kind', direction: 'desc'}, DESCRIBE))).toEqual([1, 2, 3]);
    expect(ids(sortRows(rows, {key: 'direction', direction: 'desc'}, DESCRIBE))).toEqual([2, 1, 3]);
    expect(ids(sortRows(rows, {key: 'type', direction: 'desc'}, DESCRIBE))).toEqual([1, 2, 3]);
  });
});

describe('sortAfterClick', () => {
  it('reverses the order on the same column', () => {
    expect(sortAfterClick({key: 'title', direction: 'asc'}, 'title')).toEqual({
      key: 'title',
      direction: 'desc'
    });
    expect(sortAfterClick({key: 'title', direction: 'desc'}, 'title')).toEqual({
      key: 'title',
      direction: 'asc'
    });
  });

  it('starts a new column in ascending order, except updated', () => {
    expect(sortAfterClick({key: 'title', direction: 'desc'}, 'status')).toEqual({
      key: 'status',
      direction: 'asc'
    });
    expect(sortAfterClick(DEFAULT_RELATION_SORT, 'updated')).toEqual({
      key: 'updated',
      direction: 'desc'
    });
  });

  it('knows the keys of the sort', () => {
    expect(isRelationSortKey('status')).toBe(true);
    expect(isRelationSortKey('Status')).toBe(false);
    expect(isRelationSortKey('priority')).toBe(false);
  });
});
