import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render, within} from '@testing-library/svelte';

import CommentPopup from './CommentPopup.svelte';
import type {Comment} from '../comments/anchor.js';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

/** A comment with the values of a test. */
function makeComment(overrides: Partial<Comment> = {}): Comment {
  return {
    id: 'c1',
    itemId: 7,
    blockId: 'block-1',
    quote: 'The text',
    before: '',
    after: '.',
    text: 'Good!',
    createdAt: '2026-12-05T20:00:00.000Z',
    ...overrides
  };
}

describe('CommentPopup', () => {
  let app: AppStore;

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  /**
   * Starts the page, with the comments of its item in the storage, and waits for the load
   * of the item. The item is the item 7, with one block `block-1`.
   */
  async function start(comments: Comment[] = []): Promise<void> {
    localStorage.setItem('nazarick.comments.7', JSON.stringify(comments));
    ({app} = startTestApp('/items/7'));
    await settle(() => app.item.item !== null && app.itemComments.count === comments.length);
    render(CommentPopup, {context: appContext(app)});
  }

  it('shows nothing when no popup is open', async () => {
    await start();

    expect(document.querySelector('.comment-popup')).toBeNull();
  });

  it('has the field with the focus for a new comment, and Save is disabled for an empty text', async () => {
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 20}
    );
    await waitForPopup();

    const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});
    expect(dialog.querySelector('blockquote')!.textContent).toBe('text');
    const field = within(dialog).getByRole('textbox', {name: 'Comment'}) as HTMLTextAreaElement;
    expect(document.activeElement).toBe(field);
    expect((within(dialog).getByRole('button', {name: 'Save'}) as HTMLButtonElement).disabled).toBe(true);
    expect(within(dialog).getByRole('button', {name: 'Cancel'})).toBeTruthy();
    expect(within(dialog).queryByRole('button', {name: 'Remove'})).toBeNull();

    // The popup is at the point of the selection.
    expect(dialog.style.left).toBe('10px');
    expect(dialog.style.top).toBe('20px');
  });

  it('saves a new comment, and closes', async () => {
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 20}
    );
    await waitForPopup();
    const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});

    await fireEvent.input(within(dialog).getByRole('textbox', {name: 'Comment'}), {target: {value: ' Nice! '}});
    await fireEvent.click(within(dialog).getByRole('button', {name: 'Save'}));

    expect(app.itemComments.count).toBe(1);
    expect(app.itemComments.comments[0]?.text).toBe('Nice!');
    expect(app.itemComments.pending).toBeNull();
    expect(document.querySelector('.comment-popup')).toBeNull();
  });

  it('shows the message of the error for a text with an empty line, and Cancel closes', async () => {
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 20}
    );
    await waitForPopup();
    const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});

    await fireEvent.input(within(dialog).getByRole('textbox', {name: 'Comment'}), {target: {value: 'One.\n\nTwo.'}});
    await fireEvent.click(within(dialog).getByRole('button', {name: 'Save'}));

    expect(within(dialog).getByRole('alert').textContent).toBe('A comment has no empty line.');
    expect(app.itemComments.count).toBe(0);

    await fireEvent.click(within(dialog).getByRole('button', {name: 'Cancel'}));

    expect(app.itemComments.pending).toBeNull();
    expect(document.querySelector('.comment-popup')).toBeNull();
  });

  it('shows one part for each comment of a highlight: Save changes one, Remove removes one', async () => {
    await start([makeComment(), makeComment({id: 'c2', text: 'Second.'})]);
    await settle(() => app.itemComments.count === 2);
    app.itemComments.setAnchors(
      new Map([
        ['c1', {blockId: 'block-1', start: 4, end: 8}],
        ['c2', {blockId: 'block-1', start: 4, end: 8}]
      ])
    );
    app.itemComments.openHighlight('c1', {x: 1, y: 2});
    await waitForPopup();

    const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});
    expect(dialog.querySelector('blockquote')!.textContent).toBe('The text');
    const fields = within(dialog).getAllByRole('textbox');
    expect(fields.map((field) => (field as HTMLTextAreaElement).value)).toEqual(['Good!', 'Second.']);
    expect(within(dialog).getAllByRole('button', {name: 'Save'})).toHaveLength(2);
    expect(within(dialog).getAllByRole('button', {name: 'Remove'})).toHaveLength(2);
    expect(within(dialog).getByRole('button', {name: 'Close'})).toBeTruthy();

    await fireEvent.input(fields[1]!, {target: {value: 'Changed.'}});
    await fireEvent.click(within(dialog).getAllByRole('button', {name: 'Save'})[1]!);
    expect(app.itemComments.comments.map((comment) => comment.text)).toEqual(['Good!', 'Changed.']);
    expect(document.querySelector('.comment-popup')).toBeNull();

    app.itemComments.openHighlight('c1', {x: 1, y: 2});
    await waitForPopup();
    const again = within(document.body).getByRole('dialog', {name: 'Comment'});
    await fireEvent.click(within(again).getAllByRole('button', {name: 'Remove'})[0]!);

    expect(app.itemComments.comments.map((comment) => comment.id)).toEqual(['c2']);
  });

  it('closes on the key Escape', async () => {
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 20}
    );
    await waitForPopup();

    await fireEvent.keyDown(window, {key: 'Escape'});

    expect(app.itemComments.pending).toBeNull();
    expect(document.querySelector('.comment-popup')).toBeNull();
  });

  it('opens above a selection that is at the bottom of the window', async () => {
    // jsdom gives no height to an element: the popup is 300 pixels high in the test. The
    // window of jsdom is 768 pixels high.
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(300);
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 740, top: 720}
    );
    await waitForPopup();

    // Under the selection, the popup would end at 1040: it opens above the selection.
    const popup = () => document.querySelector('.comment-popup') as HTMLElement;
    await settle(() => popup().style.top === '420px');
    expect(popup().style.top).toBe('420px');
    // The buttons of a new comment are in the popup.
    expect(within(popup()).getByRole('button', {name: 'Save'})).toBeTruthy();
    expect(within(popup()).getByRole('button', {name: 'Cancel'})).toBeTruthy();
  });

  it('stays under the selection when it has room, even near the bottom of the window', async () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(300);
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 458, top: 440}
    );
    await waitForPopup();
    await settle(() => app.itemComments.popupPoint !== null);

    // 458 + 300 = 758, and the popup ends 10 pixels above the bottom of the window.
    expect((document.querySelector('.comment-popup') as HTMLElement).style.top).toBe('458px');
  });

  it('never goes above the top of the window', async () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(300);
    await start();
    app.itemComments.startFromSelection(
      {blockId: 'block-1', start: 4, end: 8, quote: 'text', before: 'The ', after: '.'},
      {x: 10, y: 740, top: 100}
    );
    await waitForPopup();

    // Above the selection, the popup would start at -200: it starts at the margin.
    const popup = () => document.querySelector('.comment-popup') as HTMLElement;
    await settle(() => popup().style.top === '8px');
    expect(popup().style.top).toBe('8px');
  });

  it('opens above a highlight that is at the bottom of the window', async () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(300);
    await start([makeComment()]);
    await settle(() => app.itemComments.count === 1);
    app.itemComments.setAnchors(new Map([['c1', {blockId: 'block-1', start: 4, end: 8}]]));
    app.itemComments.openHighlight('c1', {x: 10, y: 750, top: 730});
    await waitForPopup();

    const popup = () => document.querySelector('.comment-popup') as HTMLElement;
    await settle(() => popup().style.top === '430px');
    // The buttons of the comment of the highlight are in the popup.
    expect(within(popup()).getByRole('button', {name: 'Save'})).toBeTruthy();
    expect(within(popup()).getByRole('button', {name: 'Remove'})).toBeTruthy();
    expect(within(popup()).getByRole('button', {name: 'Close'})).toBeTruthy();
  });
});

/** Waits for the popup, then for the update of the DOM (the focus of the field). */
async function waitForPopup(): Promise<void> {
  await settle(() => document.querySelector('.comment-popup') !== null);
}
