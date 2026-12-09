<script lang="ts">
  // The page of an item: the two toggles, the banner of an old version, the system fields,
  // the fields, the relations, and the page by blocks or whole.
  //
  // The comments on a selection of the page: the bar of the comments, then the two views of
  // the page in one element (`page-content`). A selection that ends in one block opens the
  // popup of a new comment, and the browser selection goes away: the provisional highlight
  // is the only mark of the selection. A click on a highlight opens the popup of its
  // comment. `CommentLayer` puts the highlights, and `CommentPopup` shows the popup.
  import {getAppStore} from '../../context.js';
  import type {ItemDiagrams, ItemView, ItemRender} from '../../stores/routes/ItemRoute.js';
  import {historyHref} from '../../stores/routes/HistoryRoute.js';
  import {anchorOfRange} from '../comments/dom.js';
  import {formatTime} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import BlockList from './BlockList.svelte';
  import CommentLayer from './CommentLayer.svelte';
  import CommentPopup from './CommentPopup.svelte';
  import CommentsBar from './CommentsBar.svelte';
  import CopyId from './CopyId.svelte';
  import ErrorBox from './ErrorBox.svelte';
  import RelationTable from './RelationTable.svelte';
  import StatusBadge from './StatusBadge.svelte';
  import VersionBanner from './VersionBanner.svelte';
  import WholePage from './WholePage.svelte';

  const app = getAppStore();

  const item = mobxObservable(() => app.item.item);
  const loading = mobxObservable(() => app.item.loading);
  const error = mobxObservable(() => app.item.error);
  const apiError = mobxObservable(() => app.item.apiError);
  const view = mobxObservable(() => app.item.view);
  const render = mobxObservable(() => app.item.render);
  const renderEnabled = mobxObservable(() => app.item.renderEnabled);
  const hasDiagrams = mobxObservable(() => app.item.hasDiagrams);
  const diagrams = mobxObservable(() => app.item.diagrams);
  const anchor = mobxObservable(() => app.item.anchor);

  /** The element that has the two views of the page: the roots of the comments are in it. */
  let page: HTMLElement | undefined = $state();

  const fields = $derived(item() === null ? [] : Object.entries(item()!.fields));
  const isBlocks = $derived(view() === 'blocks');
  const isText = $derived(render() === 'text');
  const isSource = $derived(diagrams() === 'source');

  // The anchor: after a load, the page scrolls to the element that has the id of the hash
  // of the URL. The scroll happens one time per value of the anchor: `lastAnchor` keeps
  // the anchor that the page applied.
  let lastAnchor: string | null = null;

  $effect(() => {
    const current = item();
    const hash = anchor();
    if (current === null || hash === null) {
      lastAnchor = null;
      return;
    }
    if (lastAnchor === hash) {
      return;
    }
    const target = document.getElementById(hash);
    if (target === null) {
      return;
    }
    target.scrollIntoView?.();
    target.classList.add('target');
    lastAnchor = hash;
  });

  function setView(value: ItemView): void {
    app.item.setView(value);
  }

  function setRender(value: ItemRender): void {
    app.item.setRender(value);
  }

  function setDiagrams(value: ItemDiagrams): void {
    app.item.setDiagrams(value);
  }

  /**
   * The end of a selection with the pointer or with the keyboard, in the two views of the
   * page. A selection that is not collapsed and that is in one block opens the popup of a
   * new comment at the end of the selection. The browser selection goes away: the
   * provisional highlight is the only mark of the selection.
   */
  function onSelectionEnd(): void {
    const element = page;
    const selection = window.getSelection();
    if (element === undefined || selection === null || selection.rangeCount === 0) {
      return;
    }
    const range = selection.getRangeAt(0);
    if (range.collapsed) {
      return;
    }
    const selectionAnchor = anchorOfRange(range, element);
    if (selectionAnchor === null) {
      return;
    }
    // A browser that gives no rectangle for the range (and jsdom in the tests): the popup
    // opens at the start of the page.
    const rect = range.getBoundingClientRect?.();
    selection.removeAllRanges();
    app.itemComments.startFromSelection(selectionAnchor, {
      x: rect?.right ?? 0,
      y: rect?.bottom ?? 0,
      top: rect?.top ?? 0
    });
  }

  /**
   * A click in the two views of the page. A click on a highlight, with no selection, opens
   * the popup of the comment of the highlight under the pointer. A click on a link does
   * nothing.
   */
  function onPageClick(event: MouseEvent): void {
    const target = event.target;
    const selection = window.getSelection();
    if (!(target instanceof Element) || selection === null || !selection.isCollapsed) {
      return;
    }
    if (target.closest('a') !== null) {
      return;
    }
    const mark = target.closest<HTMLElement>('mark.comment');
    const id = mark?.dataset.commentId;
    if (mark === null || id === undefined) {
      return;
    }
    const rect = mark.getBoundingClientRect();
    app.itemComments.openHighlight(id, {x: rect.left, y: rect.bottom, top: rect.top});
  }
