import {describe, it, expect, afterEach, vi} from 'vitest';
import {render, within} from '@testing-library/svelte';

import CommentsPage from './CommentsPage.svelte';
import {ApiError} from '../api/nazarickApi.js';
import type {ItemRow} from '../api/schemas.js';
import type {Comment} from '../comments/anchor.js';
import {writeComments} from '../comments/storage.js';
import type {AppStore} from '../../stores/AppStore.js';
import {createFalseApi, deferred, makeRow, type FalseApi} from '../../stores/testHelpers.js';
import {writePref} from '../../util/prefs.js';
import {appContext, clickEvent, endTestApp, settle, startTestApp} from './componentTestHelpers.js';

/** The button with the name `name` in `scope`, or `null` when it is not there. */
function makeComment(itemId: number, id: string, createdAt: string, text = 'Good!'): Comment {
  return {
    id,
    itemId,
    blockId: `block-${id}`,
    quote: `The quote of ${id}`,
    before: '',
    after: '',
    text,
    createdAt
  };
}

/** A false API whose rows of the items come from `rows`. */
function apiWithRows(rows: Promise<{items: ItemRow[]}>): FalseApi {
  const api = createFalseApi();
  api.itemRows.mockReturnValue(rows);
  return api;
}

/** Builds the page in the DOM, with the store of the test. */
function renderPage(app: AppStore) {
  return render(CommentsPage, {context: appContext(app)});
}

/** The page in the DOM, as `renderPage` gives it. */
type Screen = ReturnType<typeof renderPage>;

/** The button with the name `name` in `scope`, or `null` when it is not there. */
function findButton(scope: HTMLElement, name: string): HTMLButtonElement | null {
  return (within(scope).queryByRole('button', {name}) as HTMLButtonElement | null) ?? null;
}

/** The button with the name `name` in `scope`. It must be there. */
function button(scope: HTMLElement, name: string): HTMLButtonElement {
  return within(scope).getByRole('button', {name}) as HTMLButtonElement;
}

/** The group of the page of the item `itemId`. */
function groupOf(screen: Screen, itemId: number): HTMLElement {
  return screen.container.querySelector(`#comments-${itemId}`) as HTMLElement;
}

/** The link with the name `name` in the page. It must be there. */
function linkOf(screen: Screen, name: string): HTMLAnchorElement {
  return screen.getByRole('link', {name}) as HTMLAnchorElement;
}

