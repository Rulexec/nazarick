import {describe, it, expect} from 'vitest';
import type {BlockView} from '../api/schemas.js';
import {renderMarkdown} from './renderMarkdown.js';
import {renderMarkdownWithBlocks} from './renderMarkdownBlocks.js';
import {renderPieces} from './renderPage.js';

const AT = '2026-12-02T10:00:00.000Z';

/** A block of a page, by hand: the gate is `null` and the block is not phantom. */
function block(id: string, kind: BlockView['kind'], gap: BlockView['gap_before'], markdown: string): BlockView {
  return {
    id,
    position: 0,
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

const PAGE = '# Title\n\nFirst **paragraph**.\n\n- Item one.\n- Item two.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n> Quoted.\n';
const BLOCKS: BlockView[] = [
  block('aaaa0001', 'heading', 'newline', '# Title\n'),
  block('aaaa0002', 'paragraph', 'blank', 'First **paragraph**.\n'),
  block('aaaa0003', 'list_item', 'blank', '- Item one.\n'),
  block('aaaa0004', 'list_item', 'newline', '- Item two.\n'),
  block('aaaa0005', 'table_row', 'blank', '| A | B |\n|---|---|\n'),
  block('aaaa0007', 'table_row', 'newline', '| 1 | 2 |\n'),
  block('aaaa0008', 'quote', 'blank', '> Quoted.\n')
];

/** The HTML with the ids of the blocks of the page of the test. */
function html(): string {
  return renderMarkdownWithBlocks(PAGE, renderPieces(BLOCKS, false));
}

/** The HTML without the attributes `data-block-ids`. */
function withoutIds(markup: string): string {
  return markup.replace(/ data-block-ids="[^"]*"/g, '');
}

describe('renderMarkdownWithBlocks', () => {
  it('puts the attribute on each element of a block', () => {
    const markup = html();

    expect(markup).toContain('<h1 data-block-ids="aaaa0001">Title</h1>');
    expect(markup).toContain('<p data-block-ids="aaaa0002">First <strong>paragraph</strong>.</p>');
    expect(markup).toContain('<li data-block-ids="aaaa0003">Item one.</li>');
    expect(markup).toContain('<li data-block-ids="aaaa0004">Item two.</li>');
    expect(markup).toContain('<tr data-block-ids="aaaa0005">\n<th>A</th>');
    expect(markup).toContain('<tr data-block-ids="aaaa0007">\n<td>1</td>');
    expect(markup).toContain('<p data-block-ids="aaaa0008">Quoted.</p>');
  });

  it('gives the HTML of renderMarkdown plus the attributes', () => {
    expect(withoutIds(html())).toBe(renderMarkdown(PAGE));
  });

  it('gives the HTML of the default function when the pieces are absent', () => {
    expect(renderMarkdownWithBlocks(PAGE, [])).not.toContain('data-block-ids');
    expect(withoutIds(renderMarkdownWithBlocks(PAGE, []))).toBe(renderMarkdown(PAGE));
  });

  it('keeps rule 1: the raw HTML of a block is text, in a span with the attribute', () => {
    const text = '<script>alert(1)</script>\n';
    const markup = renderMarkdownWithBlocks(text, renderPieces([block('bbbb0001', 'html', 'newline', text)], false));

    expect(markup).toBe('<span data-block-ids="bbbb0001">&lt;script&gt;alert(1)&lt;/script&gt;</span>\n');
  });

  it('keeps rule 2: a link with an unsafe scheme is text', () => {
    const text = 'See [a site](javascript:alert(1)).\n';
    const markup = renderMarkdownWithBlocks(text, renderPieces([block('bbbb0001', 'paragraph', 'newline', text)], false));

    expect(markup).toBe('<p data-block-ids="bbbb0001">See a site.</p>\n');
  });

  it('gives an empty string for an empty text', () => {
    expect(renderMarkdownWithBlocks('', [])).toBe('');
  });
});
