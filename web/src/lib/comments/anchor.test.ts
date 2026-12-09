import {describe, it, expect} from 'vitest';
import {commentText, contextOf, findAnchor, isCommentList, newCommentId} from './anchor.js';

describe('contextOf', () => {
  it('gives 32 code units before the range and 32 code units after it', () => {
    const text = 'abcdefghijklmnopqrstuvwxyz 0123456789 abcdefghijklmnopqrstuvwxyz 0123456789 end';
    const start = text.indexOf('0123456789');
    const end = start + '0123456789'.length;

    expect(contextOf(text, start, end)).toEqual({
      before: 'abcdefghijklmnopqrstuvwxyz ',
      after: ' abcdefghijklmnopqrstuvwxyz 0123'
    });
  });

  it('gives less at the two ends of the text', () => {
    expect(contextOf('The text.', 0, 3)).toEqual({before: '', after: ' text.'});
    expect(contextOf('The text.', 4, 8)).toEqual({before: 'The ', after: '.'});
    expect(contextOf('The text.', 4, 9)).toEqual({before: 'The ', after: ''});
  });

  it('does not cut a pair of surrogates in the context before the quote', () => {
    // 16 faces (32 code units: a face is one pair of surrogates), a space, the quote. The
    // cut of the context is at the code unit 1: it is inside the first face. The context
    // starts after that face.
    const text = `${'😀'.repeat(16)} QUOTE`;

    const {before} = contextOf(text, 33, 38);

    expect(before).toBe(`${'😀'.repeat(15)} `);
  });

  it('does not cut a pair of surrogates in the context after the quote', () => {
    // The quote, a space, 16 faces. The cut of the context is between the two code units of
    // the sixteenth face: the context stops before that face.
    const text = `QUOTE ${'😀'.repeat(16)}`;

    const {after} = contextOf(text, 0, 5);

    expect(after).toBe(` ${'😀'.repeat(15)}`);
  });
});

describe('findAnchor', () => {
  const text = 'One the word. Two the word. Three the word.';

  it('gives null for an empty quote and for a quote that is not in the text', () => {
    expect(findAnchor(text, '', '', '')).toBeNull();
    expect(findAnchor(text, 'Four', '', '')).toBeNull();
  });

  it('takes the occurrence that agrees with the context', () => {
    // The occurrences are at the offsets 4, 18 and 34.
    expect(findAnchor(text, 'the word', 'Two ', '. Three')).toEqual({start: 18, end: 26});
    expect(findAnchor(text, 'the word', 'One ', '. Two')).toEqual({start: 4, end: 12});
    expect(findAnchor(text, 'the word', 'Two ', '. Three the')).toEqual({start: 18, end: 26});
  });

  it('falls back to the quote alone when the context changed', () => {
    // The text before the second occurrence changed: the quote alone is at the first occurrence.
    expect(findAnchor(text, 'the word', 'Changed ', ' Three')).toEqual({start: 4, end: 12});
    // The text after the first occurrence changed: no occurrence agrees, the first one wins.
    expect(findAnchor(text, 'the word', 'One ', ' Changed')).toEqual({start: 4, end: 12});
  });

  it('takes the first occurrence when there is no context', () => {
    expect(findAnchor(text, 'the word', '', '')).toEqual({start: 4, end: 12});
  });

  it('uses the context on one side only', () => {
    expect(findAnchor(text, 'word', 'Two the ', '')).toEqual({start: 22, end: 26});
    expect(findAnchor(text, 'Two', '', ' the')).toEqual({start: 14, end: 17});
  });

  it('finds a comment after a change of the text before its context', () => {
    // The block was "Alpha beta gamma QUOTE omega." and the text near the quote changed.
    const stored = {quote: 'QUOTE', before: 'lpha beta gamma ', after: ' omega.'};
    const changed = 'A new text. beta gamma QUOTE omega.';

    expect(findAnchor(changed, stored.quote, stored.before, stored.after)).toEqual({start: 23, end: 28});
    expect(findAnchor(changed, stored.quote, stored.before, '')).toEqual({start: 23, end: 28});
  });

  it('gives null after a change of the quote', () => {
    const stored = {quote: 'QUOTE', before: 'gamma ', after: ' omega'};
    const changed = 'Alpha beta gamma quote omega.';

    expect(findAnchor(changed, stored.quote, stored.before, stored.after)).toBeNull();
  });
});

describe('commentText', () => {
  it('trims the text and makes its line breaks LF', () => {
    expect(commentText('  Good! \n')).toEqual({text: 'Good!', error: null});
    expect(commentText('One\r\nTwo\rThree')).toEqual({text: 'One\nTwo\nThree', error: null});
  });

  it('gives an error for an empty text', () => {
    expect(commentText('   \n ')).toEqual({text: '', error: 'The comment is empty.'});
  });

  it('gives an error for an empty line', () => {
    expect(commentText('One\n\nTwo')).toEqual({text: 'One\n\nTwo', error: 'A comment has no empty line.'});
    expect(commentText('One\n  \nTwo').error).toBe('A comment has no empty line.');
  });
});

describe('newCommentId', () => {
  it('gives two different texts', () => {
    expect(newCommentId()).not.toBe(newCommentId());
    expect(newCommentId().length).toBeGreaterThan(8);
  });
});

describe('isCommentList', () => {
  it('refuses a text that is not a list of comments', () => {
    expect(isCommentList('[]')).toBe(false);
    expect(isCommentList([{id: 'a'}])).toBe(false);
    expect(isCommentList([])).toBe(true);
  });

  it('accepts a comment with the fields of the model', () => {
    const comment = {
      id: 'c1',
      itemId: 18,
      blockId: 'gscbg2l0',
      quote: 'A popup opens.',
      before: '',
      after: '',
      text: 'Good!',
      createdAt: '2026-12-05T20:00:00.000Z'
    };

    expect(isCommentList([comment])).toBe(true);
    expect(isCommentList([{...comment, itemId: '18'}])).toBe(false);
  });
});
