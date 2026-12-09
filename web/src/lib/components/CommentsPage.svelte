<script lang="ts">
  // The page of the comments of all the pages (the page `/comments`): the count, the copy of
  // all the comments, the removal of all the comments, and one group for each page that has
  // comments.
  //
  // A group has the title of its page (a link to the page), the number of its comments, its
  // copy (`Copy comments`), and `Remove all` (in two steps: the question, then `Yes`). Its
  // comments are in the order of their creation: the first line of the copy, the quote, the
  // text, the time, and the buttons `Copy` (that comment) and `Remove`.
  //
  // The group with the newest comment is last. This page does not read the text of the pages:
  // no comment is an orphan here. The page of an item has the list of its orphans.
  import {onDestroy} from 'svelte';
  import {getAppStore} from '../../context.js';
  import type {Comment} from '../comments/anchor.js';
  import {commentFirstLine, formatComment} from '../comments/format.js';
  import {formatTime} from '../format.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import type {CommentGroup} from '../../stores/AllCommentsStore.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import ErrorBox from './ErrorBox.svelte';

  const app = getAppStore();

  const groups = mobxObservable(() => app.comments.groups);
  const loading = mobxObservable(() => app.comments.loading);
  const error = mobxObservable(() => app.comments.error);
  const apiError = mobxObservable(() => app.comments.apiError);
  const count = mobxObservable(() => app.comments.count);

  /** The clipboard of the browser is available (`navigator.clipboard`). */
  const clipboardAvailable = typeof navigator !== 'undefined' && navigator.clipboard !== undefined;

  /** The key of the copy that shows `Copied`: `all`, `page-<id>`, `comment-<id>`, or none. */
  let copied: string | null = $state(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** The key of the page whose removal asks the question: `all`, `page-<id>`, or none. */
  let asking: string | null = $state(null);

  /** `comment` or `comments`, for one count. */
  function plural(n: number): string {
    return n === 1 ? 'comment' : 'comments';
  }

  /** The count at the top: the number of the comments and of the pages. */
  const summary = $derived.by(() => {
    const n = count();
    if (n === 0) {
      return 'No comment on any page.';
    }
    const pages = groups().length;
    return `${n} ${plural(n)} on ${pages} ${pages === 1 ? 'page' : 'pages'}`;
  });

  /** The count of a group. */
  function countOf(group: CommentGroup): string {
    return `${group.comments.length} ${plural(group.comments.length)}`;
  }

  /** The title of a page: the title of its row, or `Item #<id>` when the row did not come. */
  function titleOf(group: CommentGroup): string {
    return group.row === null ? `Item #${group.itemId}` : group.row.title;
  }

  /** The item of the copy of a group: its id and its slug, when the row came. */
  function itemOf(group: CommentGroup): {id: number; slug: string | null} {
    return {id: group.itemId, slug: group.row?.slug ?? null};
  }

  /** The copy of one comment: the first line, the quote and its text. */
  function commentTextOf(group: CommentGroup, comment: Comment): string {
    return `${formatComment(comment, itemOf(group), false)}\n`;
  }

  $effect(() => {
    // A change of the comments ends the message `Copied`.
    count();
    copied = null;
  });

  $effect(() => {
    // With no comment, the question of the removal of all the comments has no object.
    if (count() === 0) {
      asking = null;
    }
  });

  onDestroy(() => {
    clearTimeout(timer);
  });

  /**
   * Copies a text to the clipboard, then shows `Copied` for two seconds.
   *
   * @param key - The key of the button that made the copy.
   * @param text - The Markdown of the copy.
   */
  async function copy(key: string, text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = key;
      clearTimeout(timer);
      timer = setTimeout(() => {
        copied = null;
      }, 2000);
    } catch {
      // The browser refuses the copy: the page shows nothing.
    }
  }

  /** Removes the comments after `Yes`: all of them, or those of one page. */
  function confirmRemoval(): void {
    if (asking === 'all') {
      app.comments.removeAll();
    } else if (asking !== null) {
      app.comments.removeItem(Number(asking.slice('page-'.length)));
    }
    asking = null;
  }
</script>

<h1>Comments</h1>

<ErrorBox error={error()} apiError={apiError()} />

{#if loading()}
  <p class="loading">Loading the comments...</p>
{/if}

<div class="comments-summary">
  <span class="count">{summary}</span>
  <button
    type="button"
    class="copy"
    disabled={!clipboardAvailable || loading() || count() === 0}
    onclick={() => copy('all', app.comments.copyText)}
  >
    {copied === 'all' ? 'Copied' : 'Copy all comments'}
  </button>
  {#if asking === 'all'}
    <span class="question">Remove the {count()} {plural(count())} of all the pages?</span>
    <button type="button" class="confirm" onclick={confirmRemoval}>Yes</button>
    <button type="button" onclick={() => (asking = null)}>No</button>
  {:else}
    <button type="button" disabled={count() === 0} onclick={() => (asking = 'all')}>
      Remove all comments
    </button>
  {/if}
</div>

{#each groups() as group (group.itemId)}
  {@const pageKey = `page-${group.itemId}`}
  <section class="comment-group" id={`comments-${group.itemId}`}>
    <header class="comment-group-header">
      <h2>
        <a href={itemHref(String(group.itemId))}>{titleOf(group)}</a>
        {#if group.row?.deleted}
          <span class="mark">deleted</span>
        {/if}
      </h2>
      <span class="count">{countOf(group)}</span>
      <button
        type="button"
        class="copy"
        disabled={!clipboardAvailable || loading()}
        onclick={() => copy(pageKey, app.comments.textOf(group.itemId))}
      >
        {copied === pageKey ? 'Copied' : 'Copy comments'}
      </button>
      {#if asking === pageKey}
        <span class="question">Remove the {countOf(group)} of this page?</span>
        <button type="button" class="confirm" onclick={confirmRemoval}>Yes</button>
        <button type="button" onclick={() => (asking = null)}>No</button>
      {:else}
        <button type="button" onclick={() => (asking = pageKey)}>Remove all</button>
      {/if}
    </header>
    <ul class="comment-list">
      {#each group.comments as comment (comment.id)}
        {@const commentKey = `comment-${comment.id}`}
        <li class="comment-entry">
          <span class="first-line">{commentFirstLine(comment, itemOf(group), false)}</span>
          <blockquote>{comment.quote}</blockquote>
          <p class="text">{comment.text}</p>
          <time datetime={comment.createdAt}>{formatTime(comment.createdAt)}</time>
          <button
            type="button"
            class="copy"
            disabled={!clipboardAvailable || loading()}
            onclick={() => copy(commentKey, commentTextOf(group, comment))}
          >
            {copied === commentKey ? 'Copied' : 'Copy'}
          </button>
          <button type="button" onclick={() => app.comments.remove(group.itemId, comment.id)}>
            Remove
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/each}
