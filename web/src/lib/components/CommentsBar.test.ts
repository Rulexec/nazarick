import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render, within, type RenderResult} from '@testing-library/svelte';

import CommentsBar from './CommentsBar.svelte';
import type {Comment} from '../comments/anchor.js';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 7,
    blockId: 'block-1',
    quote: 'world',
    before: 'Hello ',
    after: '.',
    text: 'Good!',
    createdAt: '2026-12-05T20:00:00.000Z',
    ...overrides
  };
}

describe('CommentsBar', () => {
  let app: AppStore;

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  /** Starts the page with the comments of its item in the storage. */
  function start(comments: Comment[] = []): RenderResult<typeof CommentsBar> {
    localStorage.setItem('nazarick.comments.7', JSON.stringify(comments));
    ({app} = startTestApp('/items/7'));
    return render(CommentsBar, {context: appContext(app)});
  }

  /** Gives the false clipboard to the browser, and gives its function `writeText`. */
  function clipboard(): ReturnType<typeof vi.fn> {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {value: {writeText}, configurable: true});
    return writeText;
  }

  it('says that there is no comment, and its two buttons are disabled', async () => {
    const screen = start();
    await settle(() => app.item.item !== null);

    expect(screen.getByText('No comment')).toBeTruthy();
    expect((screen.getByRole('button', {name: 'Copy comments'}) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', {name: 'Remove all comments'}) as HTMLButtonElement).disabled).toBe(
      true
    );
    expect(screen.container.querySelector('.orphan-list')).toBeNull();
  });

  it('counts the comments', async () => {
    const screen = start([makeComment()]);
    await settle(() => app.itemComments.count === 1);

    expect(screen.getByText('1 comment')).toBeTruthy();

    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 0, end: 1, quote: 'H', before: '', after: ''},
      {x: 0, y: 0}
    );
    app.itemComments.saveNew('Second.');
    await settle(() => app.itemComments.count === 2);

    expect(screen.getByText('2 comments')).toBeTruthy();
  });

  it('copies the comments and the orphans', async () => {
    const writeText = clipboard();
    const screen = start([makeComment(), makeComment({id: 'c-lost', quote: 'Changed'})]);
    await settle(() => app.itemComments.count === 2);
    app.itemComments.setAnchors(
      new Map([
        ['c1', {blockId: 'block-1', start: 6, end: 11}],
        ['c-lost', null]
      ])
    );
    await settle(() => screen.container.querySelector('.orphan-list') !== null);

    await fireEvent.click(screen.getByRole('button', {name: 'Copy comments'}));
    await settle(() => screen.queryByRole('button', {name: 'Copy comments'}) === null);

    expect(writeText).toHaveBeenLastCalledWith(
      [
        'Item #7 (memory-index), block block-1:',
        '> world',
        '',
        'Good!',
        '',
        'Item #7 (memory-index), block block-1: (orphan)',
        '> Changed',
        '',
        'Good!',
        ''
      ].join('\n')
    );

    await fireEvent.click(screen.getByRole('button', {name: 'Copy orphans'}));

    expect(writeText).toHaveBeenLastCalledWith(
      'Item #7 (memory-index), block block-1: (orphan)\n> Changed\n\nGood!\n'
    );
  });

  it('removes all the comments in two steps, and keeps the comments of another item', async () => {
    localStorage.setItem('nazarick.comments.8', '[]');
    const screen = start([makeComment(), makeComment({id: 'c2'})]);
    await settle(() => app.itemComments.count === 2);

    await fireEvent.click(screen.getByRole('button', {name: 'Remove all comments'}));
    expect(screen.getByText('Remove the 2 comments of this page?')).toBeTruthy();

    // `No` closes the question.
    await fireEvent.click(screen.getByRole('button', {name: 'No'}));
    expect(app.itemComments.count).toBe(2);
    expect(screen.queryByText('Remove the 2 comments of this page?')).toBeNull();

    await fireEvent.click(screen.getByRole('button', {name: 'Remove all comments'}));
    await fireEvent.click(screen.getByRole('button', {name: 'Yes'}));

    expect(app.itemComments.count).toBe(0);
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.8')).toBe('[]');
  });

  it('lists the orphans, and removes them one by one or all together', async () => {
    const screen = start([makeComment({id: 'c-lost', quote: 'Changed'}), makeComment({id: 'c-here'})]);
    await settle(() => app.itemComments.count === 2);
    app.itemComments.setAnchors(
      new Map([
        ['c-lost', null],
        ['c-here', {blockId: 'block-1', start: 6, end: 11}]
      ])
    );
    await settle(() => app.itemComments.orphans.length === 1);

    const list = within(screen.container.querySelector('.orphan-list')!);
    expect(list.getByRole('heading', {name: 'Orphan comments'})).toBeTruthy();
    expect(list.getByText('Item #7 (memory-index), block block-1: (orphan)')).toBeTruthy();
    expect(list.getByText('Changed').tagName).toBe('BLOCKQUOTE');

    // The page does not find the second comment: it is in the list too.
    app.itemComments.setAnchors(new Map([['c-lost', null], ['c-here', null]]));
    await settle(() => screen.container.querySelectorAll('.orphan-list li').length === 2);

    await fireEvent.click(screen.container.querySelectorAll('.orphan-list li button')[0]!);
    await settle(() => app.itemComments.count === 1);

    await fireEvent.click(screen.getByRole('button', {name: 'Remove orphans'}));
    expect(app.itemComments.count).toBe(0);
    await settle(() => screen.container.querySelector('.orphan-list') === null);
  });

  it('has the buttons of the copy disabled when the clipboard is not available', async () => {
    Object.defineProperty(navigator, 'clipboard', {value: undefined, configurable: true});
    const screen = start([makeComment({id: 'c-lost', blockId: 'no-such-block', quote: 'Changed'})]);
    await settle(() => app.itemComments.count === 1);
    await settle(() => screen.container.querySelector('.orphan-list') !== null);

    expect((screen.getByRole('button', {name: 'Copy comments'}) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', {name: 'Copy orphans'}) as HTMLButtonElement).disabled).toBe(true);
  });
});
