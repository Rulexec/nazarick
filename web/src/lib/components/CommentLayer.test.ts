import {describe, it, expect, afterEach} from 'vitest';
import {render} from '@testing-library/svelte';

import CommentLayer from './CommentLayer.svelte';
import type {Comment} from '../comments/anchor.js';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {createFalseApi, makeBlock, makeItem} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 7,
    blockId: 'a',
    quote: 'world',
    before: 'Hello ',
    after: '.',
    text: 'Good!',
    createdAt: '2026-12-05T20:00:00.000Z',
    ...overrides
  };
}

const HTML = '<p data-block-ids="a">Hello <b>world</b>.</p><p data-block-ids="b">Second.</p>';

/** The marks of the comments in the page. */
function marks(page: HTMLElement): HTMLElement[] {
  return [...page.querySelectorAll<HTMLElement>('mark.comment')];
}

describe('CommentLayer', () => {
  let app: AppStore;
  let page: HTMLElement;

  afterEach(() => {
    endTestApp(app);
    page.remove();
    localStorage.clear();
  });

  /**
   * Starts the page with the comments of its item in the storage, and the element of the
   * page. The item is the item 7, with the blocks `a` and `b`.
   */
  async function start(comments: Comment[]): Promise<void> {
    const api = createFalseApi();
    api.item.mockResolvedValue(
      makeItem({blocks: [makeBlock({id: 'a', markdown: 'Hello world.'}), makeBlock({id: 'b', position: 1})]})
    );
    localStorage.setItem('nazarick.comments.7', JSON.stringify(comments));
    page = document.createElement('div');
    page.innerHTML = HTML;
    document.body.append(page);
    ({app} = startTestApp('/items/7', api));
    render(CommentLayer, {context: appContext(app), props: {page}});
    await settle(() => app.item.item !== null && app.itemComments.count === comments.length);
  }

  it('puts a highlight on each comment that the page finds, and sends the result of the lookup', async () => {
    await start([makeComment(), makeComment({id: 'c-lost', quote: 'Changed'})]);
    await settle(() => marks(page).length === 1);

    expect(marks(page).map((mark) => [mark.dataset.commentId, mark.textContent])).toEqual([['c1', 'world']]);
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
    // The map of the anchors is an observable map of MobX: the test compares its entries.
    expect([...app.itemComments.anchors]).toEqual([
      ['c1', {blockId: 'a', start: 6, end: 11}],
      ['c-lost', null]
    ]);
    expect(app.itemComments.orphans.map((comment) => comment.id)).toEqual(['c-lost']);
  });

  it('puts a provisional highlight on the selection of a new comment, and removes it at the cancel', async () => {
    await start([]);

    app.itemComments.startFromSelection(
      {blockId: 'a', start: 6, end: 11, quote: 'world', before: 'Hello ', after: '.'},
      {x: 10, y: 20}
    );
    await settle(() => marks(page).length === 1);

    expect(marks(page)[0]!.classList.contains('pending')).toBe(true);
    expect(marks(page)[0]!.textContent).toBe('world');
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');

    app.itemComments.cancelNew();
    await settle(() => marks(page).length === 0);

    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
    expect(page.querySelector('b')!.textContent).toBe('world');
  });

  it('marks the highlights of the comments of the popup', async () => {
    await start([makeComment(), makeComment({id: 'c2', quote: 'Hello'})]);
    await settle(() => marks(page).length === 2);
    app.itemComments.openHighlight('c1', {x: 1, y: 2});
    await settle(() => marks(page).some((mark) => mark.classList.contains('active')));

    expect(marks(page).map((mark) => [mark.dataset.commentId, mark.classList.contains('active')])).toEqual([
      ['c2', false],
      ['c1', true]
    ]);
    expect(page.querySelector('p')!.textContent).toBe('Hello world.');

    app.itemComments.closePopup();
    await settle(() => marks(page).every((mark) => !mark.classList.contains('active')));

    expect(marks(page).length).toBe(2);
  });

  it('removes the highlights of the comments of the page before, at each change of the comments', async () => {
    await start([makeComment()]);
    await settle(() => marks(page).length === 1);

    app.itemComments.remove('c1');
    await settle(() => marks(page).length === 0);

    expect(page.querySelector('p')!.textContent).toBe('Hello world.');
    expect(page.querySelector('b')!.textContent).toBe('world');
    expect(app.itemComments.anchors.size).toBe(0);
  });
});
