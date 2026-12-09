/**
 * The store of the page of the comments of all the pages (`/comments`).
 *
 * The comments are in the storage of the browser (see `lib/comments/storage.ts`). The store
 * reads them when the page opens, then it asks the rows of the items in one call, for the
 * slug and the title of each page. The store writes the storage at each removal: the storage
 * is the truth, and the page of an item reads it at its next opening.
 *
 * The link between the page and the URL is `app.commentsRoute.data`: a data that is not
 * `null` loads the comments, and `null` clears them.
 */

import {makeAutoObservable} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {ItemRow} from '../lib/api/schemas.js';
import type {Comment} from '../lib/comments/anchor.js';
import {formatComments} from '../lib/comments/format.js';
import {
  commentItemIds,
  readComments,
  removeAllComments,
  writeComments
} from '../lib/comments/storage.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {CommentsRouteData} from './routes/CommentsRoute.js';

/** The comments of one page, with the row of its item. */
export interface CommentGroup {
  /** The id of the item of the page. */
  itemId: number;
  /** The comments of the page, in the order of their creation. */
  comments: Comment[];
  /** The row of the item, or `null` when the database does not have the item, or when the
   * rows did not come. */
  row: ItemRow | null;
}

/**
 * The groups of the comments in the storage, in the order of the page: the time of the
 * newest comment of each group, the oldest first, thus the newest last. Two groups with the
 * same time are in the order of their ids.
 */
function readGroups(): CommentGroup[] {
  return commentItemIds()
    .map((itemId) => ({itemId, comments: readComments(itemId), row: null}))
    .filter((group) => group.comments.length > 0)
    .sort(
      (left, right) =>
        newestTime(left.comments) === newestTime(right.comments)
          ? left.itemId - right.itemId
          : newestTime(left.comments) < newestTime(right.comments)
            ? -1
            : 1
    );
}

/** The time of creation of the newest comment of a list that has one comment or more. */
function newestTime(comments: readonly Comment[]): string {
  return comments.reduce(
    (newest, comment) => (comment.createdAt > newest ? comment.createdAt : newest),
    ''
  );
}

/** The item of the copy of the comments of a group: its id and its slug, when the row came. */
function itemOf(group: CommentGroup): {id: number; slug: string | null} {
  return {id: group.itemId, slug: group.row?.slug ?? null};
}

/** The Markdown of the copy of one group, with no orphan: this page does not read the text
 * of the pages. */
function copyOf(group: CommentGroup): string {
  return formatComments(group.comments, itemOf(group), () => false);
}

export class AllCommentsStore {
  /**
   * The groups of the comments, the page with the newest comment last. The order is the
   * order of the last load: a removal does not move a group.
   */
  groups: CommentGroup[] = [];
  /** `true` while the rows of the items load. */
  loading: boolean = false;
  /** The message of the error of the last load, or `null`. */
  error: string | null = null;
  /** The error of the API when the last load failed with an `ApiError`, or `null`. */
  apiError: ApiError | null = null;

  #app: AppStore;
  #api: NazarickApi;
  /** Grows on each load: the store drops the answer of a load that is not the last. */
  #loadCounter = 0;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore; api: NazarickApi}) {
    this.#app = options.app;
    this.#api = options.api;
    makeAutoObservable(this);

    this.#disposeReaction = routeDataReaction<CommentsRouteData>(
      this.#app.commentsRoute,
      () => {
        void this.load();
      },
      () => this.#clear()
    );
  }

  /** Drops the reaction on the route. */
  dispose(): void {
    this.#disposeReaction?.();
    this.#disposeReaction = null;
    ++this.#loadCounter;
  }

  /** The number of the comments of all the groups. */
  get count(): number {
    return this.groups.reduce((count, group) => count + group.comments.length, 0);
  }

  /**
   * The Markdown of the copy of all the comments: the copy of each group, in the order of the
   * page. An empty line separates two pages: the copy of a group ends with one line break.
   */
  get copyText(): string {
    return this.groups
      .map(copyOf)
      .filter((text) => text !== '')
      .join('\n');
  }

  /**
   * The Markdown of the copy of the comments of one page, with no orphan.
   *
   * @param itemId - The id of the item of the page.
   * @returns The Markdown of the copy, or the empty text when the page has no comment.
   */
  textOf(itemId: number): string {
    const group = this.groups.find((candidate) => candidate.itemId === itemId);
    return group === undefined ? '' : copyOf(group);
  }

  /**
   * Loads the comments of the storage and the rows of their items. The comments come first:
   * the page shows them before the rows. No comment gives no call of the API.
   */
  *load(): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.error = null;
    this.apiError = null;
    const rows = new Map(this.groups.map((group) => [group.itemId, group.row]));
    const groups = readGroups();
    this.groups = groups.map((group) => ({...group, row: rows.get(group.itemId) ?? null}));
    if (groups.length === 0) {
      this.loading = false;
      return;
    }
    this.loading = true;
    try {
      const response = yield* yieldPromise(this.#api.itemRows(groups.map((group) => group.itemId)));
      if (loadId !== this.#loadCounter) {
        return;
      }
      const byId = new Map(response.items.map((row) => [row.id, row]));
      this.groups = this.groups.map((group) => ({
        ...group,
        row: byId.get(group.itemId) ?? null
      }));
    } catch (error) {
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.error = errorMessage(error);
      this.apiError = apiErrorOf(error);
    } finally {
      if (loadId === this.#loadCounter) {
        this.loading = false;
      }
    }
  }

  /** Opens the page of the comments. It adds an entry in the history of the browser. */
  open(): void {
    this.#app.commentsRoute.open();
  }

  /**
   * Removes one comment of a page, in the storage and on the page. The last comment of a
   * page removes the page.
   *
   * @param itemId - The id of the item of the page.
   * @param commentId - The id of the comment.
   */
  remove(itemId: number, commentId: string): void {
    this.#write(itemId, readComments(itemId).filter((comment) => comment.id !== commentId));
  }

  /**
   * Removes the comments of one page. The comments of the other pages stay.
   *
   * @param itemId - The id of the item of the page.
   */
  removeItem(itemId: number): void {
    this.#write(itemId, []);
  }

  /** Removes the comments of each page. The other values of the storage stay. */
  removeAll(): void {
    removeAllComments();
    this.groups = [];
  }

  /** Writes the comments of a page and changes its group. The copy reads the storage. */
  #write(itemId: number, comments: Comment[]): void {
    writeComments(itemId, comments);
    this.groups = this.groups.flatMap((group) => {
      if (group.itemId !== itemId) {
        return [group];
      }
      return comments.length === 0 ? [] : [{...group, comments}];
    });
  }

  /** Clears the groups: the page of the comments is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.groups = [];
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}
