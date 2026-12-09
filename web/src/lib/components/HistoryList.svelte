<script lang="ts">
  // The table of the entries of a history: the page of the history of an item and the page
  // of the global history show it. The component takes the rows as a property because the
  // two pages read two stores. The links open the item through their address: the router
  // reads it on a plain click.
  import {formatTime} from '../format.js';
  import type {HistoryRow} from '../history/rows.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';

  interface Props {
    /** The rows of the history, the newest first. */
    rows: HistoryRow[];
    /** `true` to show the column of the item (the global history). */
    showItem: boolean;
  }

  let {rows, showItem = false}: Props = $props();

  /** The entries (`entry`) whose texts are fully shown. The other entries are collapsed. */
  let expanded = $state<Record<number, boolean>>({});

  function isExpanded(entry: number): boolean {
    return expanded[entry] === true;
  }

  function toggle(entry: number): void {
    expanded = { ...expanded, [entry]: !isExpanded(entry) };
  }

  /**
   * The click on the row changes the collapse of the row. The click on a link of the row does
   * not: the link opens the item, and the event must reach `window` for the router (no
   * `stopPropagation()`).
   */
  function rowClicked(event: MouseEvent, entry: number): void {
    const target = event.target;
    if (target instanceof Element && target.closest('a') !== null) {
      return;
    }
    toggle(entry);
  }
</script>

{#if rows.length === 0}
  <p class="empty">No entry.</p>
{:else}
  <div class="table-scroll">
    <table class="history">
      <thead>
        <tr>
          <th class="narrow">time</th>
          <th class="narrow">identity</th>
          <th class="narrow">operation</th>
          <th class="narrow">entity</th>
          {#if showItem}
            <th class="narrow">item</th>
          {/if}
          <th class="narrow">block</th>
          <th>before</th>
          <th>after</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as row (row.entry)}
          <tr
            class="entry"
            class:expanded={isExpanded(row.entry)}
            onclick={(event) => rowClicked(event, row.entry)}
            title="Show the full texts, or collapse them"
          >
            <td class="narrow"><time datetime={row.at}>{formatTime(row.at)}</time></td>
            <td class="narrow">{row.identity}</td>
            <td class="narrow"><code class="operation">{row.operation}</code></td>
            <td class="narrow">{row.entity ?? '-'}</td>
            {#if showItem}
              <td class="narrow">
                {#if row.itemId === null}
                  -
                {:else}
                  <a class="link" href={itemHref(String(row.itemId))}>#{row.itemId}</a>
                {/if}
              </td>
            {/if}
            <td class="narrow">
              {#if row.itemId !== null && row.blockId !== null}
                <a
                  class="link"
                  href={itemHref(String(row.itemId), { hash: 'block-' + row.blockId })}
                >
                  {row.blockId}
                </a>
              {:else}
                {row.blockId ?? '-'}
              {/if}
            </td>
            <td><pre class="state" class:collapsed={!isExpanded(row.entry)}>{row.before}</pre></td>
            <td><pre class="state" class:collapsed={!isExpanded(row.entry)}>{row.after}</pre></td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
