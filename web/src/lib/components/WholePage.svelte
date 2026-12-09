<script lang="ts">
  // The view of the whole page: the page as one Markdown text, or as rendered HTML.
  // Each Mermaid block is a segment: the box of its diagram is between the segments of text.
  // The button `Copy page` copies the Markdown of the page (without the marks) to the
  // clipboard.
  //
  // Each block keeps a root of the comments (the attribute `data-block-ids`) inside the
  // text of the page: a `span.page-block` for each piece in the form as text, and the
  // elements of the blocks in the rendered HTML (`renderMarkdownWithBlocks`). A highlight
  // cuts the text nodes, thus a new Markdown makes a new element: the key of a piece has
  // the Markdown.
  import {onDestroy} from 'svelte';
  import {getAppStore} from '../../context.js';
  import {renderMarkdownWithBlocks} from '../markdown/renderMarkdownBlocks.js';
  import type {Piece, Segment} from '../markdown/renderPage.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import MermaidDiagram from './MermaidDiagram.svelte';

  const app = getAppStore();

  const render = mobxObservable(() => app.item.render);
  const text = mobxObservable(() => app.item.pageTextWithMarks);
  const groups = mobxObservable(() => app.item.pageGroups);
  const segments = mobxObservable(() => app.item.pageSegments);
  const segmentPieces = mobxObservable(() => app.item.pageSegmentPieces);
  const groupPieces = mobxObservable(() => app.item.pageGroupPieces);

  /** `true` the short time after a copy. */
  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** The clipboard of the browser is available (`navigator.clipboard`). */
  const clipboardAvailable = typeof navigator !== 'undefined' && navigator.clipboard !== undefined;

  $effect(() => {
    // A new page ends the message `Copied`.
    text();
    copied = false;
  });

  onDestroy(() => {
    clearTimeout(timer);
  });

  /** Copies the Markdown of the page to the clipboard. */
  async function copyPage(): Promise<void> {
    try {
      await navigator.clipboard.writeText(app.item.pageText);
      copied = true;
      clearTimeout(timer);
      timer = setTimeout(() => {
        copied = false;
      }, 2000);
    } catch {
      // The browser refuses the copy: the page shows nothing.
    }
  }

  /**
   * The key of a segment in a list of Svelte. A diagram has the id of its block: when the
   * page changes, the box of a new diagram is a new component, with no local change.
   */
  function keyOf(segment: Segment, index: number): string {
    if (segment.type === 'diagram') {
      return `diagram:${segment.blockId}`;
    }
    return `text:${segment.blockIds[0] ?? index}`;
  }

  /** The key of a piece in the list of a segment of text: a new Markdown makes a new element. */
  function pieceKey(piece: Piece): string {
    return `${piece.id}\n${piece.markdown}`;
  }
</script>

<div class="toolbar">
  <button
    type="button"
    class="copy"
    onclick={copyPage}
    disabled={!clipboardAvailable || text().length === 0}
  >
    {copied ? 'Copied' : 'Copy page'}
  </button>
</div>

{#if text().length === 0}
  <p class="empty">The page has no block.</p>
{:else if render() === 'html'}
  <div class="page rendered">
    {#each groups() as group, index (index)}
      <div class="markdown" class:phantom={group.phantom}>
        {#if group.phantom}
          <span class="gate">gate: {group.gates.join(', ')}</span>
        {/if}
        {#each group.segments as segment, segmentIndex (keyOf(segment, segmentIndex))}
          {#if segment.type === 'diagram'}
            <MermaidDiagram
              blockId={segment.blockId}
              source={segment.source}
              markdown={segment.markdown}
              phantom={group.phantom}
              gate={segment.gate}
            />
          {:else}
            {@html renderMarkdownWithBlocks(segment.markdown, groupPieces()[index]?.[segmentIndex] ?? [])}
          {/if}
        {/each}
      </div>
    {/each}
  </div>
{:else}
  <div class="page text">
    {#each segments() as segment, index (keyOf(segment, index))}
      {#if segment.type === 'diagram'}
        <MermaidDiagram
          blockId={segment.blockId}
          source={segment.source}
          markdown={segment.markdown}
          phantom={segment.phantom}
          gate={segment.gate}
        />
      {:else}
        <!-- The list has no whitespace between the tags: the text of the `pre` is the Markdown of the segment. -->
        <pre class="page-text">{#each segmentPieces()[index] ?? [] as piece (pieceKey(piece))}<span class="page-block" data-block-ids={piece.id}>{piece.gap}{piece.markdown}</span>{/each}</pre>
      {/if}
    {/each}
  </div>
{/if}
