<script lang="ts">
  // The box of one Mermaid block: the Mermaid text, or the diagram.
  //
  // The form of the box is the toggle of the page (`app.item.diagrams`), or the local
  // change of this diagram. The local change is a state of the component: it is not in the
  // URL and not in the storage of the browser, and it goes away with the component. It is
  // the one exception to the rule that the logic is in the stores: the value is not a
  // choice of the human for the application.
  //
  // The SVG comes from Mermaid with the security level `strict`
  // (`web/src/lib/mermaid/mermaid.ts`). It goes to the DOM with `{@html}` here only.
  import {getAppStore} from '../../context.js';
  import {renderMermaid} from '../mermaid/mermaid.js';
  import type {ItemDiagrams} from '../../stores/routes/ItemRoute.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import MermaidPopup from './MermaidPopup.svelte';

  let {
    /** The id of the block: the toggle of the diagram has it in its name. */
    blockId,
    /** The Mermaid text of the diagram, without the fences. */
    source,
    /** The Markdown of the block, for the source. */
    markdown,
    /** `true` when the block is phantom. */
    phantom = false,
    /** The label of the gate of the block, or `null`. */
    gate = null
  }: {
    blockId: string;
    source: string;
    markdown: string;
    phantom?: boolean;
    gate?: string | null;
  } = $props();

  const app = getAppStore();
  const pageDiagrams = mobxObservable(() => app.item.diagrams);

  /** The local change of this diagram, or `null` when the box follows the toggle of the page. */
  let override = $state<ItemDiagrams | null>(null);
  /** The form of the page for this box: `true` when the box shows the diagram. */
  const shown = $derived((override ?? pageDiagrams()) === 'rendered');

  /** The state of the render. `idle` is the form `source`. */
  let status = $state<'idle' | 'rendering' | 'done' | 'error'>('idle');
  let svg = $state('');
  let message = $state('');
  /** Grows on each render and when the effect stops: the answers that are not the last are dropped. */
  let renderCounter = 0;
  /** `true` when the popup of the diagram is open. */
  let popupOpen = $state(false);

  $effect(() => {
    if (!shown) {
      status = 'idle';
      svg = '';
      message = '';
      return;
    }
    // The effect reads `source` here: a new source starts a new render.
    const text = source;
    const run = ++renderCounter;
    status = 'rendering';
    renderMermaid(text).then(
      (result: string) => {
        if (run !== renderCounter) {
          return;
        }
        svg = result;
        status = 'done';
      },
      (error: unknown) => {
        if (run !== renderCounter) {
          return;
        }
        message = error instanceof Error ? error.message : String(error);
        status = 'error';
      }
    );
    return () => {
      ++renderCounter;
    };
  });

  /** Sets the local change of this diagram. */
  function setOverride(value: ItemDiagrams): void {
    override = value;
  }

  /** Opens the popup of the diagram. */
  function openPopup(): void {
    popupOpen = true;
  }

  /** Closes the popup of the diagram. */
  function closePopup(): void {
    popupOpen = false;
  }
</script>

<div class="mermaid" class:phantom>
  {#if phantom}
    <span class="gate">gate: {gate ?? '-'}</span>
  {/if}
  <div class="mermaid-bar">
    <span class="label">Mermaid</span>
    <div class="toggle" role="group" aria-label="Diagram {blockId}">
      <button type="button" aria-pressed={!shown} onclick={() => setOverride('source')}>Source</button>
      <button type="button" aria-pressed={shown} onclick={() => setOverride('rendered')}>Rendered</button>
    </div>
  </div>
  {#if !shown}
    <pre class="mermaid-source">{markdown}</pre>
  {:else if status === 'rendering'}
    <p class="mermaid-loading">Rendering the diagram...</p>
  {:else if status === 'error'}
    <p class="mermaid-error" role="alert">The diagram has an error: {message}</p>
    <pre class="mermaid-source">{markdown}</pre>
  {:else}
    {@html svg}
    <details class="mermaid-source">
      <summary>Source</summary>
      <pre>{markdown}</pre>
    </details>
    <div class="mermaid-actions">
      <button type="button" class="link" onclick={openPopup}>Full screen</button>
    </div>
  {/if}
</div>

{#if popupOpen}
  <MermaidPopup {blockId} {source} onclose={closePopup} />
{/if}
