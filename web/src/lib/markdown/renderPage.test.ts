import { describe, it, expect } from 'vitest';
import type { BlockView, BlockKind, Gap } from '../api/schemas.js';
import {
  blockSeparator,
  pageTextWithMarks,
  renderBlocks,
  renderGroups,
  renderSegments
} from './renderPage.js';
import type { Group, Segment } from './renderPage.js';
import nestedList from './fixtures/nested-list.md?raw';
import tableTwoBodyRows from './fixtures/table-two-body-rows.md?raw';
import blockquoteTwoParagraphs from './fixtures/blockquote-two-paragraphs.md?raw';
import twoParagraphs from './fixtures/two-paragraphs.md?raw';
import listInBlockquote from './fixtures/list-in-blockquote.md?raw';

const AT = '2026-12-02T10:00:00.000Z';

/**
 * A block of a page, by hand. The gate is `null` and the block is not phantom, except when the
 * test says otherwise.
 */
function block(
  id: string,
  position: number,
  kind: BlockKind,
  gap: Gap,
  markdown: string,
  flags: Partial<Pick<BlockView, 'gate' | 'phantom' | 'phantom_for_you'>> = {}
): BlockView {
  return {
    id,
    position,
    kind,
    gap_before: gap,
    markdown,
    gate: flags.gate ?? null,
    origin: { human: true },
    phantom: flags.phantom ?? false,
    phantom_for_you: flags.phantom_for_you ?? false,
    created_at: AT,
    updated_at: AT
  };
}

/**
 * The blocks of each fixture, as `parse_blocks` of `nazarick-core` cuts the fixture. The
 * golden file is `render_blocks` of these blocks.
 */
const PAGES: { name: string; golden: string; blocks: BlockView[] }[] = [
  {
    name: 'two-paragraphs',
    golden: twoParagraphs,
    blocks: [
      block('aaaaaa01', 0, 'paragraph', 'blank', 'The first paragraph states the problem.\n'),
      block('aaaaaa02', 1, 'paragraph', 'blank', 'The second paragraph states the solution.\n')
    ]
  },
  {
    name: 'nested-list',
    golden: nestedList,
    blocks: [
      block('aaaaaa01', 0, 'list_item', 'blank', '- The parent item.\n'),
      block('aaaaaa02', 1, 'list_item', 'newline', '  - The first child item.\n    A continuation line of the first child.\n'),
      block('aaaaaa03', 2, 'list_item', 'newline', '  - The second child item.\n'),
      block('aaaaaa04', 3, 'list_item', 'newline', '- The second parent item.\n'),
      block('aaaaaa05', 4, 'list_item', 'newline', '  - A child of the second parent.\n'),
      block('aaaaaa06', 5, 'paragraph', 'blank', 'Text after the list.\n')
    ]
  },
  {
    name: 'table-two-body-rows',
    golden: tableTwoBodyRows,
    blocks: [
      block('aaaaaa01', 0, 'table_row', 'blank', '| Kind | Description | Status |\n|------|-------------|--------|\n'),
      block('aaaaaa02', 1, 'table_row', 'newline', '| task | A unit of work | open |\n'),
      block('aaaaaa03', 2, 'table_row', 'newline', '| doc | A document | draft |\n'),
      block('aaaaaa04', 3, 'paragraph', 'blank', 'Text after the table.\n')
    ]
  },
  {
    name: 'blockquote-two-paragraphs',
    golden: blockquoteTwoParagraphs,
    blocks: [
      block(
        'aaaaaa01',
        0,
        'quote',
        'blank',
        '> The first paragraph of the blockquote.\n> A second line, then a lazy continuation line\nwithout the marker.\n'
      ),
      block('aaaaaa02', 1, 'quote', 'quote', '> The second paragraph of the blockquote.\n')
    ]
  },
  {
    name: 'list-in-blockquote',
    golden: listInBlockquote,
    blocks: [
      block('aaaaaa01', 0, 'quote', 'blank', '> - The first item in the blockquote.\n>   A continuation line.\n'),
      block('aaaaaa02', 1, 'quote', 'newline', '> - The second item in the blockquote.\n'),
      block('aaaaaa03', 2, 'quote', 'blank', '> A paragraph, then a list:\n'),
      block('aaaaaa04', 3, 'quote', 'blank', '> - the first item\n'),
      block('aaaaaa05', 4, 'quote', 'newline', '> - the second item\n'),
      block('aaaaaa06', 5, 'paragraph', 'blank', 'Text after the blockquotes.\n')
    ]
  }
];