</script>

<h1>{item()?.title ?? 'Item'}</h1>

<ErrorBox error={error()} apiError={apiError()} />

{#if loading()}
  <p class="loading">Loading the item...</p>
{/if}

{#if item() !== null}
  <div class="toolbar">
    <div class="toggle" role="group" aria-label="View">
      <button type="button" aria-pressed={isBlocks} onclick={() => setView('blocks')}>
        Blocks
      </button>
      <button type="button" aria-pressed={!isBlocks} onclick={() => setView('page')}>
        Whole page
      </button>
    </div>
    <div class="toggle" role="group" aria-label="Render">
      <button type="button" aria-pressed={isText} onclick={() => setRender('text')}>
        Text
      </button>
      <button
        type="button"
        aria-pressed={!isText}
        disabled={!renderEnabled()}
        onclick={() => setRender('html')}
      >
        Rendered
      </button>
    </div>
    {#if hasDiagrams()}
      <div class="toggle" role="group" aria-label="Diagrams">
        <button type="button" aria-pressed={isSource} onclick={() => setDiagrams('source')}>
          Source
        </button>
        <button type="button" aria-pressed={!isSource} onclick={() => setDiagrams('rendered')}>
          Rendered
        </button>
      </div>
    {/if}
    <a href={historyHref(String(item()!.id))}>History</a>
  </div>

  <CommentsBar />

  <VersionBanner />

  <section class="system">
    <h2>System fields</h2>
    <dl class="system">
      <dt>id</dt>
      <dd><CopyId id={item()!.id} showId /></dd>
      <dt>kind</dt>
      <dd>{item()!.kind}</dd>
      <dt>slug</dt>
      <dd>{item()!.slug}</dd>
      <dt>status</dt>
      <dd><StatusBadge status={item()!.status} kind={item()!.kind} /></dd>
      <dt>project</dt>
      <dd>{item()!.project ?? '-'}</dd>
      <dt>tags</dt>
      <dd>{item()!.tags.length === 0 ? '-' : item()!.tags.join(', ')}</dd>
      <dt>source</dt>
      <dd>{item()!.source ?? '-'}</dd>
      <dt>version</dt>
      <dd>{item()!.version}</dd>
      <dt>created</dt>
      <dd><time datetime={item()!.created_at}>{formatTime(item()!.created_at)}</time></dd>
      <dt>updated</dt>
      <dd><time datetime={item()!.updated_at}>{formatTime(item()!.updated_at)}</time></dd>
      <dt>tokens</dt>
      <dd>{item()!.token_count}</dd>
      <dt>deleted</dt>
      <dd>{item()!.deleted_at ?? '-'}</dd>
    </dl>
  </section>

  <section class="fields">
    <h2>Fields</h2>
    {#if fields.length === 0}
      <p class="empty">This kind has no field.</p>
    {:else}
      <dl class="fields">
        {#each fields as [name, value] (name)}
          <dt>{name}</dt>
          <dd><code>{JSON.stringify(value)}</code></dd>
        {/each}
      </dl>
    {/if}
  </section>

  <RelationTable />

  <section class="page-section">
    <h2>Page</h2>
    <div
      class="page-content"
      role="presentation"
      bind:this={page}
      onmouseup={onSelectionEnd}
      onkeyup={onSelectionEnd}
      onclick={onPageClick}
    >
      {#if isBlocks}
        <BlockList />
      {:else}
        <WholePage />
      {/if}
    </div>
    <CommentLayer page={page} />
    <CommentPopup />
  </section>
{/if}
