import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';
import ForceGraph from './ForceGraph.svelte';
import {appContext, clickEvent, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {falseForce} from '../graph/falseForce.js';
import type {GraphEdge} from '../api/schemas.js';
import {flush, makeRow} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

/** The nodes of the tests: three items of three kinds. */
const NODES = [
  makeRow({id: 7, kind: 'task', slug: 'a-task', title: 'A task', status: 'todo', project: 'nazarick'}),
  makeRow({id: 8, kind: 'plan', slug: 'a-plan', title: 'A plan', status: 'Draft', project: 'nazarick'}),
  makeRow({
    id: 9,
    kind: 'memory',
    slug: 'a-note',
    title: 'A note with a title that is long enough to be cut in the label',
    status: 'active',
    project: null
  })
];

/** The arrows of the tests: one relation, and one relation of an item with itself. */
const EDGES: GraphEdge[] = [
  {from: 7, type: 'has-plan', to: 8},
  {from: 9, type: 'see-also', to: 9}
];

describe('ForceGraph', () => {
  let app: AppStore;

  /** What the tests read on the page that `render` gives. */
  interface Screen {
    container: HTMLElement;
    getByText: (text: string) => HTMLElement;
    getByRole: (role: string, options?: {name?: string}) => HTMLElement;
    rerender: (props: Record<string, unknown>) => Promise<void>;
  }

  /** Renders the graph with the nodes and the arrows of the tests. */
  function renderGraph(nodes = NODES, edges = EDGES): Screen {
    return render(ForceGraph, {
      props: {nodes, edges},
      context: appContext(app)
    }) as unknown as Screen;
  }

  /** The nodes of the drawing, in the order of the answer. jsdom has no `SVGAElement`: the
   * nodes are read with a selector of the class. */
  function nodeLinks(screen: Screen): Element[] {
    return [...screen.container.querySelectorAll('a.graph-node')];
  }

  /** The transform of CSS of the stage when the view is at its start. */
  const START = 'translate(0px, 0px) scale(1)';

  /** The position of the node at `index`, from the attribute `transform` of the group around its anchor. */
  function positionOf(screen: Screen, index: number): {x: number; y: number} {
    const group = screen.container.querySelectorAll('g.graph-node-position')[index]!;
    const parts = group.getAttribute('transform')!.match(/translate\(([^,]+), ([^)]+)\)/)!;
    return {x: Number(parts[1]), y: Number(parts[2])};
  }

  /** The numbers of the attribute `d` of a path: `x` and `y` of its two ends. */
  function numbersOf(d: string): number[] {
    return d.match(/-?\d+(?:\.\d+)?(?:e-?\d+)?/g)!.map(Number);
  }

  /** The transform of CSS of the stage: the zoom and the move of the view. */
  function stageTransformOf(screen: Screen): string {
    return screen.container.querySelector<SVGSVGElement>('.graph-stage')!.style.transform;
  }

  /** Renders the graph and waits for the first step of the simulation. */
  async function openGraph(nodes = NODES, edges = EDGES): Promise<Screen> {
    const screen = renderGraph(nodes, edges);
    await settle(() => nodeLinks(screen).length === nodes.length);
    return screen;
  }

  /** Sends an event of the wheel to the viewport, then waits for the DOM. The event must be
   * cancelled by the graph. */
  async function wheel(screen: Screen, deltaY: number): Promise<void> {
    const viewport = screen.container.querySelector('.graph-viewport')!;
    const event = new WheelEvent('wheel', {deltaY, deltaMode: 0, bubbles: true, cancelable: true});
    viewport.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    await flush();
  }

  /**
   * Sends an event of the pointer to an element.
   *
   * jsdom has no `PointerEvent`: the event is a `MouseEvent`, with the position, and the
   * `pointerId` is on the event by hand.
   */
  async function pointerEvent(
    target: Element,
    type: string,
    init: {pointerId: number; clientX: number; clientY: number; button?: number}
  ): Promise<void> {
    const event = new MouseEvent(type, {
      ...init,
      bubbles: true,
      cancelable: true,
      button: init.button ?? 0
    });
    Object.defineProperty(event, 'pointerId', {value: init.pointerId});
    await fireEvent(target, event);
  }

  afterEach(() => {
    endTestApp(app);
    vi.restoreAllMocks();
  });

  it('draws one link for each node, with the address of its page, its kind and its group', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();

    const links = nodeLinks(screen);
    expect(links.map((link) => link.getAttribute('href'))).toEqual([
      '/items/7',
      '/items/8',
      '/items/9'
    ]);
    expect(links.map((link) => link.getAttribute('data-kind'))).toEqual(['task', 'plan', 'memory']);
    // `todo` is the first status of `task` in the description and `active` is the first
    // status of `memory`. The description of the tests does not know `plan`: the group is
    // `other`. The group is on the ring of the node.
    const groupsOf = (link: Element): string | null =>
      link.querySelector('circle.ring')!.getAttribute('data-group');
    expect(links.map(groupsOf)).toEqual(['todo', 'other', 'todo']);
    // Each node has its ring and its disc, and the title as its label. A long title is cut.
    expect(links.map((link) => link.querySelectorAll('circle').length)).toEqual([2, 2, 2]);
    expect(links[0]!.querySelector('text')!.textContent).toBe('A task');
    expect(links[2]!.querySelector('text')!.textContent).toBe(`${NODES[2]!.title.slice(0, 28)}…`);
    // The marker of the head of the arrows is in the SVG.
    expect(screen.container.querySelector('marker#graph-arrow')).toBeTruthy();
  });

  it('puts the nodes at the first step of the simulation: the spiral, moved by one step', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();

    // The false simulation adds 1 to `x` and to `y` on each step: one step since the start.
    expect(positionOf(screen, 0)).toEqual({x: 1, y: 1});
    const second = positionOf(screen, 1);
    expect(second.x).toBeCloseTo(40 * Math.cos(2.399963) + 1, 4);
    expect(second.y).toBeCloseTo(40 * Math.sin(2.399963) + 1, 4);
    expect(falseForce.simulations).toBe(1);
    expect(falseForce.ticks).toBe(1);
  });

  it('draws one path and one label for each arrow, with the type', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();

    const paths = [...screen.container.querySelectorAll('path.graph-edge')];
    expect(paths.map((path) => path.getAttribute('data-type'))).toEqual(['has-plan', 'see-also']);
    expect(paths.every((path) => path.getAttribute('marker-end') === 'url(#graph-arrow)')).toBe(
      true
    );
    // The first arrow goes from the border of the task to the gap from the plan. The radius
    // of a node that has one relation is 6.5, and the nodes moved by one step.
    const [sx, sy, ex, ey] = numbersOf(paths[0]!.getAttribute('d')!);
    expect(Math.hypot(sx! - 1, sy! - 1)).toBeCloseTo(6.5, 6);
    expect(
      Math.hypot(ex! - (40 * Math.cos(2.399963) + 1), ey! - (40 * Math.sin(2.399963) + 1))
    ).toBeCloseTo(6.5 + 2, 6);
    // The relation of the note with itself is a loop: its radius is the radius of the node
    // (7: two arrows touch it) and 8 more.
    expect(paths[1]!.getAttribute('d')!.startsWith('M ')).toBe(true);
    expect(paths[1]!.getAttribute('d')).toContain(' A 15 15 0 0 1 ');
    expect(
      [...screen.container.querySelectorAll('text.graph-edge-label')].map((text) => text.textContent)
    ).toEqual(['has-plan', 'see-also']);
  });

  it('shows the card of the node under the pointer, and a text when there is none', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();

    expect(screen.getByText('Move the pointer over a node.')).toBeTruthy();

    // jsdom has no `PointerEvent`: the event is a `MouseEvent` with the type of the pointer.
    nodeLinks(screen)[0]!.dispatchEvent(new MouseEvent('pointerenter'));
    await flush();

    expect(screen.getByText('#7 A task')).toBeTruthy();
    // The kind, the project and the count of the relations of the node.
    const meta = screen.container.querySelector('.graph-info-meta')!;
    expect(meta.textContent).toContain('task');
    expect(meta.textContent).toContain('nazarick');
    expect(meta.textContent).toContain('1 relations');
    // The badge of the status is in the card.
    expect(screen.container.querySelector('.graph-info .status-badge')!.textContent).toContain(
      'todo'
    );

    nodeLinks(screen)[0]!.dispatchEvent(new MouseEvent('pointerleave'));
    await flush();
    expect(screen.getByText('Move the pointer over a node.')).toBeTruthy();
  });

  it('lets a plain click on a node go to the router, which opens the page of the item', async () => {
    ({app} = startTestApp('/graph'));
    const screen = await openGraph();

    // The click is on a shape in the link: the router finds the link of the shape.
    clickEvent(nodeLinks(screen)[1]!.querySelector('circle')!);

    expect(window.location.pathname).toBe('/items/8');
  });

  it('moves a node with a drag, and prevents the click at the end of the drag', async () => {
    ({app} = startTestApp('/graph'));
    const screen = await openGraph();
    const node = nodeLinks(screen)[0]!;
    const before = falseForce.ticks;

    await pointerEvent(node, 'pointerdown', {pointerId: 1, clientX: 100, clientY: 80});
    await pointerEvent(node, 'pointermove', {pointerId: 1, clientX: 130, clientY: 95});
    await pointerEvent(node, 'pointerup', {pointerId: 1, clientX: 130, clientY: 95});

    // The node is fixed at the pointer, and the simulation runs again: one step more, which
    // puts the node at the pointer. The viewport has no size in jsdom, thus the pointer is
    // the point of the stage. The node is free at the end. The viewport has no size in jsdom, thus the pointer is
    // the point of the stage. The node is free at the end.
    expect(falseForce.ticks).toBe(before + 1);
    expect(falseForce.alphaTargets).toBe(2);
    expect(positionOf(screen, 0)).toEqual({x: 130, y: 95});

    // The click at the end of the drag is prevented: the router does not open the page.
    clickEvent(node.querySelector('circle')!);
    expect(window.location.pathname).toBe('/graph');

    // The next plain click opens the page.
    clickEvent(nodeLinks(screen)[0]!.querySelector('circle')!);
    expect(window.location.pathname).toBe('/items/7');
  });

  it('zooms with the wheel around the pointer, and comes back with Reset view', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();

    expect(stageTransformOf(screen)).toBe(START);
    expect(screen.getByText('100%')).toBeTruthy();

    await wheel(screen, -100);
    const scale = Number(stageTransformOf(screen).match(/scale\(([^)]+)\)/)![1]);
    expect(scale).toBeGreaterThan(1);
    expect(screen.getByText(`${Math.round(scale * 100)}%`)).toBeTruthy();

    await wheel(screen, 1000);
    expect(Number(stageTransformOf(screen).match(/scale\(([^)]+)\)/)![1])).toBeLessThan(1);

    await fireEvent.click(screen.getByRole('button', {name: 'Reset view'}));
    expect(stageTransformOf(screen)).toBe(START);
  });
  it('moves the view with a drag on the empty area of the viewport', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();
    const viewport = screen.container.querySelector('.graph-viewport')!;

    await pointerEvent(viewport, 'pointerdown', {pointerId: 2, clientX: 10, clientY: 10});
    await pointerEvent(viewport, 'pointermove', {pointerId: 2, clientX: 40, clientY: -5});
    await pointerEvent(viewport, 'pointerup', {pointerId: 2, clientX: 40, clientY: -5});

    expect(stageTransformOf(screen)).toBe('translate(30px, -15px) scale(1)');
    // A drag of the view does not make the simulation run again.
    expect(falseForce.alphaTargets).toBe(0);
  });

  it('starts a new simulation for a new graph, and stops the old one', async () => {
    ({app} = startTestApp('/'));
    const screen = await openGraph();
    expect(falseForce.simulations).toBe(1);
    expect(falseForce.stops).toBe(0);

    await screen.rerender({props: {nodes: [NODES[1]!], edges: []}});

    await settle(() => nodeLinks(screen).length === 1);
    expect(falseForce.simulations).toBe(2);
    expect(falseForce.stops).toBe(1);
    expect(nodeLinks(screen)[0]!.getAttribute('href')).toBe('/items/8');
    expect(screen.container.querySelectorAll('path.graph-edge')).toHaveLength(0);

    // The component goes: the last simulation stops.
    endTestApp(app);
    expect(falseForce.stops).toBe(2);
  });
});
