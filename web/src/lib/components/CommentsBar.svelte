<script lang="ts">
  // The bar of the comments, at the top of the page of an item: the number of comments, the
  // copy of the comments, the removal of all the comments (in two steps: the question, then
  // `Yes`), and the list of the orphans.
  //
  // An orphan is a comment whose text is not in the page: the block changed, or the comment
  // was made in another form of the page. The list gives the first line of the copy and the
  // quote of each orphan. `Remove` removes one orphan; `Remove orphans` removes them all.
  import {onDestroy} from 'svelte';
  import {getAppStore} from '../../context.js';
  import {commentFirstLine} from '../comments/format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';

  const app = getAppStore();
  const item = mobxObservable(() => app.item.item);
  const count = mobxObservable(() => app.itemComments.count);
  const orphans = mobxObservable(() => app.itemComments.orphans);

  /** The clipboard of the browser is available (`navigator.clipboard`). */
  const clipboardAvailable = typeof navigator !== 'undefined' && navigator.clipboard !== undefined;

  /** The copy that shows `Copied`: `comments`, `orphans`, or none. */
  let copied: 'comments' | 'orphans' | null = $state(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** `true` after the click on `Remove all comments`: the bar asks the question. */
  let asking = $state(false);

  const label = $derived(count() === 1 ? '1 comment' : `${count()} comments`);

  $effect(() => {
    // A change of the comments ends the message `Copied` and the question.
    count();
    orphans();
    copied = null;
    asking = false;
  });

  onDestroy(() => {
    clearTimeout(timer);
  });

  /**
   * Copies a text to the clipboard, then shows `Copied` for two seconds.
   *
   * @param which - The copy that the button made.
   * @param text - The Markdown of the copy.
   */
  async function copy(which: 'comments' | 'orphans', text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = which;
      clearTimeout(timer);
      timer = setTimeout(() => {
        copied = null;
      }, 2000);
    } catch {
      // The browser refuses the copy: the bar shows nothing.
    }
  }
</script>

{#if item() !== null}
  <div class="comments-bar">
    <span class="count">{count() === 0 ? 'No comment' : label}</span>
    <button
      type="button"
      class="copy"
      disabled={!clipboardAvailable || count() === 0}
      onclick={() => copy('comments', app.itemComments.copyText)}
    >
      {copied === 'comments' ? 'Copied' : 'Copy comments'}
    </button>
    {#if asking}
      <span class="question">Remove the {label} of this page?</span>
      <button type="button" class="confirm" onclick={() => app.itemComments.removeAll()}>Yes</button>
      <button type="button" onclick={() => (asking = false)}>No</button>
    {:else}
      <button type="button" disabled={count() === 0} onclick={() => (asking = true)}>Remove all comments</button>
    {/if}

    {#if orphans().length > 0}
      <section class="orphan-list" aria-label="Orphan comments">
        <h3>Orphan comments</h3>
        <ul>
          {#each orphans() as orphan (orphan.id)}
            <li>
              <span class="first-line">{commentFirstLine(orphan, item()!, true)}</span>
              <blockquote>{orphan.quote}</blockquote>
              <button type="button" onclick={() => app.itemComments.remove(orphan.id)}>Remove</button>
            </li>
          {/each}
        </ul>
        <button
          type="button"
          class="copy"
          disabled={!clipboardAvailable}
          onclick={() => copy('orphans', app.itemComments.orphansText)}
        >
          {copied === 'orphans' ? 'Copied' : 'Copy orphans'}
        </button>
        <button type="button" onclick={() => app.itemComments.removeOrphans()}>Remove orphans</button>
      </section>
    {/if}
  </div>
{/if}
