/**
 * The DOM of the comments: the roots of the blocks, the text of a block, the anchor of a
 * selection and of a comment, and the highlights.
 *
 * A root of anchoring is an element with the attribute `data-block-ids`: it holds the text of
 * one block (`ItemPage.svelte`, `BlockList.svelte`, `WholePage.svelte`, and
 * `renderMarkdownBlocks.ts` for the rendered form). The value of the attribute is a list of
 * ids with a space between them: the first is the block of a selection in the root.
 *
 * The text of a block is the join of its text nodes under its root, without the text nodes
 * under the roots of the other blocks: a list item has the roots of its nested items in it.
 * The quote of a comment is a part of that text, thus the lookup finds it again.
 *
 * A highlight is a `<mark>` around a part of a text node. The function cuts the text nodes
 * of the range with `splitText`. Thus the text of an element that takes a mark must be in a
 * list of Svelte with a key that has the Markdown, or must come from `{@html}`: a new
 * Markdown makes new elements.
 *
 * The functions have no store. A component reads the DOM with them and sends the anchor to
 * `ItemCommentsStore`.
 */

import {contextOf, findAnchor, type Comment, type SelectionAnchor} from './anchor.js';

/** The attribute of a root of anchoring: the ids of its blocks, with a space between them. */
export const ROOT_ATTRIBUTE = 'data-block-ids';

/**
 * The elements that have no `<mark>` in them. The whitespace between their children is in
 * the text of the block (a quote can cross two cells of a row), but it has no highlight: the
 * browser moves an element that is in a `<tr>` out of the table.
 */
const NO_MARK_PARENTS: ReadonlySet<string> = new Set(['TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR', 'UL', 'OL']);

/** The text nodes of a block under its root, and the root. */
export interface BlockText {
  /** The root of the block. */
  root: HTMLElement;
  /** The text nodes of the block, in the order of the document. */
  nodes: Text[];
}

/** A quote in the text of a block. */
export interface Found {
  /** The offset of the start of the quote, in the text of the block. */
  start: number;
  /** The offset of the end of the quote. */
  end: number;
}

/** The ids of the blocks of a root. */
export function rootIds(root: Element): string[] {
  return (root.getAttribute(ROOT_ATTRIBUTE) ?? '').split(/\s+/).filter((id) => id !== '');
}

/** The roots of the blocks in a container, in the order of the document. */
export function rootsIn(container: Element): HTMLElement[] {
  return [...container.querySelectorAll<HTMLElement>(`[${ROOT_ATTRIBUTE}]`)];
}

/**
 * The text nodes of the block `id` under its root, in the order of the document. The text
 * nodes under an element that has the attribute and does not have `id` are not there: they
 * are the text of another block (a nested item of a list).
 */
export function textNodesOf(root: Element, id: string): Text[] {
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const text = node as Text;
    let parent = text.parentElement;
    let inside = true;
    while (parent !== null && parent !== root) {
      if (parent.hasAttribute(ROOT_ATTRIBUTE) && !rootIds(parent).includes(id)) {
        inside = false;
        break;
      }
      parent = parent.parentElement;
    }
    if (inside) {
      nodes.push(text);
    }
  }
  return nodes;
}

/** The text of a block: the join of its text nodes. */
export function textOf(nodes: readonly Text[]): string {
  return nodes.map((node) => node.data).join('');
}

/**
 * The root of the block `id` in a container, and the text nodes of the block. When more than
 * one root has the block (a paragraph in an item that is not tight has the id of the item),
 * the root where the block is the first is the block: the selection gives that root.
 *
 * @param container - The element that holds the page.
 * @param id - The id of the block.
 * @returns The root and the text nodes, or `null` when no root has the block.
 */
export function findBlock(container: Element, id: string): BlockText | null {
  const roots = rootsIn(container).filter((root) => rootIds(root).includes(id));
  const root = roots.find((candidate) => rootIds(candidate)[0] === id) ?? roots[0];
  return root === undefined ? null : {root, nodes: textNodesOf(root, id)};
}

/** The part of a text node that a range selects. */
interface Part {
  node: Text;
  a: number;
  b: number;
}

/**
 * The part of a text node that the range selects, or `null` when the range has no character
 * of the node. The two ranges compare their boundaries: a range that ends where the node
 * starts selects nothing of the node.
 */
function selectedPart(range: Range, node: Text, nodeRange: Range): {a: number; b: number} | null {
  nodeRange.selectNodeContents(node);
  // The end of the range is not after the start of the node.
  if (range.compareBoundaryPoints(Range.START_TO_END, nodeRange) <= 0) {
    return null;
  }
  // The start of the range is not before the end of the node.
  if (range.compareBoundaryPoints(Range.END_TO_START, nodeRange) >= 0) {
    return null;
  }
  const a = range.compareBoundaryPoints(Range.START_TO_START, nodeRange) > 0 ? range.startOffset : 0;
  const b = range.compareBoundaryPoints(Range.END_TO_END, nodeRange) < 0 ? range.endOffset : node.length;
  return {a, b};
}

