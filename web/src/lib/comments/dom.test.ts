import {describe, it, expect, beforeEach} from 'vitest';
import type {Comment} from './anchor.js';
import {
  anchorOfComment,
  anchorOfRange,
  findBlock,
  highlight,
  removeHighlights,
  textNodesOf,
  textOf
} from './dom.js';

/** The element that holds the page in a test. */
let page: HTMLElement;

/** The text node at `index` of the block that holds the element of a selector. */
function textNode(selector: string, index = 0): Text {
  const root = page.querySelector(selector)!.closest('[data-block-ids]')!;
  return textNodesOf(root, root.getAttribute('data-block-ids')!.split(' ')[0]!)[index]!;
}

/** Makes a range from a node to a node. */
function range(from: Node, start: number, to: Node, end: number): Range {
  const result = document.createRange();
  result.setStart(from, start);
  result.setEnd(to, end);
  return result;
}

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 7,
    blockId: 'aaaa0001',
    quote: 'world',
    before: 'Hello ',
    after: '.',
    createdAt: '2026-12-05T20:00:00.000Z',
    text: 'Good!',
    ...overrides
  };
}

beforeEach(() => {
  document.body.innerHTML = '';
  page = document.createElement('div');
  document.body.append(page);
});

describe('textNodesOf', () => {
  it('gives the text nodes of a root, without the text of the nested roots', () => {
    page.innerHTML =
      '<ul><li data-block-ids="item">Parent<ul><li data-block-ids="nested">Child</li></ul></li></ul>';

    const item = page.querySelector('li')!;
    const nested = page.querySelector('li li')!;

    expect(textOf(textNodesOf(item, 'item'))).toBe('Parent');
    expect(textOf(textNodesOf(nested, 'nested'))).toBe('Child');
    // The text of the nested item with the id of its parent: the root of the nested item has not that id.
    expect(textOf(textNodesOf(item, 'nested'))).toBe('ParentChild');
  });

  it('keeps the text of a nested root that has the same block', () => {
    page.innerHTML = '<li data-block-ids="item"><p data-block-ids="item">A paragraph.</p></li>';

    expect(textOf(textNodesOf(page.querySelector('li')!, 'item'))).toBe('A paragraph.');
  });
});

describe('anchorOfRange', () => {
  const HTML = '<p data-block-ids="aaaa0001">Hello <b>world</b>.</p><p data-block-ids="aaaa0002">Second.</p>';

  beforeEach(() => {
    page.innerHTML = HTML;
  });

  it('gives the block, the quote, the offsets and the context of a selection in one root', () => {
    const anchor = anchorOfRange(range(textNode('p', 0), 0, textNode('p', 1), 5), page);

    expect(anchor).toEqual({
      blockId: 'aaaa0001',
      start: 0,
      end: 11,
      quote: 'Hello world',
      before: '',
      after: '.'
    });
  });

  it('gives a quote across two text nodes', () => {
    const anchor = anchorOfRange(range(textNode('p', 0), 4, textNode('p', 1), 5), page);

    expect(anchor?.quote).toBe('o world');
    expect([anchor?.start, anchor?.end]).toEqual([4, 11]);
  });

  it('removes the whitespace at the two ends of the selection', () => {
    const anchor = anchorOfRange(range(textNode('p', 0), 5, textNode('p', 1), 5), page);

    expect(anchor?.quote).toBe('world');
    expect([anchor?.start, anchor?.end]).toEqual([6, 11]);
  });

  it('gives null for a selection in two roots', () => {
    expect(anchorOfRange(range(textNode('p', 0), 0, textNode('p:nth-of-type(2)'), 4), page)).toBeNull();
  });

  it('gives null for a selection outside a root', () => {
    page.innerHTML = '<p>Outside <span data-block-ids="aaaa0001">inside</span>.</p>';
    const nodes = textNodesOf(page.querySelector('p')!, 'x');

    expect(anchorOfRange(range(nodes[0]!, 0, nodes[0]!, 7), page)).toBeNull();
    expect(anchorOfRange(range(nodes[0]!, 0, page.querySelector('span')!, 0), page)).toBeNull();
    expect(anchorOfRange(range(page.querySelector('span')!, 0, page.querySelector('span')!, 0), page)).toBeNull();
  });

  it('does not select the node that ends where the range starts, nor the node that starts where it ends', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001">One</p><p data-block-ids="aaaa0002">Two</p>';
    const nodes = textNodesOf(page, 'aaaa0002');

    // From the start of the second paragraph to its third character.
    const anchor = anchorOfRange(range(nodes[0]!, 0, nodes[0]!, 3), page);
    expect(anchor?.quote).toBe('Two');

    // A range from the end of the first paragraph to the end of the second: only the second is in the range.
    const whole = document.createRange();
    whole.setStart(page.querySelector('p')!, 1);
    whole.setEnd(nodes[0]!, 3);
    expect(anchorOfRange(whole, page)?.quote).toBe('Two');
  });

  it('gives the nested item to a selection in it, not the item that contains it', () => {
    page.innerHTML =
      '<ul><li data-block-ids="item">Parent<ul><li data-block-ids="nested">Child</li></ul></li></ul>';
    const child = textNodesOf(page.querySelector('li li')!, 'nested')[0]!;

    expect(anchorOfRange(range(child, 0, child, 5), page)).toMatchObject({blockId: 'nested', quote: 'Child'});
  });
});

