<script lang="ts">
  // The global history (the page `/history`): the filters and the table of the entries.
  import {getAppStore} from '../../context.js';
  import type {GlobalHistoryFilterName} from '../../stores/routes/GlobalHistoryRoute.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import ErrorBox from './ErrorBox.svelte';
  import HistoryList from './HistoryList.svelte';

  const app = getAppStore();

  const rows = mobxObservable(() => app.globalHistory.rows);
  const loading = mobxObservable(() => app.globalHistory.loading);
  const error = mobxObservable(() => app.globalHistory.error);
  const apiError = mobxObservable(() => app.globalHistory.apiError);
  const item = mobxObservable(() => String(app.globalHistoryRoute.data?.item ?? ''));
  const identity = mobxObservable(() => app.globalHistoryRoute.data?.identity ?? '');
  const since = mobxObservable(() => app.globalHistoryRoute.data?.since ?? '');
  const limit = mobxObservable(() => {
    const data = app.globalHistoryRoute.data;
    return data?.limit === undefined ? '' : String(data.limit);
  });

  /** The limits that the form proposes. */
  const LIMITS: readonly string[] = ['20', '50', '100', '200'];

  /** Sets a filter: the store loads the entries when the URL changes. */
  function setFilter(name: GlobalHistoryFilterName, value: string): void {
    app.globalHistory.setFilter(name, value);
  }
</script>

<h1>History</h1>

<form class="history-form" onsubmit={(event) => event.preventDefault()}>
  <p class="field">
    <label for="history-item">Item (id)</label>
    <input
      id="history-item"
      type="text"
      inputmode="numeric"
      value={item()}
      oninput={(event) => setFilter('item', event.currentTarget.value)}
    />
  </p>
  <p class="field">
    <label for="history-identity">Identity</label>
    <input
      id="history-identity"
      type="text"
      value={identity()}
      oninput={(event) => setFilter('identity', event.currentTarget.value)}
    />
  </p>
  <p class="field">
    <label for="history-since">Since</label>
    <input
      id="history-since"
      type="date"
      value={since()}
      oninput={(event) => setFilter('since', event.currentTarget.value)}
    />
  </p>
  <p class="field">
    <label for="history-limit">Limit</label>
    <select
      id="history-limit"
      value={limit()}
      onchange={(event) => setFilter('limit', event.currentTarget.value)}
    >
      <option value="">Default</option>
      {#each LIMITS as value (value)}
        <option {value}>{value}</option>
      {/each}
    </select>
  </p>
</form>

<ErrorBox error={error()} apiError={apiError()} />

{#if loading()}
  <p class="loading">Loading the history...</p>
{/if}

<HistoryList rows={rows()} showItem={true} />

{#if error() === null}
  <p class="count">{rows().length} entries</p>
{/if}
