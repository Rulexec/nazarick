/**
 * The detection of the Mermaid blocks of a page.
 *
 * A Mermaid block is a block of the kind `code_block` or `quote` whose first line is a
 * fence with the info string `mermaid`. The block grammar
 * (`crates/nazarick-core/src/blocks/mod.rs`) makes a fenced code block one block, and each
 * construct in a blockquote one block with the marks `>` on its lines. Thus a diagram that
 * is written directly in a page is one block, and this module finds it.
 *
 * A fence inside a list item is part of the block `list_item`: it is not a Mermaid block.
 * The page shows it as a code block.
 */

import type {BlockView} from '../api/schemas.js';

/**
 * The opening fence of a Mermaid block: 3 or more backticks or tildes, then the info string
 * `mermaid` alone. The case is ignored. Up to 3 spaces can come before the fence.
 */
const OPENING_FENCE = /^ {0,3}(`{3,}|~{3,})[ \t]*mermaid[ \t]*$/i;

/** The characters of a fence at the start of a line. */
const FENCE_START = /^ {0,3}(`{3,}|~{3,})/;

/**
 * Removes the mark of a blockquote at the start of a line: `>` and one space after it.
 *
 * @param line - A line of the Markdown of a block.
 * @returns The line without its mark.
 */
function withoutQuoteMark(line: string): string {
  return line.replace(/^> ?/, '');
}

/**
 * Gives the Mermaid text of a block, when the block is a Mermaid block.
 *
 * The text is the lines between the two fences, without the marks of a blockquote. A fence
 * that the page does not close gives the lines to the end of the block.
 *
 * @param block - A block of a page.
 * @returns The Mermaid text, or `null` when the block is not a Mermaid block.
 */
export function mermaidSource(block: BlockView): string | null {
  if (block.kind !== 'code_block' && block.kind !== 'quote') {
    return null;
  }
  const lines = block.markdown.replace(/\n+$/, '').split('\n').map(withoutQuoteMark);
  const opening = lines[0];
  if (opening === undefined || !OPENING_FENCE.test(opening)) {
    return null;
  }
  const fence = FENCE_START.exec(opening)![1]!;
  const closing = new RegExp(`^ {0,3}\\${fence[0]}{${fence.length},}[ \\t]*$`);
  const last = lines[lines.length - 1]!;
  const body = lines.length > 1 && closing.test(last) ? lines.slice(1, -1) : lines.slice(1);
  return body.join('\n');
}

/**
 * `true` when the block is a Mermaid block.
 *
 * @param block - A block of a page.
 */
export function isMermaidBlock(block: BlockView): boolean {
  return mermaidSource(block) !== null;
}

/**
 * `true` when one block of the list is a Mermaid block.
 *
 * @param blocks - The blocks of a page.
 */
export function hasMermaidBlock(blocks: BlockView[]): boolean {
  return blocks.some(isMermaidBlock);
}
