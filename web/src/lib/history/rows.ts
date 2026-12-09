/**
 * The rows of the history: the entries as the tables of the pages show them, and the
 * versions of an item.
 *
 * `before` and `after` of an entry of the history are each `null` or one object
 * `{entity, state}` with the full state of one entity (`item`, `block`, `relation` or
 * `gate`). The rows give the two states as short texts.
 */

import type {HistoryView, IdentityView, JsonValue} from '../api/schemas.js';

/**
 * The operations of the history that an update of an item records: the operations that
 * make a version. Rust: `nazarick_app::recovery::UPDATE_OPERATIONS`.
 */
export const UPDATE_OPERATIONS: readonly string[] = [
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
];

/** `true` when the operation is one of `UPDATE_OPERATIONS`. */
export function isUpdateOperation(operation: string): boolean {
  return UPDATE_OPERATIONS.includes(operation);
}

/** One entry of the history, as the table of the history shows it. */
export interface HistoryRow {
  /** The `seq` of the transaction of the change. */
  seq: number;
  /** The id of the row of the entry. It grows with each entry. */
  entry: number;
  /** The time of the transaction, in RFC 3339 in UTC. */
  at: string;
  /** The identity: the name with the branch and the gate in parentheses, or `human`. */
  identity: string;
  /** The name of the operation, for example `set_title`. */
  operation: string;
  /** The kind of the entity of the change, or `null` when the entry has no state. */
  entity: string | null;
  /** The block of the change, or `null`. */
  blockId: string | null;
  /** The item of the change, or `null`. */
  itemId: number | null;
  /**
   * The state before the change, as text.
   *
   * For a block: its Markdown. For a relation or a gate: the JSON of the state. For an item:
   * empty when the entry has the two states (the change is in `after`), or the JSON of the
   * state when the item starts or stops to exist.
   */
  before: string;
  /**
   * The state after the change, as text.
   *
   * For a block: its Markdown. For a relation or a gate: the JSON of the state. For an item
   * with its two states: the list of the keys that changed, with the two values, for example
   * `title: "A" -> "B"`.
   */
  after: string;
}

/** One version of an item, as the list of the versions shows it. */
export interface HistoryVersion {
  /** The number of the version. It starts at 1. */
  version: number;
  /** The time of the transaction that made the version. */
  at: string;
  /** The identity of the transaction: the name with the branch and the gate, or `human`. */
  identity: string;
  /** The names of the operations of the transaction, without duplicates. */
  operations: string[];
  /**
   * `true` when the page of the item at this version can be rebuilt: each transaction after
   * this version is an update. A `restore`, an `undo` or a change of a gate after the
   * version makes the version impossible to rebuild, and the list shows no link.
   */
  rebuildable: boolean;
}

/**
 * Makes the row of one entry of the history.
 *
 * @param entry - The entry of the history.
 * @returns The row.
 */
export function historyRow(entry: HistoryView): HistoryRow {
  const entity = entry.entity ?? entityOf(entry.after) ?? entityOf(entry.before);
  const before = stateOf(entry.before);
  const after = stateOf(entry.after);

  let beforeText = '';
  let afterText = '';
  if (entity === 'block') {
    beforeText = markdownOf(before);
    afterText = markdownOf(after);
  } else if (entity === 'item' && before !== null && after !== null) {
    afterText = itemChanges(before, after);
  } else {
    beforeText = jsonOf(before);
    afterText = jsonOf(after);
  }

  return {
    seq: entry.seq,
    entry: entry.entry,
    at: entry.at,
    identity: identityText(entry.identity),
    operation: entry.operation,
    entity,
    blockId: entry.block_id,
    itemId: entry.item_id,
    before: beforeText,
    after: afterText
  };
}

/**
 * The name of an identity as the tables show it: `human` for the human identity, else the
 * name with the branch and the gate in parentheses, for example `coder (feature-x, g1)`.
 *
 * @param identity - The identity of a transaction.
 * @returns The text of the identity.
 */
export function identityText(identity: IdentityView): string {
  if (identity.workspace === 'host') {
    return 'human';
  }
  const parts = [identity.branch, identity.gate].filter(
    (part): part is string => part !== null && part !== ''
  );
  return parts.length === 0 ? identity.name : `${identity.name} (${parts.join(', ')})`;
}

/**
 * Makes the versions of an item from its history.
 *
 * The history is the newest entry first. The function groups the entries by `seq`: one
 * transaction. A transaction is a version when the operation of each of its entries is an
 * update (`UPDATE_OPERATIONS`) and when it has an entry of the entity `item`: the number of
 * the version is the `version` of the state after that entry. The versions are the newest
 * first. `rebuildable` is `false` for each version that has a transaction after it that is
 * not an update.
 *
 * @param entries - The history of the item, the newest entry first.
 * @returns The versions, the newest first.
 */
export function historyVersions(entries: HistoryView[]): HistoryVersion[] {
  const versions: HistoryVersion[] = [];
  let blocked = false;
  let index = 0;
  while (index < entries.length) {
    const seq = entries[index]!.seq;
    let end = index;
    while (end < entries.length && entries[end]!.seq === seq) {
      end += 1;
    }
    const transaction = entries.slice(index, end);
    index = end;

    if (!transaction.every((entry) => isUpdateOperation(entry.operation))) {
      blocked = true;
      continue;
    }
    const itemEntry = transaction.find((entry) => versionOf(entry) !== null);
    if (itemEntry === undefined) {
      continue;
    }
    versions.push({
      version: versionOf(itemEntry)!,
      at: itemEntry.at,
      identity: identityText(itemEntry.identity),
      operations: [...new Set(transaction.map((entry) => entry.operation))],
      rebuildable: !blocked
    });
  }
  return versions;
}

/** The entity of a snapshot `{entity, state}`, or `null`. */
function entityOf(snapshot: JsonValue | null): string | null {
  return isRecord(snapshot) && typeof snapshot['entity'] === 'string'
    ? snapshot['entity']
    : null;
}

/** The state of a snapshot `{entity, state}`, or `null`. */
function stateOf(snapshot: JsonValue | null): Record<string, unknown> | null {
  if (!isRecord(snapshot)) {
    return null;
  }
  const state = snapshot['state'];
  return isRecord(state) ? state : null;
}

/** The number of the version in an entry of the entity `item`, or `null`. */
function versionOf(entry: HistoryView): number | null {
  const state = stateOf(entry.after);
  const version = state?.['version'];
  return entry.entity === 'item' && typeof version === 'number' ? version : null;
}

/** The Markdown of a block, or an empty text when the block does not exist. */
function markdownOf(state: Record<string, unknown> | null): string {
  const markdown = state?.['markdown'];
  return typeof markdown === 'string' ? markdown : '';
}

/** The JSON of a state, or an empty text when the entity does not exist. */
function jsonOf(state: Record<string, unknown> | null): string {
  return state === null ? '' : JSON.stringify(state);
}

/**
 * The keys that changed between the two states of an item, with the two values: the keys of
 * the state after the change, then the keys that the change removed.
 */
function itemChanges(before: Record<string, unknown>, after: Record<string, unknown>): string {
  const keys = [...Object.keys(after), ...Object.keys(before).filter((key) => !(key in after))];
  const changes = keys
    .filter((key) => JSON.stringify(before[key]) !== JSON.stringify(after[key]))
    .map((key) => `${key}: ${JSON.stringify(before[key] ?? null)} -> ${JSON.stringify(after[key] ?? null)}`);
  return changes.join(', ');
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
