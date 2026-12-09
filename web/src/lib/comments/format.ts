/**
 * The copy of the comments: Markdown with no address, with the identifiers only, in the form
 * of the comments on a file.
 *
 * One comment is:
 *
 * ```
 * Item #18 (todo-web-text-comments), block gscbg2l0:
 * > A popup opens. The popup has a field for the comment
 *
 * Good!
 * ```
 *
 * An orphan has ` (orphan)` at the end of its first line. The quote is at the line after
 * the first line. An empty line separates the quote from the text of the comment, and two
 * comments.
 */

import type {Comment} from './anchor.js';

/** The item of the comments: its id and its slug. */
export interface CommentItem {
  /** The id of the item. */
  id: number;
  /** The slug of the item, or `null`. */
  slug: string | null;
}

/** The first line of a comment in the copy: the item, its slug, the block, and the mark of an orphan. */
export function commentFirstLine(comment: Comment, item: CommentItem, orphan: boolean): string {
  const slug = item.slug === null ? '' : ` (${item.slug})`;
  return `Item #${item.id}${slug}, block ${comment.blockId}:${orphan ? ' (orphan)' : ''}`;
}

/** The quote of a comment as a block quote: `> ` at the start of each of its lines. */
export function commentQuote(quote: string): string {
  return quote
    .split('\n')
    .map((line) => (line.trim() === '' ? '>' : `> ${line}`))
    .join('\n');
}

/**
 * The Markdown of one comment.
 *
 * @param comment - The comment.
 * @param item - The item of the comment.
 * @param orphan - `true` when the comment is an orphan.
 * @returns The first line, the quote in a block quote at the next line, an empty line, and the
 *   text of the comment.
 */
export function formatComment(comment: Comment, item: CommentItem, orphan: boolean): string {
  return `${commentFirstLine(comment, item, orphan)}\n${commentQuote(comment.quote)}\n\n${comment.text}`;
}

/**
 * The Markdown of the copy of a list of comments, in the order of the list. An empty line
 * separates two comments. The copy ends with one line break. No comment gives the empty text.
 *
 * @param comments - The comments, in the order of the copy.
 * @param item - The item of the comments.
 * @param isOrphan - Tells for each comment whether it is an orphan.
 * @returns The Markdown of the copy.
 */
export function formatComments(
  comments: readonly Comment[],
  item: CommentItem,
  isOrphan: (comment: Comment) => boolean
): string {
  if (comments.length === 0) {
    return '';
  }
  const parts = comments.map((comment) => formatComment(comment, item, isOrphan(comment)));
  return `${parts.join('\n\n')}\n`;
}
