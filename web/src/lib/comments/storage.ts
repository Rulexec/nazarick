/**
 * The comments in the storage of the browser: the key of the comments of an item, and the
 * reads and the writes of that key.
 *
 * The comments of an item are one value, a JSON list of `Comment`, under the key
 * `nazarick.comments.<id of the item>`. An item with no comment has no key. The storage is
 * the truth: the page of an item (`ItemCommentsStore`) and the page of all the comments
 * (`AllCommentsStore`) read it at each opening.
 */

import {isCommentList, type Comment} from './anchor.js';
import {prefKeys, readJson, removePref, writeJson} from '../../util/prefs.js';

/** The name of the values of the comments in the storage: `comments.<id of the item>`. */
export const COMMENTS = 'comments';

/**
 * The key of the comments of an item.
 *
 * @param itemId - The id of the item.
 * @returns The name of the value, without the prefix `nazarick.`.
 */
export function commentsKey(itemId: number): string {
  return `${COMMENTS}.${itemId}`;
}

/**
 * Reads the comments of an item. A storage that is empty or not available, or a value of
 * another form, gives an empty list.
 *
 * @param itemId - The id of the item.
 * @returns The comments, in the order of their creation.
 */
export function readComments(itemId: number): Comment[] {
  return readJson(commentsKey(itemId), [], isCommentList);
}

/**
 * Writes the comments of an item. No comment removes the key: an item with no comment has
 * no key.
 *
 * @param itemId - The id of the item.
 * @param comments - The comments of the item.
 */
export function writeComments(itemId: number, comments: readonly Comment[]): void {
  if (comments.length === 0) {
    removeComments(itemId);
    return;
  }
  writeJson(commentsKey(itemId), comments);
}

/**
 * Removes the comments of an item.
 *
 * @param itemId - The id of the item.
 */
export function removeComments(itemId: number): void {
  removePref(commentsKey(itemId));
}

/**
 * The id of an item in the name of a value of the comments. A text that is not the digits
 * of a positive integer gives `null`: a human can write another key by hand.
 */
function idOfKey(name: string): number | null {
  const digits = name.slice(COMMENTS.length + 1);
  if (!/^[1-9][0-9]*$/.test(digits)) {
    return null;
  }
  const id = Number(digits);
  return Number.isSafeInteger(id) ? id : null;
}

/**
 * Reads the ids of the items that have a key of the comments in the storage.
 *
 * @returns The ids, the smallest first. A key whose text after `comments.` is not the id of
 *   an item is not in the list.
 */
export function commentItemIds(): number[] {
  return prefKeys(`${COMMENTS}.`)
    .map(idOfKey)
    .filter((id): id is number => id !== null)
    .sort((left, right) => left - right);
}

/**
 * Removes the comments of each item. The other values of the storage stay.
 */
export function removeAllComments(): void {
  for (const id of commentItemIds()) {
    removeComments(id);
  }
}
