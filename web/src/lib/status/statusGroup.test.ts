import {describe, it, expect} from 'vitest';
import {
  DONE_STATUSES,
  STOPPED_STATUSES,
  isKnownStatus,
  isTerminalStatus,
  kindIndex,
  statusGroupOf,
  statusIndex
} from './statusGroup.js';
import {makeDescribe} from '../../stores/testHelpers.js';
import type {DescribeOutput, Kind} from '../api/schemas.js';

/** The description with the built-in kinds, as the daemon gives it. */
const DESCRIBE: DescribeOutput = {
  ...makeDescribe(),
  kinds: [
    {
      name: 'task',
      statuses: ['Initial', 'Draft', 'Implementation', 'PR', 'Merged', 'Completed', 'Cancelled'],
      terminal: ['Merged', 'Completed', 'Cancelled'],
      fields: []
    },
    {
      name: 'plan',
      statuses: ['Draft', 'Approved', 'Implemented', 'Archived'],
      terminal: ['Implemented', 'Archived'],
      fields: []
    },
    {name: 'memory', statuses: ['Active', 'Archived'], terminal: ['Archived'], fields: []}
  ]
};

/** The groups of the statuses of a kind, in the order of `describe`. */
function groupsOf(kind: Kind): string[] {
  const description = DESCRIBE.kinds.find((candidate) => candidate.name === kind)!;
  return description.statuses.map((status) => statusGroupOf(status, kind, DESCRIBE));
}

describe('statusGroupOf', () => {
  it('gives the seven statuses of task', () => {
    expect(groupsOf('task')).toEqual([
      'todo',
      'doing',
      'doing',
      'doing',
      'done',
      'done',
      'stopped'
    ]);
  });

  it('gives the four statuses of plan', () => {
    expect(groupsOf('plan')).toEqual(['todo', 'doing', 'done', 'stopped']);
  });

  it('gives the two statuses of memory: the first status is todo', () => {
    expect(groupsOf('memory')).toEqual(['todo', 'stopped']);
  });

  it('compares the names without case', () => {
    expect(statusGroupOf('completed', 'task', DESCRIBE)).toBe('done');
    expect(statusGroupOf('CANCELLED', 'task', DESCRIBE)).toBe('stopped');
  });

  it('gives other for a status that describe does not know', () => {
    expect(statusGroupOf('Rejected', 'task', DESCRIBE)).toBe('other');
    expect(statusGroupOf('', 'task', DESCRIBE)).toBe('other');
  });

  it('gives other for a kind that describe does not know, and before the load of describe', () => {
    expect(statusGroupOf('Active', 'ticket', DESCRIBE)).toBe('other');
    expect(statusGroupOf('Initial', 'task', null)).toBe('other');
  });

  it('gives other for a terminal status with a name that is in no list', () => {
    const describe: DescribeOutput = {
      ...DESCRIBE,
      kinds: [{name: 'ticket', statuses: ['Active', 'Closed'], terminal: ['Closed'], fields: []}]
    };
    expect(statusGroupOf('Closed', 'ticket', describe)).toBe('other');
  });

  it('knows a status by its name, in the two lists', () => {
    expect(DONE_STATUSES).toEqual(['Completed', 'Merged', 'Implemented']);
    expect(STOPPED_STATUSES).toEqual(['Cancelled', 'Archived', 'Rejected']);
  });
});

describe('isKnownStatus and isTerminalStatus', () => {
  it('knows the statuses of a kind, and no other status', () => {
    expect(isKnownStatus('Initial', 'task', DESCRIBE)).toBe(true);
    expect(isKnownStatus('Initial', 'plan', DESCRIBE)).toBe(false);
    expect(isKnownStatus('Initial', 'task', null)).toBe(false);
  });

  it('tells the terminal statuses, and an unknown status is not terminal', () => {
    expect(isTerminalStatus('Initial', 'task', DESCRIBE)).toBe(false);
    expect(isTerminalStatus('Completed', 'task', DESCRIBE)).toBe(true);
    expect(isTerminalStatus('Archived', 'memory', DESCRIBE)).toBe(true);
    expect(isTerminalStatus('Rejected', 'task', DESCRIBE)).toBe(false);
    expect(isTerminalStatus('Active', 'ticket', DESCRIBE)).toBe(false);
  });
});

describe('statusIndex and kindIndex', () => {
  it('gives the position of a status in the order of describe', () => {
    expect(statusIndex('Initial', 'task', DESCRIBE)).toBe(0);
    expect(statusIndex('Cancelled', 'task', DESCRIBE)).toBe(6);
    expect(statusIndex('Active', 'memory', DESCRIBE)).toBe(0);
  });

  it('puts an unknown status or kind after each known one', () => {
    expect(statusIndex('Rejected', 'task', DESCRIBE)).toBe(Number.MAX_SAFE_INTEGER);
    expect(statusIndex('Initial', 'ticket', DESCRIBE)).toBe(Number.MAX_SAFE_INTEGER);
    expect(statusIndex('Initial', 'task', null)).toBe(Number.MAX_SAFE_INTEGER);
    expect(kindIndex('ticket', DESCRIBE)).toBe(Number.MAX_SAFE_INTEGER);
    expect(kindIndex('ticket', null)).toBe(Number.MAX_SAFE_INTEGER);
  });

  it('gives the position of a kind in the order of describe', () => {
    expect(kindIndex('task', DESCRIBE)).toBe(0);
    expect(kindIndex('memory', DESCRIBE)).toBe(2);
  });
});
