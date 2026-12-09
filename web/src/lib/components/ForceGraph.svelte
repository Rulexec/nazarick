<script lang="ts">
  // The drawing of the graph: one circle for each node, one arrow for each relation.
  //
  // The layout is the simulation of `../graph/layout.ts`. Each step of the simulation gives
  // new positions, and the component writes them to the elements. The component reads no
  // store of the data: it gets the nodes and the arrows as properties. It reads the
  // description only, for the group of the status of a node.
  //
  // The pointer:
  // - A drag that starts on a node moves the node. The click that follows a drag does not
  //   open the page of the item: the component prevents that click. A click with no move
  //   is a plain click on a link, and the router opens the page.
  // - A drag that starts on the empty area moves the view. The wheel zooms around the pointer.
  //
  // The zoom and the move follow the popup of a diagram (`MermaidPopup.svelte`): the pure
  // functions of `../mermaid/zoom.ts`, and the CSS transform of the stage. The stage is the
  // `<svg>`: it has the size 0 at the center of the viewport, and its content is visible
  // outside that size. Thus the origin of the positions of the nodes is the center of the
  // viewport, and the component needs no measure of the viewport.
  import {getAppStore} from '../../context.js';
  import type {GraphEdge, ItemRow} from '../api/schemas.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {statusGroupOf} from '../status/statusGroup.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import {INITIAL_VIEW, panBy, pointOf, transformOf, wheelFactor, zoomAt, type View} from '../mermaid/zoom.js';
  import {
    LABEL_BASELINE,
    RING_WIDTH,
    degreeOf,
    edgeLabelPoint,
    edgePath,
    initialPositions,
    labelOf,
    radiusOf,
    type Point
  } from '../graph/model.js';
  import {createLayout, type Layout, type LayoutNode} from '../graph/layout.js';
  import StatusBadge from './StatusBadge.svelte';

  let {
    /** The nodes of the graph: the items. */
    nodes,
    /** The arrows of the graph: the relations. */
    edges
  }: {
    nodes: ItemRow[];
    edges: GraphEdge[];
  } = $props();

  const app = getAppStore();

  const describe = mobxObservable(() => app.describe.output);

  /** A move of less than this distance in pixels is a click, not a drag. */
  const CLICK_PIXELS = 4;

  /** The positions of the nodes at the last step of the simulation. */
  let frame = $state<{id: number; x: number; y: number}[]>([]);
  /** The id of the node under the pointer, or `null`. */
  let hovered = $state<number | null>(null);
  /** The view of the stage. */
  let view = $state<View>({...INITIAL_VIEW});
  /** The message of the error of the load of the package, or `null`. */
  let loadError = $state<string | null>(null);
  let viewport: HTMLDivElement | null = $state(null);

  /** The drag in progress. It is not a state: the view and the layout change, not the drag. */
  let drag: {
    kind: 'none' | 'node' | 'view';
    pointerId: number;
    id: number;
    x: number;
    y: number;
    startX: number;
    startY: number;
    moved: boolean;
  } = {kind: 'none', pointerId: -1, id: 0, x: 0, y: 0, startX: 0, startY: 0, moved: false};

  /** `true` when the gesture of the pointer that ended moved: the next click on a node is the end of a drag. */
  let gestureMoved = false;

  /** The simulation of the graph. It is not a state: the component reads it in the handlers. */
  let layout: Layout | null = null;
  /** Grows on each graph and when the effect stops: the answers that are not the last are dropped. */
  let runCounter = 0;

  const nodeOf = $derived(new Map(nodes.map((node) => [node.id, node])));
  const degree = $derived(degreeOf(edges));
  const positions = $derived(new Map(frame.map((point) => [point.id, {x: point.x, y: point.y}])));
  const radii = $derived(new Map(nodes.map((node) => [node.id, radiusOf(degree.get(node.id) ?? 0)])));
  const nodeUnderPointer = $derived(hovered === null ? null : (nodeOf.get(hovered) ?? null));

  /** The radius of the circle of the node `id`. */
  function radiusOfNode(id: number): number {
    return radii.get(id) ?? radiusOf(0);
  }

  // The simulation: one for each graph. The effect reads the nodes and the arrows, thus it
  // runs again when the graph changes.
  $effect(() => {
    const currentNodes = nodes;
    const currentEdges = edges;
    const run = ++runCounter;
    layout = null;
    hovered = null;
    loadError = null;
    frame = [];

    const layoutNodes: LayoutNode[] = initialPositions(currentNodes.length).map((point, index) => ({
      id: currentNodes[index]!.id,
      x: point.x,
      y: point.y,
      fx: null,
      fy: null
    }));
    const links = currentEdges.map((edge) => ({source: edge.from, target: edge.to}));
    let created: Layout | null = null;

    // The titles give the label of each node: two labels never touch.
    createLayout(
      layoutNodes,
      links,
      currentNodes.map((node) => node.title),
      () => {
        if (run !== runCounter) {
          return;
        }
        frame = layoutNodes.map((node) => ({id: node.id, x: node.x, y: node.y}));
      }
    ).then(
      (result) => {
        if (run !== runCounter) {
          // The graph changed during the load: this simulation must not run.
          result.stop();
          return;
        }
        created = result;
        layout = result;
      },
      (error: unknown) => {
        if (run !== runCounter) {
          return;
        }
        loadError = error instanceof Error ? error.message : String(error);
      }
    );

    return () => {
      ++runCounter;
      created?.stop();
      layout = null;
    };
  });

  /** The pointer of an event, in pixels from the center of the viewport. */
  function pointerFromCenter(event: MouseEvent): Point {
    const rect = viewport?.getBoundingClientRect();
    const left = rect === undefined ? 0 : rect.left + rect.width / 2;
    const top = rect === undefined ? 0 : rect.top + rect.height / 2;
    return {x: event.clientX - left, y: event.clientY - top};
  }

  /** Sets the move of the pointer, and tells whether the gesture moved since its start. */
  function trackPointer(event: PointerEvent): void {
    drag.x = event.clientX;
    drag.y = event.clientY;
    if (
      Math.abs(event.clientX - drag.startX) > CLICK_PIXELS ||
      Math.abs(event.clientY - drag.startY) > CLICK_PIXELS
    ) {
      drag.moved = true;
    }
  }

  /** Starts the drag of a node. */
  function onNodePointerDown(event: PointerEvent, id: number): void {
    if (event.button !== 0) {
      return;
    }
    gestureMoved = false;
    drag = {
      kind: 'node',
      pointerId: event.pointerId,
      id,
      x: event.clientX,
      y: event.clientY,
      startX: event.clientX,
      startY: event.clientY,
      moved: false
    };
    // jsdom has no capture of a pointer; a browser keeps the events of the drag.
    (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
  }

  /** Starts the move of the view on the empty area of the viewport only. */
  function onViewPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || event.target !== viewport) {
      return;
    }
    drag = {
      kind: 'view',
      pointerId: event.pointerId,
      id: 0,
      x: event.clientX,
      y: event.clientY,
      startX: event.clientX,
      startY: event.clientY,
      moved: false
    };
    // jsdom has no capture of a pointer; a browser keeps the events of the drag.
    (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  }

  /** Moves the node of the drag, or the view. */
  function onPointerMove(event: PointerEvent): void {
    if (drag.kind === 'none' || event.pointerId !== drag.pointerId) {
      return;
    }
    if (drag.kind === 'node') {
      const fromCenter = pointerFromCenter(event);
      const stage = pointOf(view, fromCenter.x, fromCenter.y);
      layout?.drag(drag.id, stage.x, stage.y);
    } else {
      view = panBy(view, event.clientX - drag.x, event.clientY - drag.y);
    }
    trackPointer(event);
  }

  /** Ends the drag: the node is free again. */
  function onPointerUp(event: PointerEvent): void {
    if (drag.kind === 'none' || event.pointerId !== drag.pointerId) {
      return;
    }
    if (drag.kind === 'node') {
      layout?.release(drag.id);
      gestureMoved = drag.moved;
    }
    drag = {...drag, kind: 'none', pointerId: -1};
  }

  /** Ends a drag that the browser cancels: the node is free, and the next click is a plain click. */
  function onPointerCancel(): void {
    if (drag.kind === 'node') {
      layout?.release(drag.id);
    }
    gestureMoved = false;
    drag = {...drag, kind: 'none', pointerId: -1};
  }

  /** The click at the end of a drag of a node does not open the page of the item. */
  function onNodeClick(event: MouseEvent): void {
    const moved = gestureMoved;
    gestureMoved = false;
    if (moved) {
      // The router reads `defaultPrevented`: it does nothing. The event goes to `window`.
      event.preventDefault();
    }
  }

  /** Zooms around the pointer. */
  function onWheel(event: WheelEvent): void {
    event.preventDefault();
    const fromCenter = pointerFromCenter(event);
    view = zoomAt(view, wheelFactor(event), fromCenter.x, fromCenter.y);
  }

  /** Puts the view back at the center of the graph, with no zoom. */
  function resetView(): void {
    view = {...INITIAL_VIEW};
  }
