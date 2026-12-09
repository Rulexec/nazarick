<script lang="ts">
  // The tree of the entries: a flat list with one row for each node that the tree shows. The
  // depth of a row is in `aria-level`, and the CSS indents the row. A row is on one line: a
  // title that does not fit is cut with an ellipsis, and the tooltip has the full title.
  //
  // The tree has one root for each value of `root_items` in the config, or one root when the
  // human uses `Use as root`. A value that names no item gives a row with an error and no
  // link.
  //
  // The title of a row is a link: the router changes the page on a plain click, and a click
  // with a modifier key opens a new tab. The control of the expansion is a button: it changes
  // a detail of the same page.
  import {getAppStore} from '../../context.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import {missingRootText} from '../../stores/TreeStore.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {tooltipIfOverflow} from '../../util/tooltipIfOverflow.js';

  const app = getAppStore();

  const rows = mobxObservable(() => app.tree.visibleNodes);
  const currentItemId = mobxObservable(() => app.tree.currentItemId);
</script>

{#if rows().length === 0}
  <p class="empty">No entry. The key 'root_items' of a project in the config gives the roots of the tree.</p>
{:else}
  <ul class="tree" role="tree" aria-label="Entries">
    {#each rows() as row (row.key)}
      {#if row.missing !== null}
        <!-- The row of a value of the config that names no item: no toggle, no link. -->
        <li
          class="tree-row tree-row-missing"
          role="treeitem"
          aria-level={row.depth + 1}
          aria-selected="false"
          style="--depth: {row.depth}"
        >
          <span class="tree-spacer" aria-hidden="true"></span>
          <span class="tree-title">{row.title}</span>
          <span class="tree-error" role="alert">
            <span class="tree-error-message" title={missingRootText(row.missing)}>
              {missingRootText(row.missing)}
            </span>
          </span>
        </li>
      {:else}
        <li
          class="tree-row"
          role="treeitem"
          aria-level={row.depth + 1}
          aria-selected={row.id === currentItemId()}
          style="--depth: {row.depth}"
        >
          {#if row.hasChildren}
            <button
              type="button"
              class="tree-toggle"
              aria-expanded={row.expanded}
              aria-label="{row.expanded ? 'Collapse' : 'Expand'} {row.title}"
              onclick={() => app.tree.toggle(row.key)}
            >
              {row.expanded ? '▾' : '▸'}
            </button>
          {:else}
            <span class="tree-spacer" aria-hidden="true"></span>
          {/if}
          <a
            class="link"
            href={itemHref(String(row.id))}
            aria-current={row.id === currentItemId() ? 'page' : undefined}
            use:tooltipIfOverflow={{text: row.title, hint: row.hint}}
          >
            {row.title}
          </a>
          {#if row.loading}
            <span class="tree-state">Loading...</span>
          {/if}
          {#if row.error !== null}
            <span class="tree-error" role="alert">
              <span class="tree-error-message" title={row.error}>{row.error}</span>
              <button type="button" onclick={() => app.tree.retry(row.key)}>Retry</button>
            </span>
          {/if}
        </li>
      {/if}
    {/each}
  </ul>
{/if}
