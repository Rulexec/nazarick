<script lang="ts">
  // The popup of a comment: at the end of a selection (a new comment), or on a highlight
  // (the comment of the highlight, and each comment that overlaps it). It opens under the
  // selection, or above it when its buttons would be below the window.
  //
  // - A new comment has a field and the buttons `Save` and `Cancel`.
  // - A highlight has one part per comment, with the text and the buttons `Save` and
  //   `Remove`, and the button `Close` at the end. `Remove` removes its comment only.
  // - The key Escape, `Cancel` and `Close` close the popup. A comment that is not saved
  //   is lost.
  import {tick} from 'svelte';
  import {getAppStore} from '../../context.js';
  import {commentText} from '../comments/anchor.js';
  import {POPUP_MARGIN, popupTop} from '../comments/popup.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';

  const app = getAppStore();
  const pending = mobxObservable(() => app.itemComments.pending);
  const openComments = mobxObservable(() => app.itemComments.openComments);
  const point = mobxObservable(() => app.itemComments.popupPoint);

  /** The width of the popup (`22rem` in `global.css`), in pixels at the size of the root. */
  const WIDTH_PX = 22 * 16;

  /** The box of the popup. */
  let box: HTMLDivElement | null = $state(null);
  /** The text of a new comment. */
  let text = $state('');
  /** The text of each comment of a highlight, in the order of `openComments`. */
  let texts = $state<string[]>([]);
  /** The message of the error of the last save, or `null`. */
  let error = $state<string | null>(null);

  /** `true` when the popup shows. */
  let open = $derived(point() !== null && (pending() !== null || openComments().length > 0));
  /** The quote at the top of the popup: the selection, or the quote of the first comment. */
  let quote = $derived(pending()?.quote ?? openComments()[0]?.quote ?? '');
  /** The distance from the left of the window. The popup stays inside the window. */
  let left = $derived(Math.max(POPUP_MARGIN, Math.min(point()?.x ?? 0, window.innerWidth - WIDTH_PX - POPUP_MARGIN)));
  /**
   * The height of the popup, read after each update of its content. It is 0 before the first
   * read, thus the first position is under the selection.
   */
  let height = $state(0);
  /**
   * The distance from the top of the window: under the selection when the popup has room,
   * above it when its buttons would be below the window (see `popupTop`).
   */
  let top = $derived.by(() => {
    const at = point();
    if (at === null) {
      return 0;
    }
    return popupTop(at.y, at.top ?? at.y, height, window.innerHeight);
  });

  $effect(() => {
    // The reads make the effect run again at each change of the content of the popup.
    open;
    quote;
    pending();
    openComments();
    error;
    void tick().then(() => {
      height = box?.offsetHeight ?? 0;
    });
  });

  $effect(() => {
    // The fields start with the text of the comments each time the popup opens on another
    // selection or highlight.
    const list = openComments();
    const selection = pending();
    text = '';
    texts = list.map((comment) => comment.text);
    error = null;
    if (selection !== null || list.length > 0) {
      // The field has the focus when the popup opens.
      void tick().then(() => box?.querySelector('textarea')?.focus());
    }
  });

  /** Saves a new comment. A text with an empty line shows the message of the error. */
  function saveNew(): void {
    const result = commentText(text);
    if (result.error !== null) {
      error = result.error;
      return;
    }
    app.itemComments.saveNew(text);
  }

  /**
   * Changes the text of a comment.
   *
   * @param id - The id of the comment.
   * @param value - The new text.
   */
  function save(id: string, value: string | undefined): void {
    const result = commentText(value ?? '');
    if (result.error !== null) {
      error = result.error;
      return;
    }
    app.itemComments.save(id, result.text);
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      app.itemComments.closePopup();
    }
  }
</script>

<svelte:window onkeydown={onKeyDown} />

{#if open}
  <div class="comment-popup" role="dialog" aria-label="Comment" bind:this={box} style:left="{left}px" style:top="{top}px">
    <blockquote>{quote}</blockquote>
    {#if pending() !== null}
      <textarea aria-label="Comment" rows="4" bind:value={text}></textarea>
      {#if error !== null}
        <p class="comment-error" role="alert">{error}</p>
      {/if}
      <div class="actions">
        <button type="button" class="save" disabled={text.trim() === ''} onclick={saveNew}>Save</button>
        <button type="button" onclick={() => app.itemComments.closePopup()}>Cancel</button>
      </div>
    {:else}
      {#each openComments() as comment, index (comment.id)}
        <div class="comment-part">
          <textarea aria-label="Comment {index + 1}" rows="4" bind:value={texts[index]}></textarea>
          {#if error !== null}
            <p class="comment-error" role="alert">{error}</p>
          {/if}
          <div class="actions">
            <button type="button" class="save" disabled={(texts[index] ?? '').trim() === ''} onclick={() => save(comment.id, texts[index])}>
              Save
            </button>
            <button type="button" onclick={() => app.itemComments.remove(comment.id)}>Remove</button>
          </div>
        </div>
      {/each}
      <div class="actions">
        <button type="button" onclick={() => app.itemComments.closePopup()}>Close</button>
      </div>
    {/if}
  </div>
{/if}
