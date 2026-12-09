<script lang="ts">
  // The view of the page by blocks: one box per block, with the Markdown as text.
  // A Mermaid block shows the box of its diagram in place of the text.
  //
  // The text of a block is a root of the comments: the element `pre.block-text` has the
  // attribute `data-block-ids` with the id of the block. A highlight of a comment cuts the
  // text nodes, thus a new Markdown makes a new box: the key of the list has the Markdown.
  import {getAppStore} from '../../context.js';
  import {originText} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import MermaidDiagram from './MermaidDiagram.svelte';

  const app = getAppStore();
  const blocks = mobxObservable(() => app.item.blocks);
  const mermaidSources = mobxObservable(() => app.item.mermaidSources);

  /** The key of a box in the list: a new Markdown makes a new box. */
  function keyOf(block: {id: string; markdown: string}): string {
    return `${block.id}\n${block.markdown}`;
  }
</script>

<div class="blocks">
  {#if blocks().length === 0}
    <p class="empty">The page has no block.</p>
  {:else}
    {#each blocks() as block (keyOf(block))}
      <div class="block" class:phantom={block.phantom} id={'block-' + block.id}>
        <header>
          <span class="id">{block.id}</span>
          {#if block.phantom}
            <span class="gate">gate: {block.gate ?? '-'}</span>
          {/if}
          <span class="origin">origin: {originText(block.origin)}</span>
        </header>
        {#if mermaidSources().has(block.id)}
          <MermaidDiagram
            blockId={block.id}
            source={mermaidSources().get(block.id)!}
            markdown={block.markdown}
          />
        {:else}
          <pre class="block-text" data-block-ids={block.id}>{block.markdown}</pre>
        {/if}
      </div>
    {/each}
  {/if}
</div>
