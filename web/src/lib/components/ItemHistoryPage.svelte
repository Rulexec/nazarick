<script lang="ts">
  // The history of an item (the page `/items/:id/history`): the versions and the entries.
  // The link `Item` opens the item. It shows when the item is loaded, so that its address has
  // the digits of the id and not the slug of the URL.
  import {getAppStore} from '../../context.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import ErrorBox from './ErrorBox.svelte';
  import HistoryList from './HistoryList.svelte';
  import VersionList from './VersionList.svelte';

  const app = getAppStore();

  const item = mobxObservable(() => app.itemHistory.item);
  const rows = mobxObservable(() => app.itemHistory.rows);
  const loading = mobxObservable(() => app.itemHistory.loading);
  const error = mobxObservable(() => app.itemHistory.error);
  const apiError = mobxObservable(() => app.itemHistory.apiError);
  const id = mobxObservable(() => app.historyRoute.data?.id ?? '');
</script>

<h1>History of {item()?.title ?? `item ${id()}`}</h1>

<div class="toolbar">
  {#if item() !== null}
    <a href={itemHref(String(item()!.id))}>Item</a>
  {/if}
</div>

<ErrorBox error={error()} apiError={apiError()} />

{#if loading()}
  <p class="loading">Loading the history...</p>
{/if}

<section class="versions-section">
  <h2>Versions</h2>
  <VersionList />
</section>

<section class="entries-section">
  <h2>Entries</h2>
  <HistoryList rows={rows()} showItem={false} />
</section>
