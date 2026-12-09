import {action, makeAutoObservable, reaction} from 'mobx';
import {
  commentText,
  newCommentId,
  type Anchor,
  type Comment,
  type SelectionAnchor
} from '../lib/comments/anchor.js';
import {formatComments} from '../lib/comments/format.js';
import {readComments, removeComments, writeComments} from '../lib/comments/storage.js';
import type {AppStore} from './AppStore.js';

/** The point of the window where a popup opens. */
export interface PopupPoint {
  /** The distance from the left of the window, in pixels. */
  x: number;
  /** The distance from the top of the window to the bottom of the selection or of the
   * highlight, in pixels: the popup opens under it when it has room. */
  y: number;
  /** The distance from the top of the window to the top of the selection or of the highlight,
   * in pixels. The popup opens above it when it has no room under it. */
  top?: number;
}

/** `true` when two maps of anchors have the same entries. */
function sameAnchors(
  left: ReadonlyMap<string, Anchor | null>,
  right: ReadonlyMap<string, Anchor | null>
): boolean {
  return (
    left.size === right.size &&
    [...left].every(([id, anchor]) => {
      const other = right.get(id);
      if (other === undefined) {
        return false;
      }
      return anchor === other || (
        anchor !== null &&
        other !== null &&
        anchor.blockId === other.blockId &&
        anchor.start === other.start &&
        anchor.end === other.end
      );
    })
  );
}

/**
 * `true` when a comment is an orphan: the page looked for its quote and did not find it, or
 * its block is not in the page.
 */
function isOrphanOf(
  comment: Comment,
  anchors: ReadonlyMap<string, Anchor | null>,
  blockIds: ReadonlySet<string>
): boolean {
  return anchors.get(comment.id) === null || !blockIds.has(comment.blockId);
}

/** The orphans of a list of comments, in the order of their creation. */
function orphanList(comments: readonly Comment[], anchors: ReadonlyMap<string, Anchor | null>, blockIds: ReadonlySet<string>): Comment[] {
  return comments.filter((comment) => isOrphanOf(comment, anchors, blockIds));
}

/**
 * The store of the comments on the page of the open item.
 *
 * The comments are in the storage of the browser, in one group for one item. The store reads
 * the group when the id of the open item changes. A comment is never in the base.
 *
 * The lookup of the quotes is the work of the DOM (`lib/comments/dom.ts`): `CommentLayer`
 * sends the result with `setAnchors`. A comment with `null` for its anchor is an orphan: the
 * page did not find its text. A comment with no entry is not an orphan: the page did not
 * look for it yet.
 */
export class ItemCommentsStore {
  /** The comments of the open item, in the order of their creation. */
  comments: Comment[] = [];
  /**
   * The result of the lookup of each comment of the page. `null` is for a comment that the
   * page looked for and did not find.
   */
  anchors: ReadonlyMap<string, Anchor | null> = new Map();
  /** The selection of the popup of a comment that is not saved yet, or `null`. */
  pending: SelectionAnchor | null = null;
  /** The ids of the comments of the popup that a click on a highlight opened. */
  openIds: string[] = [];
  /** The point of the window where the popup opens, or `null` when no popup is open. */
  popupPoint: PopupPoint | null = null;