/**
 * The concatenation of the groups: the Markdown of each group without its last line break,
 * with the separator of the first block of each group after the first, and one line break at
 * the end.
 */
function joinGroups(groups: Group[], blocks: BlockView[]): string {
  let text = '';
  groups.forEach((group, index) => {
    if (index > 0) {
      const first = blocks.find((candidate) => candidate.id === group.blockIds[0]);
      expect(first).toBeDefined();
      text += blockSeparator(first!.gap_before);
    }
    text += group.markdown.replace(/\n$/, '');
  });
  return text === '' ? '' : `${text}\n`;
}

describe('renderBlocks', () => {
  it.each(PAGES)('gives the golden file of $name', ({ golden, blocks }) => {
    expect(renderBlocks(blocks)).toBe(golden);
  });

  it('puts the separator of the gap before each block after the first', () => {
    const blocks = [
      block('aaaaaa01', 0, 'paragraph', 'newline', 'First.\n'),
      block('aaaaaa02', 1, 'quote', 'quote', '> Second.\n'),
      block('aaaaaa03', 2, 'heading', 'blank', '## Title\n'),
      block('aaaaaa04', 3, 'paragraph', 'newline', 'Third.\n')
    ];
    expect(renderBlocks(blocks)).toBe('First.\n>\n> Second.\n\n## Title\nThird.\n');
  });

  it('removes the line breaks at the end of the markup and ends with one line break', () => {
    const blocks = [block('aaaaaa01', 0, 'paragraph', 'blank', 'Text.\n\n\n')];
    expect(renderBlocks(blocks)).toBe('Text.\n');
    const two = [
      block('aaaaaa01', 0, 'paragraph', 'blank', 'One.\n\n\n'),
      block('aaaaaa02', 1, 'paragraph', 'newline', 'Two.\n\n')
    ];
    expect(renderBlocks(two)).toBe('One.\nTwo.\n');
  });

  it('does not use the gap of the first block', () => {
    expect(renderBlocks([block('aaaaaa01', 0, 'quote', 'quote', '> Text.\n')])).toBe('> Text.\n');
  });

  it('gives the empty string when there is no block', () => {
    expect(renderBlocks([])).toBe('');
  });
});