describe('CommentsPage', () => {
  let app: AppStore;

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  /** Opens the page of the comments, with the comments in the storage. */
  function start(): Screen {
    ({app} = startTestApp('/comments'));
    return renderPage(app);
  }

  /** Gives the false clipboard to the browser, and gives its function `writeText`. */
  function clipboard(): ReturnType<typeof vi.fn> {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {value: {writeText}, configurable: true});
    return writeText;
  }

  it('says that no page has a comment, and its two buttons are disabled', async () => {
    const screen = start();
    await settle(() => app.comments.groups.length === 0 && !app.comments.loading);

    expect(screen.getByText('No comment on any page.')).toBeTruthy();
    expect(button(screen.container, 'Copy all comments').disabled).toBe(true);
    expect(button(screen.container, 'Remove all comments').disabled).toBe(true);
    expect(screen.container.querySelector('.comment-group')).toBeNull();
    expect(screen.container.querySelector('.loading')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows the comments before the rows come, then the loading ends', async () => {
    clipboard();
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    const rows = deferred<{items: ItemRow[]}>();
    ({app} = startTestApp('/comments', apiWithRows(rows.promise)));
    const screen = renderPage(app);
    await settle(() => app.comments.groups.length === 1);

    // The comments are in the storage: they are there at once, with no title. The copy waits
    // for the rows.
    expect(screen.getByText('Loading the comments...')).toBeTruthy();
    expect(screen.getByText('1 comment on 1 page')).toBeTruthy();
    expect(linkOf(screen, 'Item #7').getAttribute('href')).toBe('/items/7');
    expect(button(screen.container, 'Copy all comments').disabled).toBe(true);
    expect(button(groupOf(screen, 7), 'Copy comments').disabled).toBe(true);
    expect(button(groupOf(screen, 7).querySelector('.comment-entry') as HTMLElement, 'Copy').disabled).toBe(
      true
    );

    rows.resolve({items: [makeRow({id: 7, slug: 'memory-index', title: 'The memory index'})]});
    await settle(() => !app.comments.loading);

    expect(screen.container.querySelector('.loading')).toBeNull();
    expect(screen.queryByRole('link', {name: 'Item #7'})).toBeNull();
    expect(linkOf(screen, 'The memory index').getAttribute('href')).toBe('/items/7');
    expect(button(screen.container, 'Copy all comments').disabled).toBe(false);
    expect(button(groupOf(screen, 7), 'Copy comments').disabled).toBe(false);
  });

  it('shows one group for each page, with the newest comment last', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-05T10:00:00.000Z', 'First'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z', 'Second')
    ]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z', 'Elsewhere')]);
    const api = apiWithRows(
      Promise.resolve({
        items: [
          makeRow({id: 18, slug: 'todo-web-text-comments', title: 'Text comments'}),
          makeRow({id: 7, slug: 'memory-index', title: 'The memory index'})
        ]
      })
    );
    ({app} = startTestApp('/comments', api));
    const screen = renderPage(app);
    await settle(() => !app.comments.loading);

    const groups = screen.container.querySelectorAll('.comment-group');
    expect([...groups].map((element) => element.id)).toEqual(['comments-18', 'comments-7']);
    expect(screen.getByText('3 comments on 2 pages')).toBeTruthy();
    expect(linkOf(screen, 'Text comments').getAttribute('href')).toBe('/items/18');
    expect(linkOf(screen, 'The memory index').getAttribute('href')).toBe('/items/7');
    expect(within(groupOf(screen, 18)).getByText('1 comment')).toBeTruthy();
    expect(within(groupOf(screen, 7)).getByText('2 comments')).toBeTruthy();

    // The comments of a group are in the order of their creation, with the parts of the copy.
    const entries = groupOf(screen, 7).querySelectorAll('.comment-entry');
    expect([...entries].map((entry) => entry.querySelector('.text')!.textContent)).toEqual([
      'First',
      'Second'
    ]);
    expect(entries[0]!.querySelector('.first-line')!.textContent).toBe(
      'Item #7 (memory-index), block block-c1:'
    );
    expect(entries[0]!.querySelector('blockquote')!.textContent).toBe('The quote of c1');
    expect(entries[0]!.querySelector('time')!.getAttribute('datetime')).toBe(
      '2026-12-05T10:00:00.000Z'
    );
    // No comment is an orphan on this page.
    expect(screen.container.textContent).not.toContain('(orphan)');
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows the mark of a deleted item, and Item #<id> for an item that the database does not have', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c2', '2026-12-03T10:00:00.000Z')]);
    const api = apiWithRows(Promise.resolve({items: [makeRow({id: 18, deleted: true, title: 'A dead doc'})]}));
    ({app} = startTestApp('/comments', api));
    const screen = renderPage(app);
    await settle(() => !app.comments.loading);

    expect(within(groupOf(screen, 18)).getByText('deleted')).toBeTruthy();
    expect(linkOf(screen, 'A dead doc').getAttribute('href')).toBe('/items/18');
    expect(linkOf(screen, 'Item #7').getAttribute('href')).toBe('/items/7');
  });

  it('copies all the comments, the comments of one page, and one comment', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-05T10:00:00.000Z', 'First'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z', 'Second')
    ]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z', 'Elsewhere')]);
    const writeText = clipboard();
    const api = apiWithRows(
      Promise.resolve({
        items: [
          makeRow({id: 18, slug: 'todo-web-text-comments', title: 'Text comments'}),
          makeRow({id: 7, slug: 'memory-index', title: 'The memory index'})
        ]
      })
    );
    ({app} = startTestApp('/comments', api));
    const screen = renderPage(app);
    await settle(() => !app.comments.loading);

    clickEvent(button(screen.container, 'Copy all comments'));
    await settle(() => findButton(screen.container, 'Copied') !== null);
    const ofSeven =
      'Item #7 (memory-index), block block-c1:\n> The quote of c1\n\nFirst\n\n' +
      'Item #7 (memory-index), block block-c2:\n> The quote of c2\n\nSecond\n';
    const ofEighteen =
      'Item #18 (todo-web-text-comments), block block-c3:\n> The quote of c3\n\nElsewhere\n';
    // The page 18 has the older comment: its copy is first. An empty line separates the pages.
    expect(writeText).toHaveBeenNthCalledWith(1, `${ofEighteen}\n${ofSeven}`);

    clickEvent(button(groupOf(screen, 7), 'Copy comments'));
    await settle(() => findButton(groupOf(screen, 7), 'Copied') !== null);
    expect(writeText).toHaveBeenNthCalledWith(2, ofSeven);

    const firstEntry = groupOf(screen, 7).querySelector('.comment-entry') as HTMLElement;
    clickEvent(button(firstEntry, 'Copy'));
    await settle(() => findButton(firstEntry, 'Copied') !== null);
    expect(writeText).toHaveBeenNthCalledWith(
      3,
      'Item #7 (memory-index), block block-c1:\n> The quote of c1\n\nFirst\n'
    );
    expect(writeText).toHaveBeenCalledTimes(3);
  });

  it('removes one comment, and the last comment of a page removes the page', async () => {
    writeComments(7, [
      makeComment(7, 'c1', '2026-12-05T10:00:00.000Z'),
      makeComment(7, 'c2', '2026-12-01T10:00:00.000Z')
    ]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z')]);
    const screen = start();
    await settle(() => !app.comments.loading);
    const entries = (): NodeListOf<Element> => groupOf(screen, 7).querySelectorAll('.comment-entry');

    clickEvent(button(entries()[1] as HTMLElement, 'Remove'));
    await settle(() => app.comments.count === 2);

    expect([...entries()].map((entry) => entry.querySelector('.text')!.textContent)).toEqual([
      'Good!'
    ]);
    expect(screen.getByText('2 comments on 2 pages')).toBeTruthy();
    expect(JSON.parse(localStorage.getItem('nazarick.comments.7')!)).toEqual([
      expect.objectContaining({id: 'c1'})
    ]);

    clickEvent(button(entries()[0] as HTMLElement, 'Remove'));
    await settle(() => app.comments.count === 1);

    expect(screen.container.querySelector('#comments-7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(screen.getByText('1 comment on 1 page')).toBeTruthy();
  });

  it('removes the comments of one page after Yes only', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z')]);
    const screen = start();
    await settle(() => !app.comments.loading);

    clickEvent(button(groupOf(screen, 7), 'Remove all'));
    await settle(() => findButton(groupOf(screen, 7), 'Yes') !== null);

    expect(within(groupOf(screen, 7)).getByText('Remove the 1 comment of this page?')).toBeTruthy();
    expect(localStorage.getItem('nazarick.comments.7')).not.toBeNull();

    // `No` ends the question.
    clickEvent(button(groupOf(screen, 7), 'No'));
    await settle(() => findButton(groupOf(screen, 7), 'No') === null);
    expect(localStorage.getItem('nazarick.comments.7')).not.toBeNull();

    clickEvent(button(groupOf(screen, 7), 'Remove all'));
    await settle(() => findButton(groupOf(screen, 7), 'Yes') !== null);
    clickEvent(button(groupOf(screen, 7), 'Yes'));
    await settle(() => app.comments.count === 1);

    expect(screen.container.querySelector('#comments-7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.18')).not.toBeNull();
    expect(screen.getByText('1 comment on 1 page')).toBeTruthy();
  });

  it('removes all the comments after Yes only, and the other values stay', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    writeComments(18, [makeComment(18, 'c3', '2026-12-03T10:00:00.000Z')]);
    writePref('view', 'page');
    const screen = start();
    await settle(() => !app.comments.loading);

    clickEvent(button(screen.container, 'Remove all comments'));
    await settle(() => findButton(screen.container, 'Yes') !== null);

    expect(screen.getByText('Remove the 2 comments of all the pages?')).toBeTruthy();
    expect(localStorage.getItem('nazarick.comments.7')).not.toBeNull();

    clickEvent(button(screen.container, 'Yes'));
    await settle(() => app.comments.count === 0);

    expect(screen.getByText('No comment on any page.')).toBeTruthy();
    expect(screen.container.querySelector('.comment-group')).toBeNull();
    expect(screen.queryByText('Remove the 2 comments of all the pages?')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.18')).toBeNull();
    expect(localStorage.getItem('nazarick.view')).toBe('page');
    expect(button(screen.container, 'Remove all comments').disabled).toBe(true);
  });

  it('shows the error of a load, and the comments stay', async () => {
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    const api = apiWithRows(
      Promise.reject(new ApiError('invalid_argument', 'Too many ids', {field: 'ids'}))
    );
    ({app} = startTestApp('/comments', api));
    const screen = renderPage(app);
    await settle(() => app.comments.error !== null);

    const alert = screen.getByRole('alert');
    expect(within(alert).getByText('Too many ids')).toBeTruthy();
    expect(within(alert).getByText('invalid_argument')).toBeTruthy();
    expect(screen.getByText('1 comment on 1 page')).toBeTruthy();
    expect(screen.container.querySelector('.loading')).toBeNull();
    expect(localStorage.getItem('nazarick.comments.7')).not.toBeNull();
  });

  it('has the buttons of the copy disabled when the clipboard is not available', async () => {
    Object.defineProperty(navigator, 'clipboard', {value: undefined, configurable: true});
    writeComments(7, [makeComment(7, 'c1', '2026-12-05T10:00:00.000Z')]);
    const screen = start();
    await settle(() => !app.comments.loading);

    expect(button(screen.container, 'Copy all comments').disabled).toBe(true);
    expect(button(groupOf(screen, 7), 'Copy comments').disabled).toBe(true);
    expect(
      button(groupOf(screen, 7).querySelector('.comment-entry') as HTMLElement, 'Copy').disabled
    ).toBe(true);
    // The removal needs no clipboard.
    expect(button(groupOf(screen, 7), 'Remove all').disabled).toBe(false);
    expect(button(groupOf(screen, 7).querySelector('.comment-entry') as HTMLElement, 'Remove').disabled).toBe(
      false
    );
  });
});
