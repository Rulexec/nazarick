import {describe, it, expect, beforeEach, afterEach} from 'vitest';
import {AllCommentsStore} from './AllCommentsStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import type {Comment} from '../lib/comments/anchor.js';
import {commentItemIds, writeComments} from '../lib/comments/storage.js';
import {writePref} from '../util/prefs.js';
import {
  browserNavigatesTo,
  createFalseApi,
  deferred,
  flush,
  makeRow,
  setBrowserUrl,
  waitFor,
  type FalseApi
} from './testHelpers.js';

/** A comment with the values of a test. */
function makeComment(itemId: number, id: string, createdAt: string, text = 'Good!'): Comment {
  return {
    id,
    itemId,
    blockId: `block-${id}`,
    quote: 'text',
    before: 'The ',
    after: '.',
    text,
    createdAt
  };
}

/** The ids of the items of the groups, in the order of the page. */
function itemIds(store: AllCommentsStore): number[] {
  return store.groups.map((group) => group.itemId);
}

/** The slugs of the rows of the groups, or `null`. */
function slugs(store: AllCommentsStore): (string | null)[] {
  return store.groups.map((group) => group.row?.slug ?? null);
}

describe('AllCommentsStore', () => {
  let api: FalseApi;
  let app: AppStore;

  /** Opens the page `/comments` in the browser, then makes the store: the router reads the
   * data of the route, and the reaction of the store loads the comments. */
  const openStore = (): AllCommentsStore => {
    browserNavigatesTo('/comments');
    return app.comments;
  };

  beforeEach(() => {
    localStorage.clear();
    setBrowserUrl('/');
    api = createFalseApi();
    app = new AppStore({api});
    // The router listens to the browser: the tests simulate the button Back.
    app.router.start();
  });

  afterEach(() => {
    app.dispose();
  });

  it('starts empty', () => {
    const store = new AllCommentsStore({app, api});

    expect(store.groups).toEqual([]);
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.apiError).toBeNull();
    expect(store.count).toBe(0);
    expect(store.copyText).toBe('');
    store.dispose();
  });

  it('loads the groups and the rows when the route gets its data, with one call', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c2', '2026-12-05T09:00:00.000Z')]);
    api.itemRows.mockResolvedValue({
      items: [makeRow({id: 7, slug: 'memory-index'}), makeRow({id: 18, slug: 'todo-web-text-comments'})]
    });
    const store = openStore();

    expect(store.loading).toBe(true);
    expect(store.groups).toHaveLength(2);
    await waitFor(() => !store.loading);

    // The ids are in the order of the groups: the page with the newest comment is last.
    expect(api.itemRows).toHaveBeenCalledTimes(1);
    expect(api.itemRows).toHaveBeenCalledWith([18, 7]);
    expect(slugs(store)).toEqual(['todo-web-text-comments', 'memory-index']);
    expect(store.error).toBeNull();
  });

  it('orders the groups by the time of the newest comment, the oldest first', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-06T10:00:00.000Z'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z')
    ]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z')]);
    writeComments(3, [makeComment(3, 'c4', '2026-12-07T10:00:00.000Z')]);
    // Two pages with the same time: the order of their ids.
    writeComments(30, [makeComment(30, 'c5', '2026-12-05T10:00:00.000Z')]);
    writeComments(25, [makeComment(25, 'c6', '2026-12-05T10:00:00.000Z')]);
    const store = openStore();

    await waitFor(() => !store.loading);

    expect(itemIds(store)).toEqual([18, 25, 30, 7, 3]);
    // The comments of a group are in the order of their creation.
    expect(store.groups[3]!.comments.map((comment) => comment.id)).toEqual(['c1', 'c2']);
    expect(store.count).toBe(6);
  });

  it('makes no call of the API when no page has a comment', async () => {
    const store = openStore();

    await waitFor(() => !store.loading);

    expect(api.itemRows).not.toHaveBeenCalled();
    expect(store.groups).toEqual([]);
    expect(store.loading).toBe(false);
  });

  it('leaves out a key whose value is an empty list, or whose text is not the id of an item', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writePref('comments.8', '[]');
    writePref('comments.abc', '[]');
    const store = openStore();

    await waitFor(() => !store.loading);

    expect(itemIds(store)).toEqual([7]);
    expect(api.itemRows).toHaveBeenCalledWith([7]);
  });

  it('gives no row to a page whose item is not in the answer, and keeps the group', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(999, [makeComment(999, 'c2', '2026-12-04T10:00:00.000Z')]);
    api.itemRows.mockResolvedValue({items: [makeRow({id: 7, slug: 'memory-index'})]});
    const store = openStore();

    await waitFor(() => !store.loading);

    // The page 999 has the older comment: it is first, with no row.
    expect(store.groups.map((group) => group.row)).toEqual([
      null,
      expect.objectContaining({id: 7})
    ]);
    expect(store.error).toBeNull();
  });

  it('copyText is the copy of each group in the order of the page, with no orphan', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-05T10:00:00.000Z', 'First'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z', 'Second')
    ]);
    writeComments(999, [makeComment(999, 'c3', '2026-12-04T10:00:00.000Z', 'Elsewhere')]);
    api.itemRows.mockResolvedValue({items: [makeRow({id: 7, slug: 'memory-index'})]});
    const store = openStore();

    await waitFor(() => !store.loading);

    const ofSeven = [
      'Item #7 (memory-index), block block-c1:',
      '> text',
      '',
      'First',
      '',
      'Item #7 (memory-index), block block-c2:',
      '> text',
      '',
      'Second',
      ''
    ].join('\n');
    const ofNine = 'Item #999, block block-c3:\n> text\n\nElsewhere\n';
    // The page of 999 has the older comment: it is first. An empty line separates the two pages.
    expect(store.copyText).toBe(`${ofNine}\n${ofSeven}`);
    expect(store.copyText).toContain('Elsewhere\n\nItem #7 (memory-index), block block-c1:');
    expect(store.textOf(7)).toBe(ofSeven);
    expect(store.textOf(999)).toBe(ofNine);
    expect(store.textOf(55)).toBe('');
    expect(store.copyText).not.toContain('(orphan)');
  });

  it('remove() removes one comment in the storage and on the page, and the last comment removes the page', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-05T10:00:00.000Z'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z')
    ]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-04T10:00:00.000Z')]);
    const store = openStore();
    await waitFor(() => !store.loading);

    store.remove(7, 'c2');

    expect(store.groups[1]!.comments.map((comment) => comment.id)).toEqual(['c1']);
    expect(store.count).toBe(2);
    expect(JSON.parse(localStorage.getItem('nazarick.comments.7')!)).toEqual([
      expect.objectContaining({id: 'c1'})
    ]);

    store.remove(7, 'c1');

    expect(itemIds(store)).toEqual([18]);
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(commentItemIds()).toEqual([18]);
  });

  it('removeItem() removes the comments of one page only', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-04T10:00:00.000Z')]);
    const store = openStore();
    await waitFor(() => !store.loading);

    store.removeItem(7);

    expect(itemIds(store)).toEqual([18]);
    expect(store.count).toBe(1);
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.18')).not.toBeNull();
  });

  it('removeAll() removes the key of each page, and the other values stay', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-04T10:00:00.000Z')]);
    writePref('view', 'page');
    const store = openStore();
    await waitFor(() => !store.loading);

    store.removeAll();

    expect(store.groups).toEqual([]);
    expect(store.count).toBe(0);
    expect(store.copyText).toBe('');
    expect(localStorage.getItem('nazarick.view')).toBe('page');
    expect(localStorage.length).toBe(1);
  });

  it('clears when the route goes away, and loads again at a new opening', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    api.itemRows.mockResolvedValue({items: [makeRow({id: 7, slug: 'memory-index'})]});
    const store = openStore();
    await waitFor(() => !store.loading);
    expect(api.itemRows).toHaveBeenCalledTimes(1);

    browserNavigatesTo('/');

    expect(store.groups).toEqual([]);
    expect(store.loading).toBe(false);
    expect(store.copyText).toBe('');

    // A comment written elsewhere (on the page of an item) is in the groups at the new opening.
    writeComments(18, [makeComment(18, 'c3', '2026-12-06T10:00:00.000Z')]);
    store.open();
    await waitFor(() => !store.loading);

    expect(api.itemRows).toHaveBeenCalledTimes(2);
    expect(itemIds(store)).toEqual([7, 18]);
  });

  it('keeps the comments and gives the error when the rows do not come', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    api.itemRows.mockRejectedValue(new Error('The daemon is not reachable'));
    const store = openStore();

    expect(store.loading).toBe(true);
    await waitFor(() => !store.loading);

    expect(store.error).toBe('The daemon is not reachable');
    expect(store.apiError).toBeNull();
    expect(itemIds(store)).toEqual([7]);
    // The copy has no slug when the row did not come.
    expect(store.copyText).toContain('Item #7, block block-c1:');

    // A new opening loads again.
    api.itemRows.mockResolvedValue({items: [makeRow({id: 7, slug: 'memory-index'})]});
    store.open();
    await waitFor(() => !store.loading);

    expect(store.error).toBeNull();
    expect(slugs(store)).toEqual(['memory-index']);
  });

  it('gives the error of the API when the call refuses the ids', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    api.itemRows.mockRejectedValue(
      new ApiError('invalid_argument', 'bad ids', {field: 'ids'})
    );
    const store = openStore();

    await waitFor(() => !store.loading);

    expect(store.error).toBe('bad ids');
    expect(store.apiError).toBeInstanceOf(ApiError);
  });

  it('drops the answer of a load that is not the last', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    const first = deferred<{items: ReturnType<typeof makeRow>[]}>();
    api.itemRows.mockReturnValueOnce(first.promise);
    api.itemRows.mockResolvedValue({items: [makeRow({id: 7, slug: 'the-last'})]});
    const store = openStore();
    expect(store.loading).toBe(true);

    // A second opening starts a second load before the answer of the first.
    store.open();
    await waitFor(() => !store.loading);
    expect(slugs(store)).toEqual(['the-last']);

    first.resolve({items: [makeRow({id: 7, slug: 'the-first'})]});
    await flush();

    expect(slugs(store)).toEqual(['the-last']);
    expect(store.loading).toBe(false);
  });

  it('dispose() drops the reaction on the route', () => {
    const store = new AllCommentsStore({app, api});
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);

    store.dispose();
    store.open();

    expect(store.groups).toEqual([]);
    expect(api.itemRows).not.toHaveBeenCalled();
  });
});