/** The nearest root of a text node, or `null`. */
function rootOf(node: Text): Element | null {
  return node.parentElement?.closest(`[${ROOT_ATTRIBUTE}]`) ?? null;
}

/**
 * The anchor of a selection in the container: the block, the quote, and the offsets of the
 * quote in the text of the block.
 *
 * The first text node and the last text node of the selection with a character that is not
 * whitespace give the block: their nearest root. When a root is absent, or when the two roots
 * differ, the selection is outside the text of a block or in more than one block: the result
 * is `null`.
 *
 * @param range - The range of the selection.
 * @param container - The element that holds the page.
 * @returns The anchor, or `null`.
 */
export function anchorOfRange(range: Range, container: Element): SelectionAnchor | null {
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const nodeRange = document.createRange();
  let first: Part | null = null;
  let last: Part | null = null;
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const text = node as Text;
    if (text.length === 0) {
      continue;
    }
    const part = selectedPart(range, text, nodeRange);
    if (part === null || text.data.slice(part.a, part.b).trim() === '') {
      continue;
    }
    first ??= {node: text, ...part};
    last = {node: text, ...part};
  }
  if (first === null || last === null) {
    return null;
  }
  const root = rootOf(first.node);
  if (root === null || rootOf(last.node) !== root) {
    return null;
  }
  const blockId = rootIds(root)[0];
  if (blockId === undefined) {
    return null;
  }
  const nodes = textNodesOf(root, blockId);
  const startOffset = offsetOf(nodes, first.node);
  const endOffset = offsetOf(nodes, last.node);
  if (startOffset < 0 || endOffset < 0) {
    return null;
  }
  const text = textOf(nodes);
  // The quote is the selection without the whitespace at its two ends.
  const raw = text.slice(startOffset + first.a, endOffset + last.b);
  const lead = raw.length - raw.trimStart().length;
  const trail = raw.length - raw.trimEnd().length;
  const start = startOffset + first.a + lead;
  const end = endOffset + last.b - trail;
  if (end <= start) {
    return null;
  }
  return {blockId, start, end, quote: text.slice(start, end), ...contextOf(text, start, end)};
}

/** The offset of a text node in the list of the text nodes of a block, or `-1`. */
function offsetOf(nodes: readonly Text[], node: Text): number {
  let offset = 0;
  for (const candidate of nodes) {
    if (candidate === node) {
      return offset;
    }
    offset += candidate.length;
  }
  return -1;
}

/**
 * Finds the quote of a comment in the text of its block.
 *
 * @param container - The element that holds the page.
 * @param comment - The comment.
 * @returns The block and the offsets of the quote, or `null` when the page has no root for the block or the text has no occurrence of the quote.
 */
export function anchorOfComment(container: Element, comment: Comment): (BlockText & Found) | null {
  const block = findBlock(container, comment.blockId);
  if (block === null) {
    return null;
  }
  const found = findAnchor(textOf(block.nodes), comment.quote, comment.before, comment.after);
  return found === null ? null : {...block, ...found};
}

/**
 * Puts a highlight on a range of the text of a block. Each text node with a part in the
 * range is cut, and its part goes in a `<mark class="comment">` with the id of the comment.
 * A text node with a parent that has no `<mark>` in it (the whitespace between two cells of a
 * row) has no highlight.
 *
 * @param nodes - The text nodes of the block.
 * @param start - The offset of the start of the range.
 * @param end - The offset of the end of the range.
 * @param commentId - The value of `data-comment-id` of the marks.
 * @param className - A class that the marks have too, or `undefined`.
 */
export function highlight(
  nodes: readonly Text[],
  start: number,
  end: number,
  commentId: string,
  className?: string
): void {
  let offset = 0;
  for (const node of nodes) {
    // The start and the end of the node, before a cut changes its length.
    const nodeStart = offset;
    const nodeEnd = offset + node.length;
    offset = nodeEnd;
    const a = Math.max(start, nodeStart);
    const b = Math.min(end, nodeEnd);
    if (a >= b) {
      continue;
    }
    if (node.parentElement === null || NO_MARK_PARENTS.has(node.parentElement.tagName)) {
      continue;
    }
    // The cuts keep the part `[a, b)` of the node in one text node. The first cut gives the
    // end of the part, thus the second cut is inside the start of the node.
    let part = node;
    if (b < nodeEnd) {
      part.splitText(b - nodeStart);
    }
    if (a > nodeStart) {
      part = part.splitText(a - nodeStart);
    }
    const mark = document.createElement('mark');
    mark.className = className === undefined ? 'comment' : `comment ${className}`;
    mark.dataset.commentId = commentId;
    part.replaceWith(mark);
    mark.append(part);
  }
}

/** Removes each highlight of a container: each mark gives its children back to its parent. */
export function removeHighlights(container: Element): void {
  container.querySelectorAll('mark.comment').forEach((mark) => {
    mark.replaceWith(...mark.childNodes);
  });
}

/** Adds a class to each mark of a comment in a container. */
export function markClass(container: Element, commentId: string, className: string): void {
  container.querySelectorAll(`mark.comment[data-comment-id="${commentId}"]`).forEach((mark) => {
    mark.classList.add(className);
  });
}
