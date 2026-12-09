import {describe, it, expect} from 'vitest';
import {UPDATE_OPERATIONS, historyRow, historyVersions, identityText, isUpdateOperation} from './rows.js';
import type {HistoryView, IdentityView} from '../api/schemas.js';
import {makeHistoryEntry} from '../../stores/testHelpers.js';

const AGENT: IdentityView = {name: 'coder', workspace: 'ws', project: 'nazarick', branch: 'feature-x', gate: 'g1'};

describe('UPDATE_OPERATIONS', () => {
  it('has the eleven operations that make a version', () => {
    expect([...UPDATE_OPERATIONS]).toEqual([
      'set_title',
      'set_slug',
      'set_project',
      'set_status',
      'set_tags',
      'set_fields',
      'block_insert',
      'block_replace',
      'block_delete',
      'relation_add',
      'relation_remove'
    ]);
    expect(isUpdateOperation('block_replace')).toBe(true);
    expect(isUpdateOperation('gate_release')).toBe(false);
    expect(isUpdateOperation('item_create')).toBe(false);
    expect(isUpdateOperation('restore')).toBe(false);
    expect(isUpdateOperation('undo')).toBe(false);
    expect(isUpdateOperation('block_set_gate')).toBe(false);
  });
});

describe('identityText', () => {
  it('gives human for the human identity', () => {
    expect(identityText({name: 'coder', workspace: 'host', project: null, branch: null, gate: null})).toBe('human');
  });

  it('gives the name with the branch and the gate in parentheses', () => {
    expect(identityText(AGENT)).toBe('coder (feature-x, g1)');
    expect(identityText({...AGENT, gate: null})).toBe('coder (feature-x)');
    expect(identityText({...AGENT, branch: null, gate: null})).toBe('coder');
  });
});

describe('historyRow', () => {
  it('copies the keys of the entry', () => {
    const row = historyRow(makeHistoryEntry({seq: 4, entry: 9, item_id: 7, block_id: 'abc', operation: 'x'}));

    expect(row).toMatchObject({seq: 4, entry: 9, at: '2026-12-02T10:00:00Z', identity: 'human', operation: 'x', itemId: 7, blockId: 'abc'});
  });

  it('gives the Markdown of the block before and after the change', () => {
    const row = historyRow(
      makeHistoryEntry({
        entity: 'block',
        operation: 'block_replace',
        block_id: 'abc',
        before: {entity: 'block', state: {id: 'abc', markdown: 'Old'}},
        after: {entity: 'block', state: {id: 'abc', markdown: 'New'}}
      })
    );

    expect(row.entity).toBe('block');
    expect(row.before).toBe('Old');
    expect(row.after).toBe('New');
  });

  it('gives an empty text for a snapshot that is null', () => {
    const inserted = historyRow(
      makeHistoryEntry({entity: 'block', operation: 'block_insert', before: null, after: {entity: 'block', state: {markdown: 'New'}}})
    );
    const deleted = historyRow(
      makeHistoryEntry({entity: 'block', operation: 'block_delete', before: {entity: 'block', state: {markdown: 'Old'}}, after: null})
    );

    expect(inserted.before).toBe('');
    expect(inserted.after).toBe('New');
    expect(deleted.before).toBe('Old');
    expect(deleted.after).toBe('');
  });

  it('gives the changed keys of an item with the two values', () => {
    const row = historyRow(
      makeHistoryEntry({
        before: {entity: 'item', state: {title: 'A', status: 'todo', tags: ['x'], version: 1}},
        after: {entity: 'item', state: {title: 'B', status: 'todo', tags: ['x', 'y'], version: 2}}
      })
    );

    expect(row.entity).toBe('item');
    expect(row.before).toBe('');
    expect(row.after).toBe('title: "A" -> "B", tags: ["x"] -> ["x","y"], version: 1 -> 2');
  });

  it('gives the keys that the change removed, and the JSON of one state when the other is null', () => {
    const removed = historyRow(
      makeHistoryEntry({
        before: {entity: 'item', state: {title: 'A', project: 'p'}},
        after: {entity: 'item', state: {title: 'A'}}
      })
    );
    const created = historyRow(
      makeHistoryEntry({
        operation: 'item_create',
        before: null,
        after: {entity: 'item', state: {title: 'A', version: 1}}
      })
    );

    expect(removed.after).toBe('project: "p" -> null');
    expect(created.before).toBe('');
    expect(created.after).toBe('{"title":"A","version":1}');
  });

  it('gives the JSON of the state for a relation and for a gate', () => {
    const relation = historyRow(
      makeHistoryEntry({
        entity: 'relation',
        operation: 'relation_remove',
        before: {entity: 'relation', state: {from: 7, type: 'see-also', to: 8}},
        after: null
      })
    );
    const gate = historyRow(
      makeHistoryEntry({
        entity: 'gate',
        operation: 'gate_release',
        item_id: null,
        before: {entity: 'gate', state: {label: 'g1', state: 'open', block_ids: ['abc']}},
        after: {entity: 'gate', state: {label: 'g1', state: 'released', block_ids: ['abc']}}
      })
    );

    expect(relation.before).toBe('{"from":7,"type":"see-also","to":8}');
    expect(relation.after).toBe('');
    expect(gate.before).toBe('{"label":"g1","state":"open","block_ids":["abc"]}');
    expect(gate.after).toBe('{"label":"g1","state":"released","block_ids":["abc"]}');
  });

  it('reads the entity of the snapshot when the entry has no entity', () => {
    const row = historyRow(
      makeHistoryEntry({
        entity: null,
        before: null,
        after: {entity: 'block', state: {markdown: 'New'}}
      })
    );

    expect(row.entity).toBe('block');
    expect(row.after).toBe('New');
  });

  it('gives empty texts when the entry has no state', () => {
    const row = historyRow(makeHistoryEntry({entity: null, before: null, after: null}));

    expect(row.entity).toBeNull();
    expect(row.before).toBe('');
    expect(row.after).toBe('');
  });

  it('gives the identity of an agent with its branch and gate', () => {
    const row = historyRow(makeHistoryEntry({identity: AGENT}));

    expect(row.identity).toBe('coder (feature-x, g1)');
  });
});

