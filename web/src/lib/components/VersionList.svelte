<script lang="ts">
  // The versions of an item: one line per version, with the link that opens the page of the
  // item at that version. The link replaces the entry in the history of the browser
  // (`data-router="replace"`): the button Back finds the page that was open before the
  // history. A version that cannot be rebuilt exactly has no link.
  import {getAppStore} from '../../context.js';
  import {formatTime} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';

  const app = getAppStore();
  const versions = mobxObservable(() => app.itemHistory.versions);
  /** The id of the item: its digits when the history is loaded, else the id of the URL. */
  const itemId = mobxObservable(() =>
    String(app.itemHistory.item?.id ?? app.historyRoute.data?.id ?? '')
  );
</script>

{#if versions().length === 0}
  <p class="empty">No version.</p>
{:else}
  <ul class="versions">
    {#each versions() as row (row.version)}
      <li class="version-row">
        <span class="version">Version {row.version}</span>
        <time datetime={row.at}>{formatTime(row.at)}</time>
        <span class="identity">{row.identity}</span>
        <span class="operations">{row.operations.join(', ')}</span>
        <span
          class="open"
          title={row.rebuildable ? undefined : 'This version cannot be rebuilt exactly.'}
        >
          {#if row.rebuildable}
            <a href={itemHref(itemId(), {version: row.version})} data-router="replace">Open</a>
          {:else}
            <span class="disabled" aria-disabled="true">Open</span>
          {/if}
        </span>
      </li>
    {/each}
  </ul>
{/if}