describe('anchorOfComment', () => {
  const HTML = '<p data-block-ids="aaaa0001">Hello <b>world</b>.</p><p data-block-ids="aaaa0002">Second.</p>';

  beforeEach(() => {
    page.innerHTML = HTML;
  });

  it('finds the comment in its block', () => {
    const found = anchorOfComment(page, makeComment());

    expect(found && {start: found.start, end: found.end}).toEqual({start: 6, end: 11});
    expect(found?.root).toBe(page.querySelector('p'));
  });

  it('gives null when the page has no root for the block, and when the text has no occurrence', () => {
    expect(anchorOfComment(page, makeComment({blockId: 'zzzzzzzz'}))).toBeNull();
    expect(anchorOfComment(page, makeComment({quote: 'Changed'}))).toBeNull();
  });

  it('finds the comment when the text before its context changed, with the quote alone', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001">New text! world.</p>';

    expect(anchorOfComment(page, makeComment())).toMatchObject({start: 10, end: 15});
  });
});

describe('findBlock', () => {
  it('gives the root where the block is the first', () => {
    page.innerHTML = '<ul><li data-block-ids="item nested">Parent<ul><li data-block-ids="nested">Child</li></ul></li></ul>';

    expect(findBlock(page, 'nested')?.root).toBe(page.querySelector('li li'));
    expect(findBlock(page, 'item')?.root).toBe(page.querySelector('li'));
    expect(findBlock(page, 'zzzzzzzz')).toBeNull();
  });
});

describe('highlight and removeHighlights', () => {
  it('gives two marks with the same id for a range of two text nodes', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001">Hello <b>world</b>.</p>';
    const nodes = textNodesOf(page.querySelector('p')!, 'aaaa0001');

    highlight(nodes, 3, 8, 'c1');

    const marks = page.querySelectorAll('mark.comment[data-comment-id="c1"]');
    expect(marks).toHaveLength(2);
    expect(marks[0]!.textContent).toBe('lo ');
    expect(marks[1]!.textContent).toBe('wo');
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
    // The text nodes of the block are the same text after the cut.
    expect(textOf(textNodesOf(page.querySelector('p')!, 'aaaa0001'))).toBe('Hello world.');

    removeHighlights(page);

    expect(page.querySelector('mark')).toBeNull();
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
    expect(textOf(textNodesOf(page.querySelector('p')!, 'aaaa0001'))).toBe('Hello world.');
  });

  it('gives two marks one in the other for two highlights one in the other', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001">Hello world.</p>';

    highlight(textNodesOf(page.querySelector('p')!, 'aaaa0001'), 0, 11, 'outer');
    highlight(textNodesOf(page.querySelector('p')!, 'aaaa0001'), 6, 11, 'inner');

    const marks = page.querySelectorAll<HTMLElement>('mark.comment');
    expect([...marks].map((mark) => mark.dataset.commentId)).toEqual(['outer', 'inner']);
    expect(marks[1]!.parentElement).toBe(marks[0]);
    expect(marks[0]!.textContent).toBe('Hello world');

    removeHighlights(page);

    expect(page.querySelector('mark')).toBeNull();
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
  });

  it('puts the class of a provisional highlight on the marks', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001">Hello world.</p>';

    highlight(textNodesOf(page.querySelector('p')!, 'aaaa0001'), 6, 11, 'pending', 'pending');

    expect(page.querySelector('mark.comment.pending[data-comment-id="pending"]')?.textContent).toBe('world');
  });

  it('puts no mark between the cells of a row', () => {
    page.innerHTML = '<table><tr data-block-ids="aaaa0001"><td>One</td>\n<td>Two</td></tr></table>';
    const row = page.querySelector('tr')!;

    highlight(textNodesOf(row, 'aaaa0001'), 0, 7, 'c1');

    expect([...row.querySelectorAll('mark')].map((mark) => mark.textContent)).toEqual(['One', 'Two']);
    expect([...row.children].map((child) => child.tagName)).toEqual(['TD', 'TD']);
  });

  it('puts no mark in a root that has no text node', () => {
    page.innerHTML = '<p data-block-ids="aaaa0001"></p>';

    expect(() => highlight(textNodesOf(page.querySelector('p')!, 'aaaa0001'), 0, 0, 'c1')).not.toThrow();
  });
});
