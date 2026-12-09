import {describe, it, expect} from 'vitest';
import type {BlockKind, BlockView, Gap} from '../api/schemas.js';
import {lexMarkdown} from './renderMarkdownBlocks.js';
import {annotateBlockIds, type BlockToken} from './blockLines.js';
import {renderPieces} from './renderPage.js';

const AT = '2026-12-02T10:00:00.000Z';

/** A block of a page, by hand: the gate is `null` and the block is not phantom. */
function block(id: string, kind: BlockKind, gap: Gap, markdown: string, position: number): BlockView {
  return {
    id,
    position,
    kind,
    gap_before: gap,
    markdown,
    gate: null,
    origin: {human: true},
    phantom: false,
    phantom_for_you: false,
    created_at: AT,
    updated_at: AT
  };
}

/**
 * The tokens of a text with their annotation. A check says that the blocks rebuild the text:
 * the pieces of the blocks, joined, are the text without its last line break.
 */
function annotate(text: string, blocks: BlockView[]): BlockToken[] {
  const pieces = renderPieces(blocks, false);
  expect(`${pieces.map((piece) => `${piece.gap}${piece.markdown}`).join('')}\n`).toBe(text);
  const tokens = lexMarkdown(text);
  annotateBlockIds(tokens, pieces);
  return tokens;
}

/** The ids of the tokens of one type, at the top level. */
function idsOf(tokens: BlockToken[], type: string): (string[] | undefined)[] {
  return tokens.filter((token) => token.type === type).map((token) => token.blockIds);
}

describe('annotateBlockIds', () => {
  it('gives one id to each of two paragraphs', () => {
    const text = 'One.\n\nTwo.\n';
    const blocks = [block('aaaa0001', 'paragraph', 'newline', 'One.\n', 0), block('aaaa0002', 'paragraph', 'blank', 'Two.\n', 1)];

    expect(idsOf(annotate(text, blocks), 'paragraph')).toEqual([['aaaa0001'], ['aaaa0002']]);
  });

  it('gives the item to the outer li and the nested item to the inner li', () => {
    const text = '- First.\n  - Nested.\n- Second.\n';
    const blocks = [
      block('aaaa0001', 'list_item', 'newline', '- First.\n', 0),
      block('aaaa0002', 'list_item', 'newline', '  - Nested.\n', 1),
      block('aaaa0003', 'list_item', 'newline', '- Second.\n', 2)
    ];
    const tokens = annotate(text, blocks);
    const list = tokens.find((token) => token.type === 'list')!;
    const items = list.items as BlockToken[];
    const nested = (items[0]!.tokens as BlockToken[]).find((token) => token.type === 'list')!;

    expect(list.blockIds).toEqual(['aaaa0001', 'aaaa0002', 'aaaa0003']);
    expect(items.map((item) => item.blockIds)).toEqual([['aaaa0001'], ['aaaa0003']]);
    expect(((nested.items as BlockToken[])[0]!.blockIds)).toEqual(['aaaa0002']);
  });

  it('gives the three blocks to the three rows of a table', () => {
    // The block of the header has the header and the line of the separators: two lines.
    const text = '| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n';
    const blocks = [
      block('aaaa0001', 'table_row', 'newline', '| A | B |\n|---|---|\n', 0),
      block('aaaa0002', 'table_row', 'newline', '| 1 | 2 |\n', 1),
      block('aaaa0003', 'table_row', 'newline', '| 3 | 4 |\n', 2)
    ];
    const table = annotate(text, blocks).find((token) => token.type === 'table')!;

    expect(table.rowBlockIds).toEqual([['aaaa0001'], ['aaaa0002'], ['aaaa0003']]);
  });

  it('gives the two blocks of a blockquote to its two paragraphs', () => {
    const text = '> One.\n>\n> Two.\n';
    const blocks = [
      block('aaaa0001', 'quote', 'newline', '> One.\n', 0),
      block('aaaa0002', 'quote', 'quote', '> Two.\n', 1)
    ];
    const quote = annotate(text, blocks).find((token) => token.type === 'blockquote')!;

    expect(quote.blockIds).toEqual(['aaaa0001', 'aaaa0002']);
    expect(idsOf(quote.tokens as BlockToken[], 'paragraph')).toEqual([['aaaa0001'], ['aaaa0002']]);
  });

  it('gives the item to the li and its block to each row of a table in the item', () => {
    const text = '- Text.\n\n  | A | B |\n  |---|---|\n  | 1 | 2 |\n';
    // The blocks are a partition of the lines: the item stops before the row of the header.
    // The block of the header has the header and the line of the separators: two lines.
    const blocks = [
      block('aaaa0001', 'list_item', 'newline', '- Text.\n', 0),
      block('aaaa0002', 'table_row', 'blank', '  | A | B |\n  |---|---|\n', 1),
      block('aaaa0003', 'table_row', 'newline', '  | 1 | 2 |\n', 2)
    ];
    const tokens = annotate(text, blocks);
    const item = (tokens.find((token) => token.type === 'list')!.items as BlockToken[])[0]!;
    const table = (item.tokens as BlockToken[]).find((token) => token.type === 'table')!;

    expect(item.blockIds).toEqual(['aaaa0001']);
    expect(table.rowBlockIds).toEqual([['aaaa0002'], ['aaaa0003']]);
  });

  it('gives one block to a paragraph before an empty line and a heading', () => {
    const text = 'Para.\n\n# Head\n';
    const blocks = [
      block('aaaa0001', 'paragraph', 'newline', 'Para.\n', 0),
      block('aaaa0002', 'heading', 'blank', '# Head\n', 1)
    ];
    const tokens = annotate(text, blocks);

    expect(idsOf(tokens, 'paragraph')).toEqual([['aaaa0001']]);
    expect(idsOf(tokens, 'heading')).toEqual([['aaaa0002']]);
  });

  it('gives the id of an item of many lines, and of the lines after it', () => {
    const text = '- First\n  continued.\n- Second.\n';
    const blocks = [
      block('aaaa0001', 'list_item', 'newline', '- First\n  continued.\n', 0),
      block('aaaa0002', 'list_item', 'newline', '- Second.\n', 1)
    ];
    const list = annotate(text, blocks).find((token) => token.type === 'list')!;

    expect((list.items as BlockToken[]).map((item) => item.blockIds)).toEqual([['aaaa0001'], ['aaaa0002']]);
  });
});