describe('renderGroups', () => {
  it.each(PAGES)('gives one group for $name, whose Markdown is the page', ({ golden, blocks }) => {
    const groups = renderGroups(blocks);
    // No fixture has a phantom block: the whole page is one group, with one segment of text.
    expect(groups).toHaveLength(1);
    expect(groups[0]).toEqual({
      markdown: golden,
      blockIds: blocks.map((b) => b.id),
      phantom: false,
      gates: [],
      segments: [
        {type: 'text', markdown: golden.replace(/\n$/, ''), blockIds: blocks.map((b) => b.id), gap: ''}
      ]
    });
    // The concatenation of the groups is still `renderBlocks` of the page.
    expect(joinGroups(groups, blocks)).toBe(renderBlocks(blocks));
  });

  it('gives no group when there is no block', () => {
    expect(renderGroups([])).toEqual([]);
  });

  it('gives three groups for a phantom item in the middle of a list', () => {
    const blocks = [
      block('aaaaaa01', 0, 'list_item', 'blank', '- a\n'),
      block('aaaaaa02', 1, 'list_item', 'newline', '- b\n', {
        gate: 'g1',
        phantom: true,
        phantom_for_you: true
      }),
      block('aaaaaa03', 2, 'list_item', 'newline', '- c\n')
    ];
    const groups = renderGroups(blocks);
    // One group before, the phantom item, one group after.
    expect(groups.map((group) => group.blockIds)).toEqual([
      ['aaaaaa01'],
      ['aaaaaa02'],
      ['aaaaaa03']
    ]);
    expect(groups.map((group) => group.phantom)).toEqual([false, true, false]);
    expect(groups.map((group) => group.markdown)).toEqual(['- a\n', '- b\n', '- c\n']);
    expect(groups.flatMap((group) => group.gates)).toEqual(['g1']);
    expect(joinGroups(groups, blocks)).toBe(renderBlocks(blocks));
  });

  it('gives two groups when the phantom block is at an end', () => {
    const blocks = [
      block('aaaaaa01', 0, 'paragraph', 'blank', 'First.\n'),
      block('aaaaaa02', 1, 'paragraph', 'blank', 'Second.\n', {
        gate: 'g1',
        phantom: true,
        phantom_for_you: true
      })
    ];
    const groups = renderGroups(blocks);
    expect(groups.map((group) => group.blockIds)).toEqual([['aaaaaa01'], ['aaaaaa02']]);
    expect(groups.map((group) => group.phantom)).toEqual([false, true]);
    expect(joinGroups(groups, blocks)).toBe(renderBlocks(blocks));
  });

  it('marks a group phantom and lists the gates of its phantom blocks without duplicates', () => {
    const blocks = [
      block('aaaaaa01', 0, 'list_item', 'blank', '- a\n', { gate: 'g1', phantom: true, phantom_for_you: true }),
      block('aaaaaa02', 1, 'list_item', 'newline', '- b\n'),
      block('aaaaaa03', 2, 'list_item', 'newline', '- c\n', { gate: 'g1', phantom: true, phantom_for_you: true }),
      block('aaaaaa04', 3, 'list_item', 'newline', '- d\n', { gate: 'g2', phantom: true, phantom_for_you: true }),
      block('aaaaaa05', 4, 'paragraph', 'blank', 'Text.\n', { gate: 'old' })
    ];
    const groups = renderGroups(blocks);
    // One group per run of blocks with the same `phantom` flag.
    expect(groups.map((group) => group.blockIds)).toEqual([
      ['aaaaaa01'],
      ['aaaaaa02'],
      ['aaaaaa03', 'aaaaaa04'],
      ['aaaaaa05']
    ]);
    expect(groups[0]).toEqual({
      markdown: '- a\n',
      blockIds: ['aaaaaa01'],
      phantom: true,
      gates: ['g1'],
      segments: [{type: 'text', markdown: '- a', blockIds: ['aaaaaa01'], gap: ''}]
    });
    expect(groups[1]).toEqual({
      markdown: '- b\n',
      blockIds: ['aaaaaa02'],
      phantom: false,
      gates: [],
      segments: [{type: 'text', markdown: '- b', blockIds: ['aaaaaa02'], gap: ''}]
    });
    expect(groups[2]).toEqual({
      markdown: '- c\n- d\n',
      blockIds: ['aaaaaa03', 'aaaaaa04'],
      phantom: true,
      gates: ['g1', 'g2'],
      segments: [{type: 'text', markdown: '- c\n- d', blockIds: ['aaaaaa03', 'aaaaaa04'], gap: ''}]
    });
    // A block with a gate that is not open is not phantom.
    expect(groups[3]).toEqual({
      markdown: 'Text.\n',
      blockIds: ['aaaaaa05'],
      phantom: false,
      gates: [],
      segments: [{type: 'text', markdown: 'Text.', blockIds: ['aaaaaa05'], gap: ''}]
    });
    expect(joinGroups(groups, blocks)).toBe(renderBlocks(blocks));
  });
});

describe('pageTextWithMarks', () => {
  it('adds the line of the gate after each phantom block and before the separator', () => {
    const blocks = [
      block('aaaaaa01', 0, 'paragraph', 'blank', 'First.\n'),
      block('aaaaaa02', 1, 'quote', 'quote', '> Phantom.\n', { gate: 'g1', phantom: true, phantom_for_you: true }),
      block('aaaaaa03', 2, 'heading', 'blank', '## Title\n', { gate: 'g2', phantom: true, phantom_for_you: true }),
      block('aaaaaa04', 3, 'paragraph', 'newline', 'Last.\n')
    ];
    expect(pageTextWithMarks(blocks)).toBe(
      'First.\n>\n> Phantom.\n<!-- gate: g1 -->\n\n## Title\n<!-- gate: g2 -->\nLast.\n'
    );
  });

  it('is the page without its marks when no block is phantom', () => {
    for (const { blocks } of PAGES) {
      expect(pageTextWithMarks(blocks)).toBe(renderBlocks(blocks));
    }
  });

  it('gives the empty string when there is no block', () => {
    expect(pageTextWithMarks([])).toBe('');
  });
});

/** The concatenation of the segments: the separator and the Markdown of each, and one line break at the end. */
function joinSegments(segments: Segment[]): string {
  const text = segments.map((segment) => segment.gap + segment.markdown).join('');
  return text === '' ? '' : `${text}\n`;
}

