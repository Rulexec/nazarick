import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {AppStore} from './AppStore.js';
import type {Comment} from '../lib/comments/anchor.js';
import {
  browserNavigatesTo,
  createTestApp,
  flush,
  makeBlock,
  makeItem,
  setBrowserUrl,
  waitFor,
  type FalseApi
} from './testHelpers.js';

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

/** The selection of a new comment. */
const SELECTION = {blockId: 'block-2', quote: 'fox', before: 'quick ', after: ' jumps', start: 4, end: 7};

/** Two blocks of text for the item of a test. */
const TWO_BLOCKS = [
  makeBlock({id: 'block-1', markdown: 'The text.'}),
  makeBlock({id: 'block-2', position: 1, markdown: 'A second block.'})
];

/** The comments of an item in the storage, as the store writes them. */
function stored(itemId: number): unknown {
  return JSON.parse(localStorage.getItem(`nazarick.comments.${itemId}`) ?? 'null');
}

describe('ItemCommentsStore', () => {
  let app: AppStore;
  let api: FalseApi;

  beforeEach(() => {
    setBrowserUrl('/');
    localStorage.clear();
    ({app, api} = createTestApp());
    // The router listens to the browser: the test simulates the button Back.
    app.router.start();
  });

  afterEach(() => {
    app.dispose();
  });

  it('starts empty, with no item', () => {
    const store = app.itemComments;

    expect(store.comments).toEqual([]);
    expect(store.count).toBe(0);
    expect(store.pending).toBeNull();
    expect(store.popupPoint).toBeNull();
    expect(store.orphans).toEqual([]);
    expect(store.copyText).toBe('');
  });

  it('reads the comments of the item, and the comments of another item when the item changes', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    localStorage.setItem('nazarick.comments.8', JSON.stringify([makeComment({id: 'c8', itemId: 8})]));
    const store = app.itemComments;

    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);
    expect(store.comments[0]?.id).toBe('c1');

    app.itemRoute.open('8');
    await waitFor(() => store.comments[0]?.id === 'c8');
  });

  it('gives no comment when the storage holds another form', async () => {
    localStorage.setItem('nazarick.comments.7', '{"a":1}');
    const store = app.itemComments;

    app.itemRoute.open('7');
    await waitFor(() => app.item.item !== null);

    expect(store.comments).toEqual([]);
  });

  it('closes the popup when the item goes away', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => app.item.item !== null);
    store.startFromSelection(SELECTION, {x: 10, y: 20});

    browserNavigatesTo('/');

    expect(app.item.item).toBeNull();
    expect(store.pending).toBeNull();
    expect(store.popupPoint).toBeNull();
    expect(store.comments).toEqual([]);
  });

  it('saves a new comment on the selection and writes the storage', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => app.item.item !== null);

    store.startFromSelection(SELECTION, {x: 10, y: 20});
    expect(store.pending).toEqual(SELECTION);

    store.saveNew('  Nice!\n ');

    expect(store.count).toBe(1);
    expect(store.comments[0]).toMatchObject({
      itemId: 7,
      blockId: 'block-2',
      quote: 'fox',
      before: 'quick ',
      after: ' jumps',
      text: 'Nice!'
    });
    expect(store.pending).toBeNull();
    expect(store.popupPoint).toBeNull();
    expect(stored(7)).toHaveLength(1);
  });

  it('does not save a comment with an empty text, or with an empty line', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => app.item.item !== null);

    store.startFromSelection(SELECTION, {x: 10, y: 20});
    store.saveNew('');
    store.saveNew('One.\n\nTwo.');
    expect(store.count).toBe(0);
    // The popup stays open: the human can correct the text.
    expect(store.pending).toEqual(SELECTION);

    store.cancelNew();
    expect(store.pending).toBeNull();
    expect(store.popupPoint).toBeNull();
  });

  it('changes the text of a comment, and removes one comment', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment(), makeComment({id: 'c2'})]));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 2);

    store.save('c1', 'New text.');
    expect(store.comments.map((comment) => comment.text)).toEqual(['New text.', 'Good!']);
    store.save('c1', '');
    expect(store.comments[0]?.text).toBe('New text.');

    store.remove('c2');
    expect(store.comments.map((comment) => comment.id)).toEqual(['c1']);
    expect(stored(7)).toHaveLength(1);
  });

  it('removes all the comments with the key of the item', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    localStorage.setItem('nazarick.comments.8', '[]');
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);

    store.removeAll();

    expect(store.count).toBe(0);
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.8')).toBe('[]');
  });

  it('removes the key when the last comment goes away', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);

    store.remove('c1');

    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
  });

  it('gives an orphan for a comment that the page did not find, or whose block is not in the page', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    localStorage.setItem(
      'nazarick.comments.7',
      JSON.stringify([
        makeComment({id: 'found'}),
        makeComment({id: 'lost'}),
        makeComment({id: 'elsewhere', blockId: 'no-such-block'})
      ])
    );
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 3);

    // A comment whose block is not in the page is an orphan at once. A comment that the
    // page did not look for yet is not one.
    expect(store.orphans.map((comment) => comment.id)).toEqual(['elsewhere']);

    store.setAnchors(
      new Map([
        ['found', {blockId: 'block-1', start: 4, end: 8}],
        ['lost', null]
      ])
    );

    expect(store.orphans.map((comment) => comment.id)).toEqual(['lost', 'elsewhere']);
    expect(store.anchored.map((comment) => comment.id)).toEqual(['found']);

    store.removeOrphans();
    expect(store.comments.map((comment) => comment.id)).toEqual(['found']);
  });

  it('keeps the same map of anchors when each entry is equal', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);
    store.setAnchors(new Map([['c1', {blockId: 'block-1', start: 4, end: 8}]]));
    const first = store.anchors;

    store.setAnchors(new Map([['c1', {blockId: 'block-1', start: 4, end: 8}]]));
    expect(store.anchors).toBe(first);

    store.setAnchors(new Map([['c1', {blockId: 'block-1', start: 5, end: 8}]]));
    expect(store.anchors).not.toBe(first);
  });

  it('orders the comments with a highlight as the page, then puts the orphans at the end of the copy', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    localStorage.setItem(
      'nazarick.comments.7',
      JSON.stringify([
        makeComment({id: 'second', blockId: 'block-2', quote: 'second'}),
        makeComment({id: 'first-late', blockId: 'block-1', quote: 'zzz'}),
        makeComment({id: 'first-early', blockId: 'block-1', quote: 'aaa'}),
        makeComment({id: 'lost', quote: 'lost'})
      ])
    );
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 4);
    store.setAnchors(
      new Map([
        ['second', {blockId: 'block-2', start: 0, end: 6}],
        ['first-late', {blockId: 'block-1', start: 9, end: 12}],
        ['first-early', {blockId: 'block-1', start: 4, end: 7}],
        ['lost', null]
      ])
    );

    expect(store.ordered.map((comment) => comment.id)).toEqual(['first-early', 'first-late', 'second']);
    expect(store.copyText).toBe(
      [
        'Item #7 (memory-index), block block-1:',
        '> aaa',
        '',
        'Good!',
        '',
        'Item #7 (memory-index), block block-1:',
        '> zzz',
        '',
        'Good!',
        '',
        'Item #7 (memory-index), block block-2:',
        '> second',
        '',
        'Good!',
        '',
        'Item #7 (memory-index), block block-1: (orphan)',
        '> lost',
        '',
        'Good!',
        ''
      ].join('\n')
    );
    expect(store.orphansText).toBe('Item #7 (memory-index), block block-1: (orphan)\n> lost\n\nGood!\n');
  });

  it('opens the popup of a highlight with the comments that overlap it', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    localStorage.setItem(
      'nazarick.comments.7',
      JSON.stringify([
        makeComment({id: 'a'}),
        makeComment({id: 'b'}),
        makeComment({id: 'c'}),
        makeComment({id: 'd', blockId: 'block-2'}),
        makeComment({id: 'e'})
      ])
    );
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 5);
    store.setAnchors(
      new Map([
        ['a', {blockId: 'block-1', start: 0, end: 5}],
        ['b', {blockId: 'block-1', start: 3, end: 8}],
        ['c', {blockId: 'block-1', start: 5, end: 9}],
        ['d', {blockId: 'block-2', start: 3, end: 8}],
        ['e', null]
      ])
    );

    store.openHighlight('a', {x: 1, y: 2});

    expect(store.openIds).toEqual(['a', 'b']);
    expect(store.openComments.map((comment) => comment.id)).toEqual(['a', 'b']);
    expect(store.popupPoint).toEqual({x: 1, y: 2});

    // A comment that the page did not find opens no popup.
    store.closePopup();
    store.openHighlight('e', {x: 1, y: 2});
    expect(store.openIds).toEqual([]);
    expect(store.popupPoint).toBeNull();

    store.closePopup();
    expect(store.openIds).toEqual([]);
    expect(store.popupPoint).toBeNull();
  });

  it('closes the popup of a new comment when a highlight opens', async () => {
    api.item.mockResolvedValue(makeItem({blocks: TWO_BLOCKS}));
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);
    store.setAnchors(new Map([['c1', {blockId: 'block-1', start: 4, end: 8}]]));

    store.startFromSelection(SELECTION, {x: 10, y: 20});
    store.openHighlight('c1', {x: 1, y: 2});

    expect(store.pending).toBeNull();
    expect(store.openIds).toEqual(['c1']);
  });

  it('stops the reaction on the item after dispose', async () => {
    localStorage.setItem('nazarick.comments.7', JSON.stringify([makeComment()]));
    localStorage.setItem('nazarick.comments.8', JSON.stringify([makeComment({id: 'c8'})]));
    const store = app.itemComments;
    app.itemRoute.open('7');
    await waitFor(() => store.count === 1);

    store.dispose();
    app.itemRoute.open('8');
    await waitFor(() => app.item.item?.id === 8);
    await flush();

    expect(store.comments[0]?.id).toBe('c1');
  });
});
