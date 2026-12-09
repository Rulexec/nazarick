<script lang="ts">
  // The list of the items (the page `/`): the three filters, the sort, and the table of the rows.
  // The title of a row is a link to the item: its `href` is the address of the page of the item.
  import {getAppStore} from '../../context.js';
  import {formatTime} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import type {ItemsSort} from '../api/nazarickApi.js';
  import CopyId from './CopyId.svelte';
  import ErrorBox from './ErrorBox.svelte';
  import StatusBadge from './StatusBadge.svelte';

  const app = getAppStore();

  const rows = mobxObservable(() => app.itemsList.rows);
  const loading = mobxObservable(() => app.itemsList.loading);
  const error = mobxObservable(() => app.itemsList.error);
  const apiError = mobxObservable(() => app.itemsList.apiError);
  const kinds = mobxObservable(() => app.describe.kinds);
  const projects = mobxObservable(() => app.describe.projects);
  const kind = mobxObservable(() => app.itemsRoute.data?.kind ?? '');
  const project = mobxObservable(() => app.itemsRoute.data?.project ?? '');
  const status = mobxObservable(() => app.itemsRoute.data?.status ?? 'active');
  const sort = mobxObservable(() => app.itemsRoute.data?.sort ?? 'updated_desc');

  /** The values of the filter of the status. The API is `active` by default. */
  const STATUSES: readonly ('active' | 'all' | 'archived')[] = ['active', 'all', 'archived'];

  /** The values of the sort of the list, and the text of each value. */
  const SORTS: readonly {value: ItemsSort; text: string}[] = [
    {value: 'updated_desc', text: 'last change first'},
    {value: 'tokens_desc', text: 'tokens, largest first'},
    {value: 'tokens_asc', text: 'tokens, smallest first'}
  ];
</script>

<h1>Items</h1>

<ErrorBox error={error()} apiError={apiError()} />

<p class="filters">
  <label>
    Kind
    <select
      value={kind()}
      onchange={(event) => app.itemsList.setFilter('kind', event.currentTarget.value)}
    >
      <option value="">All</option>
      {#each kinds() as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </label>
  <label>
    Project
    <select
      value={project()}
      onchange={(event) => app.itemsList.setFilter('project', event.currentTarget.value)}
    >
      <option value="">All</option>
      {#each projects() as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </label>
  <label>
    Status
    <select
      value={status()}
      onchange={(event) => app.itemsList.setFilter('status', event.currentTarget.value)}
    >
      {#each STATUSES as value (value)}
        <option {value}>{value}</option>
      {/each}
    </select>
  </label>
  <label>
    Sort
    <select
      value={sort()}
      onchange={(event) => app.itemsList.setFilter('sort', event.currentTarget.value)}
    >
      {#each SORTS as option (option.value)}
        <option value={option.value}>{option.text}</option>
      {/each}
    </select>
  </label>
</p>

{#if loading()}
  <p class="loading">Loading the items...</p>
{/if}

{#if rows().length === 0}
  {#if !loading() && error() === null}
    <p class="empty">No item.</p>
  {/if}
{:else}
  <table class="items">
    <thead>
      <tr>
        <th>id</th>
        <th>kind</th>
        <th>title</th>
        <th>status</th>
        <th>project</th>
        <th>tokens</th>
        <th>updated</th>
      </tr>
    </thead>
    <tbody>
      {#each rows() as row (row.id)}
        <tr class="item">
          <td class="id">{row.id}<CopyId id={row.id} /></td>
          <td>{row.kind}</td>
          <td>
            <a class="link" href={itemHref(String(row.id))}>
              {row.title}
            </a>
          </td>
          <td>
            <StatusBadge status={row.status} kind={row.kind} />
          </td>
          <td>{row.project ?? '-'}</td>
          <td class="tokens">{row.token_count}</td>
          <td><time datetime={row.updated_at}>{formatTime(row.updated_at)}</time></td>
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

{#if error() === null}
  <p class="count">{rows().length} items</p>
{/if}
