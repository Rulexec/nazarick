import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import type {Comment} from './anchor.js';
import {
  commentItemIds,
  commentsKey,
  readComments,
  removeAllComments,
  removeComments,
  writeComments
} from './storage.js';
import {writeJson, writePref} from '../../util/prefs.js';

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 7,
    blockId: 'block-1',
    quote: 'text',
    before: 'The ',
    after: '.',
    text: 'Good!',
    createdAt: '2026-12-05T20:00:00.000Z',
    ...overrides
  };
}

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('commentsKey', () => {
  it('has the prefix of the comments and the id of the item', () => {
    expect(commentsKey(18)).toBe('comments.18');
  });
});

describe('readComments and writeComments', () => {
  it('writes the comments under nazarick.comments.<id> and reads them', () => {
    const comments = [makeComment(), makeComment({id: 'c2', text: 'Second'})];
    writeComments(18, comments);
    expect(localStorage.getItem('nazarick.comments.18')).toBe(JSON.stringify(comments));
    expect(readComments(18)).toEqual(comments);
  });

  it('gives an empty list when the item has no key', () => {
    expect(readComments(18)).toEqual([]);
  });

  it('gives an empty list for a key that is absent or whose value has another form', () => {
    writePref('comments.18', 'not json');
    expect(readComments(18)).toEqual([]);
    writeJson('comments.19', {a: 1});
    expect(readComments(19)).toEqual([]);
    writeJson('comments.20', [{id: 'c1'}]);
    expect(readComments(20)).toEqual([]);
    writeJson('comments.21', [makeComment(), 'a text']);
    expect(readComments(21)).toEqual([]);
  });

  it('gives an empty list when the storage is not available', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('SecurityError');
    });
    expect(readComments(18)).toEqual([]);
  });

  it('replaces the comments of the item and leaves the other items', () => {
    writeComments(18, [makeComment()]);
    writeComments(19, [makeComment({itemId: 19})]);
    writeComments(18, [makeComment({id: 'c9'})]);
    expect(readComments(18)).toEqual([makeComment({id: 'c9'})]);
    expect(readComments(19)).toEqual([makeComment({itemId: 19})]);
  });
});

describe('writeComments with no comment', () => {
  it('removes the key of the item', () => {
    writeComments(18, [makeComment()]);
    writeComments(18, []);
    expect(localStorage.getItem('nazarick.comments.18')).toBeNull();
  });
});

describe('removeComments', () => {
  it('removes the key of the item and does nothing when the key is absent', () => {
    writeComments(18, [makeComment()]);
    writeComments(19, [makeComment({itemId: 19})]);
    removeComments(18);
    expect(localStorage.getItem('nazarick.comments.18')).toBeNull();
    expect(readComments(19)).toHaveLength(1);
    expect(() => removeComments(18)).not.toThrow();
  });
});

describe('commentItemIds', () => {
  it('gives the ids of the items that have a key, the smallest first', () => {
    writeComments(22, [makeComment({itemId: 22})]);
    writeComments(7, [makeComment()]);
    writeComments(300, [makeComment({itemId: 300})]);
    writePref('view', 'page');
    expect(commentItemIds()).toEqual([7, 22, 300]);
  });

  it('leaves out a key whose text is not the id of an item', () => {
    writeComments(7, [makeComment()]);
    writePref('comments.abc', '[]');
    writePref('comments.0', '[]');
    writePref('comments.-3', '[]');
    writePref('comments.07', '[]');
    writePref('comments.', '[]');
    writePref('comments', '[]');
    writePref('comments.1.5', '[]');
    writePref('comments.18x', '[]');
    expect(commentItemIds()).toEqual([7]);
  });

  it('gives an empty list when no item has a key', () => {
    expect(commentItemIds()).toEqual([]);
  });
});

describe('removeAllComments', () => {
  it('removes the key of each item, and the other values stay', () => {
    writeComments(7, [makeComment()]);
    writeComments(18, [makeComment({itemId: 18})]);
    writePref('view', 'page');
    writeJson('list', ['a']);
    removeAllComments();
    expect(commentItemIds()).toEqual([]);
    expect(localStorage.getItem('nazarick.view')).toBe('page');
    expect(localStorage.getItem('nazarick.list')).toBe('["a"]');
  });
});
