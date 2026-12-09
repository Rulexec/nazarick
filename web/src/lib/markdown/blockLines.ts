/**
 * The blocks of each token of `marked`, from the lines of the token.
 *
 * The rendered view of the whole page gives the HTML of many blocks as one text. To let a
 * selection find its block, the HTML of each block has the attribute `data-block-ids`
 * (`renderMarkdownBlocks.ts`). The lines of the token give its blocks: the `raw` of a token
 * and the Markdown of a block are both parts of the page, line for line.
 *
 * The rules:
 *
 * - A token starts at the line of the cursor. It ends at the line of its last line break
 *   that is not at the end of its `raw`. The next token of the same level starts at the line
 *   after the last line break of `raw`.
 * - The children of a token start at the first line of the token. The children of a list are
 *   its items. The `raw` of a token in a list or in a blockquote is the text without the
 *   marker of the item and without the markers of the blockquote: it has one line for one
 *   line of the page.
 * - The content of an item that is not loose gives tokens of a line with a list or a table
 *   after them. A token of a line is on its line: its line break is in its `raw`, or in the
 *   token `space` that follows it. When the two have none, the line ends after the token.
 * - A list item takes the blocks that start at its first line, and that contain no other of
 *   these blocks. The block of an item has the lines of the item only: a nested item is its
 *   own block, and it starts after the first line of the item. When no block starts at that
 *   line, the item takes the blocks that intersect its lines.
 * - A row of a table takes the blocks that contain its one line, and that contain no other
 *   of these blocks: a row in a list item is in two blocks, the item and the row, and the row
 *   is the block of the row. The header is on the first line of the table. The row `<k>` of
 *   the body is on the line `<k> + 1`: the second line is the separator of the columns.
 * - The other tokens take the blocks that intersect their lines, and that contain no other
 *   of these blocks.
 * - The first block of a token is the block of a selection in the token.
 */

import {countLineBreaks, lineRanges, type LineRange, type Piece} from './renderPage.js';

/** The types of the tokens of the blocks. The other tokens are in a line, and are not blocks. */
const BLOCK_TYPES: ReadonlySet<string> = new Set([
  'space',
  'code',
  'heading',
  'hr',
  'blockquote',
  'list',
  'list_item',
  'html',
  'paragraph',
  'table',
  'def'
]);

/**
 * A token as the annotation reads it and writes it. `marked` makes the tokens: plain objects
 * with `type` and `raw`. The annotation adds `blockIds` and `rowBlockIds`.
 */
export type BlockToken = {
  type: string;
  raw: string;
  /** The ids of the blocks of the token, in the order of the pieces. */
  blockIds?: string[];
  /** For a table: the ids of the header, then the ids of each row of the body. */
  rowBlockIds?: string[][];
  tokens?: unknown;
  items?: unknown;
  rows?: unknown;
};

/**
 * The children of a token: `items` for a list, and `tokens` for the other tokens. The tokens
 * of a line stay in the list: they have no annotation, but they are on their line.
 */
function childTokens(token: BlockToken): BlockToken[] {
  if (token.type === 'list') {
    return Array.isArray(token.items) ? (token.items as BlockToken[]) : [];
  }
  return Array.isArray(token.tokens) ? (token.tokens as BlockToken[]) : [];
}

/** `true` when the block has all the lines, from the first to the last. */
function contains(block: LineRange, first: number, last: number): boolean {
  return block.first <= first && block.last >= last;
}

/** `true` when the block and the lines have one line together. */
function intersects(block: LineRange, first: number, last: number): boolean {
  return block.first <= last && block.last >= first;
}

/**
 * The blocks that contain no other of the blocks: the smallest ones. A row in a list item is
 * in two blocks, and the row is the block of the row.
 */
function innermost(blocks: LineRange[]): string[] {
  return blocks
    .filter(
      (block) =>
        !blocks.some(
          (other) =>
            other.id !== block.id &&
            other.first >= block.first &&
            other.last <= block.last &&
            (other.first > block.first || other.last < block.last)
        )
    )
    .map((block) => block.id);
}

/**
 * The blocks that contain each of the other blocks: the largest ones. The block of an item
 * starts at the first line of the item, and a row of a table in the item starts there too.
 */
function outermost(blocks: LineRange[]): string[] {
  return blocks
    .filter(
      (block) =>
        !blocks.some(
          (other) =>
            other.id !== block.id &&
            other.first <= block.first &&
            other.last >= block.last &&
            (other.first < block.first || other.last > block.last)
        )
    )
    .map((block) => block.id);
}

/** What a unit of one level is: an item of a list, a row of a table, or another token. */
type Unit = 'item' | 'row' | 'other';

/**
 * The ids of the blocks of a unit of one level: a token, or a row of a table.
 *
 * @param unit - The kind of the unit.
 * @param ranges - The lines of the blocks of the page.
 * @param first - The first line.
 * @param last - The last line.
 * @returns The ids, in the order of the pieces.
 */
function blockIdsOf(unit: Unit, ranges: LineRange[], first: number, last: number): string[] {
  if (unit === 'item') {
    const starting = ranges.filter((block) => block.first === first);
    if (starting.length > 0) {
      return outermost(starting);
    }
  }
  if (unit === 'row') {
    const containing = ranges.filter((block) => contains(block, first, last));
    if (containing.length > 0) {
      return innermost(containing);
    }
  }
  return innermost(ranges.filter((block) => intersects(block, first, last)));
}

/** The number of rows of the body of a table. */
function rowCount(token: BlockToken): number {
  return Array.isArray(token.rows) ? token.rows.length : 0;
}

/**
 * Writes the blocks on a list of tokens of one level, and on their children.
 *
 * @param tokens - The tokens of one level.
 * @param start - The line of the first token.
 * @param ranges - The lines of the blocks of the page.
 */
function annotate(tokens: BlockToken[], start: number, ranges: LineRange[]): void {
  let cursor = start;
  for (const [index, token] of tokens.entries()) {
    const raw = typeof token.raw === 'string' ? token.raw : '';
    const first = cursor;
    if (!BLOCK_TYPES.has(token.type)) {
      // A token of a line. Its line break is in its `raw`, or in the token `space` that
      // follows it. When the two have none, the line ends after the token.
      const nextIsSpace = tokens[index + 1]?.type === 'space';
      const lineBreak = raw.endsWith('\n') || nextIsSpace ? 0 : 1;
      cursor += countLineBreaks(raw) + lineBreak;
      continue;
    }
    const last = first + countLineBreaks(raw.replace(/\n+$/, ''));
    cursor += countLineBreaks(raw);
    token.blockIds = blockIdsOf(token.type === 'list_item' ? 'item' : 'other', ranges, first, last);
    if (token.type === 'table') {
      token.rowBlockIds = Array.from({length: rowCount(token) + 1}, (_, rowIndex) =>
        rowIndex === 0
          ? blockIdsOf('row', ranges, first, first)
          : blockIdsOf('row', ranges, first + rowIndex + 1, first + rowIndex + 1)
      );
    }
    annotate(childTokens(token), first, ranges);
  }
}

/**
 * Writes the blocks of each token on the token: `blockIds` on each token of a block, and
 * `rowBlockIds` on a table (the header, then each row of the body).
 *
 * @param tokens - The tokens of the top level, from `marked.lexer`.
 * @param pieces - The pieces of the blocks of the text, with no mark of a gate.
 */
export function annotateBlockIds(tokens: BlockToken[], pieces: Piece[]): void {
  annotate(tokens, 0, lineRanges(pieces));
}