</script>

<div class="graph" data-testid="force-graph">
  <div class="graph-bar">
    <span class="zoom">{Math.round(view.scale * 100)}%</span>
    <button type="button" onclick={resetView}>Reset view</button>
  </div>
  <div
    class="graph-viewport"
    role="presentation"
    bind:this={viewport}
    onwheel={onWheel}
    onpointerdown={onViewPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
  >
    {#if loadError !== null}
      <p class="graph-error" role="alert">The graph has an error: {loadError}</p>
    {:else}
      <svg class="graph-stage" style:transform={transformOf(view)}>
        <defs>
          <marker
            id="graph-arrow"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="10"
            markerHeight="10"
            markerUnits="userSpaceOnUse"
            orient="auto"
          >
            <path class="graph-arrow" d="M 0 0 L 10 5 L 0 10 z" />
          </marker>
        </defs>
        <g class="graph-edges">
          {#each edges as edge, index (index)}
            {@const label = edgeLabelPoint(edge, positions)}
            <path
              class="graph-edge"
              d={edgePath(edge, positions, radii)}
              marker-end="url(#graph-arrow)"
              data-type={edge.type}
            />
            <text class="graph-edge-label" x={label.x} y={label.y}>{edge.type}</text>
          {/each}
        </g>
        <g class="graph-nodes">
          {#each frame as point (point.id)}
            {@const node = nodeOf.get(point.id)}
            {#if node !== undefined}
              {@const radius = radiusOfNode(node.id)}
              {@const group = statusGroupOf(node.status, node.kind, describe())}
              <!-- Svelte types an `<a>` as an anchor of HTML, even in an `<svg>`: the attribute
                   `transform` is an error of types on it. The group has the position. -->
              <g class="graph-node-position" transform={`translate(${point.x}, ${point.y})`}>
                <a
                  class="graph-node"
                  href={itemHref(String(node.id))}
                  data-id={node.id}
                  data-kind={node.kind}
                  onpointerdown={(event) => onNodePointerDown(event, node.id)}
                  onclick={onNodeClick}
                  onpointerenter={() => (hovered = node.id)}
                  onpointerleave={() => (hovered = null)}
                >
                  <circle class="ring" data-group={group} r={radius + RING_WIDTH} />
                  <circle class="disc" r={radius} />
                  <text class="graph-node-label" y={radius + LABEL_BASELINE}>{labelOf(node.title)}</text>
                </a>
              </g>
            {/if}
          {/each}
        </g>
      </svg>
    {/if}
    <div class="graph-info" aria-live="polite">
      {#if nodeUnderPointer !== null}
        <p class="graph-info-title">
          <span>#{nodeUnderPointer.id} {nodeUnderPointer.title}</span>
          <StatusBadge status={nodeUnderPointer.status} kind={nodeUnderPointer.kind} />
        </p>
        <p class="graph-info-meta">
          {nodeUnderPointer.kind}
          <span class="dot" aria-hidden="true">·</span>
          {nodeUnderPointer.project ?? 'no project'}
          <span class="dot" aria-hidden="true">·</span>
          {degree.get(nodeUnderPointer.id) ?? 0} relations
        </p>
      {:else}
        <p class="graph-info-empty">Move the pointer over a node.</p>
      {/if}
    </div>
  </div>
</div>
