<script lang="ts">
  // The highlights of the comments on the page of an item.
  //
  // The page (`ItemPage.svelte`) has the roots of the comments: the elements with the
  // attribute `data-block-ids`. After each change of the page, of the comments, of the
  // selection of a new comment, or of the popup, the effect does the work on the DOM:
  //
  // - It removes the highlights of the run before.
  // - For each comment, it looks for its quote (`anchorOfComment`) and puts a `<mark>` on it.
  //   The result of the lookup goes to the store with `setAnchors`: a comment with no
  //   occurrence is an orphan.
  // - It puts a provisional highlight on the selection of a new comment (`pending`).
  // - It marks the highlights of the comments of the popup (`active`).
  //
  // The effect runs after the update of the DOM, and it waits for `tick()`: the DOM is that
  // of the new page. It reads the values of the store before the wait, thus a change of the
  // store runs the effect again. It does not read `anchors` and `orphans`: the effect writes
  // the first, and the second comes from it.
  import {tick} from 'svelte';
  import {getAppStore} from '../../context.js';
  import type {Anchor, Comment, SelectionAnchor} from '../comments/anchor.js';
  import {anchorOfComment, findBlock, highlight, markClass, removeHighlights} from '../comments/dom.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';

  let {
    /** The element that has the two views of the page. It is absent before the mount. */
    page
  }: {
    page: HTMLElement | undefined;
  } = $props();

  const app = getAppStore();
  const item = mobxObservable(() => app.item.item);
  const view = mobxObservable(() => app.item.view);
  const render = mobxObservable(() => app.item.render);
  const comments = mobxObservable(() => app.itemComments.comments);
  const pending = mobxObservable(() => app.itemComments.pending);
  const openIds = mobxObservable(() => app.itemComments.openIds);

  /** The id of the marks of the provisional highlight. It is not the id of a comment. */
  const PENDING = 'pending';

  $effect(() => {
    // The reads make the effect run again at each change.
    const element = page;
    const currentItem = item();
    const list = comments();
    const selection = pending();
    const ids = openIds();
    view();
    render();
    if (element === undefined || currentItem === null) {
      return;
    }
    void tick().then(() => apply(element, list, selection, ids));
  });

  /**
   * Puts the highlights on the page.
   *
   * @param element - The element that has the two views of the page.
   * @param list - The comments of the item.
   * @param selection - The selection of a new comment, or `null`.
   * @param ids - The ids of the comments of the popup.
   */
  function apply(element: HTMLElement, list: readonly Comment[], selection: SelectionAnchor | null, ids: readonly string[]): void {
    removeHighlights(element);
    const anchors = new Map<string, Anchor | null>();
    for (const comment of list) {
      const found = anchorOfComment(element, comment);
      if (found === null) {
        anchors.set(comment.id, null);
        continue;
      }
      anchors.set(comment.id, {blockId: comment.blockId, start: found.start, end: found.end});
      highlight(found.nodes, found.start, found.end, comment.id);
    }
    if (selection !== null) {
      const block = findBlock(element, selection.blockId);
      if (block !== null) {
        highlight(block.nodes, selection.start, selection.end, PENDING, PENDING);
      }
    }
    for (const id of ids) {
      markClass(element, id, 'active');
    }
    app.itemComments.setAnchors(anchors);
  }
</script>
