<script lang="ts">
  // The relations of the item, in one table. Each row is one type and one other item: a
  // relation that is in the two directions is one row, with the direction `both`. The row
  // has the other item, its status, its kind, the direction, the type and the time of its
  // last change.
  //
  // Above the table, the filter: the group of the statuses, the checkbox of each status of
  // that group, and the kind. The head of each column is a button: a click sorts the table
  // by that column, and a second click reverses the order.
  //
  // The store of the item has the state of the filter and of the sort, and it keeps the last
  // choice of the human in the preferences.
  import {getAppStore} from '../../context.js';
  import type {RelationSortKey, RelationStatusGroup} from '../../stores/ItemStore.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import {formatTime} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import CopyId from './CopyId.svelte';
  import StatusBadge from './StatusBadge.svelte';

  const app = getAppStore();

  const rows = mobxObservable(() => app.item.relationRows);
  const total = mobxObservable(() => app.item.relationMerged.length);
  const isOldVersion = mobxObservable(() => app.item.isOldVersion);
  const statusGroup = mobxObservable(() => app.item.relationStatusGroup);
  const statusOptions = mobxObservable(() => app.item.relationStatusOptions);
  const hiddenStatuses = mobxObservable(() => app.item.relationHiddenList);
  const kinds = mobxObservable(() => app.item.relationKinds);
  const kind = mobxObservable(() => app.item.relationKindFilter);
  const sortKey = mobxObservable(() => app.item.relationSortKey);
  const sortDirection = mobxObservable(() => app.item.relationSortDirection);

  /** The columns of the table, in order. The key of a column is the key of its sort. */
  const COLUMNS: readonly {key: RelationSortKey; label: string}[] = [
    {key: 'title', label: 'Title'},
    {key: 'status', label: 'Status'},
    {key: 'kind', label: 'Kind'},
    {key: 'direction', label: 'Direction'},
    {key: 'type', label: 'Type'},
    {key: 'updated', label: 'Updated'}
  ];

  /** The value of `aria-sort` for the head of a column: the order of the sort, or nothing. */
  function ariaSort(key: RelationSortKey): 'ascending' | 'descending' | undefined {
    if (key !== sortKey()) {
      return undefined;
    }
    return sortDirection() === 'asc' ? 'ascending' : 'descending';
  }
</script>

<section class="relations">
  <h2>Relations</h2>

  {#if isOldVersion()}
    <p class="empty">This version has no relations.</p>
  {:else if total() === 0}
    <p class="empty">This item has no relation.</p>
  {:else}
    <div class="filters">
      <label>
        Status
        <select
          value={statusGroup()}
          onchange={(event) => app.item.setRelationStatusGroup(event.currentTarget.value as RelationStatusGroup)}
        >
          <option value="open">Open</option>
          <option value="done">Done</option>
          <option value="all">All</option>
        </select>
      </label>
      <details class="relation-statuses">
        <summary>
          Statuses
          {#if hiddenStatuses().length > 0}({hiddenStatuses().length} hidden){/if}
        </summary>
        {#if statusOptions().length === 0}
          <p class="empty">This group has no status in the table.</p>
        {:else}
          <ul class="relation-status-list">
            {#each statusOptions() as option (option.kind + option.status)}
              <li>
                <label class="check">
                  <input
                    type="checkbox"
                    checked={!hiddenStatuses().includes(option.status)}
                    onchange={() => app.item.toggleRelationStatus(option.status)}
                  />
                  <StatusBadge status={option.status} kind={option.kind} />
                </label>
              </li>
            {/each}
          </ul>
        {/if}
      </details>
      <label>
        Kind
        <select value={kind()} onchange={(event) => app.item.setRelationKind(event.currentTarget.value)}>
          <option value="">All</option>
          {#each kinds() as name (name)}
            <option value={name}>{name}</option>
          {/each}
        </select>
      </label>
    </div>

    {#if rows().length === 0}
      <p class="empty">
        No relation with this filter.
        <button type="button" onclick={() => app.item.resetRelationFilter()}>Reset the filter</button>
      </p>
    {:else}
      <div class="table-scroll">
        <table class="relations-table">
          <thead>
            <tr>
              {#each COLUMNS as column (column.key)}
                <th aria-sort={ariaSort(column.key)}>
                  <button type="button" class="sort" onclick={() => app.item.setRelationSort(column.key)}>
                    {column.label}
                    {#if column.key === sortKey()}
                      <span class="order" aria-hidden="true">{sortDirection() === 'asc' ? '↑' : '↓'}</span>
                    {/if}
                  </button>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each rows() as row (row.type + row.direction + String(row.other.id))}
              <tr class="relation">
                <td class="title">
                  {#if row.dangling}
                    <span class="dangling">missing item</span>
                  {:else}
                    <a class="link" href={itemHref(String(row.other.id))}>
                      #{row.other.id} {row.other.title}
                    </a><CopyId id={row.other.id} />
                    {#if row.other.deleted}
                      <span class="deleted">deleted</span>
                    {/if}
                  {/if}
                </td>
                <td class="status">
                  {#if !row.dangling}
                    <StatusBadge status={row.other.status} kind={row.other.kind} />
                  {/if}
                </td>
                <td class="kind">{row.dangling ? '' : row.other.kind}</td>
                <td class="direction">{row.direction}</td>
                <td class="type">{row.type}</td>
                <td class="updated">
                  {#if !row.dangling}
                    <time datetime={row.other.updated_at}>{formatTime(row.other.updated_at)}</time>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}

    <p class="count">{rows().length} of {total()} relations</p>
  {/if}
</section>