  #app: AppStore;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore}) {
    this.#app = options.app;
    makeAutoObservable(this);
    this.#disposeReaction = reaction(
      () => this.#app.item.item?.id ?? null,
      action((id: number | null) => this.#load(id)),
      {fireImmediately: true}
    );
  }

  /** The number of comments of the item. */
  get count(): number {
    return this.comments.length;
  }

  /** The comments of the popup of a highlight. */
  get openComments(): Comment[] {
    const ids = new Set(this.openIds);
    return this.comments.filter((comment) => ids.has(comment.id));
  }

  /** The comments with a highlight. */
  get anchored(): Comment[] {
    const anchors = this.anchors;
    return this.comments.filter((comment) => (anchors.get(comment.id) ?? null) !== null);
  }

  /** The ids of the blocks of the page. */
  get blockIds(): ReadonlySet<string> {
    return new Set(this.#app.item.blocks.map((block) => block.id));
  }

  /** The orphans: a comment with no block in the page, or with no occurrence of its quote. */
  get orphans(): Comment[] {
    return orphanList(this.comments, this.anchors, this.blockIds);
  }

  /**
   * The comments with a highlight in the order of the copy: the order of the blocks on the
   * page, then the order of the highlights in a block.
   */
  get ordered(): Comment[] {
    const positions = new Map<string, number>();
    this.#app.item.blocks.forEach((block, index) => positions.set(block.id, index));
    const anchors = this.anchors;
    const entries: {comment: Comment; anchor: Anchor}[] = [];
    for (const comment of this.comments) {
      const anchor = anchors.get(comment.id);
      if (anchor !== undefined && anchor !== null) {
        entries.push({comment, anchor});
      }
    }
    return entries
      .sort(
        (left, right) =>
          (positions.get(left.comment.blockId) ?? 0) - (positions.get(right.comment.blockId) ?? 0) ||
          left.anchor.start - right.anchor.start
      )
      .map((entry) => entry.comment);
  }

  /** The Markdown of the copy of the comments of the page: the highlights in the order of the page, then the orphans. */
  get copyText(): string {
    const item = this.#app.item.item;
    if (item === null) {
      return '';
    }
    const anchors = this.anchors;
    const blockIds = this.blockIds;
    return formatComments([...this.ordered, ...this.orphans], item, (comment) =>
      isOrphanOf(comment, anchors, blockIds)
    );
  }

  /** The Markdown of the copy of the orphans only. */
  get orphansText(): string {
    const item = this.#app.item.item;
    if (item === null) {
      return '';
    }
    return formatComments(this.orphans, item, () => true);
  }

  /**
   * Opens the popup of a new comment on a selection.
   *
   * @param anchor - The anchor of the selection.
   * @param point - The point of the window where the popup opens.
   */
  startFromSelection(anchor: SelectionAnchor, point: PopupPoint): void {
    this.pending = anchor;
    this.openIds = [];
    this.popupPoint = point;
  }

  /** Closes the popup of a new comment: the selection has no comment. */
  cancelNew(): void {
    this.pending = null;
    this.popupPoint = null;
  }

  /**
   * Saves a new comment on the pending selection. Nothing happens when the text is not a
   * comment (see `commentText`), or when no selection is pending.
   *
   * @param text - The text of the comment.
   */
  saveNew(text: string): void {
    const result = commentText(text);
    const item = this.#app.item.item;
    if (result.error !== null || this.pending === null || item === null) {
      return;
    }
    this.comments = [
      ...this.comments,
      {
        id: newCommentId(),
        itemId: item.id,
        blockId: this.pending.blockId,
        quote: this.pending.quote,
        before: this.pending.before,
        after: this.pending.after,
        text: result.text,
        createdAt: new Date().toISOString()
      }
    ];
    this.#write();
    this.pending = null;
    this.popupPoint = null;
  }

  /**
   * Changes the text of a comment. Nothing happens when the text is not a comment.
   *
   * @param id - The id of the comment.
   * @param text - The new text.
   */
  save(id: string, text: string): void {
    const result = commentText(text);
    if (result.error !== null) {
      return;
    }
    this.comments = this.comments.map((comment) => (comment.id === id ? {...comment, text: result.text} : comment));
    this.#write();
    this.closePopup();
  }

  /**
   * Removes one comment.
   *
   * @param id - The id of the comment.
   */
  remove(id: string): void {
    this.comments = this.comments.filter((comment) => comment.id !== id);
    this.#write();
    this.closePopup();
  }

  /** Removes the comments of the open item. The comments of another item stay. */
  removeAll(): void {
    const item = this.#app.item.item;
    if (item === null) {
      return;
    }
    this.comments = [];
    removeComments(item.id);
    this.closePopup();
  }

  /** Removes the orphans of the open item. */
  removeOrphans(): void {
    const orphans = new Set(this.orphans.map((comment) => comment.id));
    this.comments = this.comments.filter((comment) => !orphans.has(comment.id));
    this.#write();
    this.closePopup();
  }

  /**
   * Opens the popup of a highlight: the comment of the highlight, and each comment whose
   * highlight overlaps it.
   *
   * @param id - The id of the comment of the highlight.
   * @param point - The point of the window where the popup opens.
   */
  openHighlight(id: string, point: PopupPoint): void {
    const anchor = this.anchors.get(id) ?? null;
    if (anchor === null) {
      return;
    }
    const anchors = this.anchors;
    this.openIds = this.comments
      .filter((comment) => {
        if (comment.id === id) {
          return true;
        }
        const other = anchors.get(comment.id) ?? null;
        return other !== null && other.blockId === anchor.blockId && other.start < anchor.end && other.end > anchor.start;
      })
      .map((comment) => comment.id);
    this.pending = null;
    this.popupPoint = point;
  }

  /** Closes the popup. */
  closePopup(): void {
    this.pending = null;
    this.openIds = [];
    this.popupPoint = null;
  }

  /**
   * Takes the result of the lookup of the comments in the page. The map stays the same when
   * each entry is equal: `CommentLayer` writes it at each of its runs.
   *
   * @param anchors - The anchor of each comment, or `null` when the page did not find it.
   */
  setAnchors(anchors: ReadonlyMap<string, Anchor | null>): void {
    if (!sameAnchors(this.anchors, anchors)) {
      this.anchors = anchors;
    }
  }

  /** Drops the reaction on the open item. */
  dispose(): void {
    this.#disposeReaction?.();
    this.#disposeReaction = null;
  }

  /** Reads the comments of an item in the storage. No item gives no comment. */
  #load(id: number | null): void {
    this.comments = id === null ? [] : readComments(id);
    this.anchors = new Map();
    this.pending = null;
    this.openIds = [];
    this.popupPoint = null;
  }

  /** Writes the comments of the item. No comment removes the key. */
  #write(): void {
    const item = this.#app.item.item;
    if (item === null) {
      return;
    }
    writeComments(item.id, this.comments);
  }
}