describe('historyVersions', () => {
  const itemUpdate = (seq: number, entry: number, version: number, operation = 'set_title'): HistoryView =>
    makeHistoryEntry({
      seq,
      entry,
      operation,
      before: {entity: 'item', state: {version: version - 1}},
      after: {entity: 'item', state: {version}}
    });

  it('gives one row per transaction of updates, the newest first', () => {
    const versions = historyVersions([
      // The newest first: one transaction with two entries, then one with one entry.
      itemUpdate(3, 5, 3, 'set_tags'),
      makeHistoryEntry({seq: 3, entry: 6, entity: 'block', operation: 'block_insert', before: null, after: {entity: 'block', state: {markdown: 'x'}}}),
      itemUpdate(2, 3, 2),
      itemUpdate(1, 1, 1)
    ]);

    expect(versions).toEqual([
      {version: 3, at: '2026-12-02T10:00:00Z', identity: 'human', operations: ['set_tags', 'block_insert'], rebuildable: true},
      {version: 2, at: '2026-12-02T10:00:00Z', identity: 'human', operations: ['set_title'], rebuildable: true},
      {version: 1, at: '2026-12-02T10:00:00Z', identity: 'human', operations: ['set_title'], rebuildable: true}
    ]);
  });

  it('a gate after a version makes the version and the older ones impossible to rebuild', () => {
    const versions = historyVersions([
      itemUpdate(4, 6, 3),
      makeHistoryEntry({seq: 3, entry: 5, entity: 'gate', operation: 'gate_release', item_id: null, before: null, after: {entity: 'gate', state: {label: 'g1'}}}),
      itemUpdate(2, 3, 2),
      itemUpdate(1, 1, 1)
    ]);

    expect(versions.map((version) => [version.version, version.rebuildable])).toEqual([
      [3, true],
      [2, false],
      [1, false]
    ]);
  });

  it('leaves out a transaction that is not an update, and a transaction with no entry of an item', () => {
    const versions = historyVersions([
      makeHistoryEntry({
        seq: 4,
        entry: 8,
        operation: 'item_replace',
        entity: 'item',
        before: {entity: 'item', state: {version: 2}},
        after: {entity: 'item', state: {version: 3}}
      }),
      itemUpdate(3, 6, 3),
      makeHistoryEntry({seq: 3, entry: 7, entity: 'block', operation: 'block_insert', before: null, after: {entity: 'block', state: {markdown: 'x'}}}),
      makeHistoryEntry({seq: 2, entry: 4, entity: 'block', operation: 'block_set_gate', before: null, after: {entity: 'block', state: {markdown: 'x'}}}),
      makeHistoryEntry({seq: 1, entry: 1, operation: 'item_create', entity: 'item', before: null, after: {entity: 'item', state: {version: 1}}})
    ]);

    expect(versions).toEqual([
      {version: 3, at: '2026-12-02T10:00:00Z', identity: 'human', operations: ['set_title', 'block_insert'], rebuildable: false}
    ]);
  });

  it('gives an empty list for no entry', () => {
    expect(historyVersions([])).toEqual([]);
  });
});
