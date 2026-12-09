/**
 * The model of a comment, the anchor of a comment, and the functions of the lookup.
 *
 * A comment is on a selection of text in one block of the page of an item. Its anchor is
 * the id of the block, the quote (the text that the human selected), and the context: 32
 * code units before the quote and 32 code units after it, in the text of the block.
 *
 * The functions have no DOM and no storage: `dom.ts` reads the text of a block, and the
 * store reads and writes the storage.
 */

/** The number of code units of the context before the quote and after it. */
export const CONTEXT_CODE_UNITS = 32;

/** A comment on a selection of text in the page of an item. */
export interface Comment {
  /** The id of the comment: a random text that the browser makes. */
  id: string;
  /** The id of the item. */
  itemId: number;
  /** The id of the block that has the quote. */
  blockId: string;
  /** The text that the human selected, without the whitespace at its two ends. */
  quote: string;
  /** The 32 code units before the quote in the text of the block, with less at the start of the block. */
  before: string;
  /** The 32 code units after the quote in the text of the block, with less at the end of the block. */
  after: string;
  /** The text of the comment. It has no empty line. */
  text: string;
  /** The time of the creation, in RFC 3339 in UTC. */
  createdAt: string;
}

/** Where the quote of a comment is in the text of its block. */
export interface Anchor {
  /** The id of the block. */
  blockId: string;
  /** The offset of the start of the quote, in the text of the block. */
  start: number;
  /** The offset of the end of the quote. */
  end: number;
}

/** The anchor of a selection, for a comment that is not saved yet. */
export interface SelectionAnchor extends Anchor {
  /** The text that the human selected. */
  quote: string;
  /** The context before the quote. */
  before: string;
  /** The context after the quote. */
  after: string;
}

/**
 * Gives the id of a new comment.
 *
 * @returns A UUID when the browser has `crypto.randomUUID`, else a text with the time and a random number.
 */
export function newCommentId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/**
 * The context of the range of a text: the 32 code units before the range and the 32 code
 * units after it. A cut inside a pair of surrogates takes one code unit less.
 *
 * @param text - The text of the block.
 * @param start - The offset of the start of the quote.
 * @param end - The offset of the end of the quote.
 * @returns The context before the quote and the context after it.
 */
export function contextOf(text: string, start: number, end: number): {before: string; after: string} {
  let beforeStart = Math.max(0, start - CONTEXT_CODE_UNITS);
  if (beforeStart > 0 && splitsSurrogatePair(text, beforeStart)) {
    beforeStart += 1;
  }
  let afterEnd = Math.min(text.length, end + CONTEXT_CODE_UNITS);
  if (afterEnd < text.length && splitsSurrogatePair(text, afterEnd)) {
    afterEnd -= 1;
  }
  return {before: text.slice(beforeStart, start), after: text.slice(end, afterEnd)};
}

/**
 * `true` when the cut at `offset` is between the two code units of a pair of surrogates.
 */
function splitsSurrogatePair(text: string, offset: number): boolean {
  const code = text.charCodeAt(offset);
  const previous = text.charCodeAt(offset - 1);
  return code >= 0xdc00 && code <= 0xdfff && previous >= 0xd800 && previous <= 0xdbff;
}

/**
 * Finds the quote of a comment in the text of its block.
 *
 * The quote with its context comes first: the function takes the first occurrence of the
 * quote with `before` at its start and `after` at its end. When there is none, the function
 * takes the first occurrence of the quote alone. Thus the comment stays on its text after a
 * small change of the block near the quote.
 *
 * @param text - The text of the block.
 * @param quote - The quote of the comment.
 * @param before - The context before the quote.
 * @param after - The context after the quote.
 * @returns The offsets of the quote, or `null` when the quote is not in the text.
 */
export function findAnchor(
  text: string,
  quote: string,
  before: string,
  after: string
): {start: number; end: number} | null {
  if (quote === '') {
    return null;
  }
  if (before !== '' || after !== '') {
    let from = 0;
    while (from <= text.length) {
      const at = text.indexOf(quote, from);
      if (at === -1) {
        break;
      }
      const contextBefore = before === '' || (at >= before.length && text.startsWith(before, at - before.length));
      const contextAfter = after === '' || text.startsWith(after, at + quote.length);
      if (contextBefore && contextAfter) {
        return {start: at, end: at + quote.length};
      }
      from = at + 1;
    }
  }
  const at = text.indexOf(quote);
  return at === -1 ? null : {start: at, end: at + quote.length};
}

/**
 * Reads the text of a comment from the field of the popup. The line breaks become `\n`, and
 * the whitespace at the two ends goes away. A comment has no empty line: an empty line
 * separates two comments in the copy.
 *
 * @param text - The text of the field.
 * @returns The text of the comment, and the message of the error, or `null`.
 */
export function commentText(text: string): {text: string; error: string | null} {
  const clean = text.replace(/\r\n?/g, '\n').trim();
  if (clean === '') {
    return {text: '', error: 'The comment is empty.'};
  }
  if (/\n\s*\n/.test(clean)) {
    return {text: clean, error: 'A comment has no empty line.'};
  }
  return {text: clean, error: null};
}

/**
 * `true` when the value is a comment with the fields of the model.
 *
 * @param value - A value that comes from the storage of the browser.
 */
export function isComment(value: unknown): value is Comment {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const comment = value as Record<string, unknown>;
  return (
    typeof comment.id === 'string' &&
    typeof comment.itemId === 'number' &&
    typeof comment.blockId === 'string' &&
    typeof comment.quote === 'string' &&
    typeof comment.before === 'string' &&
    typeof comment.after === 'string' &&
    typeof comment.text === 'string' &&
    typeof comment.createdAt === 'string'
  );
}

/**
 * `true` when the value is a list of comments.
 *
 * @param value - A value that comes from the storage of the browser.
 */
export function isCommentList(value: unknown): value is Comment[] {
  return Array.isArray(value) && value.every(isComment);
}
