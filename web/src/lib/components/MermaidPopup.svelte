<script lang="ts">
  // The popup of a diagram: the diagram at the width of the viewport, with the zoom by the
  // wheel and the move by a drag.
  //
  // The rules of the pointer:
  // - A drag starts on the empty area of the viewport only, outside the diagram. A drag on
  //   the diagram selects its text: the SVG does not start a move.
  // - A click without a move on the empty area closes the popup. The keys Escape and the
  //   button Close close it too.
  //
  // The diagram is rendered a second time, with a new id: the two SVG in the page have
  // different ids, thus their internal references agree. The SVG goes to the DOM with
  // `{@html}` here, as in `MermaidDiagram.svelte`, with the security level `strict`.
  import {renderMermaid} from '../mermaid/mermaid.js';
  import {
    INITIAL_VIEW,
    panBy,
    transformOf,
    wheelFactor,
    zoomAt,
    type View
  } from '../mermaid/zoom.js';

  let {
    /** The Mermaid text of the diagram, without the fences. */
    source,
    /** The id of the block: the name of the dialog. */
    blockId,
    /** The call that closes the popup. */
    onclose
  }: {
    source: string;
    blockId: string;
    onclose: () => void;
  } = $props();

  /** The state of the render. */
  let status = $state<'rendering' | 'done' | 'error'>('rendering');
  let svg = $state('');
  let message = $state('');
  /** The view of the stage. */
  let view = $state<View>({...INITIAL_VIEW});
  let viewport: HTMLDivElement | null = $state(null);

  /** Grows on each render and when the effect stops: the answers that are not the last are dropped. */
  let renderCounter = 0;

  /** The drag in progress. It is not a state: the view changes, not the drag. */
  let drag = {active: false, pointerId: -1, x: 0, y: 0, startX: 0, startY: 0, moved: false};

  /** A move of less than this distance in pixels is a click, not a drag. */
  const CLICK_PIXELS = 4;

  $effect(() => {
    const run = ++renderCounter;
    renderMermaid(source).then(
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

  $effect(() => {
    // The page does not scroll behind the popup.
    const before = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = before;
    };
  });

  /** Puts the diagram back at the width of the viewport, at its center. */
  function resetView(): void {
    view = {...INITIAL_VIEW};
  }

  /** Zooms around the pointer. */
  function onWheel(event: WheelEvent): void {
    event.preventDefault();
    if (viewport === null) {
      return;
    }
    const rect = viewport.getBoundingClientRect();
    const cx = event.clientX - rect.left - rect.width / 2;
    const cy = event.clientY - rect.top - rect.height / 2;
    view = zoomAt(view, wheelFactor(event), cx, cy);
  }

  /** Starts a drag on the empty area of the viewport only. */
  function onPointerDown(event: PointerEvent): void {
    if (event.target !== viewport) {
      return;
    }
    drag = {
      active: true,
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      startX: event.clientX,
      startY: event.clientY,
      moved: false
    };
    // jsdom has no capture of a pointer; a browser keeps the events of the drag.
    (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  }

  /** Moves the stage with the pointer during a drag. */
  function onPointerMove(event: PointerEvent): void {
    if (!drag.active || event.pointerId !== drag.pointerId) {
      return;
    }
    view = panBy(view, event.clientX - drag.x, event.clientY - drag.y);
    drag.x = event.clientX;
    drag.y = event.clientY;
    if (Math.abs(event.clientX - drag.startX) > CLICK_PIXELS || Math.abs(event.clientY - drag.startY) > CLICK_PIXELS) {
      drag.moved = true;
    }
  }

  /** Ends a drag. A click on the empty area closes the popup. */
  function onPointerUp(event: PointerEvent): void {
    if (!drag.active || event.pointerId !== drag.pointerId) {
      return;
    }
    const click = !drag.moved && event.target === viewport;
    drag.active = false;
    if (click) {
      onclose();
    }
  }

  /** Ends a drag that the browser cancels: nothing closes. */
  function onPointerCancel(): void {
    drag.active = false;
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKeyDown} />

<div class="mermaid-popup" role="dialog" aria-modal="true" aria-label="Diagram {blockId}">
  <div class="mermaid-popup-bar">
    <span class="title">Diagram {blockId}</span>
    <span class="zoom">{Math.round(view.scale * 100)}%</span>
    <button type="button" onclick={resetView}>Reset view</button>
    <button type="button" class="close" onclick={onclose}>Close</button>
  </div>
  <div
    class="mermaid-popup-viewport"
    role="presentation"
    bind:this={viewport}
    onwheel={onWheel}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
  >
    {#if status === 'done'}
      <div class="mermaid-popup-stage" style:transform={transformOf(view)}>
        {@html svg}
      </div>
    {:else if status === 'error'}
      <p class="mermaid-error" role="alert">The diagram has an error: {message}</p>
    {:else}
      <p class="mermaid-loading">Rendering the diagram...</p>
    {/if}
  </div>
</div>