describe('renderSegments', () => {
  const FLOWCHART = 'flowchart LR\n    A --> B';
  const FENCE = '```';
  const diagram = 'aaaaaa02';

  /** A page with a Mermaid block between two paragraphs. */
  const PAGE: BlockView[] = [
    block('aaaaaa01', 0, 'paragraph', 'blank', 'First.\n'),
    block(diagram, 1, 'code_block', 'blank', `${FENCE}mermaid\n${FLOWCHART}\n${FENCE}\n`),
    block('aaaaaa03', 2, 'paragraph', 'newline', 'Last.\n')
  ];

  it('gives no segment when there is no block', () => {
    expect(renderSegments([], false)).toEqual([]);
  });

  it.each(PAGES)('gives one segment of text for $name, which has no Mermaid block', ({ blocks }) => {
    const segments = renderSegments(blocks, false);

    expect(segments).toHaveLength(1);
    expect(segments[0]!.type).toBe('text');
    expect(segments[0]!.gap).toBe('');
    expect(joinSegments(segments)).toBe(renderBlocks(blocks));
  });

  it('cuts the page at the Mermaid block: text, diagram, text', () => {
    const segments = renderSegments(PAGE, false);

    expect(segments).toEqual([
      {type: 'text', markdown: 'First.', blockIds: ['aaaaaa01'], gap: ''},
      {
        type: 'diagram',
        blockId: diagram,
        source: FLOWCHART,
        markdown: `${FENCE}mermaid\n${FLOWCHART}\n${FENCE}`,
        gap: '\n\n',
        phantom: false,
        gate: null
      },
      // The third segment starts with the gap of the block after the diagram.
      {type: 'text', markdown: 'Last.', blockIds: ['aaaaaa03'], gap: '\n'}
    ]);
    expect(joinSegments(segments)).toBe(renderBlocks(PAGE));
  });

  it('puts two Mermaid blocks that follow each other in two segments', () => {
    const blocks: BlockView[] = [
      block('aaaaaa01', 0, 'code_block', 'blank', `${FENCE}mermaid\ngraph TD\n${FENCE}\n`),
      block('aaaaaa02', 1, 'quote', 'newline', `> ${FENCE}mermaid\n> graph LR\n> ${FENCE}\n`),
      block('aaaaaa03', 2, 'paragraph', 'blank', 'Last.\n')
    ];

    const segments = renderSegments(blocks, false);

    expect(segments.map((segment) => segment.type)).toEqual(['diagram', 'diagram', 'text']);
    expect(segments.map((segment) => segment.gap)).toEqual(['', '\n', '\n\n']);
    expect(segments[0]).toMatchObject({type: 'diagram', source: 'graph TD'});
    expect(segments[1]).toMatchObject({type: 'diagram', source: 'graph LR'});
    expect(joinSegments(segments)).toBe(renderBlocks(blocks));
  });

  it('adds the line of the gate after a phantom block with the marks, and not without them', () => {
    const blocks: BlockView[] = [
      block('aaaaaa01', 0, 'paragraph', 'blank', 'First.\n', {gate: 'g1', phantom: true, phantom_for_you: true}),
      block(diagram, 1, 'code_block', 'blank', `${FENCE}mermaid\n${FLOWCHART}\n${FENCE}\n`, {
        gate: 'g2',
        phantom: true,
        phantom_for_you: true
      })
    ];

    const withMarks = renderSegments(blocks, true);
    const without = renderSegments(blocks, false);

    expect(withMarks[0]).toEqual({
      type: 'text',
      markdown: 'First.\n<!-- gate: g1 -->',
      blockIds: ['aaaaaa01'],
      gap: ''
    });
    expect(withMarks[1]).toEqual({
      type: 'diagram',
      blockId: diagram,
      source: FLOWCHART,
      markdown: `${FENCE}mermaid\n${FLOWCHART}\n${FENCE}\n<!-- gate: g2 -->`,
      gap: '\n\n',
      phantom: true,
      gate: 'g2'
    });
    expect(without[0]).toMatchObject({type: 'text', markdown: 'First.'});
    expect(without[1]).toMatchObject({type: 'diagram', markdown: `${FENCE}mermaid\n${FLOWCHART}\n${FENCE}`});
    expect(joinSegments(withMarks)).toBe(pageTextWithMarks(blocks));
    expect(joinSegments(without)).toBe(renderBlocks(blocks));
  });

  it('gives the segments of each group, and the gap of the first block of a group is empty', () => {
    const blocks: BlockView[] = [...PAGE, block('aaaaaa04', 3, 'paragraph', 'blank', 'Ghost.\n', {gate: 'g1', phantom: true})];

    // One group for the three blocks that are not phantom, one for the phantom block.
    const groups = renderGroups(blocks);

    expect(groups.map((group) => group.blockIds)).toEqual([
      ['aaaaaa01', diagram, 'aaaaaa03'],
      ['aaaaaa04']
    ]);
    expect(groups[0]!.segments).toEqual(renderSegments(PAGE, false));
    expect(groups[1]!.segments).toEqual([
      {type: 'text', markdown: 'Ghost.', blockIds: ['aaaaaa04'], gap: ''}
    ]);
  });
});
