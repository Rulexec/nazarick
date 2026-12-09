import {describe, it, expect} from 'vitest';
import type {BlockKind} from '../api/schemas.js';
import {makeBlock} from '../../stores/testHelpers.js';
import {hasMermaidBlock, isMermaidBlock, mermaidSource} from './detect.js';

/** A block with a kind and a Markdown, not phantom. */
function blockOf(kind: BlockKind, markdown: string): ReturnType<typeof makeBlock> {
  return makeBlock({kind, markdown});
}

const FLOWCHART = 'flowchart LR\n    A --> B';

describe('mermaidSource: the Mermaid blocks', () => {
  it('gives the lines between two backtick fences', () => {
    const block = blockOf('code_block', `\
\`\`\`mermaid
${FLOWCHART}
\`\`\`
`);

    expect(isMermaidBlock(block)).toBe(true);
    expect(mermaidSource(block)).toBe(FLOWCHART);
  });

  it('accepts a fence of tildes with 4 characters, and the same fence at the end', () => {
    const block = blockOf('code_block', `~~~~mermaid
${FLOWCHART}
~~~~
`);

    expect(mermaidSource(block)).toBe(FLOWCHART);
  });

  it('ignores the case of the info string, and the spaces around it', () => {
    const block = blockOf('code_block', '```   MERMAID   \ngraph TD\n  A\n```\n');

    expect(mermaidSource(block)).toBe('graph TD\n  A');
  });

  it('reads a diagram in a blockquote, without the marks of the quote', () => {
    const block = blockOf('quote', `> \`\`\`mermaid
> ${FLOWCHART.split('\n').join('\n> ')}
> \`\`\`
`);

    expect(isMermaidBlock(block)).toBe(true);
    expect(mermaidSource(block)).toBe(FLOWCHART);
  });

  it('gives the lines to the end when the fence is not closed', () => {
    const block = blockOf('code_block', '```mermaid\ngraph TD\n  A\n');

    expect(mermaidSource(block)).toBe('graph TD\n  A');
  });

  it('gives an empty source for an empty diagram', () => {
    const block = blockOf('code_block', '```mermaid\n```\n');

    expect(mermaidSource(block)).toBe('');
  });
});

describe('mermaidSource: the blocks that are not Mermaid blocks', () => {
  it.each([
    ['paragraph', 'The text.'],
    ['paragraph', '```mermaid\ngraph TD\n```\n'],
    ['heading', '# ```mermaid'],
    ['list_item', `- Step:
  \`\`\`mermaid
  ${FLOWCHART.split('\n').join('\n  ')}
  \`\`\`
`],
    ['html', '<!-- ```mermaid -->'],
    ['table_row', '| a | b |\n|---|---|'],
    ['math', '$$\n```mermaid\n$$']
  ])('gives null for a block %s', (kind, markdown) => {
    expect(mermaidSource(blockOf(kind as BlockKind, markdown))).toBeNull();
  });

  it.each([
    ['```\ngraph TD\n```\n'],
    ['```mermaid title=The graph\ngraph TD\n```\n'],
    ['```mermaidjs\ngraph TD\n```\n'],
    ['```Mermaid.\ngraph TD\n```\n'],
    ['```dot\ndigraph G\n```\n'],
    ['```rust\nfn main() {}\n```\n'],
    ['Some text, then a fence:\n```mermaid\ngraph TD\n```\n'],
    ['    ```mermaid\ngraph TD\n    ```\n']
  ])('gives null for the Markdown %j', (markdown) => {
    expect(mermaidSource(blockOf('code_block', markdown))).toBeNull();
  });
});

describe('hasMermaidBlock', () => {
  it('is false with no block and with no Mermaid block', () => {
    expect(hasMermaidBlock([])).toBe(false);
    expect(hasMermaidBlock([blockOf('paragraph', 'The text.')])).toBe(false);
  });

  it('is true when one block of the list is a Mermaid block', () => {
    const blocks = [
      blockOf('paragraph', 'The text.'),
      blockOf('code_block', `\`\`\`mermaid\n${FLOWCHART}\n\`\`\`\n`)
    ];

    expect(hasMermaidBlock(blocks)).toBe(true);
  });
});
