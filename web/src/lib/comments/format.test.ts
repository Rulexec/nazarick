import {describe, it, expect} from 'vitest';
import type {Comment} from './anchor.js';
import {formatComments} from './format.js';

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 18,
    blockId: 'gscbg2l0',
    quote: 'A popup opens. The popup has a field for the comment',
    before: '',
    after: '',
    text: 'Good!',
    createdAt: '2026-12-05T20:00:00.000Z',
    ...overrides
  };
}

const ITEM = {id: 18, slug: 'todo-web-text-comments'};
const notOrphan = (): boolean => false;

describe('formatComments', () => {
  it('gives the example of the todo, byte for byte', () => {
    const copy = formatComments([makeComment()], ITEM, notOrphan);

    expect(copy).toBe(
      'Item #18 (todo-web-text-comments), block gscbg2l0:\n' +
        '> A popup opens. The popup has a field for the comment\n\n' +
        'Good!\n'
    );
  });

  it('gives the empty text for no comment', () => {
    expect(formatComments([], ITEM, notOrphan)).toBe('');
  });

  it('writes each line of a quote of many lines in the block quote', () => {
    const copy = formatComments([makeComment({quote: 'One\n\nThree'})], ITEM, notOrphan);

    expect(copy).toContain('> One\n>\n> Three');
  });

  it('marks an orphan at the end of the first line', () => {
    const copy = formatComments([makeComment()], ITEM, () => true);

    expect(copy.startsWith('Item #18 (todo-web-text-comments), block gscbg2l0: (orphan)\n')).toBe(true);
  });

  it('omits the slug when the item has none', () => {
    const copy = formatComments([makeComment()], {id: 7, slug: null}, notOrphan);

    expect(copy.startsWith('Item #7, block gscbg2l0:\n')).toBe(true);
  });

  it('separates two comments with an empty line', () => {
    const copy = formatComments(
      [makeComment({id: 'a', text: 'First.'}), makeComment({id: 'b', blockId: 'zzzzzzzz', text: 'Second.\nLine two.'})],
      ITEM,
      notOrphan
    );
    const parts = copy.split('\n\n');

    // Four parts: the first line and the quote of a comment are one text.
    expect(parts).toHaveLength(4);
    expect(parts[0]).toBe(
      'Item #18 (todo-web-text-comments), block gscbg2l0:\n> A popup opens. The popup has a field for the comment'
    );
    expect(parts[1]).toBe('First.');
    expect(parts[2]).toBe(
      'Item #18 (todo-web-text-comments), block zzzzzzzz:\n> A popup opens. The popup has a field for the comment'
    );
    expect(parts[3]).toBe('Second.\nLine two.\n');
  });

  it('keeps the comment with its line breaks in a copy of many comments', () => {
    const copy = formatComments([makeComment({text: 'One\nTwo'})], ITEM, notOrphan);

    expect(copy.endsWith('\n\nOne\nTwo\n')).toBe(true);
  });
});
